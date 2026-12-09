//! Offline models: which files are needed, where they live and how they are fetched.
//!
//! Five offline models are managed:
//! * `ja-en` – Japanese → English (`Helsinki-NLP/opus-mt-ja-en`), OPUS-MT Marian;
//! * `en-ru` – English → Russian (`Helsinki-NLP/opus-mt-en-ru`), OPUS-MT Marian;
//! * `depth` – Depth Anything V2 Small (`jeroenvlek/depth-anything-v2-safetensors`),
//!   used by [`crate::parallax`] to compute 3D depth maps for covers, thumbnails and paused frames;
//! * `upscale` – Real-ESRGAN Compact Anime (`D3rPapst/realesrgan-srvgg-gufo` / `realesr-animevideov3`),
//!   lightweight `SRVGGNetCompact` (~2.5 MB) super-resolution network for crisp anime art;
//! * `decide` – `vllm-sr/d3-edge` (`D3-Omni / D3-Edge` multimodal foundation decision model),
//!   optional universal scene/routing decision model (`readout` + `Qwen3.5` vision-decision weights).
//!
//! Downloads resume after interruption (`Range`) and report progress through a callback.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::error::{AppError, AppResult};

/// Identifier of a downloadable model.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum ModelId {
    /// Japanese → English.
    JaEn,
    /// English → Russian.
    EnRu,
    /// Depth Anything V2 Small (FP32, ~99 MB) – depth map for 3D scenes & parallax.
    Depth,
    /// Quantized Depth Anything V2 Small (FP16, ~49.6 MB) – compact fast 3D mini-scene model.
    DepthMini,
    /// Microsoft MoGe-2 Normal (FP16, ~200 MB, from the TRELLIS team) – metric 3D point cloud + 3D normals + boundary mask.
    Moge,
    /// TripoSR (Stability AI / Tripo AI, ~1.6 GB) – feed-forward DINO + Triplane NeRF 3D character figure reconstructor.
    Triposr,
    /// Real-ESRGAN AnimeVideo-v3 (`SRVGGNetCompact`) – fast anime image upscaler.
    Upscale,
    /// D3-Edge (`vllm-sr/d3-edge`) – multimodal decision router (`D3-Omni` mini family).
    Decide,
}

impl ModelId {
    /// Translation models only, in download order.
    pub const TRANSLATOR: [ModelId; 2] = [ModelId::JaEn, ModelId::EnRu];

    /// Everything that can be downloaded, in download order.
    pub const ALL: [ModelId; 8] = [
        ModelId::JaEn,
        ModelId::EnRu,
        ModelId::Depth,
        ModelId::DepthMini,
        ModelId::Moge,
        ModelId::Triposr,
        ModelId::Upscale,
        ModelId::Decide,
    ];

