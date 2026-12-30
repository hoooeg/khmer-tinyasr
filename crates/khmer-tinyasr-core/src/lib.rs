pub mod audio;
pub mod cer;
pub mod engine;
pub mod error;
pub mod models;
pub mod subtitles;

pub use audio::{AudioMeta, TARGET_SAMPLE_RATE, decode_audio_to_16k_mono, resample_linear};
pub use cer::{CerReport, compute_cer, normalize_khmer};
pub use engine::{
    DecodeMode, EngineConfig, InferenceMetrics, KhmerEngine, LidResult, LiveEvent, LiveSession,
    LiveSessionOptions, TranscribeOptions, TranscribeResult, Unit, format_units, format_words,
};
pub use error::{CoreError, Result};
pub use models::{
    ALL_ARTIFACTS, MODEL_EN_KM, MODEL_LID, MODEL_PARA, MODEL_VAD, ModelArtifact, ModelPaths,
    UPSTREAM_REV, ensure_models,
};
pub use subtitles::{SubtitleConfig, SubtitleCue, build_cues, format_srt, format_vtt};
