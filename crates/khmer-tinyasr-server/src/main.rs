mod realtime;
mod server;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Parser, Subcommand};
use khmer_tinyasr_core::{
    DecodeMode, EngineConfig, KhmerEngine, SubtitleConfig, TranscribeOptions, compute_cer,
    ensure_models, format_srt, format_vtt,
};
use serde::{Deserialize, Serialize};
use tracing_subscriber::EnvFilter;

use crate::server::{ServerConfig, run_server};

#[derive(Debug, Parser)]
#[command(
    name = "khmer-tinyasr",
    version,
    about = "Open-source Khmer speech-to-text server and CLI powered by dkaraush/tinyasr"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start the OpenAI-compatible HTTP + WebSocket server and embedded Khmer Test Studio (/ui)
    Serve {
        #[arg(long, env = "KHMER_TINYASR_HOST", default_value = "127.0.0.1")]
        host: String,

        #[arg(long, env = "KHMER_TINYASR_PORT", default_value_t = 8000)]
        port: u16,

        #[arg(long, env = "KHMER_TINYASR_MODEL_DIR", default_value = "./models")]
        model_dir: PathBuf,

        #[arg(long, env = "KHMER_TINYASR_THREADS", default_value_t = 4)]
        threads: usize,

        #[arg(long, env = "KHMER_TINYASR_API_KEY")]
        api_key: Option<String>,

        #[arg(long, env = "KHMER_TINYASR_CORS_ORIGIN", default_value = "*")]
        cors_origin: String,

        #[arg(long, env = "KHMER_TINYASR_MAX_UPLOAD_MB", default_value_t = 50)]
        max_upload_mb: usize,

        /// Disable automatic Hugging Face download if models are missing (for air-gapped deployments)
        #[arg(long, env = "KHMER_TINYASR_NO_DOWNLOAD", default_value_t = false)]
        no_download: bool,

        /// Enable tinypar automatic paragraphing for long recordings (>300 chars)
        #[arg(long, env = "KHMER_TINYASR_PARAGRAPHS", default_value_t = false)]
        paragraphs: bool,
    },

    /// Manage local model artifacts (en-km.tzf, silero_vad.onnx, tinylid.bin, tinypar.tpar)
    Models {
        #[command(subcommand)]
        action: ModelsAction,
    },

    /// Transcribe a local audio file directly from the command line (text, json, srt, vtt)
    Transcribe {
        /// Path to audio file (WAV, MP3, OGG, FLAC, M4A, WebM)
        audio: PathBuf,

        #[arg(long, env = "KHMER_TINYASR_MODEL_DIR", default_value = "./models")]
        model_dir: PathBuf,

        #[arg(long, default_value = "km")]
        lang: String,

        #[arg(long, default_value_t = 4)]
        beam: usize,

        #[arg(long, default_value_t = 4)]
        threads: usize,

        #[arg(long, default_value_t = false)]
        stream: bool,

        #[arg(long)]
        prompt: Option<String>,

        #[arg(long = "hotword")]
        hotwords: Vec<String>,

        #[arg(long)]
        reference: Option<String>,

        /// Output format: text, json, srt, or vtt
        #[arg(long, default_value = "text")]
        format: String,

        /// Shortcut for --format json
        #[arg(long, default_value_t = false)]
        json: bool,

        #[arg(long, default_value_t = false)]
        no_download: bool,
    },

    /// Evaluate Khmer CER & speed on a JSON manifest or TSV dataset (audio_path<TAB>reference)
    Eval {
        /// Path to JSON manifest (array of {file, reference|raw_transcription|transcription}) or TSV file
        dataset: PathBuf,

        #[arg(long, env = "KHMER_TINYASR_MODEL_DIR", default_value = "./models")]
        model_dir: PathBuf,

        #[arg(long, default_value = "km")]
        lang: String,

        #[arg(long, default_value_t = 4)]
        beam: usize,

        #[arg(long, default_value_t = 4)]
        threads: usize,

        #[arg(long, default_value_t = false)]
        stream: bool,

        #[arg(long, default_value_t = false)]
        json: bool,

        #[arg(long, default_value_t = false)]
        no_download: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ModelsAction {
    /// Download and verify all Khmer TinyASR models into --model-dir
    Pull {
        #[arg(long, env = "KHMER_TINYASR_MODEL_DIR", default_value = "./models")]
        model_dir: PathBuf,
    },
}

#[derive(Debug, Deserialize)]
struct JsonEvalItem {
    file: String,
    reference: Option<String>,
    raw_transcription: Option<String>,
    transcription: Option<String>,
}

#[derive(Debug, Serialize)]
struct EvalItemReport {
    file: String,
    duration_sec: f64,
    inference_sec: f64,
    speed_x_realtime: f64,
    cer_pct: f64,
    edits: usize,
    ref_chars: usize,
    reference: String,
    hypothesis: String,
}

#[derive(Debug, Serialize)]
struct EvalSummary {
    samples: usize,
    language: String,
    mode: DecodeMode,
    beam: usize,
    total_audio_sec: f64,
    total_inference_sec: f64,
    overall_speed_x_realtime: f64,
    overall_cer_pct: f64,
    total_edits: usize,
    total_ref_chars: usize,
    items: Vec<EvalItemReport>,
}

fn load_eval_dataset(path: &Path) -> anyhow::Result<Vec<(PathBuf, String)>> {
    let raw = fs::read_to_string(path)?;
    let trimmed = raw.trim();
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

    if trimmed.starts_with('[') {
        let items: Vec<JsonEvalItem> = serde_json::from_str(trimmed)?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let reference = item
                .reference
                .or(item.raw_transcription)
                .or(item.transcription)
                .unwrap_or_default();
            let p = PathBuf::from(&item.file);
            let resolved = if p.is_absolute() { p } else { base_dir.join(p) };
            out.push((resolved, reference));
        }
        return Ok(out);
    }

    let mut out = Vec::new();
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((file_str, ref_str)) = line.split_once('\t') else {
            anyhow::bail!("invalid TSV line (expected <audio_path>\\t<reference>): {line}");
        };
        let p = PathBuf::from(file_str.trim());
        let resolved = if p.is_absolute() { p } else { base_dir.join(p) };
        out.push((resolved, ref_str.trim().to_string()));
    }
    Ok(out)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::Serve {
        host: std::env::var("KHMER_TINYASR_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
        port: std::env::var("KHMER_TINYASR_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8000),
        model_dir: std::env::var("KHMER_TINYASR_MODEL_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./models")),
        threads: std::env::var("KHMER_TINYASR_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4),
        api_key: std::env::var("KHMER_TINYASR_API_KEY").ok(),
        cors_origin: std::env::var("KHMER_TINYASR_CORS_ORIGIN").unwrap_or_else(|_| "*".into()),
        max_upload_mb: std::env::var("KHMER_TINYASR_MAX_UPLOAD_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(50),
        no_download: std::env::var("KHMER_TINYASR_NO_DOWNLOAD")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
        paragraphs: std::env::var("KHMER_TINYASR_PARAGRAPHS")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
    });

    match command {
        Command::Serve {
            host,
            port,
            model_dir,
            threads,
            api_key,
            cors_origin,
            max_upload_mb,
            no_download,
            paragraphs,
        } => {
            let engine = KhmerEngine::load(&EngineConfig {
                model_dir,
                threads,
                allow_download: !no_download,
                enable_paragraphs: paragraphs,
            })?;
            run_server(
                Arc::new(engine),
                ServerConfig {
                    host,
                    port,
                    api_key,
                    cors_origin,
                    max_upload_mb,
                },
            )
            .await?;
        }
        Command::Models { action } => match action {
            ModelsAction::Pull { model_dir } => {
                let paths = ensure_models(&model_dir, true)?;
                println!("Models ready in {}:", model_dir.display());
                println!("  ASR : {}", paths.asr.display());
                println!("  VAD : {}", paths.vad.display());
                println!("  LID : {}", paths.lid.display());
                println!("  PARA: {}", paths.para.display());
            }
        },
        Command::Transcribe {
            audio,
            model_dir,
            lang,
            beam,
            threads,
            stream,
            prompt,
            hotwords,
            reference,
            format,
            json,
            no_download,
        } => {
            let engine = KhmerEngine::load(&EngineConfig {
                model_dir,
                threads,
                allow_download: !no_download,
                enable_paragraphs: false,
            })?;
            let opts = TranscribeOptions {
                language: lang,
                mode: if stream {
                    DecodeMode::Streaming
                } else {
                    DecodeMode::File
                },
                beam,
                prompt,
                hotwords,
                reference,
            };
            let res = engine.transcribe_file_path(&audio, &opts)?;
            let fmt = if json {
                "json".to_string()
            } else {
                format.trim().to_ascii_lowercase()
            };
            match fmt.as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&res)?),
                "srt" => print!("{}", format_srt(&res.units, SubtitleConfig::default())),
                "vtt" => print!("{}", format_vtt(&res.units, SubtitleConfig::default())),
                "text" => {
                    println!("{}", res.text);
                    eprintln!(
                        "[lang={} | {:.2}s audio | {:.3}s infer | {:.1}x RT | units={}]",
                        res.language,
                        res.duration,
                        res.metrics.inference_sec,
                        res.metrics.speed_x_realtime,
                        res.units.len()
                    );
                    if let Some(cer) = res.cer {
                        eprintln!(
                            "[CER={:.2}% ({}/{} chars)]",
                            cer.cer_pct, cer.edits, cer.ref_chars
                        );
                    }
                }
                other => anyhow::bail!("unsupported --format '{other}' (use text, json, srt, vtt)"),
            }
        }
        Command::Eval {
            dataset,
            model_dir,
            lang,
            beam,
            threads,
            stream,
            json,
            no_download,
        } => {
            let entries = load_eval_dataset(&dataset)?;
            if entries.is_empty() {
                anyhow::bail!("dataset {} contains 0 samples", dataset.display());
            }
            let engine = KhmerEngine::load(&EngineConfig {
                model_dir,
                threads,
                allow_download: !no_download,
                enable_paragraphs: false,
            })?;
            let mode = if stream {
                DecodeMode::Streaming
            } else {
                DecodeMode::File
            };

            let mut items = Vec::with_capacity(entries.len());
            let mut total_audio = 0.0f64;
            let mut total_infer = 0.0f64;
            let mut total_edits = 0usize;
            let mut total_ref_chars = 0usize;

            for (idx, (audio_path, reference)) in entries.into_iter().enumerate() {
                let opts = TranscribeOptions {
                    language: lang.clone(),
                    mode,
                    beam,
                    prompt: None,
                    hotwords: Vec::new(),
                    reference: Some(reference.clone()),
                };
                let res = engine.transcribe_file_path(&audio_path, &opts)?;
                let cer = compute_cer(&reference, &res.text);
                let (cer_pct, edits, ref_chars) = cer
                    .map(|c| (c.cer_pct, c.edits, c.ref_chars))
                    .unwrap_or((0.0, 0, 0));

                total_audio += res.duration;
                total_infer += res.metrics.inference_sec;
                total_edits += edits;
                total_ref_chars += ref_chars;

                if !json {
                    println!(
                        "[{:>2}] {} | {:.2}s | {:.1}x RT | CER={:.2}% ({}/{})",
                        idx + 1,
                        audio_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(""),
                        res.duration,
                        res.metrics.speed_x_realtime,
                        cer_pct,
                        edits,
                        ref_chars
                    );
                    println!("     REF: {reference}");
                    println!("     HYP: {}", res.text);
                }

                items.push(EvalItemReport {
                    file: audio_path.display().to_string(),
                    duration_sec: res.duration,
                    inference_sec: res.metrics.inference_sec,
                    speed_x_realtime: res.metrics.speed_x_realtime,
                    cer_pct,
                    edits,
                    ref_chars,
                    reference,
                    hypothesis: res.text,
                });
            }

            let overall_cer_pct = if total_ref_chars > 0 {
                ((total_edits as f64 / total_ref_chars as f64) * 100.0 * 100.0).round() / 100.0
            } else {
                0.0
            };
            let overall_speed = if total_infer > 0.0 {
                ((total_audio / total_infer) * 10.0).round() / 10.0
            } else {
                0.0
            };

            let summary = EvalSummary {
                samples: items.len(),
                language: lang,
                mode,
                beam,
                total_audio_sec: (total_audio * 1000.0).round() / 1000.0,
                total_inference_sec: (total_infer * 10000.0).round() / 10000.0,
                overall_speed_x_realtime: overall_speed,
                overall_cer_pct,
                total_edits,
                total_ref_chars,
                items,
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!(
                    "\n=== Summary ({} samples) ===\nAudio: {:.2}s | Infer: {:.3}s | Speed: {:.1}x RT | Overall CER: {:.2}% ({}/{} chars)",
                    summary.samples,
                    summary.total_audio_sec,
                    summary.total_inference_sec,
                    summary.overall_speed_x_realtime,
                    summary.overall_cer_pct,
                    summary.total_edits,
                    summary.total_ref_chars
                );
            }
        }
    }

    Ok(())
}
