use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use crate::error::{CoreError, Result};

/// Pinned upstream commit in dkaraush/tinyasr matching Cargo.toml.
pub const UPSTREAM_REV: &str = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";

#[derive(Debug, Clone, Copy)]
pub struct ModelArtifact {
    pub unpacked_name: &'static str,
    pub gz_name: &'static str,
    pub gz_sha256: &'static str,
}

pub const MODEL_EN_KM: ModelArtifact = ModelArtifact {
    unpacked_name: "en-km.tzf",
    gz_name: "en-km.tzf.gz",
    gz_sha256: "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590",
};

pub const MODEL_VAD: ModelArtifact = ModelArtifact {
    unpacked_name: "silero_vad.onnx",
    gz_name: "silero_vad.onnx.gz",
    gz_sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
};

pub const MODEL_LID: ModelArtifact = ModelArtifact {
    unpacked_name: "tinylid.bin",
    gz_name: "tinylid.bin.gz",
    gz_sha256: "3c5a84e8ef21c8245f07a9fe1f3ea2c0bf1366b2a2db7ecc26668d491ecf8e79",
};

pub const MODEL_PARA: ModelArtifact = ModelArtifact {
    unpacked_name: "tinypar.tpar",
    gz_name: "tinypar.tpar.gz",
    gz_sha256: "e8b35212b43fd673de7fd86ced813fe44a2b126132a52b1c394d227e04917f4c",
};

pub const ALL_ARTIFACTS: &[ModelArtifact] = &[MODEL_EN_KM, MODEL_VAD, MODEL_LID, MODEL_PARA];

#[derive(Debug, Clone)]
pub struct ModelPaths {
    pub asr: PathBuf,
    pub vad: PathBuf,
    pub lid: PathBuf,
    pub para: PathBuf,
}

impl ModelPaths {
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            asr: dir.join(MODEL_EN_KM.unpacked_name),
            vad: dir.join(MODEL_VAD.unpacked_name),
            lid: dir.join(MODEL_LID.unpacked_name),
            para: dir.join(MODEL_PARA.unpacked_name),
        }
    }
}

fn candidate_urls(gz_name: &str) -> [String; 2] {
    [
        format!("https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/{gz_name}"),
        format!("https://github.com/dkaraush/tinyasr/raw/{UPSTREAM_REV}/models/{gz_name}"),
    ]
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn append_tmp_suffix(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

/// Replace `dst` with `src` safely on both Unix and Windows (where `fs::rename`
/// fails if `dst` already exists).
fn replace_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    fs::rename(src, dst)
}

fn unpack_gz_verified(gz_path: &Path, dst_path: &Path, expected_sha256: &str) -> Result<()> {
    let mut f = File::open(gz_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = to_hex(&hasher.finalize());
    if actual != expected_sha256 {
        return Err(CoreError::ChecksumMismatch {
            file: gz_path.display().to_string(),
            expected: expected_sha256.to_string(),
            actual,
        });
    }

    let tmp_out = append_tmp_suffix(dst_path);
    let gz_file = File::open(gz_path)?;
    let mut decoder = GzDecoder::new(gz_file);
    let mut out_file = File::create(&tmp_out)?;
    std::io::copy(&mut decoder, &mut out_file)?;
    out_file.flush()?;
    drop(out_file);
    replace_file(&tmp_out, dst_path)?;
    Ok(())
}

fn download_gz(artifact: &ModelArtifact, dst_gz: &Path) -> Result<()> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("khmer-tinyasr/", env!("CARGO_PKG_VERSION")))
        .build()?;

    let mut last_err: Option<CoreError> = None;
    for url in candidate_urls(artifact.gz_name) {
        info!(model = artifact.gz_name, %url, "downloading model artifact");
        match client.get(&url).send() {
            Ok(resp) if resp.status().is_success() => {
                let tmp_gz = append_tmp_suffix(dst_gz);
                let mut file = File::create(&tmp_gz)?;
                let mut reader = resp;
                let mut hasher = Sha256::new();
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = reader.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                    file.write_all(&buf[..n])?;
                }
                file.flush()?;
                drop(file);
                let actual = to_hex(&hasher.finalize());
                if actual != artifact.gz_sha256 {
                    let _ = fs::remove_file(&tmp_gz);
                    warn!(model = artifact.gz_name, expected = artifact.gz_sha256, %actual, "checksum mismatch, trying fallback mirror");
                    last_err = Some(CoreError::ChecksumMismatch {
                        file: artifact.gz_name.to_string(),
                        expected: artifact.gz_sha256.to_string(),
                        actual,
                    });
                    continue;
                }
                replace_file(&tmp_gz, dst_gz)?;
                return Ok(());
            }
            Ok(resp) => {
                warn!(model = artifact.gz_name, status = %resp.status(), %url, "mirror returned non-success status");
                last_err = Some(CoreError::Model(format!(
                    "HTTP {} downloading {}",
                    resp.status(),
                    url
                )));
            }
            Err(e) => {
                warn!(model = artifact.gz_name, error = %e, %url, "download failed, trying fallback");
                last_err = Some(CoreError::Http(e));
            }
        }
    }

    Err(last_err.unwrap_or_else(|| {
        CoreError::Model(format!("failed to download {}", artifact.gz_name))
    }))
}

/// Ensure all required Khmer TinyASR model artifacts are present and unpacked in `model_dir`.
///
/// Resolution order per artifact:
/// 1. Unpacked file already exists in `model_dir` (non-empty) -> use directly.
/// 2. `.gz` file exists in `model_dir` -> verify SHA-256 and unpack.
/// 3. Download `.gz` from Hugging Face (with GitHub fallback), verify SHA-256, unpack, and remove `.gz`.
pub fn ensure_models(model_dir: &Path, allow_download: bool) -> Result<ModelPaths> {
    fs::create_dir_all(model_dir)?;

    for artifact in ALL_ARTIFACTS {
        let unpacked = model_dir.join(artifact.unpacked_name);
        if unpacked.exists() && fs::metadata(&unpacked)?.len() > 0 {
            continue;
        }

        let gz_path = model_dir.join(artifact.gz_name);
        if gz_path.exists() && fs::metadata(&gz_path)?.len() > 0 {
            info!(model = artifact.unpacked_name, "unpacking local compressed model");
            unpack_gz_verified(&gz_path, &unpacked, artifact.gz_sha256)?;
            continue;
        }

        if !allow_download {
            return Err(CoreError::Model(format!(
                "missing model {} in {} (auto-download disabled; run `khmer-tinyasr models pull`)",
                artifact.unpacked_name,
                model_dir.display()
            )));
        }

        download_gz(artifact, &gz_path)?;
        unpack_gz_verified(&gz_path, &unpacked, artifact.gz_sha256)?;
        let _ = fs::remove_file(&gz_path);
        info!(model = artifact.unpacked_name, path = %unpacked.display(), "model ready");
    }

    Ok(ModelPaths::in_dir(model_dir))
}
