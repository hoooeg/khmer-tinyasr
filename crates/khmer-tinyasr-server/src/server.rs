use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::{error, info};

use khmer_tinyasr_core::{
    CoreError, DecodeMode, KhmerEngine, SubtitleConfig, TranscribeOptions, TranscribeResult,
    format_srt, format_vtt,
};

use crate::metrics::{GaugeGuard, ServerMetrics};
use crate::realtime::ws_realtime;

const STUDIO_HTML: &str = include_str!("../../../web/index.html");
const POSTMAN_COLLECTION_JSON: &str =
    include_str!("../../../docs/postman/khmer-tinyasr.postman_collection.json");
const POSTMAN_ENV_JSON: &str =
    include_str!("../../../docs/postman/khmer-tinyasr.local.postman_environment.json");

#[derive(Clone)]
pub struct AppState {
    pub engine: Arc<KhmerEngine>,
    pub api_key: Option<String>,
    pub max_upload_bytes: usize,
    pub max_audio_sec: Option<f64>,
    pub max_concurrent: usize,
    pub max_ws_sessions: usize,
    pub ws_idle_timeout: Duration,
    pub semaphore: Arc<Semaphore>,
    pub ws_semaphore: Arc<Semaphore>,
    pub metrics: Arc<ServerMetrics>,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub api_key: Option<String>,
    pub cors_origin: String,
    pub max_upload_mb: usize,
    pub max_audio_sec: u64,
    pub max_concurrent: usize,
    pub max_ws_sessions: usize,
    pub ws_idle_timeout_sec: u64,
}

#[derive(Debug, Deserialize, Default)]
pub struct TranscribeQuery {
    pub language: Option<String>,
    pub response_format: Option<String>,
    pub prompt: Option<String>,
    pub hotwords: Option<String>,
    pub beam: Option<usize>,
    pub mode: Option<String>,
    pub reference: Option<String>,
    pub filename: Option<String>,
    pub detect_language: Option<bool>,
}

#[derive(Debug, Serialize)]
struct OpenAiWord {
    word: String,
    start: f32,
    end: f32,
}

#[derive(Debug, Serialize)]
struct VerboseTranscriptionResponse {
    task: &'static str,
    language: String,
    duration: f64,
    text: String,
    words: Vec<OpenAiWord>,
    // Khmer TinyASR rich fields
    language_detection: Option<khmer_tinyasr_core::LidResult>,
    mode: DecodeMode,
    beam: usize,
    metrics: khmer_tinyasr_core::InferenceMetrics,
    units: Vec<khmer_tinyasr_core::Unit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cer: Option<khmer_tinyasr_core::CerReport>,
}

impl From<TranscribeResult> for VerboseTranscriptionResponse {
    fn from(r: TranscribeResult) -> Self {
        let words = r
            .units
            .iter()
            .map(|u| OpenAiWord {
                word: u.text.clone(),
                start: u.start,
                end: u.end,
            })
            .collect();
        Self {
            task: "transcribe",
            language: r.language,
            duration: r.duration,
            text: r.text,
            words,
            language_detection: r.language_detection,
            mode: r.mode,
            beam: r.beam,
            metrics: r.metrics,
            units: r.units,
            reference: r.reference,
            cer: r.cer,
        }
    }
}

