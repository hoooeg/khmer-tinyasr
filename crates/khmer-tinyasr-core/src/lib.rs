pub mod audio;
pub mod cer;
pub mod engine;
pub mod error;
pub mod models;

pub use audio::{AudioMeta, TARGET_SAMPLE_RATE, decode_audio_to_16k_mono};
pub use cer::{CerReport, compute_cer, normalize_khmer};
pub use engine::{
    DecodeMode, EngineConfig, InferenceMetrics, KhmerEngine, LidResult, TranscribeOptions,
    TranscribeResult, Unit, format_words,
};
pub use error::{CoreError, Result};
pub use models::{
    ALL_ARTIFACTS, MODEL_EN_KM, MODEL_LID, MODEL_PARA, MODEL_VAD, ModelArtifact, ModelPaths,
    UPSTREAM_REV, ensure_models,
};
