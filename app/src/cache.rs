//! On-disk translation cache: one JSON file per (title, track file, model, target, prompt version).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CacheKey {
    pub movie_id: String,
    pub track_lang: String,
    pub file_sha256: String,
    pub model_id: String,
    pub target_lang: String,
    pub prompt_version: u32,
}

#[derive(Default, Serialize, Deserialize)]
struct CacheFile {
    key: Option<CacheKey>,
    entries: BTreeMap<usize, String>,
}

pub struct TranslationCache {
    path: PathBuf,
    file: CacheFile,
}

/// `~/Library/Caches/subtrans/translations`.
pub fn default_cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(|| PathBuf::from(".")).join("subtrans").join("translations")
}

impl TranslationCache {
    pub fn open(dir: &Path, key: &CacheKey) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let id = serde_json::to_vec(key).map_err(io::Error::other)?;
        let name: String = Sha256::digest(&id).iter().take(16).map(|b| format!("{b:02x}")).collect();
        let path = dir.join(format!("{name}.json"));
        // A missing or unreadable file just means an empty cache.
        let file = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<CacheFile>(&bytes).ok())
            .filter(|f| f.key.as_ref() == Some(key))
            .unwrap_or_else(|| CacheFile { key: Some(key.clone()), entries: BTreeMap::new() });
        Ok(Self { path, file })
    }

    pub fn get(&self, idx: usize) -> Option<&str> {
        self.file.entries.get(&idx).map(String::as_str)
    }

    pub fn put(&mut self, idx: usize, text: String) {
        self.file.entries.insert(idx, text);
    }

    /// Atomic: write a temp file next to the cache file, then rename over it.
    pub fn flush(&self) -> io::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.file).map_err(io::Error::other)?)?;
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(model: &str) -> CacheKey {
        CacheKey {
            movie_id: "81".into(),
            track_lang: "en".into(),
            file_sha256: "abc".into(),
            model_id: model.into(),
            target_lang: "bg".into(),
            prompt_version: 1,
        }
    }

    #[test]
    fn cache_roundtrip_and_key_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = TranslationCache::open(dir.path(), &key("tg4b-q4km")).unwrap();
        a.put(3, "Здравей".into());
        a.put(7, "Чао".into());
        a.flush().unwrap();
        let reopened = TranslationCache::open(dir.path(), &key("tg4b-q4km")).unwrap();
        assert_eq!((reopened.get(3), reopened.get(7), reopened.get(0)), (Some("Здравей"), Some("Чао"), None));
        let other = TranslationCache::open(dir.path(), &key("tg12b-q4km")).unwrap();
        assert_eq!(other.get(3), None);
    }
}