pub fn build_router(state: AppState, cors_origin: &str) -> Router {
    let api_routes = Router::new()
        .route("/v1/models", get(list_models))
        .route("/v1/audio/transcriptions", post(transcribe_audio))
        .route("/v1/audio/detect-language", post(detect_language))
        .route("/v1/realtime", get(ws_realtime))
        .layer(middleware::from_fn_with_state(state.clone(), require_api_key));

    let cors = build_cors(cors_origin);

    Router::new()
        .route("/", get(serve_ui))
        .route("/ui", get(serve_ui))
        .route("/docs/postman/khmer-tinyasr.postman_collection.json", get(serve_postman_collection))
        .route("/docs/postman/khmer-tinyasr.local.postman_environment.json", get(serve_postman_env))
        .route("/health", get(health))
        .route("/metrics", get(prometheus_metrics))
        .merge(api_routes)
        .layer(DefaultBodyLimit::max(state.max_upload_bytes))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

fn build_cors(cors_origin: &str) -> CorsLayer {
    let trimmed = cors_origin.trim();
    let base = CorsLayer::new()
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::HeaderName::from_static("x-api-key"),
        ]);

    if trimmed.is_empty() || trimmed == "*" {
        base.allow_origin(Any)
    } else {
        let origins: Vec<HeaderValue> = trimmed
            .split(',')
            .filter_map(|s| HeaderValue::from_str(s.trim()).ok())
            .collect();
        if origins.is_empty() {
            base.allow_origin(Any)
        } else {
            base.allow_origin(origins)
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn require_api_key(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, Response> {
    let Some(expected) = state.api_key.as_deref() else {
        return Ok(next.run(req).await);
    };

    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")));

    let x_api_key = req
        .headers()
        .get("x-api-key")
        .and_then(|v| v.to_str().ok());

    // Browser WebSocket API cannot set custom headers, so allow `?api_key=` on /v1/realtime
    let query_api_key = if req.uri().path() == "/v1/realtime" {
        req.uri().query().and_then(|q| {
            q.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                (k == "api_key").then_some(v)
            })
        })
    } else {
        None
    };

    let provided = bearer.or(x_api_key).or(query_api_key);
    if provided.is_some_and(|p| constant_time_eq(p.as_bytes(), expected.as_bytes())) {
        Ok(next.run(req).await)
    } else {
        Err(api_error(
            StatusCode::UNAUTHORIZED,
            "invalid_api_key",
            "Missing or invalid API key. Pass Authorization: Bearer <key> or X-API-Key: <key>.",
        ))
    }
}

pub(crate) fn api_error(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    let body = json!({
        "error": {
            "message": message.into(),
            "type": "invalid_request_error",
            "code": code
        }
    });
    (status, Json(body)).into_response()
}

fn map_core_error(err: CoreError) -> Response {
    match err {
        CoreError::InvalidRequest(msg) | CoreError::AudioDecode(msg) => {
            api_error(StatusCode::BAD_REQUEST, "bad_request", msg)
        }
        other => {
            error!(error = %other, "internal transcription error");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", other.to_string())
        }
    }
}

async fn serve_ui() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(STUDIO_HTML),
    )
}

async fn serve_postman_collection() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"khmer-tinyasr.postman_collection.json\"",
            ),
        ],
        POSTMAN_COLLECTION_JSON,
    )
}

async fn serve_postman_env() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"khmer-tinyasr.local.postman_environment.json\"",
            ),
        ],
        POSTMAN_ENV_JSON,
    )
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "khmer-tinyasr",
        "version": env!("CARGO_PKG_VERSION"),
        "tinyasr_version": state.engine.tinyasr_version(),
        "model": "en-km.tzf",
        "languages": state.engine.languages(),
        "threads": state.engine.threads(),
        "paragraphs": state.engine.paragraphs_enabled(),
        "load_ms": (state.engine.load_ms() * 10.0).round() / 10.0,
        "auth_enabled": state.api_key.is_some(),
        "max_upload_mb": state.max_upload_bytes / (1024 * 1024),
        "max_audio_sec": state.max_audio_sec,
        "max_concurrent": state.max_concurrent,
        "max_ws_sessions": state.max_ws_sessions,
        "ws_idle_timeout_sec": state.ws_idle_timeout.as_secs(),
        "active_jobs": state.metrics.active_jobs.load(Ordering::Relaxed).max(0),
        "queued_jobs": state.metrics.queued_jobs.load(Ordering::Relaxed).max(0),
        "active_ws_sessions": state.metrics.active_ws_sessions.load(Ordering::Relaxed).max(0)
    }))
}

async fn prometheus_metrics(State(state): State<AppState>) -> impl IntoResponse {
    let body = state.metrics.render_prometheus(
        state.max_concurrent,
        state.max_ws_sessions,
        state.engine.threads(),
    );
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
}

async fn list_models() -> impl IntoResponse {
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Json(json!({
        "object": "list",
        "data": [
            { "id": "khmer-tinyasr-v1", "object": "model", "created": created, "owned_by": "khmer-tinyasr" },
            { "id": "en-km", "object": "model", "created": created, "owned_by": "tinyasr" },
            { "id": "whisper-1", "object": "model", "created": created, "owned_by": "openai-compat-alias" }
        ]
    }))
}

