//! Offline translation models: which files are needed, where they live and how they are fetched.
//!
//! Two compact OPUS-MT Marian models (≈300 MB each, MIT/CC-BY licensed) are used:
//! * `ja-en` – Japanese → English (`Helsinki-NLP/opus-mt-ja-en`);
//! * `en-ru` – English → Russian (`Helsinki-NLP/opus-mt-en-ru`).
//!
//! Japanese is translated through English (pivot), English directly. Weights come from the
//! Helsinki-NLP repositories, the ready-made `tokenizer.json` from the Xenova conversions.
//! Downloads resume after interruption (`Range`) and report progress through a callback.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::error::{AppError, AppResult};

/// Identifier of a translation model.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum ModelId {
    /// Japanese → English.
    JaEn,
    /// English → Russian.
    EnRu,
}

impl ModelId {
    /// All models, in download order.
    pub const ALL: [ModelId; 2] = [ModelId::JaEn, ModelId::EnRu];

    /// Folder name.
    pub fn dir_name(self) -> &'static str {
        match self {
            ModelId::JaEn => "opus-mt-ja-en",
            ModelId::EnRu => "opus-mt-en-ru",
        }
    }

    /// Files to download as `(file name, URL)`.
    pub fn files(self) -> [(&'static str, String); 3] {
        let name = self.dir_name();
        [
            ("config.json", format!("https://huggingface.co/Helsinki-NLP/{name}/resolve/main/config.json")),
            ("tokenizer.json", format!("https://huggingface.co/Xenova/{name}/resolve/main/tokenizer.json")),
            ("pytorch_model.bin", format!("https://huggingface.co/Helsinki-NLP/{name}/resolve/main/pytorch_model.bin")),
        ]
    }
}

/// Install state of one model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelState {
    /// Model id.
    pub id: ModelId,
    /// All files present.
    pub installed: bool,
    /// Bytes on disk.
    pub bytes: u64,
}

/// Download progress event payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelProgress {
    /// Model being downloaded.
    pub id: ModelId,
    /// File being downloaded.
    pub file: String,
    /// Bytes received of this file.
    pub received: u64,
    /// File size (0 when unknown).
    pub total: u64,
    /// Overall fraction 0..1 across all models.
    pub overall: f64,
    /// `true` when everything finished.
    pub done: bool,
}

/// Directory of a model.
///
/// # Arguments
/// * `root` – models root (`<app data>/models`).
/// * `id` – model.
pub fn model_dir(root: &Path, id: ModelId) -> PathBuf {
    root.join(id.dir_name())
}

/// Reports whether each model is installed.
///
/// # Arguments
/// * `root` – models root.
pub fn status(root: &Path) -> Vec<ModelState> {
    ModelId::ALL
        .iter()
        .map(|&id| {
            let dir = model_dir(root, id);
            let sizes: Vec<Option<u64>> = id.files().iter().map(|(f, _)| std::fs::metadata(dir.join(f)).ok().map(|m| m.len())).collect();
            ModelState { id, installed: sizes.iter().all(|s| s.is_some_and(|n| n > 0)), bytes: sizes.iter().flatten().sum() }
        })
        .collect()
}

/// Downloads every missing model file (resuming partial `.part` files).
///
/// # Arguments
/// * `root` – models root.
/// * `http` – client.
/// * `on_progress` – called after each received block.
///
/// # Errors
/// Network or I/O failures (partial files are kept for the next attempt).
pub async fn download_all(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    let jobs: Vec<(ModelId, &'static str, String)> = ModelId::ALL.iter().flat_map(|&id| id.files().into_iter().map(move |(f, u)| (id, f, u))).collect();
    let n = jobs.len() as f64;
    for (i, (id, file, url)) in jobs.into_iter().enumerate() {
        let dir = model_dir(root, id);
        tokio::fs::create_dir_all(&dir).await?;
        let target = dir.join(file);
        if tokio::fs::metadata(&target).await.is_ok_and(|m| m.len() > 0) {
            continue;
        }
        let part = dir.join(format!("{file}.part"));
        let have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
        let mut req = http.get(&url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let res = req.send().await?;
        let status = res.status();
        if !status.is_success() {
            return Err(AppError::Http { status: status.as_u16(), message: format!("не удалось скачать {file}") });
        }
        let resumed = status.as_u16() == 206;
        let total = res.content_length().map(|l| l + if resumed { have } else { 0 }).unwrap_or(0);
        let mut f = tokio::fs::OpenOptions::new().create(true).append(resumed).write(true).truncate(!resumed).open(&part).await?;
        let mut received = if resumed { have } else { 0 };
        let mut stream = res.bytes_stream();
        let mut last_report = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            f.write_all(&chunk).await?;
            received += chunk.len() as u64;
            if received - last_report > 512 * 1024 {
                last_report = received;
                let frac = if total > 0 { received as f64 / total as f64 } else { 0.0 };
                on_progress(ModelProgress { id, file: file.into(), received, total, overall: (i as f64 + frac) / n, done: false });
            }
        }
        f.flush().await?;
        drop(f);
        tokio::fs::rename(&part, &target).await?;
    }
    on_progress(ModelProgress { id: ModelId::EnRu, file: String::new(), received: 0, total: 0, overall: 1.0, done: true });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reflects_files_on_disk() {
        let dir = tempfile::tempdir().expect("tmp");
        assert!(status(dir.path()).iter().all(|s| !s.installed));
        let d = model_dir(dir.path(), ModelId::JaEn);
        std::fs::create_dir_all(&d).expect("mkdir");
        for (f, _) in ModelId::JaEn.files() {
            std::fs::write(d.join(f), b"x").expect("write");
        }
        let s = status(dir.path());
        assert!(s[0].installed && s[0].bytes == 3);
        assert!(!s[1].installed);
    }

    #[test]
    fn urls_point_to_expected_repos() {
        let f = ModelId::EnRu.files();
        assert!(f[0].1.ends_with("Helsinki-NLP/opus-mt-en-ru/resolve/main/config.json"));
        assert!(f[1].1.contains("Xenova/opus-mt-en-ru"));
        assert_eq!(serde_json::to_string(&ModelId::JaEn).expect("ser"), "\"ja-en\"");
    }
}