    /// Folder name.
    pub fn dir_name(self) -> &'static str {
        match self {
            ModelId::JaEn => "opus-mt-ja-en",
            ModelId::EnRu => "opus-mt-en-ru",
            ModelId::Depth => "depth-anything-v2-small",
            ModelId::DepthMini => "depth-anything-v2-vits-fp16",
            ModelId::Moge => "moge-2-vitb-normal-fp16",
            ModelId::Triposr => "triposr",
            ModelId::Upscale => "realesr-animevideov3",
            ModelId::Decide => "d3-edge",
        }
    }

    /// Files to download as `(local file name, URL)`.
    pub fn files(self) -> Vec<(&'static str, String)> {
        match self {
            ModelId::JaEn | ModelId::EnRu => {
                let name = self.dir_name();
                vec![
                    ("config.json", format!("https://huggingface.co/Helsinki-NLP/{name}/resolve/main/config.json")),
                    ("tokenizer.json", format!("https://huggingface.co/Xenova/{name}/resolve/main/tokenizer.json")),
                    ("pytorch_model.bin", format!("https://huggingface.co/Helsinki-NLP/{name}/resolve/main/pytorch_model.bin")),
                ]
            }
            ModelId::Depth => vec![(
                "model.safetensors",
                "https://huggingface.co/jeroenvlek/depth-anything-v2-safetensors/resolve/main/depth_anything_v2_vits.safetensors".to_string(),
            )],
            ModelId::DepthMini => vec![(
                "model.safetensors",
                "https://huggingface.co/Kijai/DepthAnythingV2-safetensors/resolve/main/depth_anything_v2_vits_fp16.safetensors".to_string(),
            )],
            ModelId::Moge => vec![(
                "model.safetensors",
                "https://huggingface.co/zhandroid/MoGe2_safetensors/resolve/main/moge-2-vitb-normal_fp16.safetensors".to_string(),
            )],
            ModelId::Triposr => vec![(
                "model.safetensors",
                "https://huggingface.co/togawa83/TripoSRSafetensors/resolve/main/model.safetensors".to_string(),
            )],
            ModelId::Upscale => vec![(
                "model.safetensors",
                "https://huggingface.co/D3rPapst/realesrgan-srvgg-gufo/resolve/main/realesr-animevideov3.safetensors".to_string(),
            )],
            ModelId::Decide => vec![
                ("config.json", "https://huggingface.co/vllm-sr/d3-edge/resolve/main/config.json".to_string()),
                ("readout.safetensors", "https://huggingface.co/vllm-sr/d3-edge/resolve/main/readout.safetensors".to_string()),
                ("model-00001-of-00001.safetensors", "https://huggingface.co/vllm-sr/d3-edge/resolve/main/model-00001-of-00001.safetensors".to_string()),
            ],
        }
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
    /// Overall fraction 0..1 across all queued files.
    pub overall: f64,
    /// `true` when everything finished.
    pub done: bool,
}

/// Directory of a model.
pub fn model_dir(root: &Path, id: ModelId) -> PathBuf {
    root.join(id.dir_name())
}

/// Install state of a single model.
pub fn state(root: &Path, id: ModelId) -> ModelState {
    let dir = model_dir(root, id);
    let sizes: Vec<Option<u64>> = id.files().iter().map(|(f, _)| std::fs::metadata(dir.join(f)).ok().map(|m| m.len())).collect();
    ModelState { id, installed: sizes.iter().all(|s| s.is_some_and(|n| n > 0)), bytes: sizes.iter().flatten().sum() }
}

/// Reports whether each model is installed (translators + depth).
pub fn status(root: &Path) -> Vec<ModelState> {
    ModelId::ALL.iter().copied().map(|id| state(root, id)).collect()
}

/// Whether all translator models are installed (the depth model is optional).
pub fn translator_ready(root: &Path) -> bool {
    ModelId::TRANSLATOR.iter().all(|&id| state(root, id).installed)
}

/// Whether any 3D scene geometry model (`Moge`, `Depth`, or quantized `DepthMini`) is installed.
pub fn depth_ready(root: &Path) -> bool {
    state(root, ModelId::Moge).installed || state(root, ModelId::Depth).installed || state(root, ModelId::DepthMini).installed
}

/// Whether Microsoft MoGe-2 Normal FP16 (`moge`) is installed.
pub fn moge_ready(root: &Path) -> bool {
    state(root, ModelId::Moge).installed
}

/// Whether TripoSR (`triposr`) 3D figure reconstructor is installed.
pub fn triposr_ready(root: &Path) -> bool {
    state(root, ModelId::Triposr).installed
}

/// Resolves the installed Depth Anything V2 weights path (prefers full FP32 if present, otherwise quantized FP16 mini).
pub fn active_depth_weights(root: &Path) -> Option<PathBuf> {
    for id in [ModelId::Depth, ModelId::DepthMini] {
        if state(root, id).installed {
            return Some(model_dir(root, id).join("model.safetensors"));
        }
    }
    None
}

/// Whether the Real-ESRGAN AnimeVideo-v3 upscaler model is installed.
pub fn upscale_ready(root: &Path) -> bool {
    state(root, ModelId::Upscale).installed
}

/// Whether the D3-Edge (`vllm-sr/d3-edge`) multimodal decision model is installed.
pub fn decide_ready(root: &Path) -> bool {
    state(root, ModelId::Decide).installed
}