pub(crate) fn parse_hotwords(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[') {
        if let Ok(list) = serde_json::from_str::<Vec<String>>(trimmed) {
            return list
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    trimmed
        .split([',', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_mode(raw: Option<&str>) -> DecodeMode {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("streaming") | Some("stream") => DecodeMode::Streaming,
        _ => DecodeMode::File,
    }
}

async fn transcribe_audio(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TranscribeQuery>,
    req: Request,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut audio_bytes: Option<Vec<u8>> = None;
    let mut filename_hint: Option<String> = query.filename.clone();
    let mut language = query.language.unwrap_or_else(|| "km".to_string());
    let mut response_format = query
        .response_format
        .unwrap_or_else(|| "json".to_string())
        .to_ascii_lowercase();
    let mut prompt = query.prompt;
    let mut hotwords: Vec<String> = query
        .hotwords
        .as_deref()
        .map(parse_hotwords)
        .unwrap_or_default();
    let mut beam = query.beam.unwrap_or(tinyasr::DEFAULT_BEAM);
    let mut mode = parse_mode(query.mode.as_deref());
    let mut reference = query.reference;
    let mut detect_language = query.detect_language.unwrap_or(false);

    if content_type.starts_with("multipart/form-data") {
        let mut multipart = match Multipart::from_request(req, &state).await {
            Ok(m) => m,
            Err(e) => return api_error(StatusCode::BAD_REQUEST, "multipart_error", format!("Invalid multipart body: {e}")),
        };
        while let Ok(Some(field)) = multipart.next_field().await {
            let name = field.name().unwrap_or("").to_string();
            match name.as_str() {
                "file" | "audio" => {
                    if let Some(fname) = field.file_name() {
                        filename_hint = Some(fname.to_string());
                    }
                    match field.bytes().await {
                        Ok(b) => audio_bytes = Some(b.to_vec()),
                        Err(e) => return api_error(StatusCode::BAD_REQUEST, "file_read_error", format!("Failed reading uploaded file: {e}")),
                    }
                }
                "language" => {
                    if let Ok(v) = field.text().await {
                        if !v.trim().is_empty() {
                            language = v;
                        }
                    }
                }
                "response_format" => {
                    if let Ok(v) = field.text().await {
                        if !v.trim().is_empty() {
                            response_format = v.trim().to_ascii_lowercase();
                        }
                    }
                }
                "prompt" => {
                    if let Ok(v) = field.text().await {
                        if !v.trim().is_empty() {
                            prompt = Some(v);
                        }
                    }
                }
                "hotwords" => {
                    if let Ok(v) = field.text().await {
                        hotwords.extend(parse_hotwords(&v));
                    }
                }
                "beam" => {
                    if let Ok(v) = field.text().await {
                        if let Ok(parsed) = v.trim().parse::<usize>() {
                            beam = parsed;
                        }
                    }
                }
                "mode" => {
                    if let Ok(v) = field.text().await {
                        mode = parse_mode(Some(&v));
                    }
                }
                "reference" => {
                    if let Ok(v) = field.text().await {
                        if !v.trim().is_empty() {
                            reference = Some(v);
                        }
                    }
                }
                "detect_language" => {
                    if let Ok(v) = field.text().await {
                        let t = v.trim();
                        detect_language = t == "1" || t.eq_ignore_ascii_case("true");
                    }
                }
                _ => {
                    // Ignore unknown OpenAI fields such as `model`, `temperature`, `timestamp_granularities[]`
                    let _ = field.bytes().await;
                }
            }
        }
    } else {
        let bytes = match Bytes::from_request(req, &state).await {
            Ok(b) => b,
            Err(e) => return api_error(StatusCode::BAD_REQUEST, "body_read_error", format!("Failed reading audio body: {e}")),
        };
        if !bytes.is_empty() {
            audio_bytes = Some(bytes.to_vec());
        }
    }

    let Some(bytes) = audio_bytes else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "missing_file",
            "No audio payload provided. Send multipart form field 'file' or raw audio bytes.",
        );
    };

    let opts = TranscribeOptions {
        language,
        mode,
        beam,
        prompt,
        hotwords,
        reference,
        detect_language,
        max_audio_sec: state.max_audio_sec,
    };

    let engine = state.engine.clone();
    let result = {
        let _queue_guard = GaugeGuard::enter(&state.metrics.queued_jobs);
        let permit = match state.semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => {
                state.metrics.record_error();
                return api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "server_shutting_down",
                    "Server concurrency limiter closed.",
                );
            }
        };
        drop(_queue_guard);
        let _active_guard = GaugeGuard::enter(&state.metrics.active_jobs);
        let out = tokio::task::spawn_blocking(move || {
            engine.transcribe_bytes(&bytes, filename_hint.as_deref(), &opts)
        })
        .await;
        drop(permit);
        out
    };

    let res = match result {
        Ok(Ok(r)) => {
            state
                .metrics
                .record_transcription(r.duration, r.metrics.inference_sec);
            r
        }
        Ok(Err(e)) => {
            state.metrics.record_error();
            return map_core_error(e);
        }
        Err(e) => {
            state.metrics.record_error();
            error!(error = %e, "blocking inference task panicked");
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, "worker_error", "Inference worker failed");
        }
    };

    match response_format.as_str() {
        "text" => (
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            res.text,
        )
            .into_response(),
        "srt" => (
            [(header::CONTENT_TYPE, "application/x-subrip; charset=utf-8")],
            format_srt(&res.units, SubtitleConfig::default()),
        )
            .into_response(),
        "vtt" => (
            [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
            format_vtt(&res.units, SubtitleConfig::default()),
        )
            .into_response(),
        "verbose_json" => Json(VerboseTranscriptionResponse::from(res)).into_response(),
        "json" | "" => Json(json!({ "text": res.text })).into_response(),
        other => api_error(
            StatusCode::BAD_REQUEST,
            "unsupported_format",
            format!("Unsupported response_format '{other}'. Supported: json, verbose_json, text, srt, vtt."),
        ),
    }
}

