use std::sync::mpsc as std_mpsc;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use khmer_tinyasr_core::{
    KhmerEngine, LiveEvent, LiveSessionOptions, TARGET_SAMPLE_RATE, resample_linear,
};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc as tokio_mpsc;
use tracing::{debug, warn};

use crate::metrics::{GaugeGuard, ServerMetrics};
use crate::server::{AppState, parse_hotwords};

#[derive(Debug, Deserialize, Default)]
pub struct RealtimeQuery {
    pub language: Option<String>,
    pub beam: Option<usize>,
    pub sample_rate: Option<u32>,
    /// "pcm16" (default, 16-bit signed LE) or "f32" (32-bit float LE).
    pub format: Option<String>,
    pub low_cpu: Option<bool>,
    pub prompt: Option<String>,
    pub hotwords: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PcmFormat {
    Pcm16,
    F32,
}

enum WorkerCmd {
    Audio(Vec<f32>),
    Finish,
}

enum WorkerOut {
    Event(LiveEvent),
    Error(String),
    Done,
}

pub async fn ws_realtime(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(query): Query<RealtimeQuery>,
) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, state.engine, state.metrics, query))
}

fn decode_pcm_chunk(bytes: &[u8], fmt: PcmFormat, input_sr: u32) -> Vec<f32> {
    let mono: Vec<f32> = match fmt {
        Pcm16 => bytes
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect(),
        F32 => bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
    };
    if input_sr == TARGET_SAMPLE_RATE {
        mono
    } else {
        resample_linear(&mono, input_sr, TARGET_SAMPLE_RATE)
    }
}

use PcmFormat::*;

async fn handle_socket(
    socket: WebSocket,
    engine: Arc<KhmerEngine>,
    metrics: Arc<ServerMetrics>,
    query: RealtimeQuery,
) {
    let _ws_guard = GaugeGuard::enter(&metrics.active_ws_sessions);
    let language = query
        .language
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "km".to_string());
    let beam = query.beam.unwrap_or(tinyasr::DEFAULT_BEAM).clamp(1, 8);
    let input_sr = query.sample_rate.unwrap_or(TARGET_SAMPLE_RATE).clamp(8000, 96000);
    let fmt = match query
        .format
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("f32") | Some("float32") => PcmFormat::F32,
        _ => PcmFormat::Pcm16,
    };
    let low_cpu = query.low_cpu.unwrap_or(false);
    let hotwords = query
        .hotwords
        .as_deref()
        .map(parse_hotwords)
        .unwrap_or_default();

    let session_opts = LiveSessionOptions {
        language: language.clone(),
        beam,
        low_cpu,
        prompt: query.prompt,
        hotwords,
    };

    let (mut ws_tx, mut ws_rx) = socket.split();

    let (cmd_tx, cmd_rx) = std_mpsc::sync_channel::<WorkerCmd>(64);
    let (out_tx, mut out_rx) = tokio_mpsc::unbounded_channel::<WorkerOut>();

    let chunk_ms = engine.chunk_ms();
    let worker_engine = engine.clone();
    let worker_opts = session_opts.clone();

    std::thread::spawn(move || {
        let mut session = match worker_engine.start_live_session(&worker_opts) {
            Ok(s) => s,
            Err(e) => {
                let _ = out_tx.send(WorkerOut::Error(e.to_string()));
                let _ = out_tx.send(WorkerOut::Done);
                return;
            }
        };

        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                WorkerCmd::Audio(pcm) => {
                    for ev in session.push(&pcm) {
                        if out_tx.send(WorkerOut::Event(ev)).is_err() {
                            return;
                        }
                    }
                }
                WorkerCmd::Finish => {
                    for ev in session.finish() {
                        if out_tx.send(WorkerOut::Event(ev)).is_err() {
                            return;
                        }
                    }
                    let _ = out_tx.send(WorkerOut::Done);
                    return;
                }
            }
        }
        // Client disconnected without explicit finish — clean exit.
    });

    // Send ready handshake
    let ready_msg = json!({
        "type": "ready",
        "language": language,
        "beam": beam,
        "sample_rate": TARGET_SAMPLE_RATE,
        "input_sample_rate": input_sr,
        "format": if fmt == PcmFormat::F32 { "f32" } else { "pcm16" },
        "chunk_ms": chunk_ms
    });
    if ws_tx
        .send(Message::Text(ready_msg.to_string().into()))
        .await
        .is_err()
    {
        return;
    }

    let mut finishing = false;

    loop {
        tokio::select! {
            maybe_out = out_rx.recv() => {
                match maybe_out {
                    Some(WorkerOut::Event(ev)) => {
                        if let Ok(txt) = serde_json::to_string(&ev) {
                            if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(WorkerOut::Error(msg)) => {
                        let err_msg = json!({ "type": "error", "message": msg });
                        let _ = ws_tx.send(Message::Text(err_msg.to_string().into())).await;
                        break;
                    }
                    Some(WorkerOut::Done) | None => {
                        let _ = ws_tx.send(Message::Text(json!({ "type": "done" }).to_string().into())).await;
                        let _ = ws_tx.send(Message::Close(None)).await;
                        break;
                    }
                }
            }
            maybe_in = ws_rx.next(), if !finishing => {
                match maybe_in {
                    Some(Ok(Message::Binary(bytes))) => {
                        if !bytes.is_empty() {
                            let pcm = decode_pcm_chunk(&bytes, fmt, input_sr);
                            if !pcm.is_empty() && cmd_tx.send(WorkerCmd::Audio(pcm)).is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Text(txt))) => {
                        let trimmed = txt.trim();
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                            match val.get("type").and_then(|v| v.as_str()) {
                                Some("finish") => {
                                    finishing = true;
                                    let _ = cmd_tx.send(WorkerCmd::Finish);
                                }
                                Some("ping") => {
                                    let _ = ws_tx.send(Message::Text(json!({ "type": "pong" }).to_string().into())).await;
                                }
                                other => {
                                    debug!(?other, "ignoring unknown ws control message");
                                }
                            }
                        } else if trimmed.eq_ignore_ascii_case("finish") {
                            finishing = true;
                            let _ = cmd_tx.send(WorkerCmd::Finish);
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = ws_tx.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        finishing = true;
                        let _ = cmd_tx.send(WorkerCmd::Finish);
                    }
                    Some(Err(e)) => {
                        warn!(error = %e, "websocket receive error");
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
}
