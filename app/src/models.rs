//! Model registry: pinned TranslateGemma GGUF files, first-run download, checksum verification.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelChoice {
    Gemma4B,
    Gemma12B,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelSpec {
    pub repo: &'static str,
    pub revision: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub id: &'static str,
}

impl ModelChoice {
    /// The name shown in the menu.
    pub fn name(self) -> &'static str {
        match self {
            ModelChoice::Gemma4B => "TranslateGemma 4B",
            ModelChoice::Gemma12B => "TranslateGemma 12B",
        }
    }

    pub fn spec(self) -> ModelSpec {
        match self {
            ModelChoice::Gemma4B => ModelSpec {
                repo: "42ailab/TranslateGemma-4B-GGUF",
                revision: "8788a6eb70b78a2f3965fd54343d6c7e64dd0ae9",
                file: "translategemma-4b-it-Q4_K_M.gguf",
                sha256: "7f7357c14abd9da4eb200b38b05da502cd6e10d7e1d403fbc9f78c19f3209b72",
                id: "tg4b-q4km",
            },
            ModelChoice::Gemma12B => ModelSpec {
                repo: "42ailab/TranslateGemma-12B-GGUF",
                revision: "19cc3e74b8c0a7953bc10f743c75eb6ba5724cfe",
                file: "translategemma-12b-it-Q4_K_M.gguf",
                sha256: "9196d728812afbf5efc10b539298585725edc3a4ecc092c22fdde5bbaf41879e",
                id: "tg12b-q4km",
            },
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("download failed: {0}")]
    Http(String),
    #[error("checksum mismatch for {0}")]
    Checksum(String),
}

/// `$SUBTRANS_DATA_DIR/models` if set, else `~/Library/Application Support/subtrans/models`.
pub fn models_dir() -> PathBuf {
    let base = std::env::var_os("SUBTRANS_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("subtrans"));
    base.join("models")
}

pub fn verify_sha256(path: &Path, expected: &str) -> io::Result<bool> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()) == expected.to_ascii_lowercase())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hugging Face's local cache stores each file as `blobs/<sha256>`.
pub fn hf_cache_blob(hub_root: &Path, spec: &ModelSpec) -> Option<PathBuf> {
    let dir = format!("models--{}", spec.repo.replace('/', "--"));
    let blob = hub_root.join(dir).join("blobs").join(spec.sha256);
    blob.is_file().then_some(blob)
}

fn hf_hub_root() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("HF_HUB_CACHE") {
        return Some(PathBuf::from(p));
    }
    if let Some(p) = std::env::var_os("HF_HOME") {
        return Some(PathBuf::from(p).join("hub"));
    }
    dirs::home_dir().map(|h| h.join(".cache/huggingface/hub"))
}

/// Return the verified local model path, copying it from the HF cache or downloading it first.
/// A `.verified` marker (holding the file size) avoids re-hashing gigabytes on every start.
pub fn ensure_model(choice: ModelChoice, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf, ModelError> {
    let spec = choice.spec();
    let dir = models_dir();
    fs::create_dir_all(&dir)?;
    let dest = dir.join(spec.file);
    let marker = dir.join(format!("{}.verified", spec.file));

    if dest.is_file() {
        let size = fs::metadata(&dest)?.len();
        if fs::read_to_string(&marker).ok().as_deref() == Some(size.to_string().as_str()) {
            return Ok(dest);
        }
        if verify_sha256(&dest, spec.sha256)? {
            fs::write(&marker, size.to_string())?;
            return Ok(dest);
        }
        fs::remove_file(&dest)?;
    }

    if let Some(blob) = hf_hub_root().and_then(|r| hf_cache_blob(&r, &spec)) {
        if verify_sha256(&blob, spec.sha256)? {
            if fs::hard_link(&blob, &dest).is_err() {
                fs::copy(&blob, &dest)?;
            }
            fs::write(&marker, fs::metadata(&dest)?.len().to_string())?;
            return Ok(dest);
        }
    }

    download(&spec, &dest, &mut progress)?;
    fs::write(&marker, fs::metadata(&dest)?.len().to_string())?;
    Ok(dest)
}

fn download(spec: &ModelSpec, dest: &Path, progress: &mut impl FnMut(u64, u64)) -> Result<(), ModelError> {
    let url = format!("https://huggingface.co/{}/resolve/{}/{}", spec.repo, spec.revision, spec.file);
    let resp = ureq::get(&url).call().map_err(|e| ModelError::Http(e.to_string()))?;
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut reader = resp.into_body().into_reader();
    let part = dest.with_extension("gguf.part");
    let mut out = fs::File::create(&part)?;
    let mut hasher = Sha256::new();
    let (mut done, mut buf) = (0u64, vec![0u8; 1 << 20]);
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, total);
    }
    out.flush()?;
    if hex(&hasher.finalize()) != spec.sha256 {
        let _ = fs::remove_file(&part);
        return Err(ModelError::Checksum(spec.file.to_string()));
    }
    fs::rename(&part, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn spec_values() {
        let s = ModelChoice::Gemma4B.spec();
        assert_eq!(s.sha256, "7f7357c14abd9da4eb200b38b05da502cd6e10d7e1d403fbc9f78c19f3209b72");
        assert_eq!((s.repo, s.file, s.id), ("42ailab/TranslateGemma-4B-GGUF", "translategemma-4b-it-Q4_K_M.gguf", "tg4b-q4km"));
        let b = ModelChoice::Gemma12B.spec();
        assert_eq!(b.sha256, "9196d728812afbf5efc10b539298585725edc3a4ecc092c22fdde5bbaf41879e");
        assert_eq!(b.id, "tg12b-q4km");
    }

    #[test]
    fn verify_sha256_detects_mismatch() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(b"abc").unwrap();
        assert!(verify_sha256(f.path(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").unwrap());
        assert!(!verify_sha256(f.path(), "00").unwrap());
    }

    #[test]
    fn finds_blob_in_hf_cache_by_hash() {
        let root = tempfile::tempdir().unwrap();
        let spec = ModelChoice::Gemma4B.spec();
        let blobs = root.path().join("models--42ailab--TranslateGemma-4B-GGUF/blobs");
        std::fs::create_dir_all(&blobs).unwrap();
        std::fs::write(blobs.join(spec.sha256), b"x").unwrap();
        assert_eq!(hf_cache_blob(root.path(), &spec), Some(blobs.join(spec.sha256)));
        assert_eq!(hf_cache_blob(root.path(), &ModelChoice::Gemma12B.spec()), None);
    }
}