async fn detect_language(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TranscribeQuery>,
    req: Request,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut audio_bytes: Option<Vec<u8>> = None;
    let mut filename_hint: Option<String> = query.filename;

    if content_type.starts_with("multipart/form-data") {
        let mut multipart = match Multipart::from_request(req, &state).await {
            Ok(m) => m,
            Err(e) => return api_error(StatusCode::BAD_REQUEST, "multipart_error", format!("Invalid multipart body: {e}")),
        };
        while let Ok(Some(field)) = multipart.next_field().await {
            let name = field.name().unwrap_or("");
            if name == "file" || name == "audio" {
                if let Some(fname) = field.file_name() {
                    filename_hint = Some(fname.to_string());
                }
                match field.bytes().await {
                    Ok(b) => audio_bytes = Some(b.to_vec()),
                    Err(e) => return api_error(StatusCode::BAD_REQUEST, "file_read_error", format!("Failed reading file: {e}")),
                }
                break;
            }
        }
    } else {
        let bytes = match Bytes::from_request(req, &state).await {
            Ok(b) => b,
            Err(e) => return api_error(StatusCode::BAD_REQUEST, "body_read_error", format!("Failed reading body: {e}")),
        };
        if !bytes.is_empty() {
            audio_bytes = Some(bytes.to_vec());
        }
    }

    let Some(bytes) = audio_bytes else {
        return api_error(StatusCode::BAD_REQUEST, "missing_file", "No audio payload provided.");
    };

    let engine = state.engine.clone();
    let result = {
        let _queue_guard = GaugeGuard::enter(&state.metrics.queued_jobs);
        let permit = match state.semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => {
                state.metrics.record_error();
                return api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "server_shutting_down",
                    "Server concurrency limiter closed.",
                );
            }
        };
        drop(_queue_guard);
        let _active_guard = GaugeGuard::enter(&state.metrics.active_jobs);
        let out = tokio::task::spawn_blocking(move || {
            engine.detect_language_bytes(&bytes, filename_hint.as_deref())
        })
        .await;
        drop(permit);
        out
    };

    match result {
        Ok(Ok((lid, duration))) => {
            state.metrics.record_detect();
            Json(json!({
                "detected": lid.as_ref().map(|l| l.detected.as_str()),
                "probability": lid.as_ref().map(|l| l.probability),
                "candidates": state.engine.languages(),
                "duration": (duration * 1000.0).round() / 1000.0
            }))
            .into_response()
        }
        Ok(Err(e)) => {
            state.metrics.record_error();
            map_core_error(e)
        }
        Err(e) => {
            state.metrics.record_error();
            error!(error = %e, "language detection task panicked");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "worker_error", "Detection worker failed")
        }
    }
}

pub async fn run_server(engine: Arc<KhmerEngine>, cfg: ServerConfig) -> anyhow::Result<()> {
    let max_concurrent = cfg.max_concurrent.max(1);
    let max_ws_sessions = cfg.max_ws_sessions.max(1);
    let ws_idle_timeout = Duration::from_secs(cfg.ws_idle_timeout_sec.max(5));
    let max_audio_sec = (cfg.max_audio_sec > 0).then_some(cfg.max_audio_sec as f64);
    let state = AppState {
        engine,
        api_key: cfg.api_key.filter(|k| !k.trim().is_empty()),
        max_upload_bytes: cfg.max_upload_mb.max(1) * 1024 * 1024,
        max_audio_sec,
        max_concurrent,
        max_ws_sessions,
        ws_idle_timeout,
        semaphore: Arc::new(Semaphore::new(max_concurrent)),
        ws_semaphore: Arc::new(Semaphore::new(max_ws_sessions)),
        metrics: Arc::new(ServerMetrics::default()),
    };

    let app = build_router(state, &cfg.cors_origin);
    let addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port).parse()?;
    let listener = TcpListener::bind(addr).await?;

    info!(
        url = format!("http://{addr}"),
        ui = format!("http://{addr}/ui"),
        metrics = format!("http://{addr}/metrics"),
        max_concurrent,
        max_ws_sessions,
        ws_idle_timeout_sec = ws_idle_timeout.as_secs(),
        "Khmer TinyASR v{} listening",
        env!("CARGO_PKG_VERSION")
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("shutdown signal received, stopping server");
}