/// Downloads every missing file for the given model set (resuming partial `.part` files).
async fn download_ids(root: &Path, ids: &[ModelId], http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    let jobs: Vec<(ModelId, &'static str, String)> = ids.iter().flat_map(|&id| id.files().into_iter().map(move |(f, u)| (id, f, u))).collect();
    let n = jobs.len().max(1) as f64;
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
    let done_id = ids.last().copied().unwrap_or(ModelId::EnRu);
    on_progress(ModelProgress { id: done_id, file: String::new(), received: 0, total: 0, overall: 1.0, done: true });
    Ok(())
}

/// Downloads every missing translator file (`ja-en` + `en-ru`).
pub async fn download_translators(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &ModelId::TRANSLATOR, http, on_progress).await
}

/// Downloads every missing translator + depth file.
pub async fn download_all(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &ModelId::ALL, http, on_progress).await
}

/// Downloads only the depth model (used by the parallax settings card).
pub async fn download_depth(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &[ModelId::Depth], http, on_progress).await
}

/// Downloads the quantized FP16 mini 3D scene model (~49.6 MB).
pub async fn download_depth_mini(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &[ModelId::DepthMini], http, on_progress).await
}

/// Downloads Microsoft MoGe-2 Normal FP16 (~200 MB) metric 3D point-cloud + normal model.
pub async fn download_moge(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &[ModelId::Moge], http, on_progress).await
}

/// Downloads TripoSR (~1.6 GB) Triplane NeRF single-image 3D character figure model.
pub async fn download_triposr(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &[ModelId::Triposr], http, on_progress).await
}

/// Downloads only the compact anime upscaler model (`realesr-animevideov3`).
pub async fn download_upscale(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &[ModelId::Upscale], http, on_progress).await
}

/// Downloads the D3-Edge (`vllm-sr/d3-edge`) multimodal decision model.
pub async fn download_decide(root: &Path, http: &reqwest::Client, on_progress: impl Fn(ModelProgress)) -> AppResult<()> {
    download_ids(root, &[ModelId::Decide], http, on_progress).await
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
        assert!(!s[2].installed);
        assert!(!translator_ready(dir.path()));
        assert!(!depth_ready(dir.path()));
    }

    #[test]
    fn urls_point_to_expected_repos() {
        let f = ModelId::EnRu.files();
        assert!(f[0].1.ends_with("Helsinki-NLP/opus-mt-en-ru/resolve/main/config.json"));
        assert!(f[1].1.contains("Xenova/opus-mt-en-ru"));
        let d = ModelId::Depth.files();
        assert_eq!(d[0].0, "model.safetensors");
        assert!(d[0].1.contains("jeroenvlek/depth-anything-v2-safetensors"));
        assert_eq!(serde_json::to_string(&ModelId::JaEn).expect("ser"), "\"ja-en\"");
        assert_eq!(serde_json::to_string(&ModelId::Depth).expect("ser"), "\"depth\"");
        assert_eq!(serde_json::to_string(&ModelId::DepthMini).expect("ser"), "\"depth-mini\"");
        assert_eq!(serde_json::to_string(&ModelId::Moge).expect("ser"), "\"moge\"");
        assert_eq!(serde_json::to_string(&ModelId::Triposr).expect("ser"), "\"triposr\"");
        assert_eq!(serde_json::to_string(&ModelId::Upscale).expect("ser"), "\"upscale\"");
        assert!(ModelId::DepthMini.files()[0].1.contains("depth_anything_v2_vits_fp16.safetensors"));
        assert!(ModelId::Moge.files()[0].1.contains("moge-2-vitb-normal_fp16.safetensors"));
        assert!(ModelId::Triposr.files()[0].1.contains("TripoSRSafetensors"));
        assert!(ModelId::Upscale.files()[0].1.contains("realesr-animevideov3.safetensors"));
    }

    #[test]
    fn depth_ready_accepts_quantized_depth_mini() {
        let dir = tempfile::tempdir().expect("tmp");
        assert!(active_depth_weights(dir.path()).is_none());
        let d_mini = model_dir(dir.path(), ModelId::DepthMini);
        std::fs::create_dir_all(&d_mini).expect("mkdir");
        std::fs::write(d_mini.join("model.safetensors"), b"fp16").expect("write");
        assert!(depth_ready(dir.path()));
        assert_eq!(active_depth_weights(dir.path()), Some(d_mini.join("model.safetensors")));
    }
}
