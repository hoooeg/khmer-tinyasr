mod server;

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use khmer_tinyasr_core::{
    DecodeMode, EngineConfig, KhmerEngine, TranscribeOptions, ensure_models,
};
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
    /// Start the OpenAI-compatible HTTP server and embedded Khmer Test Studio (/ui)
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

    /// Transcribe a local audio file directly from the command line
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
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
            if json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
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
        }
    }

    Ok(())
}
