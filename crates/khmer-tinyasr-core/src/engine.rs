use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tinyasr::{DEFAULT_BEAM, DEFAULT_CONTEXT_SCORE, Event, Models, Options, Session, Transcription, Word};
use tracing::info;

use crate::audio::decode_audio_to_16k_mono;
use crate::cer::{CerReport, compute_cer};
use crate::error::{CoreError, Result};
use crate::models::{ModelPaths, ensure_models};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DecodeMode {
    File,
    Streaming,
}

impl Default for DecodeMode {
    fn default() -> Self {
        Self::File
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unit {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub join: bool,
}

impl From<Word> for Unit {
    fn from(w: Word) -> Self {
        Self {
            text: w.text,
            start: w.start,
            end: w.end,
            join: w.join,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LidResult {
    pub detected: String,
    pub probability: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceMetrics {
    pub inference_sec: f64,
    pub realtime_factor: f64,
    pub speed_x_realtime: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscribeOptions {
    /// "km" (default), "en", or "auto" (tinylid detection).
    pub language: String,
    pub mode: DecodeMode,
    pub beam: usize,
    /// Optional raw context text for BPE shallow-fusion biasing.
    pub prompt: Option<String>,
    /// Optional explicit hotword phrases for BPE shallow-fusion biasing.
    pub hotwords: Vec<String>,
    /// Optional reference text to compute normalized CER.
    pub reference: Option<String>,
    /// Run `tinylid` even when `language` is explicitly given (always runs when `language == "auto"`).
    #[serde(default)]
    pub detect_language: bool,
    /// Optional maximum decoded audio duration in seconds (rejects excessively long clips before inference).
    #[serde(default)]
    pub max_audio_sec: Option<f64>,
}

impl Default for TranscribeOptions {
    fn default() -> Self {
        Self {
            language: "km".to_string(),
            mode: DecodeMode::File,
            beam: DEFAULT_BEAM,
            prompt: None,
            hotwords: Vec::new(),
            reference: None,
            detect_language: false,
            max_audio_sec: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscribeResult {
    pub text: String,
    pub language: String,
    pub language_detection: Option<LidResult>,
    pub duration: f64,
    pub orig_sample_rate: u32,
    pub orig_channels: u16,
    pub mode: DecodeMode,
    pub beam: usize,
    pub metrics: InferenceMetrics,
    pub units: Vec<Unit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cer: Option<CerReport>,
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub model_dir: std::path::PathBuf,
    pub threads: usize,
    pub allow_download: bool,
    pub enable_paragraphs: bool,
}

/// Hot-in-RAM Khmer TinyASR engine (thread-safe, shared via Arc across requests).
pub struct KhmerEngine {
    models: Models,
    lid: tinyasr::lid::Model,
    threads: usize,
    load_ms: f64,
    languages: Vec<String>,
    paragraphs_enabled: bool,
}

impl KhmerEngine {
    pub fn load(cfg: &EngineConfig) -> Result<Self> {
        let paths = ensure_models(&cfg.model_dir, cfg.allow_download)?;
        Self::load_from_paths(&paths, cfg.threads, cfg.enable_paragraphs)
    }

    pub fn load_from_paths(
        paths: &ModelPaths,
        threads: usize,
        enable_paragraphs: bool,
    ) -> Result<Self> {
        let t0 = Instant::now();
        let threads = threads.clamp(1, 32);

        let mut models = Models::load_file(&paths.asr, &paths.vad)
            .map_err(|e| CoreError::Model(format!("failed to load ASR/VAD models: {e}")))?;

        if enable_paragraphs && paths.para.exists() {
            models
                .set_para_file(Some(paths.para.as_path()))
                .map_err(|e| CoreError::Model(format!("failed to load tinypar: {e}")))?;
        }
        models.set_threads(threads);

        let lid_bytes = fs::read(&paths.lid)?;
        let vad_bytes = fs::read(&paths.vad)?;
        let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes)
            .map_err(|e| CoreError::Model(format!("failed to load tinylid: {e}")))?;
        lid.set_vad(&vad_bytes)
            .map_err(|e| CoreError::Model(format!("failed to attach VAD to tinylid: {e}")))?;
        lid.set_threads(threads);

        let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let languages: Vec<String> = models.langs().into_iter().map(String::from).collect();

        info!(
            tinyasr_version = tinyasr::version(),
            ?languages,
            threads,
            paragraphs = enable_paragraphs,
            load_ms = format!("{load_ms:.1}"),
            "Khmer TinyASR engine loaded and hot in RAM"
        );

        Ok(Self {
            models,
            lid,
            threads,
            load_ms,
            languages,
            paragraphs_enabled: enable_paragraphs,
        })
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    pub fn load_ms(&self) -> f64 {
        self.load_ms
    }

    pub fn languages(&self) -> &[String] {
        &self.languages
    }

    pub fn paragraphs_enabled(&self) -> bool {
        self.paragraphs_enabled
    }

    pub fn tinyasr_version(&self) -> u32 {
        tinyasr::version()
    }

    pub fn chunk_ms(&self) -> u32 {
        self.models.chunk_ms()
    }

    /// Create a live streaming session backed by this engine's hot-in-RAM models.
    pub fn start_live_session<'m>(&'m self, opts: &LiveSessionOptions) -> Result<LiveSession<'m>> {
        let requested = opts.language.trim().to_ascii_lowercase();
        let active_lang = if requested.is_empty() || requested == "km" || requested == "khmer" {
            "km"
        } else if requested == "en" || requested == "english" {
            "en"
        } else {
            return Err(CoreError::InvalidRequest(format!(
                "unsupported streaming language '{requested}'; use 'km' or 'en'"
            )));
        };

        let mut session_opts = Options::default();
        session_opts.beam = opts.beam.clamp(1, 8);
        session_opts.low_cpu = opts.low_cpu;

        let mut session = Session::new(&self.models, active_lang, session_opts)
            .map_err(CoreError::InvalidRequest)?;

        let hotword_refs: Vec<&str> = opts
            .hotwords
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        let prompt_clean = opts
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if !hotword_refs.is_empty() {
            session.set_context_phrases(&hotword_refs, DEFAULT_CONTEXT_SCORE);
        } else if let Some(prompt) = prompt_clean {
            session.set_context(&[(prompt, 2.0)], DEFAULT_CONTEXT_SCORE);
        }

        Ok(LiveSession {
            session,
            language: active_lang.to_string(),
        })
    }

    pub fn detect_language_pcm(&self, pcm16k: &[f32]) -> Option<LidResult> {
        let candidates = self.models.langs();
        self.lid
            .detect(pcm16k, &candidates)
            .map(|(detected, probability)| LidResult {
                detected,
                probability,
            })
    }

    pub fn detect_language_bytes(
        &self,
        bytes: &[u8],
        filename_hint: Option<&str>,
    ) -> Result<(Option<LidResult>, f64)> {
        let (pcm, meta) = decode_audio_to_16k_mono(bytes, filename_hint)?;
        let lid = self.detect_language_pcm(&pcm);
        Ok((lid, meta.duration_sec))
    }

    pub fn transcribe_file_path(
        &self,
        path: &Path,
        opts: &TranscribeOptions,
    ) -> Result<TranscribeResult> {
        let bytes = fs::read(path)?;
        let hint = path.file_name().and_then(|s| s.to_str());
        self.transcribe_bytes(&bytes, hint, opts)
    }

    pub fn transcribe_bytes(
        &self,
        bytes: &[u8],
        filename_hint: Option<&str>,
        opts: &TranscribeOptions,
    ) -> Result<TranscribeResult> {
        let (pcm, meta) = decode_audio_to_16k_mono(bytes, filename_hint)?;

        if let Some(limit) = opts.max_audio_sec.filter(|&s| s > 0.0) {
            if meta.duration_sec > limit {
                return Err(CoreError::InvalidRequest(format!(
                    "audio duration {:.1}s exceeds maximum allowed {:.1}s",
                    meta.duration_sec, limit
                )));
            }
        }

        let requested = opts.language.trim().to_ascii_lowercase();
        let need_lid = requested == "auto" || opts.detect_language;
        let lid = if need_lid {
            self.detect_language_pcm(&pcm)
        } else {
            None
        };

        let active_lang = if requested.is_empty() || requested == "km" || requested == "khmer" {
            "km".to_string()
        } else if requested == "en" || requested == "english" {
            "en".to_string()
        } else if requested == "auto" {
            lid.as_ref()
                .map(|r| r.detected.clone())
                .unwrap_or_else(|| "km".to_string())
        } else {
            return Err(CoreError::InvalidRequest(format!(
                "unsupported language '{requested}'; use 'km', 'en', or 'auto'"
            )));
        };

        let beam = opts.beam.clamp(1, 8);
        let prompt_clean = opts
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let hotword_refs: Vec<&str> = opts
            .hotwords
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();

        let t0 = Instant::now();
        let words: Vec<Word> = match opts.mode {
            DecodeMode::File => {
                let mut tr = Transcription::new(&self.models, &active_lang, beam)
                    .map_err(CoreError::InvalidRequest)?;
                if !hotword_refs.is_empty() {
                    tr.set_context_phrases(&hotword_refs, DEFAULT_CONTEXT_SCORE);
                } else if let Some(prompt) = prompt_clean {
                    tr.set_context(&[(prompt, 2.0)], DEFAULT_CONTEXT_SCORE);
                }
                tr.push(&pcm);
                tr.finish();
                let mut out = Vec::new();
                for piece in tr {
                    out.extend(piece);
                }
                out
            }
            DecodeMode::Streaming => {
                let mut session_opts = Options::default();
                session_opts.beam = beam;
                let mut session = Session::new(&self.models, &active_lang, session_opts)
                    .map_err(CoreError::InvalidRequest)?;
                if !hotword_refs.is_empty() {
                    session.set_context_phrases(&hotword_refs, DEFAULT_CONTEXT_SCORE);
                } else if let Some(prompt) = prompt_clean {
                    session.set_context(&[(prompt, 2.0)], DEFAULT_CONTEXT_SCORE);
                }
                let mut committed = Vec::new();
                for chunk in pcm.chunks(1600) {
                    for ev in session.push(chunk) {
                        match ev {
                            Event::Commit(ws) => committed.extend(ws),
                            Event::Replace(ws) => committed = ws,
                            _ => {}
                        }
                    }
                }
                for ev in session.finish() {
                    match ev {
                        Event::Commit(ws) => committed.extend(ws),
                        Event::Replace(ws) => committed = ws,
                        _ => {}
                    }
                }
                committed
            }
        };
        let elapsed = t0.elapsed().as_secs_f64();

        let text = format_words(&words);
        let units: Vec<Unit> = words.into_iter().map(Unit::from).collect();

        let rtf = if meta.duration_sec > 0.0 {
            elapsed / meta.duration_sec
        } else {
            0.0
        };
        let xrt = if elapsed > 0.0 {
            meta.duration_sec / elapsed
        } else {
            0.0
        };

        let reference = opts
            .reference
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let cer = reference.as_deref().and_then(|r| compute_cer(r, &text));

        Ok(TranscribeResult {
            text,
            language: active_lang,
            language_detection: lid,
            duration: (meta.duration_sec * 1000.0).round() / 1000.0,
            orig_sample_rate: meta.orig_sample_rate,
            orig_channels: meta.orig_channels,
            mode: opts.mode,
            beam,
            metrics: InferenceMetrics {
                inference_sec: (elapsed * 10000.0).round() / 10000.0,
                realtime_factor: (rtf * 10000.0).round() / 10000.0,
                speed_x_realtime: (xrt * 10.0).round() / 10.0,
            },
            units,
            reference,
            cer,
        })
    }
}

/// Options for a live streaming WebSocket session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSessionOptions {
    pub language: String,
    pub beam: usize,
    pub low_cpu: bool,
    pub prompt: Option<String>,
    pub hotwords: Vec<String>,
}

impl Default for LiveSessionOptions {
    fn default() -> Self {
        Self {
            language: "km".to_string(),
            beam: DEFAULT_BEAM,
            low_cpu: false,
            prompt: None,
            hotwords: Vec::new(),
        }
    }
}

/// JSON-serializable streaming event emitted by [`LiveSession`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LiveEvent {
    Commit {
        words: Vec<Unit>,
        text: String,
    },
    Replace {
        words: Vec<Unit>,
        text: String,
    },
    Partial {
        open: Vec<Unit>,
        tail: Vec<Unit>,
        open_text: String,
        tail_text: String,
    },
    Eou {
        at: f32,
        p: f32,
    },
}

fn map_event(ev: Event) -> LiveEvent {
    match ev {
        Event::Commit(ws) => {
            let text = format_words(&ws);
            let words = ws.into_iter().map(Unit::from).collect();
            LiveEvent::Commit { words, text }
        }
        Event::Replace(ws) => {
            let text = format_words(&ws);
            let words = ws.into_iter().map(Unit::from).collect();
            LiveEvent::Replace { words, text }
        }
        Event::Partial { open, tail } => {
            let open_text = format_words(&open);
            let tail_text = format_words(&tail);
            LiveEvent::Partial {
                open: open.into_iter().map(Unit::from).collect(),
                tail: tail.into_iter().map(Unit::from).collect(),
                open_text,
                tail_text,
            }
        }
        Event::Eou { at, p } => LiveEvent::Eou { at, p },
    }
}

/// Wraps a live `tinyasr::Session` for streaming 16 kHz mono f32 PCM chunks.
pub struct LiveSession<'m> {
    session: Session<'m>,
    language: String,
}

impl<'m> LiveSession<'m> {
    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn push(&mut self, pcm16k: &[f32]) -> Vec<LiveEvent> {
        self.session
            .push(pcm16k)
            .into_iter()
            .map(map_event)
            .collect()
    }

    pub fn finish(&mut self) -> Vec<LiveEvent> {
        self.session.finish().into_iter().map(map_event).collect()
    }
}

/// Reconstruct display text from `tinyasr` words/syllables respecting the `join` flag.
pub fn format_words(words: &[Word]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 && !w.join && !out.ends_with('\n') && !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

/// Reconstruct display text from [`Unit`] slices respecting the `join` flag.
pub fn format_units(units: &[Unit]) -> String {
    let mut out = String::new();
    for (i, u) in units.iter().enumerate() {
        if i > 0 && !u.join && !out.ends_with('\n') && !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&u.text);
    }
    out
}
