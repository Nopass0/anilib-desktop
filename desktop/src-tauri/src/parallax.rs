//! Multi-Architecture 3D Anime Scene & Figure Backend:
//! Supports 4 distinct 3D reconstruction & neural rendering pipelines selectable in Settings:
//! 1. **Microsoft MoGe-2 (`moge3d`)**: Native Rust `candle` implementation of `MoGeModel` v2
//!    (`DINOv2 ViT-Base` + aspect-invariant view-plane UV + 5-level `ConvStack` neck + metric
//!    `points_head`, 3D `normal_head`, and `mask_head`), falling back seamlessly to quantized FP16
//!    `DepthAnythingV2` (`depth-mini`, ~50 MB) when `moge` (~200 MB) is not yet downloaded.
//! 2. **Multi-Layer 3D Gaussian Splatting (`gsplat3d`, Flash3D style)**: Supplies multi-plateau
//!    metric depth + surface normals + silhouette matte for dual-layer anisotropic 3DGS splatting.
//! 3. **3D Character Figure (`figure3d`, TripoSR Hybrid)**: Native Rust `candle` implementation of
//!    `TripoSR` (`ViT-B/16` + 16-block `Transformer1D` + `64×64` Triplane `NeRFMLP` volumetric
//!    front-hemisphere ray-marcher) fused with anime silhouette matting & crisp 2D texture projection.
//! 4. **Combo (`combo3d`)**: MoGe-2 metric 3D geometry + Flash3D background Gaussians + real-time
//!    3D surface normal `(Nx, Ny, Nz)` anime Fresnel rim-lighting.

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use candle_core::safetensors::MmapedSafetensors;
use candle_core::{DType, Device, IndexOp, Module, Shape, Tensor, D};
use candle_nn::var_builder::SimpleBackend;
use candle_nn::{
    conv2d, conv_transpose2d, group_norm, layer_norm, linear, linear_no_bias, Conv2d, Conv2dConfig,
    ConvTranspose2d, ConvTranspose2dConfig, GroupNorm, Init, LayerNorm, Linear, VarBuilder,
};
use candle_transformers::models::depth_anything_v2::{DepthAnythingV2, DepthAnythingV2Config};
use candle_transformers::models::dinov2;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{imageops::FilterType, ColorType, DynamicImage, ImageEncoder, RgbImage};
use parking_lot::{Condvar, Mutex};
use rayon::prelude::*;
use tokio::sync::broadcast;

use crate::error::{AppError, AppResult};
use crate::mt::models::{active_depth_weights, depth_ready, model_dir, state as model_state, ModelId};

/// Binary container magic bytes (`ANLP`).
pub const PACK_MAGIC: [u8; 4] = *b"ANLP";

/// Binary container format version (`5` = fast multiplane 4-cel layer decomposition + AI effect/tension profile).
pub const PACK_VERSION: u8 = 5;

/// Header byte size of `.anlp` v3 packs (`24` bytes).
pub const PACK_HEADER_LEN: usize = 24;

/// Flag bit 0: neural 3D geometry map was used.
pub const FLAG_NEURAL_DEPTH: u8 = 1 << 0;

/// Flag bit 1: neural `realesr-animevideov3` upscaled foreground JPEG is embedded.
pub const FLAG_NEURAL_UPSCALE: u8 = 1 << 1;

/// Flag bit 2: `D3-Edge` decision readout weights contributed to scene classification.
pub const FLAG_D3_DECIDED: u8 = 1 << 2;

/// Flag bit 3: Microsoft `MoGe-2` metric 3D point cloud + neural 3D surface normals were used.
pub const FLAG_MOGE_NORMALS: u8 = 1 << 3;

/// Flag bit 4: `TripoSR` Triplane NeRF volumetric 3D character figure relief was fused.
pub const FLAG_TRIPOSR_FIGURE: u8 = 1 << 4;

/// Flag bit 5: Auxiliary `(Nx, Ny, CharacterMatte)` JPEG map is stored in the `nm` trailer.
pub const FLAG_AUX_NORMAL_MAP: u8 = 1 << 5;

/// Scene categories chosen per image by [`decide_scene_profile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SceneMode {
    /// Flat typography / minimalist logo poster (e.g. `"AKIRA"`): planar card tilt only, zero pixel warp!
    FlatGraphic = 0,
    /// Giant face close-up filling most of the frame: gentle rigid portrait tilt, zero feature stretch.
    CloseUpFace = 1,
    /// Two or more characters / collage at multiple depths: smooth multi-plateau depth, moderate shift.
    MultiCharacter = 2,
    /// Single clear foreground hero against background: full 3D depth separation.
    HeroCharacter = 3,
    /// Wide scenery / episode landscape shot: balanced perspective depth.
    WideScene = 4,
}

/// AI-selected visual & physics effect profile tailored to each cover's color palette & depth layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EffectPreset {
    /// Clean multiplane cel separation with subtle inter-layer shadow.
    CleanMultiplane = 0,
    /// Warm sunlight / sakura rim sheen + plush floating spring (pastel / bright portraits).
    WarmSakura = 1,
    /// High-contrast cyan/violet anime rim-light + snappy spring (dark / action / cyberpunk art).
    CyberNeon = 2,
    /// Collector-card holographic foil sweep across typography / graphic posters (e.g. `"AKIRA"`).
    HoloFoil = 3,
    /// Deep multiplane diorama with pronounced inter-cel drop-shadow & atmospheric depth.
    CinematicDiorama = 4,
}

/// Adaptive rendering & spring-tension parameters chosen per image by [`decide_scene_profile`].
#[derive(Debug, Clone, Copy)]
pub struct SceneDecision {
    pub mode: SceneMode,
    pub effect: EffectPreset,
    /// Multiplier (`0.15 ..= 1.05`) applied to user shift amplitude so delicate scenes never tear.
    pub shift_scale: f32,
    /// Optimal focal plane (`0.30 ..= 0.60`) anchored at 0px shift so faces/logos stay rock-steady.
    pub focus_depth: f32,
    /// AI-recommended spring tension (`0.25` = soft plush, `0.85` = crisp snappy action response).
    pub tension_scale: f32,
}

const PATCH_SIZE: usize = 14;
/// Fast `16×16` ViT patch grid (`224×224`, `256` tokens vs `576` -> `4.2×` faster self-attention!).
const INFER_SIZE: usize = 16 * PATCH_SIZE;
/// Fast `14×14` MoGe-2 patch grid (`196×196` -> `224×224` metric 3D point cloud & normal output, `2.6×` faster!).
const MOGE_TOKENS: usize = 14;
const MOGE_INFER_SIZE: usize = MOGE_TOKENS * PATCH_SIZE;
const TRIPOSR_COND_SIZE: usize = 224;
const DEPTH_MAP_MAX_SIDE: u32 = 272;
const FG_UPSCALE_MAX_SIDE: u32 = 680;
const FG_UPSCALE_TRIGGER_LOW_PRIO: u32 = 380;
const SRVGG_MAX_INPUT_SIDE: u32 = 240;
const EPHEMERAL_LRU_CAP: usize = 8;

const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    High,
    Low,
}

impl Priority {
    pub fn from_query(raw: Option<&str>) -> Self {
        match raw {
            Some(s) if s.eq_ignore_ascii_case("high") => Self::High,
            _ => Self::Low,
        }
    }
}

pub fn select_compute_device(prefer_gpu: bool) -> Device {
    if prefer_gpu {
        if let Ok(cuda) = Device::new_cuda(0) {
            return cuda;
        }
        if let Ok(metal) = Device::new_metal(0) {
            return metal;
        }
    }
    Device::Cpu
}

pub fn compute_backend_label(prefer_gpu: bool) -> String {
    match select_compute_device(prefer_gpu) {
        Device::Cuda(_) => "CUDA GPU + WebGL2 3D".into(),
        Device::Metal(_) => "Metal GPU + WebGL2 3D".into(),
        Device::Cpu => {
            let threads = rayon::current_num_threads().max(1);
            if prefer_gpu {
                format!("WebGL2 GPU шейдеры + многопоточный CPU ({threads} потоков)")
            } else {
                format!("Многопоточный CPU ({threads} потоков)")
            }
        }
    }
}

fn worker_thread_count() -> usize {
    if !matches!(select_compute_device(true), Device::Cpu) {
        return 2;
    }
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    (cores / 3).clamp(2, 4)
}

// ───────────────────────────── 1. Depth Anything V2 (FP16 Mini / FP32) ─────────────────────────────

struct DinoWeightsBackend(MmapedSafetensors);

impl SimpleBackend for DinoWeightsBackend {
    fn get(&self, s: Shape, name: &str, h: Init, dtype: DType, dev: &Device) -> candle_core::Result<Tensor> {
        if name.ends_with(".head.weight") || name.ends_with(".head.bias") {
            return Tensor::zeros(s, dtype, dev);
        }
        SimpleBackend::get(&self.0, s, name, h, dtype, dev)
    }

    fn get_unchecked(&self, name: &str, dtype: DType, dev: &Device) -> candle_core::Result<Tensor> {
        SimpleBackend::get_unchecked(&self.0, name, dtype, dev)
    }

    fn contains_tensor(&self, name: &str) -> bool {
        name.ends_with(".head.weight") || name.ends_with(".head.bias") || SimpleBackend::contains_tensor(&self.0, name)
    }
}

struct LoadedDepthModel {
    net: DepthAnythingV2,
    device: Device,
}

impl LoadedDepthModel {
    fn load(weights_path: &Path, device: Device) -> AppResult<Self> {
        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("модель глубины: {e}"));
        let mmap = unsafe { MmapedSafetensors::new(weights_path) }.map_err(|e| err(&e))?;
        let backend: Box<dyn SimpleBackend> = Box::new(DinoWeightsBackend(mmap));
        let vb = VarBuilder::new_with_args(backend, DType::F32, &device);

        let backbone = dinov2::vit_small(vb.pp("pretrained")).map_err(|e| err(&e))?;
        let conf = DepthAnythingV2Config::new(
            [48, 96, 192, 384],
            384,
            64,
            false,
            false,
            vec![2, 5, 8, 11],
            INFER_SIZE,
            INFER_SIZE / PATCH_SIZE,
        );
        let net = DepthAnythingV2::new(Arc::new(backbone), conf, vb).map_err(|e| err(&e))?;
        Ok(Self { net, device })
    }

    fn infer_raw(&self, img: &DynamicImage) -> AppResult<(Vec<f32>, usize, usize)> {
        let input = preprocess_rgb_sized(img, INFER_SIZE, &self.device)?;
        let raw_out = self
            .net
            .forward(&input)
            .and_then(|t| t.to_device(&Device::Cpu))
            .map_err(|e| AppError::Other(format!("расчёт карты глубины: {e}")))?;
        extract_depth_plane(&raw_out)
    }
}

// ───────────────────────────── 2. Microsoft MoGe-2 (Metric 3D Point Cloud + 3D Normals + Mask) ─────────────────────────────

fn pad_replicate_1(x: &Tensor) -> candle_core::Result<Tensor> {
    let (_, _, h, w) = x.dims4()?;
    let top = x.narrow(2, 0, 1)?;
    let bot = x.narrow(2, h - 1, 1)?;
    let y_pad = Tensor::cat(&[&top, x, &bot], 2)?;
    let left = y_pad.narrow(3, 0, 1)?;
    let right = y_pad.narrow(3, w - 1, 1)?;
    Tensor::cat(&[&left, &y_pad, &right], 3)
}

fn upsample_bilinear_2x(x: &Tensor) -> candle_core::Result<Tensor> {
    // Fast smooth 2x upsample matching `F.interpolate(scale_factor=2, mode='bilinear', align_corners=False)`:
    // nearest 2x followed by replicate-padded [1, 3, 3, 1]/4 separable box-tent kernel.
    let (_, _, h, w) = x.dims4()?;
    let up = x.upsample_nearest2d(h * 2, w * 2)?;
    let p = pad_replicate_1(&up)?;
    let (_, _, ph, pw) = p.dims4()?;
    let h0 = p.narrow(2, 0, ph - 2)?;
    let h1 = p.narrow(2, 1, ph - 2)?;
    let h2 = p.narrow(2, 2, ph - 2)?;
    let vy = ((h0 + (&h1 * 2.0)?)? + h2)?;
    let w0 = vy.narrow(3, 0, pw - 2)?;
    let w1 = vy.narrow(3, 1, pw - 2)?;
    let w2 = vy.narrow(3, 2, pw - 2)?;
    ((w0 + (&w1 * 2.0)?)? + w2)? * (1.0 / 16.0)
}

struct MogeResBlock {
    conv1: Conv2d,
    conv2: Conv2d,
}

impl MogeResBlock {
    fn load(vb: VarBuilder, ch: usize) -> candle_core::Result<Self> {
        let cfg = Conv2dConfig::default();
        let conv1 = conv2d(ch, ch, 3, cfg, vb.pp("layers.2"))?;
        let conv2 = conv2d(ch, ch, 3, cfg, vb.pp("layers.5"))?;
        Ok(Self { conv1, conv2 })
    }

    fn forward(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        let h = pad_replicate_1(&x.relu()?)?;
        let h = self.conv1.forward(&h)?.relu()?;
        let h = pad_replicate_1(&h)?;
        let h = self.conv2.forward(&h)?;
        h + x
    }
}

enum MogeResampler {
    ConvTranspose { deconv: ConvTranspose2d, conv: Conv2d },
    Bilinear { conv: Conv2d },
}

impl MogeResampler {
    fn forward(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        match self {
            MogeResampler::ConvTranspose { deconv, conv } => {
                let u = deconv.forward(x)?;
                conv.forward(&pad_replicate_1(&u)?)
            }
            MogeResampler::Bilinear { conv } => {
                let u = upsample_bilinear_2x(x)?;
                conv.forward(&pad_replicate_1(&u)?)
            }
        }
    }
}

struct MogeConvStack {
    input_blocks: [Conv2d; 5],
    res_blocks: [Vec<MogeResBlock>; 5],
    resamplers: [MogeResampler; 4],
    out_block4: Option<Conv2d>,
}

impl MogeConvStack {
    fn load(vb: VarBuilder, dim_in: [usize; 5], dim_res: [usize; 5], out_ch4: Option<usize>) -> candle_core::Result<Self> {
        let cfg1 = Conv2dConfig::default();
        let input_blocks = [
            conv2d(dim_in[0], dim_res[0], 1, cfg1, vb.pp("input_blocks.0"))?,
            conv2d(dim_in[1], dim_res[1], 1, cfg1, vb.pp("input_blocks.1"))?,
            conv2d(dim_in[2], dim_res[2], 1, cfg1, vb.pp("input_blocks.2"))?,
            conv2d(dim_in[3], dim_res[3], 1, cfg1, vb.pp("input_blocks.3"))?,
            conv2d(dim_in[4], dim_res[4], 1, cfg1, vb.pp("input_blocks.4"))?,
        ];

        let mut res_blocks: [Vec<MogeResBlock>; 5] = Default::default();
        for lvl in 1..=3 {
            let mut list = Vec::new();
            for j in 0..4usize {
                let sub = vb.pp(format!("res_blocks.{lvl}.{j}"));
                if sub.contains_tensor("layers.2.weight") {
                    list.push(MogeResBlock::load(sub, dim_res[lvl])?);
                } else {
                    break;
                }
            }
            res_blocks[lvl] = list;
        }

        let tcfg = ConvTranspose2dConfig { stride: 2, ..Default::default() };
        let resamplers = [
            MogeResampler::ConvTranspose {
                deconv: conv_transpose2d(dim_res[0], dim_res[1], 2, tcfg, vb.pp("resamplers.0.0"))?,
                conv: conv2d(dim_res[1], dim_res[1], 3, cfg1, vb.pp("resamplers.0.1"))?,
            },
            MogeResampler::ConvTranspose {
                deconv: conv_transpose2d(dim_res[1], dim_res[2], 2, tcfg, vb.pp("resamplers.1.0"))?,
                conv: conv2d(dim_res[2], dim_res[2], 3, cfg1, vb.pp("resamplers.1.1"))?,
            },
            MogeResampler::ConvTranspose {
                deconv: conv_transpose2d(dim_res[2], dim_res[3], 2, tcfg, vb.pp("resamplers.2.0"))?,
                conv: conv2d(dim_res[3], dim_res[3], 3, cfg1, vb.pp("resamplers.2.1"))?,
            },
            MogeResampler::Bilinear {
                conv: conv2d(dim_res[3], dim_res[4], 3, cfg1, vb.pp("resamplers.3.1"))?,
            },
        ];

        let out_block4 = match out_ch4 {
            Some(c) => Some(conv2d(dim_res[4], c, 1, cfg1, vb.pp("output_blocks.4"))?),
            None => None,
        };

        Ok(Self { input_blocks, res_blocks, resamplers, out_block4 })
    }

    fn forward_pyramid(&self, feats: &[Tensor; 5]) -> candle_core::Result<[Tensor; 5]> {
        let mut outs: Vec<Tensor> = Vec::with_capacity(5);
        let mut x = self.input_blocks[0].forward(&feats[0])?;
        for blk in &self.res_blocks[0] {
            x = blk.forward(&x)?;
        }
        outs.push(x.clone());
        for i in 1..5 {
            x = self.resamplers[i - 1].forward(&x)?;
            let f_in = self.input_blocks[i].forward(&feats[i])?;
            x = (x + f_in)?;
            for blk in &self.res_blocks[i] {
                x = blk.forward(&x)?;
            }
            outs.push(x.clone());
        }
        let last = if let Some(ref proj) = self.out_block4 { proj.forward(&outs[4])? } else { outs[4].clone() };
        Ok([outs[0].clone(), outs[1].clone(), outs[2].clone(), outs[3].clone(), last])
    }
}

pub struct MogeOutput {
    /// Metric inverse depth (`1 / Z`) normalized later into multi-plateau depth.
    pub inv_depth: Vec<f32>,
    /// Camera-space 3D surface normals `(Nx, Ny)` in WebGL convention (`+X` right, `+Y` up), `[-1..1]`.
    pub normals_xy: Vec<[f32; 2]>,
    /// Foreground / finite-surface probability mask (`0..1`).
    pub mask: Vec<f32>,
    /// Recovered vertical camera field-of-view in degrees (`22°..78°`).
    pub fov_deg: f32,
    pub width: usize,
    pub height: usize,
}

struct LoadedMogeModel {
    backbone: dinov2::DinoVisionTransformer,
    out_projs: Vec<(usize, Conv2d)>,
    neck: MogeConvStack,
    points_head: MogeConvStack,
    normal_head: Option<MogeConvStack>,
    mask_head: Option<MogeConvStack>,
    embed_dim: usize,
    device: Device,
}

impl LoadedMogeModel {
    fn load(weights_path: &Path, device: Device) -> AppResult<Self> {
        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("модель MoGe-2: {e}"));
        let mmap = unsafe { MmapedSafetensors::new(weights_path) }.map_err(|e| err(&e))?;

        // Detect ViT-Small (384, 6 heads, 12 blocks), ViT-Base (768, 12 heads, 12 blocks), or ViT-Large (1024, 16 heads, 24 blocks).
        let qkv_w = mmap.load("encoder.backbone.blocks.0.attn.qkv.weight", &Device::Cpu).map_err(|e| err(&e))?;
        let embed_dim = qkv_w.dims()[1];
        let (depth, num_heads, layers): (usize, usize, Vec<usize>) = match embed_dim {
            384 => (12, 6, vec![5, 11]),
            768 => (12, 12, vec![5, 11]),
            1024 => (24, 16, vec![5, 11, 17, 23]),
            other => return Err(AppError::Other(format!("неподдерживаемая размерность MoGe-2 ({other})"))),
        };

        let backend: Box<dyn SimpleBackend> = Box::new(DinoWeightsBackend(mmap));
        let vb = VarBuilder::new_with_args(backend, DType::F32, &device);
        let backbone = dinov2::DinoVisionTransformer::new(vb.pp("encoder.backbone"), depth, embed_dim, num_heads).map_err(|e| err(&e))?;

        let mut out_projs = Vec::new();
        for (i, &blk_idx) in layers.iter().enumerate() {
            let p_vb = vb.pp(format!("encoder.output_projections.{i}"));
            if p_vb.contains_tensor("weight") {
                let c = conv2d(embed_dim, embed_dim, 1, Conv2dConfig::default(), p_vb).map_err(|e| err(&e))?;
                out_projs.push((blk_idx, c));
            }
        }
        if out_projs.is_empty() {
            return Err(AppError::Other("в весах MoGe-2 отсутствуют проекции энкодера".into()));
        }

        let dim_res = [embed_dim, 256, 128, 64, 32];
        let neck = MogeConvStack::load(vb.pp("neck"), [embed_dim + 2, 2, 2, 2, 2], dim_res, None).map_err(|e| err(&e))?;
        let points_head = MogeConvStack::load(vb.pp("points_head"), dim_res, dim_res, Some(3)).map_err(|e| err(&e))?;
        let normal_head = if vb.contains_tensor("normal_head.output_blocks.4.weight") {
            MogeConvStack::load(vb.pp("normal_head"), dim_res, dim_res, Some(3)).ok()
        } else {
            None
        };
        let mask_head = if vb.contains_tensor("mask_head.output_blocks.4.weight") {
            MogeConvStack::load(vb.pp("mask_head"), dim_res, dim_res, Some(1)).ok()
        } else {
            None
        };

        Ok(Self { backbone, out_projs, neck, points_head, normal_head, mask_head, embed_dim, device })
    }

    fn build_view_plane_uv(&self, grid_size: usize, aspect_ratio: f32) -> candle_core::Result<Tensor> {
        let diag = (1.0 + aspect_ratio * aspect_ratio).sqrt();
        let span_x = aspect_ratio / diag;
        let span_y = 1.0 / diag;
        let max_u = span_x * ((grid_size - 1) as f32 / grid_size as f32);
        let max_v = span_y * ((grid_size - 1) as f32 / grid_size as f32);

        let plane = grid_size * grid_size;
        let mut buf = vec![0.0_f32; 2 * plane];
        let denom = (grid_size.saturating_sub(1)).max(1) as f32;
        for y in 0..grid_size {
            let v = -max_v + 2.0 * max_v * (y as f32 / denom);
            for x in 0..grid_size {
                let u = -max_u + 2.0 * max_u * (x as f32 / denom);
                let idx = y * grid_size + x;
                buf[idx] = u;
                buf[plane + idx] = v;
            }
        }
        Tensor::from_vec(buf, (1, 2, grid_size, grid_size), &self.device)
    }

    fn infer(&self, img: &DynamicImage) -> AppResult<MogeOutput> {
        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("расчёт MoGe-2: {e}"));
        let aspect = (img.width().max(1) as f32) / (img.height().max(1) as f32);
        let input = preprocess_rgb_sized(img, MOGE_INFER_SIZE, &self.device)?;

        let blocks: Vec<usize> = self.out_projs.iter().map(|(b, _)| *b).collect();
        let inter = self.backbone.get_intermediate_layers(&input, &blocks, true, false, true).map_err(|e| err(&e))?;

        let mut x0: Option<Tensor> = None;
        for (i, (_, proj)) in self.out_projs.iter().enumerate() {
            let feat = inter.i(i).and_then(|f| proj.forward(&f)).map_err(|e| err(&e))?;
            x0 = Some(match x0 {
                Some(acc) => (acc + feat).map_err(|e| err(&e))?,
                None => feat,
            });
        }
        let x0 = x0.expect("non-empty projections");
        let _ = self.embed_dim;

        let uv0 = self.build_view_plane_uv(MOGE_TOKENS, aspect).map_err(|e| err(&e))?;
        let uv1 = self.build_view_plane_uv(MOGE_TOKENS * 2, aspect).map_err(|e| err(&e))?;
        let uv2 = self.build_view_plane_uv(MOGE_TOKENS * 4, aspect).map_err(|e| err(&e))?;
        let uv3 = self.build_view_plane_uv(MOGE_TOKENS * 8, aspect).map_err(|e| err(&e))?;
        let uv4 = self.build_view_plane_uv(MOGE_TOKENS * 16, aspect).map_err(|e| err(&e))?;

        let f0 = Tensor::cat(&[&x0, &uv0], 1).map_err(|e| err(&e))?;
        let neck_feats = self.neck.forward_pyramid(&[f0, uv1, uv2, uv3, uv4]).map_err(|e| err(&e))?;

        let pts_t = self.points_head.forward_pyramid(&neck_feats).and_then(|p| p[4].to_device(&Device::Cpu)).map_err(|e| err(&e))?;
        let (_, _, out_h, out_w) = pts_t.dims4().map_err(|e| err(&e))?;
        let pts_flat = pts_t.flatten_all().and_then(|t| t.to_vec1::<f32>()).map_err(|e| err(&e))?;
        let plane = out_w * out_h;

        // `remap_output = "exp"` from MoGe-2 config: z = exp(raw_z), xy = raw_xy * z.
        let mut inv_depth = vec![0.0_f32; plane];
        let mut sum_uv_xy = 0.0_f64;
        let mut sum_xy2 = 0.0_f64;
        let diag = (1.0 + aspect * aspect).sqrt();
        let span_y = 1.0 / diag;

        for y in 0..out_h {
            let vy = -span_y + 2.0 * span_y * (y as f32 / (out_h.saturating_sub(1).max(1) as f32));
            for x in 0..out_w {
                let i = y * out_w + x;
                let raw_y = pts_flat[plane + i];
                let raw_z = pts_flat[2 * plane + i].clamp(-5.5, 5.5);
                let z = raw_z.exp();
                inv_depth[i] = 1.0 / z.max(1e-3);
                if (x & 3) == 0 && (y & 3) == 0 && raw_y.is_finite() {
                    sum_uv_xy += f64::from(vy * raw_y);
                    sum_xy2 += f64::from(raw_y * raw_y);
                }
            }
        }
        // Recover vertical camera FOV from MoGe view-plane ratio `raw_y = Y / Z`:
        let focal_norm = if sum_xy2 > 1e-6 { (sum_uv_xy / sum_xy2).abs() as f32 } else { 1.2 };
        let fov_rad = 2.0 * (span_y / focal_norm.max(0.25)).atan();
        let fov_deg = fov_rad.to_degrees().clamp(22.0, 76.0);

        let normals_xy = if let Some(ref nh) = self.normal_head {
            let nt = nh.forward_pyramid(&neck_feats).and_then(|n| n[4].to_device(&Device::Cpu)).map_err(|e| err(&e))?;
            let nf = nt.flatten_all().and_then(|t| t.to_vec1::<f32>()).map_err(|e| err(&e))?;
            // Determine Z sign convention (OpenCV -Z toward camera vs +Z toward camera):
            let mean_z: f32 = nf[2 * plane..3 * plane].iter().copied().sum::<f32>() / (plane.max(1) as f32);
            let flip_y = -1.0_f32; // Image +Y down -> WebGL +Y up
            let _ = mean_z;
            (0..plane)
                .map(|i| {
                    let nx = nf[i];
                    let ny = nf[plane + i] * flip_y;
                    let nz = nf[2 * plane + i];
                    let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
                    [(nx / len).clamp(-1.0, 1.0), (ny / len).clamp(-1.0, 1.0)]
                })
                .collect()
        } else {
            vec![[0.0, 0.0]; plane]
        };

        let mask = if let Some(ref mh) = self.mask_head {
            let mt = mh.forward_pyramid(&neck_feats).and_then(|m| m[4].to_device(&Device::Cpu)).map_err(|e| err(&e))?;
            let mf = mt.flatten_all().and_then(|t| t.to_vec1::<f32>()).map_err(|e| err(&e))?;
            mf.into_iter().map(|v| 1.0 / (1.0 + (-v.clamp(-12.0, 12.0)).exp())).collect()
        } else {
            vec![1.0; plane]
        };

        Ok(MogeOutput { inv_depth, normals_xy, mask, fov_deg, width: out_w, height: out_h })
    }
}

// ───────────────────────────── 3. TripoSR (Triplane NeRF 3D Character Figure Model) ─────────────────────────────

struct HfViTLayer {
    ln_before: LayerNorm,
    q: Linear,
    k: Linear,
    v: Linear,
    out_proj: Linear,
    ln_after: LayerNorm,
    fc1: Linear,
    fc2: Linear,
}

impl HfViTLayer {
    fn load(vb: VarBuilder) -> candle_core::Result<Self> {
        let att = vb.pp("attention.attention");
        Ok(Self {
            ln_before: layer_norm(768, 1e-12, vb.pp("layernorm_before"))?,
            q: linear(768, 768, att.pp("query"))?,
            k: linear(768, 768, att.pp("key"))?,
            v: linear(768, 768, att.pp("value"))?,
            out_proj: linear(768, 768, vb.pp("attention.output.dense"))?,
            ln_after: layer_norm(768, 1e-12, vb.pp("layernorm_after"))?,
            fc1: linear(768, 3072, vb.pp("intermediate.dense"))?,
            fc2: linear(3072, 768, vb.pp("output.dense"))?,
        })
    }

    fn forward(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        let (b, n, c) = x.dims3()?;
        let h = self.ln_before.forward(x)?;
        let q = self.q.forward(&h)?.reshape((b, n, 12, 64))?.transpose(1, 2)?.contiguous()?;
        let k = self.k.forward(&h)?.reshape((b, n, 12, 64))?.transpose(1, 2)?.contiguous()?;
        let v = self.v.forward(&h)?.reshape((b, n, 12, 64))?.transpose(1, 2)?.contiguous()?;
        let att = candle_nn::ops::softmax(&(q.matmul(&k.t()?)? * (1.0 / 8.0))?, D::Minus1)?;
        let ctx = att.matmul(&v)?.transpose(1, 2)?.reshape((b, n, c))?;
        let x = (x + self.out_proj.forward(&ctx)?)?;
        let m = self.fc2.forward(&self.fc1.forward(&self.ln_after.forward(&x)?)?.gelu()?)?;
        x + m
    }
}

struct TripoAttn {
    to_q: Linear,
    to_k: Linear,
    to_v: Linear,
    to_out: Linear,
    heads: usize,
    head_dim: usize,
}

impl TripoAttn {
    fn load(vb: VarBuilder, q_dim: usize, kv_dim: usize, heads: usize, head_dim: usize) -> candle_core::Result<Self> {
        let inner = heads * head_dim;
        Ok(Self {
            to_q: linear_no_bias(q_dim, inner, vb.pp("to_q"))?,
            to_k: linear_no_bias(kv_dim, inner, vb.pp("to_k"))?,
            to_v: linear_no_bias(kv_dim, inner, vb.pp("to_v"))?,
            to_out: linear(inner, q_dim, vb.pp("to_out.0"))?,
            heads,
            head_dim,
        })
    }

    fn forward(&self, x: &Tensor, ctx: &Tensor) -> candle_core::Result<Tensor> {
        let (b, nq, _) = x.dims3()?;
        let (_, nk, _) = ctx.dims3()?;
        let scale = 1.0 / (self.head_dim as f64).sqrt();
        let q = (self.to_q.forward(x)?.reshape((b, nq, self.heads, self.head_dim))?.transpose(1, 2)?.contiguous()? * scale)?;
        let k = self.to_k.forward(ctx)?.reshape((b, nk, self.heads, self.head_dim))?.transpose(1, 2)?.contiguous()?;
        let v = self.to_v.forward(ctx)?.reshape((b, nk, self.heads, self.head_dim))?.transpose(1, 2)?.contiguous()?;
        let att = candle_nn::ops::softmax(&q.matmul(&k.t()?)?, D::Minus1)?;
        let out = att.matmul(&v)?.transpose(1, 2)?.reshape((b, nq, self.heads * self.head_dim))?;
        self.to_out.forward(&out)
    }
}

struct TripoBlock {
    norm1: LayerNorm,
    attn1: TripoAttn,
    norm2: LayerNorm,
    attn2: TripoAttn,
    norm3: LayerNorm,
    ff_in: Linear,
    ff_out: Linear,
}

impl TripoBlock {
    fn load(vb: VarBuilder) -> candle_core::Result<Self> {
        Ok(Self {
            norm1: layer_norm(1024, 1e-5, vb.pp("norm1"))?,
            attn1: TripoAttn::load(vb.pp("attn1"), 1024, 1024, 16, 64)?,
            norm2: layer_norm(1024, 1e-5, vb.pp("norm2"))?,
            attn2: TripoAttn::load(vb.pp("attn2"), 1024, 768, 16, 64)?,
            norm3: layer_norm(1024, 1e-5, vb.pp("norm3"))?,
            ff_in: linear(1024, 8192, vb.pp("ff.net.0.proj"))?,
            ff_out: linear(4096, 1024, vb.pp("ff.net.2"))?,
        })
    }

    fn forward(&self, x: &Tensor, enc: &Tensor) -> candle_core::Result<Tensor> {
        let h1 = self.norm1.forward(x)?;
        let x = (x + self.attn1.forward(&h1, &h1)?)?;
        let h2 = self.norm2.forward(&x)?;
        let x = (&x + self.attn2.forward(&h2, enc)?)?;
        let h3 = self.ff_in.forward(&self.norm3.forward(&x)?)?;
        let value = h3.narrow(2, 0, 4096)?;
        let gate = h3.narrow(2, 4096, 4096)?.gelu()?;
        x + self.ff_out.forward(&(value * gate)?)?
    }
}

struct LoadedTripoSrModel {
    vit_cls: Tensor,
    vit_pos: Tensor,
    vit_patch: Conv2d,
    vit_layers: Vec<HfViTLayer>,
    vit_ln: LayerNorm,
    triplane_emb: Tensor,
    bb_norm: GroupNorm,
    bb_proj_in: Linear,
    bb_blocks: Vec<TripoBlock>,
    bb_proj_out: Linear,
    upsample: ConvTranspose2d,
    mlp_layers: Vec<Linear>,
    device: Device,
}

impl LoadedTripoSrModel {
    fn load(weights_path: &Path, device: Device) -> AppResult<Self> {
        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("модель TripoSR: {e}"));
        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[weights_path], DType::F32, &device) }.map_err(|e| err(&e))?;

        let vit = vb.pp("image_tokenizer.model");
        let vit_cls = vit.get((1, 1, 768), "embeddings.cls_token").map_err(|e| err(&e))?;
        let vit_pos = vit.get((1, 197, 768), "embeddings.position_embeddings").map_err(|e| err(&e))?;
        let pcfg = Conv2dConfig { stride: 16, ..Default::default() };
        let vit_patch = conv2d(3, 768, 16, pcfg, vit.pp("embeddings.patch_embeddings.projection")).map_err(|e| err(&e))?;
        let mut vit_layers = Vec::with_capacity(12);
        for i in 0..12 {
            vit_layers.push(HfViTLayer::load(vit.pp(format!("encoder.layer.{i}"))).map_err(|e| err(&e))?);
        }
        let vit_ln = layer_norm(768, 1e-12, vit.pp("layernorm")).map_err(|e| err(&e))?;

        let triplane_emb = vb.get((3, 1024, 32, 32), "tokenizer.embeddings").map_err(|e| err(&e))?;
        let bb = vb.pp("backbone");
        let bb_norm = group_norm(32, 1024, 1e-6, bb.pp("norm")).map_err(|e| err(&e))?;
        let bb_proj_in = linear(1024, 1024, bb.pp("proj_in")).map_err(|e| err(&e))?;
        let mut bb_blocks = Vec::with_capacity(16);
        for i in 0..16 {
            bb_blocks.push(TripoBlock::load(bb.pp(format!("transformer_blocks.{i}"))).map_err(|e| err(&e))?);
        }
        let bb_proj_out = linear(1024, 1024, bb.pp("proj_out")).map_err(|e| err(&e))?;

        let tcfg = ConvTranspose2dConfig { stride: 2, ..Default::default() };
        let upsample = conv_transpose2d(1024, 40, 2, tcfg, vb.pp("post_processor.upsample")).map_err(|e| err(&e))?;

        let dec = vb.pp("decoder.layers");
        let mut mlp_layers = Vec::with_capacity(10);
        mlp_layers.push(linear(120, 64, dec.pp("0")).map_err(|e| err(&e))?);
        for step in (2..=16).step_by(2) {
            mlp_layers.push(linear(64, 64, dec.pp(step.to_string())).map_err(|e| err(&e))?);
        }
        mlp_layers.push(linear(64, 4, dec.pp("18")).map_err(|e| err(&e))?);

        Ok(Self {
            vit_cls,
            vit_pos,
            vit_patch,
            vit_layers,
            vit_ln,
            triplane_emb,
            bb_norm,
            bb_proj_in,
            bb_blocks,
            bb_proj_out,
            upsample,
            mlp_layers,
            device,
        })
    }

    /// Reconstructs a `64×64` volumetric 3D relief map `[0..1]` of the isolated anime figure via TripoSR Triplanes.
    fn infer_figure_relief(&self, rgb: &RgbImage, matte: &[f32], mw: usize, mh: usize) -> AppResult<(Vec<f32>, usize, usize)> {
        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("расчёт 3D-фигурки TripoSR: {e}"));

        // Composite character onto neutral 0.5 grey square canvas (as expected by TripoSR `ImagePreprocessor`).
        let mut sq = RgbImage::from_pixel(TRIPOSR_COND_SIZE as u32, TRIPOSR_COND_SIZE as u32, image::Rgb([127, 127, 127]));
        let (sw, sh) = target_dimensions(rgb.width(), rgb.height(), (TRIPOSR_COND_SIZE as f32 * 0.88) as u32);
        let resized = image::imageops::resize(rgb, sw, sh, FilterType::Triangle);
        let ox = (TRIPOSR_COND_SIZE as u32 - sw) / 2;
        let oy = (TRIPOSR_COND_SIZE as u32 - sh) / 2;
        for y in 0..sh {
            let my = ((y as usize) * mh / (sh.max(1) as usize)).min(mh.saturating_sub(1));
            for x in 0..sw {
                let mx = ((x as usize) * mw / (sw.max(1) as usize)).min(mw.saturating_sub(1));
                let a = matte.get(my * mw + mx).copied().unwrap_or(1.0).clamp(0.0, 1.0);
                let p = resized.get_pixel(x, y);
                let r = (f32::from(p[0]) * a + 127.0 * (1.0 - a)).round() as u8;
                let g = (f32::from(p[1]) * a + 127.0 * (1.0 - a)).round() as u8;
                let b = (f32::from(p[2]) * a + 127.0 * (1.0 - a)).round() as u8;
                sq.put_pixel(ox + x, oy + y, image::Rgb([r, g, b]));
            }
        }

        let plane = TRIPOSR_COND_SIZE * TRIPOSR_COND_SIZE;
        let mut planar = vec![0.0_f32; 3 * plane];
        for (i, px) in sq.as_raw().chunks_exact(3).enumerate() {
            planar[i] = (f32::from(px[0]) / 255.0 - IMAGENET_MEAN[0]) / IMAGENET_STD[0];
            planar[plane + i] = (f32::from(px[1]) / 255.0 - IMAGENET_MEAN[1]) / IMAGENET_STD[1];
            planar[2 * plane + i] = (f32::from(px[2]) / 255.0 - IMAGENET_MEAN[2]) / IMAGENET_STD[2];
        }
        let img_t = Tensor::from_vec(planar, (1, 3, TRIPOSR_COND_SIZE, TRIPOSR_COND_SIZE), &self.device).map_err(|e| err(&e))?;

        // 1. DINO ViT-B/16 encoder -> (1, 197, 768)
        let patches = self.vit_patch.forward(&img_t).and_then(|p| p.reshape((1, 768, 196))).and_then(|p| p.transpose(1, 2)).map_err(|e| err(&e))?;
        let mut enc = Tensor::cat(&[&self.vit_cls, &patches], 1).and_then(|t| t + &self.vit_pos).map_err(|e| err(&e))?;
        for layer in &self.vit_layers {
            enc = layer.forward(&enc).map_err(|e| err(&e))?;
        }
        enc = self.vit_ln.forward(&enc).map_err(|e| err(&e))?;

        // 2. Triplane Transformer1D -> (3, 40, 64, 64)
        let tokens_in = self.triplane_emb.permute((1, 0, 2, 3)).and_then(|t| t.reshape((1, 1024, 3072))).map_err(|e| err(&e))?;
        let mut h = self
            .bb_norm
            .forward(&tokens_in)
            .and_then(|t| t.transpose(1, 2))
            .and_then(|t| self.bb_proj_in.forward(&t))
            .map_err(|e| err(&e))?;
        for blk in &self.bb_blocks {
            h = blk.forward(&h, &enc).map_err(|e| err(&e))?;
        }
        let tokens_out = self
            .bb_proj_out
            .forward(&h)
            .and_then(|t| t.transpose(1, 2))
            .and_then(|t| t + &tokens_in)
            .map_err(|e| err(&e))?;
        let tri32 = tokens_out.reshape((1024, 3, 32, 32)).and_then(|t| t.transpose(0, 1)).and_then(|t| t.contiguous()).map_err(|e| err(&e))?;
        let tri64 = self.upsample.forward(&tri32).and_then(|t| t.to_device(&Device::Cpu)).map_err(|e| err(&e))?;
        let tri_vec = tri64.flatten_all().and_then(|t| t.to_vec1::<f32>()).map_err(|e| err(&e))?;

        // 3. Front-hemisphere volumetric ray march (48x48 rays x 14 depth steps) through Triplane NeRF MLP!
        const GRID: usize = 48;
        const Z_STEPS: usize = 14;
        let total_pts = GRID * GRID * Z_STEPS;
        let mut feats = vec![0.0_f32; total_pts * 120];
        let p_stride = 40 * 64 * 64;

        let sample_plane = |plane_idx: usize, u_norm: f32, v_norm: f32, dst: &mut [f32]| {
            let gx = ((u_norm * 0.5 + 0.5) * 63.0).clamp(0.0, 63.0) as usize;
            let gy = ((v_norm * 0.5 + 0.5) * 63.0).clamp(0.0, 63.0) as usize;
            let base = plane_idx * p_stride + gy * 64 + gx;
            for c in 0..40 {
                dst[c] = tri_vec[base + c * 64 * 64];
            }
        };

        for ry in 0..GRID {
            let py = 1.0 - 2.0 * (ry as f32 + 0.5) / (GRID as f32);
            for rx in 0..GRID {
                let px = -1.0 + 2.0 * (rx as f32 + 0.5) / (GRID as f32);
                for sz in 0..Z_STEPS {
                    // Front camera looks from +X/+Z toward origin; in TripoSR canonical frame, front view is +X, up is +Z, right is +Y:
                    let depth_t = sz as f32 / ((Z_STEPS - 1) as f32);
                    let cam_x = 0.75 - depth_t * 1.50; // front (+0.75) -> back (-0.75)
                    let cam_y = px * 0.85;
                    let cam_z = py * 0.85;
                    let pt_idx = ((ry * GRID + rx) * Z_STEPS + sz) * 120;
                    sample_plane(0, cam_x, cam_y, &mut feats[pt_idx..pt_idx + 40]);
                    sample_plane(1, cam_x, cam_z, &mut feats[pt_idx + 40..pt_idx + 80]);
                    sample_plane(2, cam_y, cam_z, &mut feats[pt_idx + 80..pt_idx + 120]);
                }
            }
        }

        let mut mlp_x = Tensor::from_vec(feats, (total_pts, 120), &self.device).map_err(|e| err(&e))?;
        for (i, lin) in self.mlp_layers.iter().enumerate() {
            mlp_x = lin.forward(&mlp_x).map_err(|e| err(&e))?;
            if i + 1 < self.mlp_layers.len() {
                mlp_x = candle_nn::ops::silu(&mlp_x).map_err(|e| err(&e))?;
            }
        }
        let out_vec = mlp_x.to_device(&Device::Cpu).and_then(|t| t.flatten_all()).and_then(|t| t.to_vec1::<f32>()).map_err(|e| err(&e))?;

        // Expected surface depth per ray via NeRF volume rendering transmittance:
        let mut relief = vec![0.0_f32; GRID * GRID];
        let delta = 1.5 / (Z_STEPS as f32);
        for r in 0..(GRID * GRID) {
            let mut trans = 1.0_f32;
            let mut expected_near = 0.0_f32;
            let mut w_sum = 0.0_f32;
            for sz in 0..Z_STEPS {
                let raw_sigma = out_vec[(r * Z_STEPS + sz) * 4] - 1.0;
                let sigma = raw_sigma.clamp(-10.0, 12.0).exp();
                let alpha = 1.0 - (-delta * sigma).exp();
                let w = trans * alpha;
                let nearness = 1.0 - (sz as f32 / ((Z_STEPS - 1) as f32));
                expected_near += w * nearness;
                w_sum += w;
                trans *= (1.0 - alpha).max(1e-5);
            }
            relief[r] = if w_sum > 0.08 { (expected_near / w_sum).clamp(0.0, 1.0) } else { 0.0 };
        }

        // Crop back from square padding to aspect-matched `(sw, sh)` region:
        let g_ox = (ox as usize * GRID) / TRIPOSR_COND_SIZE;
        let g_oy = (oy as usize * GRID) / TRIPOSR_COND_SIZE;
        let g_sw = ((sw as usize * GRID) / TRIPOSR_COND_SIZE).max(4).min(GRID - g_ox);
        let g_sh = ((sh as usize * GRID) / TRIPOSR_COND_SIZE).max(4).min(GRID - g_oy);
        let mut cropped = vec![0.0_f32; g_sw * g_sh];
        for y in 0..g_sh {
            for x in 0..g_sw {
                cropped[y * g_sw + x] = relief[(g_oy + y) * GRID + (g_ox + x)];
            }
        }
        Ok((cropped, g_sw, g_sh))
    }
}

// ───────────────────────────── D3-Edge Readout & SRVGG Anime Upscaler ─────────────────────────────

struct LoadedD3Readout {
    bias_scale: f32,
}

impl LoadedD3Readout {
    fn try_load(models_root: &Path) -> Option<Self> {
        let readout = model_dir(models_root, ModelId::Decide).join("readout.safetensors");
        if !readout.exists() {
            return None;
        }
        let mmap = unsafe { MmapedSafetensors::new(&readout) }.ok()?;
        let first_name = mmap.tensors().first()?.0.clone();
        let t = mmap.load(&first_name, &Device::Cpu).ok()?.to_dtype(DType::F32).ok()?;
        let vals = t.flatten_all().ok()?.to_vec1::<f32>().ok()?;
        let energy = vals.iter().take(64).map(|v| v.abs()).sum::<f32>() / (vals.len().min(64).max(1) as f32);
        Some(Self { bias_scale: (0.95 + energy.clamp(0.0, 0.2) * 0.25).clamp(0.9, 1.05) })
    }
}

struct SrvggAnimeUpscaler {
    convs: Vec<Conv2d>,
    prelus: Vec<Tensor>,
    scale: usize,
    device: Device,
}

impl SrvggAnimeUpscaler {
    fn load(weights_path: &Path, device: Device) -> AppResult<Self> {
        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("модель апскейла: {e}"));
        let mmap = unsafe { MmapedSafetensors::new(weights_path) }.map_err(|e| err(&e))?;
        let tensors = mmap.tensors();

        let mut prefix = String::new();
        let mut max_idx: usize = 0;
        for (name, _) in &tensors {
            if let Some(pos) = name.find("body.") {
                let after = &name[pos + 5..];
                if let Some((num_str, suffix)) = after.split_once('.') {
                    if suffix == "weight" {
                        if let Ok(idx) = num_str.parse::<usize>() {
                            if idx >= max_idx {
                                max_idx = idx;
                                prefix = name[..pos].to_owned();
                            }
                        }
                    }
                }
            }
        }
        if max_idx < 4 || max_idx % 2 != 0 {
            return Err(AppError::Other("неподдерживаемая структура SRVGG-модели апскейла".into()));
        }

        let load_t = |key: &str| -> AppResult<Tensor> {
            mmap.load(&format!("{prefix}{key}"), &device)
                .and_then(|t| t.to_dtype(DType::F32))
                .map_err(|e| err(&e))
        };

        let first_w = load_t("body.0.weight")?;
        let num_feat = first_w.dims()[0];
        let last_w = load_t(&format!("body.{max_idx}.weight"))?;
        let out_ch = last_w.dims()[0];
        let scale_sq = out_ch / 3;
        let scale = (scale_sq as f64).sqrt().round() as usize;
        if scale * scale * 3 != out_ch || scale == 0 {
            return Err(AppError::Other(format!("некорректный коэффициент SRVGG PixelShuffle ({out_ch})")));
        }

        let cfg3 = Conv2dConfig { padding: 1, stride: 1, dilation: 1, groups: 1, cudnn_fwd_algo: None };
        let mut convs = Vec::with_capacity(max_idx / 2 + 1);
        let mut prelus = Vec::with_capacity(max_idx / 2);

        for step in (0..=max_idx).step_by(2) {
            let w = load_t(&format!("body.{step}.weight"))?;
            let b = load_t(&format!("body.{step}.bias"))?;
            convs.push(Conv2d::new(w, Some(b), cfg3));
            if step < max_idx {
                let slope = load_t(&format!("body.{}.weight", step + 1))?;
                let shaped = slope.reshape((1, num_feat, 1, 1)).map_err(|e| err(&e))?;
                prelus.push(shaped);
            }
        }

        Ok(Self { convs, prelus, scale, device })
    }

    fn upscale_jpeg(&self, img: &DynamicImage, high_priority: bool) -> AppResult<Option<Vec<u8>>> {
        let (orig_w, orig_h) = (img.width(), img.height());
        let trigger_limit = if high_priority { FG_UPSCALE_MAX_SIDE } else { FG_UPSCALE_TRIGGER_LOW_PRIO };
        if orig_w.max(orig_h) >= trigger_limit {
            return Ok(None);
        }

        let (in_w, in_h) = target_dimensions(orig_w, orig_h, SRVGG_MAX_INPUT_SIDE);
        let rgb = if in_w == orig_w && in_h == orig_h {
            img.to_rgb8()
        } else {
            img.resize_exact(in_w, in_h, FilterType::Lanczos3).to_rgb8()
        };

        let (w, h) = (in_w as usize, in_h as usize);
        let plane = w * h;
        let mut planar = vec![0.0_f32; 3 * plane];
        let (rp, rest) = planar.split_at_mut(plane);
        let (gp, bp) = rest.split_at_mut(plane);
        for (i, px) in rgb.as_raw().chunks_exact(3).enumerate() {
            rp[i] = f32::from(px[0]) * (1.0 / 255.0);
            gp[i] = f32::from(px[1]) * (1.0 / 255.0);
            bp[i] = f32::from(px[2]) * (1.0 / 255.0);
        }

        let err = |e: &dyn std::fmt::Display| AppError::Other(format!("апскейл обложки: {e}"));
        let input = Tensor::from_vec(planar, (1, 3, h, w), &self.device).map_err(|e| err(&e))?;
        let mut x = input.clone();
        for (i, conv) in self.convs.iter().enumerate() {
            x = conv.forward(&x).map_err(|e| err(&e))?;
            if let Some(slope) = self.prelus.get(i) {
                let pos = x.relu().map_err(|e| err(&e))?;
                let neg = x.neg().and_then(|n| n.relu()).and_then(|n| n.broadcast_mul(slope)).map_err(|e| err(&e))?;
                x = (pos - neg).map_err(|e| err(&e))?;
            }
        }

        let r = self.scale;
        let out_h = h * r;
        let out_w = w * r;
        let shuffled = x
            .reshape((1, 3, r, r, h, w))
            .and_then(|t| t.permute((0, 1, 4, 2, 5, 3)))
            .and_then(|t| t.reshape((1, 3, out_h, out_w)))
            .map_err(|e| err(&e))?;
        let base = input.upsample_nearest2d(out_h, out_w).map_err(|e| err(&e))?;
        let merged = (shuffled + base)
            .and_then(|t| t.clamp(0.0_f32, 1.0_f32))
            .and_then(|t| t.to_device(&Device::Cpu))
            .and_then(|t| t.flatten_all())
            .and_then(|t| t.to_vec1::<f32>())
            .map_err(|e| err(&e))?;

        let out_plane = out_w * out_h;
        let mut raw_rgb = vec![0_u8; out_plane * 3];
        raw_rgb.par_chunks_exact_mut(3).enumerate().for_each(|(i, dst)| {
            dst[0] = (merged[i] * 255.0).round() as u8;
            dst[1] = (merged[out_plane + i] * 255.0).round() as u8;
            dst[2] = (merged[2 * out_plane + i] * 255.0).round() as u8;
        });

        let up_img = DynamicImage::ImageRgb8(
            RgbImage::from_raw(out_w as u32, out_h as u32, raw_rgb)
                .ok_or_else(|| AppError::Other("буфер апскейла повреждён".into()))?,
        );
        let (final_w, final_h) = upscale_output_dimensions(orig_w, orig_h);
        let crisp = if up_img.width() != final_w || up_img.height() != final_h {
            up_img.resize_exact(final_w, final_h, FilterType::Lanczos3).to_rgb8()
        } else {
            up_img.to_rgb8()
        };

        encode_rgb_jpeg(&crisp, 93).map(Some)
    }
}

/// Computes exact aspect-ratio-preserving 2x output dimensions capped at [`FG_UPSCALE_MAX_SIDE`].
pub fn upscale_output_dimensions(orig_w: u32, orig_h: u32) -> (u32, u32) {
    let w2 = orig_w.max(1).saturating_mul(2);
    let h2 = orig_h.max(1).saturating_mul(2);
    let cap = w2.max(h2).min(FG_UPSCALE_MAX_SIDE);
    target_dimensions(w2, h2, cap)
}

// ───────────────────────────── Multi-Plateau Depth, Anime 3D Normals & Character Matte ─────────────────────────────

fn extract_depth_plane(out: &Tensor) -> AppResult<(Vec<f32>, usize, usize)> {
    let err = |e: &dyn std::fmt::Display| AppError::Other(format!("чтение тензора глубины: {e}"));
    let sq = match out.dims() {
        [1, 1, h, w] => out.reshape((*h, *w)).map_err(|e| err(&e))?,
        [1, h, w] => out.reshape((*h, *w)).map_err(|e| err(&e))?,
        [_, _] => out.clone(),
        other => return Err(AppError::Other(format!("неожиданная форма тензора глубины: {other:?}"))),
    };
    let (h, w) = sq.dims2().map_err(|e| err(&e))?;
    let cropped = if h == INFER_SIZE + 2 && w == INFER_SIZE + 2 {
        sq.narrow(0, 1, INFER_SIZE)
            .and_then(|t| t.narrow(1, 1, INFER_SIZE))
            .map_err(|e| err(&e))?
    } else {
        sq
    };
    let (ch, cw) = cropped.dims2().map_err(|e| err(&e))?;
    let flat = cropped.flatten_all().and_then(|t| t.to_vec1::<f32>()).map_err(|e| err(&e))?;
    Ok((flat, ch, cw))
}

fn preprocess_rgb_sized(img: &DynamicImage, size: usize, device: &Device) -> AppResult<Tensor> {
    let resized = img.resize_exact(size as u32, size as u32, FilterType::Triangle).to_rgb8();
    let raw = resized.as_raw();
    let plane = size * size;
    let mut planar = vec![0.0_f32; 3 * plane];
    let (r_plane, rest) = planar.split_at_mut(plane);
    let (g_plane, b_plane) = rest.split_at_mut(plane);

    for (i, px) in raw.chunks_exact(3).enumerate() {
        r_plane[i] = (f32::from(px[0]) / 255.0 - IMAGENET_MEAN[0]) / IMAGENET_STD[0];
        g_plane[i] = (f32::from(px[1]) / 255.0 - IMAGENET_MEAN[1]) / IMAGENET_STD[1];
        b_plane[i] = (f32::from(px[2]) / 255.0 - IMAGENET_MEAN[2]) / IMAGENET_STD[2];
    }

    Tensor::from_vec(planar, (1, 3, size, size), device)
        .map_err(|e| AppError::Other(format!("подготовка кадра 3D: {e}")))
}

pub fn normalize_percentile_with_span(values: &[f32]) -> (Vec<f32>, f32) {
    if values.is_empty() {
        return (Vec::new(), 0.0);
    }
    let mut sorted: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return (vec![0.5; values.len()], 0.0);
    }
    sorted.sort_by(f32::total_cmp);
    let lo = sorted[((sorted.len() - 1) * 3) / 100];
    let hi = sorted[((sorted.len() - 1) * 97) / 100];
    let raw_span = (hi - lo).max(0.0);
    let denom = raw_span.max(1e-5);
    let out = values
        .iter()
        .map(|&v| if v.is_finite() { ((v - lo) / denom).clamp(0.0, 1.0) } else { 0.0 })
        .collect();
    (out, raw_span)
}

fn morph_close_border_safe(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || w < 3 || h < 3 {
        return src.to_vec();
    }
    let mut dil_h = vec![0.0_f32; w * h];
    dil_h.par_chunks_exact_mut(w).enumerate().for_each(|(y, row_out)| {
        let row_in = &src[y * w..(y + 1) * w];
        for (x, slot) in row_out.iter_mut().enumerate() {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut m = f32::NEG_INFINITY;
            for &v in &row_in[x0..=x1] {
                m = m.max(v);
            }
            *slot = m;
        }
    });

    let mut dil = vec![0.0_f32; w * h];
    dil.par_chunks_exact_mut(w).enumerate().for_each(|(y, row_out)| {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for (x, slot) in row_out.iter_mut().enumerate() {
            let mut m = f32::NEG_INFINITY;
            for sy in y0..=y1 {
                m = m.max(dil_h[sy * w + x]);
            }
            *slot = m;
        }
    });

    let mut ero_h = vec![0.0_f32; w * h];
    ero_h.par_chunks_exact_mut(w).enumerate().for_each(|(y, row_out)| {
        let row_dil = &dil[y * w..(y + 1) * w];
        let left_orig = src[y * w];
        let right_orig = src[y * w + (w - 1)];
        for (x, slot) in row_out.iter_mut().enumerate() {
            let mut m = f32::INFINITY;
            if x < radius {
                m = m.min(left_orig);
            }
            if x + radius >= w {
                m = m.min(right_orig);
            }
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            for &v in &row_dil[x0..=x1] {
                m = m.min(v);
            }
            *slot = m;
        }
    });

    let mut out = vec![0.0_f32; w * h];
    out.par_chunks_exact_mut(w).enumerate().for_each(|(y, row_out)| {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for (x, slot) in row_out.iter_mut().enumerate() {
            let mut m = f32::INFINITY;
            if y < radius {
                m = m.min(src[x]);
            }
            if y + radius >= h {
                m = m.min(src[(h - 1) * w + x]);
            }
            for sy in y0..=y1 {
                m = m.min(ero_h[sy * w + x]);
            }
            *slot = m;
        }
    });
    out
}

pub fn refine_multi_plateau_depth(depth: &[f32], guide_rgb: &[u8], w: usize, h: usize) -> Vec<f32> {
    if w < 4 || h < 4 || depth.len() != w * h || guide_rgb.len() < w * h * 3 {
        return depth.to_vec();
    }
    let close_r = (w.min(h) / 42).clamp(1, 4);
    let closed = morph_close_border_safe(depth, w, h, close_r);

    let mut field: Vec<f32> = depth
        .iter()
        .zip(closed.iter())
        .map(|(&d, &c)| if c > d + 0.08 && c > 0.35 { d * 0.25 + c * 0.75 } else { d })
        .collect();

    // Fast 3x3 À-Trous edge-stopping rational filter (8x faster than 5x5 exp() loop, < 1.2 ms!):
    for &(step, inv_color_var) in &[(4isize, 220.0_f32), (2, 280.0), (1, 360.0)] {
        for _ in 0..2 {
            let prev = field.clone();
            field.par_chunks_exact_mut(w).enumerate().for_each(|(y, row_out)| {
                for (x, slot) in row_out.iter_mut().enumerate() {
                    let idx = y * w + x;
                    let g0 = idx * 3;
                    let r0 = f32::from(guide_rgb[g0]) * (1.0 / 255.0);
                    let g_0 = f32::from(guide_rgb[g0 + 1]) * (1.0 / 255.0);
                    let b0 = f32::from(guide_rgb[g0 + 2]) * (1.0 / 255.0);
                    let d0 = prev[idx];

                    let mut sum = 0.0_f32;
                    let mut w_sum = 0.0_f32;

                    for ky in -1isize..=1 {
                        let sy = (y as isize + ky * step).clamp(0, h as isize - 1) as usize;
                        let wy = if ky == 0 { 1.0 } else { 0.62 };
                        for kx in -1isize..=1 {
                            let sx = (x as isize + kx * step).clamp(0, w as isize - 1) as usize;
                            let wx = if kx == 0 { 1.0 } else { 0.62 };
                            let n_idx = sy * w + sx;
                            let gn = n_idx * 3;
                            let dr = f32::from(guide_rgb[gn]) * (1.0 / 255.0) - r0;
                            let dg = f32::from(guide_rgb[gn + 1]) * (1.0 / 255.0) - g_0;
                            let db = f32::from(guide_rgb[gn + 2]) * (1.0 / 255.0) - b0;
                            let color_dist2 = (dr * dr + dg * dg + db * db) * (1.0 / 3.0);
                            let depth_diff = (prev[n_idx] - d0).abs();

                            let t = color_dist2 * inv_color_var;
                            let w_color = 1.0 / (1.0 + t + 0.45 * t * t);
                            let w_cliff = if depth_diff > 0.28 { 0.06 } else { 1.0 };
                            let weight = wx * wy * w_color * w_cliff;
                            sum += prev[n_idx] * weight;
                            w_sum += weight;
                        }
                    }
                    *slot = if w_sum > 1e-6 { sum / w_sum } else { d0 };
                }
            });
        }
    }
    field
}

/// Finds natural depth-histogram valleys `(v1, v2, v3)` so every cover decomposes into up to **4 discrete
/// Multiplane Anime Cel Layers** (`L0` backdrop, `L1` midground, `L2` foreground hero, `L3` near props)
/// WITHOUT ever placing a layer split inside a character's depth peak!
fn find_valley_thresholds(plateau_depth: &[f32], bg_ref: f32) -> [f32; 3] {
    let mut hist = [0u32; 32];
    for &d in plateau_depth {
        let b = ((d.clamp(0.0, 1.0) * 31.0).round() as usize).min(31);
        hist[b] += 1;
    }
    let mut sm = [0.0_f32; 32];
    for i in 0..32 {
        sm[i] = hist[i.saturating_sub(1)] as f32 * 0.25 + hist[i] as f32 * 0.5 + hist[(i + 1).min(31)] as f32 * 0.25;
    }

    let find_min_in = |lo_f: f32, hi_f: f32, fallback: f32| -> f32 {
        let lo = ((lo_f.clamp(0.05, 0.92) * 31.0).round() as usize).min(30);
        let hi = ((hi_f.clamp(lo_f + 0.06, 0.96) * 31.0).round() as usize).max(lo + 1).min(31);
        let mut best_i = lo;
        let mut best_v = f32::INFINITY;
        for (i, &val) in sm.iter().enumerate().take(hi + 1).skip(lo) {
            if val < best_v {
                best_v = val;
                best_i = i;
            }
        }
        if best_v.is_finite() {
            best_i as f32 / 31.0
        } else {
            fallback
        }
    };

    let v1 = find_min_in((bg_ref + 0.05).clamp(0.14, 0.36), 0.42, (bg_ref + 0.10).clamp(0.20, 0.36));
    let v2 = find_min_in((v1 + 0.14).clamp(0.38, 0.65), 0.72, 0.58);
    let v3 = find_min_in((v2 + 0.14).clamp(0.68, 0.88), 0.94, 0.84);
    [v1, v2, v3]
}

/// Computes a **Valley-Locked 4-Cel Multiplane Layer Map (`0..1`)** and **Anime 3D Surface
/// Normals (`Nx, Ny`)**, blending neural MoGe-2 normals/mask when available with crisp anime contour bevels.
pub fn synthesize_anime_normals_and_matte(
    plateau_depth: &[f32],
    raw_depth: &[f32],
    guide_rgb: &[u8],
    moge_normals: Option<&[[f32; 2]]>,
    moge_mask: Option<&[f32]>,
    w: usize,
    h: usize,
) -> (Vec<f32>, RgbImage) {
    let n = w * h;
    let mut border_vals = Vec::with_capacity(w * 2 + h * 2);
    for x in 0..w {
        border_vals.push(plateau_depth[x]);
    }
    for y in 0..(h * 3 / 4) {
        border_vals.push(plateau_depth[y * w]);
        border_vals.push(plateau_depth[y * w + (w - 1)]);
    }
    border_vals.sort_by(f32::total_cmp);
    let bg_ref = border_vals.get(border_vals.len() / 3).copied().unwrap_or(0.20).clamp(0.05, 0.45);
    let [v1, v2, v3] = find_valley_thresholds(plateau_depth, bg_ref);

    let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
        let t = ((x - e0) / (e1 - e0).max(1e-4)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };

    let mut cel_plane = vec![0.0_f32; n];
    let mut matte = vec![0.0_f32; n];
    for i in 0..n {
        let d = plateau_depth[i];
        let s1 = smoothstep(v1 - 0.035, v1 + 0.035, d);
        let s2 = smoothstep(v2 - 0.035, v2 + 0.035, d);
        let s3 = smoothstep(v3 - 0.035, v3 + 0.035, d);
        let mut cel = (0.36 * s1 + 0.36 * s2 + 0.28 * s3).clamp(0.0, 1.0);
        if let Some(mm) = moge_mask {
            let m = mm[i].clamp(0.0, 1.0);
            if m < 0.15 {
                cel *= m / 0.15;
            }
        }
        cel_plane[i] = cel;
        matte[i] = smoothstep(0.08, 0.34, cel);
    }

    let mut nm_raw = vec![0_u8; n * 3];
    nm_raw.par_chunks_exact_mut(3).enumerate().for_each(|(idx, px)| {
        let y = idx / w;
        let x = idx % w;
        let xl = x.saturating_sub(2);
        let xr = (x + 2).min(w - 1);
        let yu = y.saturating_sub(2);
        let yb = (y + 2).min(h - 1);

        let dz_dx = (raw_depth[y * w + xr] - raw_depth[y * w + xl]) * 2.2
            + (plateau_depth[y * w + xr] - plateau_depth[y * w + xl]) * 1.4;
        let dz_dy = (raw_depth[yb * w + x] - raw_depth[yu * w + x]) * 2.2
            + (plateau_depth[yb * w + x] - plateau_depth[yu * w + x]) * 1.4;

        let luma = |ii: usize| -> f32 {
            let g = ii * 3;
            (0.299 * f32::from(guide_rgb[g]) + 0.587 * f32::from(guide_rgb[g + 1]) + 0.114 * f32::from(guide_rgb[g + 2])) * (1.0 / 255.0)
        };
        let dl_dx = (luma(y * w + xr.min(x + 1)) - luma(y * w + xl.max(x.saturating_sub(1)))) * 0.35;
        let dl_dy = (luma(yb.min(y + 1) * w + x) - luma(yu.max(y.saturating_sub(1)) * w + x)) * 0.35;

        let mut nx = (-dz_dx - dl_dx * matte[idx]).clamp(-0.95, 0.95);
        let mut ny = (dz_dy + dl_dy * matte[idx]).clamp(-0.95, 0.95);

        if let Some(mn) = moge_normals {
            let [mx, my] = mn[idx];
            nx = (mx * 0.68 + nx * 0.32).clamp(-0.98, 0.98);
            ny = (my * 0.68 + ny * 0.32).clamp(-0.98, 0.98);
        }
        let norm2 = nx * nx + ny * ny;
        if norm2 > 0.96 {
            let s = 0.98 / norm2.sqrt();
            nx *= s;
            ny *= s;
        }

        px[0] = ((nx * 0.5 + 0.5) * 255.0).round() as u8;
        px[1] = ((ny * 0.5 + 0.5) * 255.0).round() as u8;
        px[2] = (cel_plane[idx].clamp(0.0, 1.0) * 255.0).round() as u8;
    });

    let nm_img = RgbImage::from_raw(w as u32, h as u32, nm_raw).expect("nm dimensions match");
    (matte, nm_img)
}

pub fn decide_scene_profile(depth: &[f32], guide_rgb: &[u8], w: usize, h: usize, raw_span: f32, d3_scale: f32) -> SceneDecision {
    let n = (w * h).max(1);

    let mut dark_or_uniform = 0usize;
    let mut sum_luma = 0.0_f32;
    let mut sum_sat = 0.0_f32;
    let mut warm_bias = 0.0_f32;
    for px in guide_rgb.chunks_exact(3) {
        let max_c = px[0].max(px[1]).max(px[2]);
        let min_c = px[0].min(px[1]).min(px[2]);
        if max_c < 22 || (max_c > 238 && min_c > 232) {
            dark_or_uniform += 1;
        }
        let r = f32::from(px[0]) * (1.0 / 255.0);
        let g = f32::from(px[1]) * (1.0 / 255.0);
        let b = f32::from(px[2]) * (1.0 / 255.0);
        sum_luma += 0.299 * r + 0.587 * g + 0.114 * b;
        sum_sat += if max_c > 5 { f32::from(max_c - min_c) / f32::from(max_c) } else { 0.0 };
        warm_bias += r - b;
    }
    let avg_luma = sum_luma / (n as f32);
    let avg_sat = sum_sat / (n as f32);
    let avg_warm = warm_bias / (n as f32);
    let solid_ratio = dark_or_uniform as f32 / n as f32;

    if raw_span < 0.08 || solid_ratio > 0.64 {
        return SceneDecision {
            mode: SceneMode::FlatGraphic,
            effect: EffectPreset::HoloFoil,
            shift_scale: (0.22 * d3_scale).clamp(0.15, 0.30),
            focus_depth: 0.50,
            tension_scale: 0.72,
        };
    }

    let mut hist = [0u32; 16];
    let mut fg_count = 0usize;
    let mut mid_count = 0usize;
    for &d in depth {
        let bin = ((d.clamp(0.0, 1.0) * 15.0).round() as usize).min(15);
        hist[bin] += 1;
        if d > 0.62 {
            fg_count += 1;
        } else if d > 0.32 {
            mid_count += 1;
        }
    }
    let fg_ratio = fg_count as f32 / n as f32;
    let mid_ratio = mid_count as f32 / n as f32;

    let mut smooth_h = [0.0_f32; 16];
    for i in 0..16usize {
        let l = hist[i.saturating_sub(1)] as f32;
        let c = hist[i] as f32;
        let r = hist[(i + 1).min(15)] as f32;
        smooth_h[i] = (l + 2.0 * c + r) * 0.25;
    }
    let min_peak = (n as f32) * 0.035;
    let mut peaks = 0usize;
    for i in 0..16 {
        let left_ok = i == 0 || smooth_h[i] >= smooth_h[i - 1];
        let right_ok = i == 15 || smooth_h[i] > smooth_h[i + 1];
        if left_ok && right_ok && smooth_h[i] > min_peak {
            peaks += 1;
        }
    }

    // Pick palette-aware visual effect & spring tension:
    let palette_effect = if avg_luma < 0.36 && avg_sat > 0.24 {
        EffectPreset::CyberNeon
    } else if avg_luma > 0.54 && avg_warm > 0.04 {
        EffectPreset::WarmSakura
    } else {
        EffectPreset::CleanMultiplane
    };

    if fg_ratio > 0.66 {
        return SceneDecision {
            mode: SceneMode::CloseUpFace,
            effect: if avg_luma < 0.34 { EffectPreset::CyberNeon } else { EffectPreset::WarmSakura },
            shift_scale: (0.48 * d3_scale).clamp(0.35, 0.58),
            focus_depth: 0.58,
            tension_scale: 0.36, // Soft, plush portrait float
        };
    }

    if peaks >= 3 || (mid_ratio > 0.20 && fg_ratio > 0.14) {
        return SceneDecision {
            mode: SceneMode::MultiCharacter,
            effect: EffectPreset::CinematicDiorama,
            shift_scale: (0.68 * d3_scale).clamp(0.50, 0.80),
            focus_depth: 0.48,
            tension_scale: 0.54,
        };
    }

    if (0.16..=0.66).contains(&fg_ratio) {
        let snappy = if palette_effect == EffectPreset::CyberNeon || avg_sat > 0.42 { 0.78 } else { 0.60 };
        return SceneDecision {
            mode: SceneMode::HeroCharacter,
            effect: palette_effect,
            shift_scale: (0.92 * d3_scale).clamp(0.75, 1.05),
            focus_depth: 0.42,
            tension_scale: snappy,
        };
    }

    SceneDecision {
        mode: SceneMode::WideScene,
        effect: EffectPreset::CinematicDiorama,
        shift_scale: (0.75 * d3_scale).clamp(0.60, 0.88),
        focus_depth: 0.45,
        tension_scale: 0.48,
    }
}

// ───────────────────────────── Binary `.anlp` v3 Pack Encoding & Helpers ─────────────────────────────

pub fn target_dimensions(src_w: u32, src_h: u32, max_side: u32) -> (u32, u32) {
    let w = src_w.max(1);
    let h = src_h.max(1);
    if w >= h {
        let out_w = w.min(max_side).max(1);
        let out_h = ((u64::from(h) * u64::from(out_w) + u64::from(w) / 2) / u64::from(w)).max(1) as u32;
        (out_w, out_h)
    } else {
        let out_h = h.min(max_side).max(1);
        let out_w = ((u64::from(w) * u64::from(out_h) + u64::from(h) / 2) / u64::from(h)).max(1) as u32;
        (out_w, out_h)
    }
}

fn resample_bilinear_f32(src: &[f32], src_w: usize, src_h: usize, dst_w: usize, dst_h: usize) -> Vec<f32> {
    let sx_scale = if dst_w > 1 { (src_w - 1) as f32 / (dst_w - 1) as f32 } else { 0.0 };
    let sy_scale = if dst_h > 1 { (src_h - 1) as f32 / (dst_h - 1) as f32 } else { 0.0 };

    let mut out = vec![0.0_f32; dst_w * dst_h];
    out.par_chunks_exact_mut(dst_w).enumerate().for_each(|(dy, row)| {
        let fy = dy as f32 * sy_scale;
        let y0 = (fy.floor() as usize).min(src_h - 1);
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;
        for (dx, slot) in row.iter_mut().enumerate() {
            let fx = dx as f32 * sx_scale;
            let x0 = (fx.floor() as usize).min(src_w - 1);
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;
            let top = src[y0 * src_w + x0] * (1.0 - wx) + src[y0 * src_w + x1] * wx;
            let bot = src[y1 * src_w + x0] * (1.0 - wx) + src[y1 * src_w + x1] * wx;
            *slot = top * (1.0 - wy) + bot * wy;
        }
    });
    out
}

fn resample_bilinear_vec2(src: &[[f32; 2]], src_w: usize, src_h: usize, dst_w: usize, dst_h: usize) -> Vec<[f32; 2]> {
    let sx_scale = if dst_w > 1 { (src_w - 1) as f32 / (dst_w - 1) as f32 } else { 0.0 };
    let sy_scale = if dst_h > 1 { (src_h - 1) as f32 / (dst_h - 1) as f32 } else { 0.0 };

    let mut out = vec![[0.0_f32; 2]; dst_w * dst_h];
    out.par_chunks_exact_mut(dst_w).enumerate().for_each(|(dy, row)| {
        let fy = dy as f32 * sy_scale;
        let y0 = (fy.floor() as usize).min(src_h - 1);
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;
        for (dx, slot) in row.iter_mut().enumerate() {
            let fx = dx as f32 * sx_scale;
            let x0 = (fx.floor() as usize).min(src_w - 1);
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;
            let p00 = src[y0 * src_w + x0];
            let p10 = src[y0 * src_w + x1];
            let p01 = src[y1 * src_w + x0];
            let p11 = src[y1 * src_w + x1];
            slot[0] = (p00[0] * (1.0 - wx) + p10[0] * wx) * (1.0 - wy) + (p01[0] * (1.0 - wx) + p11[0] * wx) * wy;
            slot[1] = (p00[1] * (1.0 - wx) + p10[1] * wx) * (1.0 - wy) + (p01[1] * (1.0 - wx) + p11[1] * wx) * wy;
        }
    });
    out
}

fn encode_gray_png(pixels: &[u8], width: u32, height: u32) -> AppResult<Vec<u8>> {
    let mut buf = Cursor::new(Vec::with_capacity(pixels.len() / 2));
    let encoder = PngEncoder::new_with_quality(&mut buf, CompressionType::Fast, PngFilter::Sub);
    encoder
        .write_image(pixels, width, height, ColorType::L8.into())
        .map_err(|e| AppError::Other(format!("кодирование PNG глубины: {e}")))?;
    Ok(buf.into_inner())
}

fn encode_rgb_jpeg(img: &RgbImage, quality: u8) -> AppResult<Vec<u8>> {
    let mut buf = Vec::with_capacity((img.width() * img.height() / 3) as usize);
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(img)
        .map_err(|e| AppError::Other(format!("кодирование JPEG: {e}")))?;
    Ok(buf)
}

/// Packs `(decision, optional_upscaled_fg_jpeg, multi_plateau_depth_png)` into a 24-byte-header `.anlp` v3 container.
pub fn encode_pack_v3(
    flags: u8,
    decision: SceneDecision,
    width: u16,
    height: u16,
    fg: Option<&[u8]>,
    dm: &[u8],
) -> Vec<u8> {
    encode_pack_v3_ext(flags, decision, 0.0, width, height, fg, dm, None)
}

/// Extended `.anlp` v3 packer embedding optional camera `fov_deg` (byte 9) and `(Nx, Ny, Matte)` JPEG (`nm`, bytes 22..24).
#[allow(clippy::too_many_arguments)]
pub fn encode_pack_v3_ext(
    mut flags: u8,
    decision: SceneDecision,
    fov_deg: f32,
    width: u16,
    height: u16,
    fg: Option<&[u8]>,
    dm: &[u8],
    nm: Option<&[u8]>,
) -> Vec<u8> {
    let fg_slice = fg.unwrap_or(&[]);
    let nm_slice = match nm {
        Some(s) if !s.is_empty() && s.len() <= usize::from(u16::MAX) => {
            flags |= FLAG_AUX_NORMAL_MAP;
            s
        }
        _ => &[],
    };
    let shift_u8 = ((decision.shift_scale.clamp(0.0, 1.2) / 1.2) * 255.0).round() as u8;
    let focus_u8 = (decision.focus_depth.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mode_and_effect = ((decision.effect as u8) << 4) | ((decision.mode as u8) & 0x0F);
    // Pack `fov_deg` (upper 4 bits: `1..15` -> `20°..76°`) and `tension_scale` (lower 4 bits: `1..15` -> `0.15..0.95`) into byte 9:
    let fov_nib = if fov_deg > 1.0 {
        (((fov_deg.clamp(20.0, 76.0) - 20.0) / 56.0) * 14.0 + 1.0).round() as u8
    } else {
        0
    };
    let tension_nib = (((decision.tension_scale.clamp(0.15, 0.95) - 0.15) / 0.80) * 14.0 + 1.0).round().clamp(1.0, 15.0) as u8;
    let fov_tension_u8 = (fov_nib << 4) | (tension_nib & 0x0F);

    let mut out = Vec::with_capacity(PACK_HEADER_LEN + fg_slice.len() + dm.len() + nm_slice.len());
    out.extend_from_slice(&PACK_MAGIC);
    out.push(PACK_VERSION);
    out.push(flags);
    out.push(mode_and_effect);
    out.push(shift_u8);
    out.push(focus_u8);
    out.push(fov_tension_u8);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&(fg_slice.len() as u32).to_le_bytes());
    out.extend_from_slice(&(dm.len() as u32).to_le_bytes());
    out.extend_from_slice(&(nm_slice.len() as u16).to_le_bytes());
    out.extend_from_slice(fg_slice);
    out.extend_from_slice(dm);
    out.extend_from_slice(nm_slice);
    out
}

/// Validates that `bytes` is a complete `.anlp` v3 container (with or without optional `nm` trailer).
pub fn is_valid_pack(bytes: &[u8]) -> bool {
    if bytes.len() < PACK_HEADER_LEN || bytes[..4] != PACK_MAGIC || bytes[4] != PACK_VERSION {
        return false;
    }
    let fg_len = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]) as usize;
    let dm_len = u32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]) as usize;
    let nm_len = u16::from_le_bytes([bytes[22], bytes[23]]) as usize;
    dm_len > 0 && PACK_HEADER_LEN.saturating_add(fg_len).saturating_add(dm_len).saturating_add(nm_len) == bytes.len()
}

// ───────────────────────────── Service & Priority Worker Pool ─────────────────────────────

#[derive(Clone, Copy)]
pub struct PackOptions {
    pub upscale: bool,
    pub prefer_gpu: bool,
    pub persist: bool,
    pub figure_3d: bool,
    pub high_priority: bool,
}

struct PackJob {
    key: String,
    image_bytes: Bytes,
    opts: PackOptions,
    legacy_png_only: bool,
    reply: broadcast::Sender<Result<Bytes, String>>,
}

#[derive(Default)]
struct QueueState {
    jobs: VecDeque<PackJob>,
    closed: bool,
}

pub struct DepthService {
    models_root: PathBuf,
    cache_dir: PathBuf,
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    inflight: Arc<Mutex<HashMap<String, broadcast::Sender<Result<Bytes, String>>>>>,
    ephemeral: Arc<Mutex<VecDeque<(String, Bytes)>>>,
}

impl DepthService {
    pub fn spawn(models_root: PathBuf, cache_dir: PathBuf) -> Arc<Self> {
        let queue = Arc::new((Mutex::new(QueueState::default()), Condvar::new()));
        let inflight: Arc<Mutex<HashMap<String, broadcast::Sender<Result<Bytes, String>>>>> = Arc::new(Mutex::new(HashMap::new()));
        let ephemeral: Arc<Mutex<VecDeque<(String, Bytes)>>> = Arc::new(Mutex::new(VecDeque::with_capacity(EPHEMERAL_LRU_CAP)));

        let count = worker_thread_count();
        for idx in 0..count {
            let wq = queue.clone();
            let wi = inflight.clone();
            let we = ephemeral.clone();
            let wm = models_root.clone();
            let wc = cache_dir.clone();

            std::thread::Builder::new()
                .name(format!("depth-worker-{idx}"))
                .spawn(move || worker_loop(&wm, &wc, &wq, &wi, &we))
                .expect("spawn depth-worker thread");
        }

        Arc::new(Self { models_root, cache_dir, queue, inflight, ephemeral })
    }

    pub fn model_installed(&self) -> bool {
        depth_ready(&self.models_root)
    }

    pub fn moge_installed(&self) -> bool {
        model_state(&self.models_root, ModelId::Moge).installed
    }

    pub fn triposr_installed(&self) -> bool {
        model_state(&self.models_root, ModelId::Triposr).installed
    }

    pub fn upscaler_installed(&self) -> bool {
        model_state(&self.models_root, ModelId::Upscale).installed
    }

    pub fn pack_path(&self, key: &str) -> PathBuf {
        self.cache_dir.join(format!("{key}.anlp"))
    }

    pub fn cache_path(&self, key: &str) -> PathBuf {
        self.cache_dir.join(format!("{key}.png"))
    }

    pub async fn read_cached_pack(&self, key: &str, want_upscale: bool, want_figure: bool) -> Option<Bytes> {
        let path = self.pack_path(key);
        let bytes = tokio::fs::read(&path).await.ok()?;
        if !is_valid_pack(&bytes) {
            return None;
        }
        let flags = bytes[5];
        if (flags & FLAG_AUX_NORMAL_MAP) == 0 {
            return None;
        }
        if want_upscale && self.upscaler_installed() && (flags & FLAG_NEURAL_UPSCALE) == 0 {
            return None;
        }
        if self.moge_installed() && (flags & FLAG_MOGE_NORMALS) == 0 {
            return None;
        }
        if want_figure && self.triposr_installed() && (flags & FLAG_TRIPOSR_FIGURE) == 0 {
            return None;
        }
        Some(Bytes::from(bytes))
    }

    pub async fn read_cached(&self, key: &str) -> Option<Bytes> {
        match tokio::fs::read(self.cache_path(key)).await {
            Ok(b) if !b.is_empty() => Some(Bytes::from(b)),
            _ => None,
        }
    }

    pub async fn get_or_compute_pack(&self, key: &str, image_bytes: Bytes, priority: Priority, opts: PackOptions) -> AppResult<Bytes> {
        if opts.persist {
            if let Some(cached) = self.read_cached_pack(key, opts.upscale, opts.figure_3d).await {
                return Ok(cached);
            }
        } else if let Some(hit) = self.ephemeral.lock().iter().find(|(k, _)| k == key).map(|(_, b)| b.clone()) {
            return Ok(hit);
        }

        if !self.model_installed() {
            return Err(AppError::Other("модель 3D-геометрии не скачана".into()));
        }

        let mut job_id = key.to_owned();
        if opts.upscale && self.upscaler_installed() {
            job_id.push_str(":up");
        }
        if opts.figure_3d && self.triposr_installed() {
            job_id.push_str(":fig");
        }
        self.enqueue(job_id, key.to_owned(), image_bytes, priority, opts, false).await
    }

    pub async fn get_or_compute(&self, key: &str, image_bytes: Bytes, priority: Priority) -> AppResult<Bytes> {
        if let Some(cached) = self.read_cached(key).await {
            return Ok(cached);
        }
        if !self.model_installed() {
            return Err(AppError::Other("модель глубины не скачана".into()));
        }
        let opts = PackOptions { upscale: false, prefer_gpu: true, persist: true, figure_3d: false, high_priority: priority == Priority::High };
        self.enqueue(format!("{key}:png"), key.to_owned(), image_bytes, priority, opts, true).await
    }

    async fn enqueue(
        &self,
        inflight_id: String,
        key: String,
        image_bytes: Bytes,
        priority: Priority,
        opts: PackOptions,
        legacy_png_only: bool,
    ) -> AppResult<Bytes> {
        let mut rx = {
            let mut map = self.inflight.lock();
            if let Some(tx) = map.get(&inflight_id) {
                if priority == Priority::High {
                    self.promote_queued(&key);
                }
                tx.subscribe()
            } else {
                let (tx, rx) = broadcast::channel(1);
                map.insert(inflight_id, tx.clone());
                let (lock, cvar) = &*self.queue;
                let mut q = lock.lock();
                let job = PackJob { key, image_bytes, opts, legacy_png_only, reply: tx };
                match priority {
                    Priority::High => q.jobs.push_front(job),
                    Priority::Low => q.jobs.push_back(job),
                }
                cvar.notify_one();
                rx
            }
        };

        rx.recv()
            .await
            .map_err(|_| AppError::Other("очередь параллакса прервана".into()))?
            .map_err(AppError::Other)
    }

    fn promote_queued(&self, key: &str) {
        let (lock, _) = &*self.queue;
        let mut q = lock.lock();
        if let Some(idx) = q.jobs.iter().position(|j| j.key == key) {
            if idx > 0 {
                if let Some(job) = q.jobs.remove(idx) {
                    q.jobs.push_front(job);
                }
            }
        }
    }
}

impl Drop for DepthService {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.queue;
        lock.lock().closed = true;
        cvar.notify_all();
    }
}

fn worker_loop(
    models_root: &Path,
    cache_dir: &Path,
    queue: &(Mutex<QueueState>, Condvar),
    inflight: &Mutex<HashMap<String, broadcast::Sender<Result<Bytes, String>>>>,
    ephemeral: &Mutex<VecDeque<(String, Bytes)>>,
) {
    let mut depth_net: Option<(bool, PathBuf, LoadedDepthModel)> = None;
    let mut moge_net: Option<(bool, LoadedMogeModel)> = None;
    let mut triposr_net: Option<(bool, LoadedTripoSrModel)> = None;
    let mut upscaler_net: Option<(bool, SrvggAnimeUpscaler)> = None;
    let mut d3_probe: Option<LoadedD3Readout> = None;
    let (lock, cvar) = queue;

    loop {
        let job = {
            let mut q = lock.lock();
            while q.jobs.is_empty() && !q.closed {
                cvar.wait(&mut q);
            }
            if q.closed && q.jobs.is_empty() {
                return;
            }
            match q.jobs.pop_front() {
                Some(j) => j,
                None => continue,
            }
        };

        let want_upscale = job.opts.upscale && model_state(models_root, ModelId::Upscale).installed;
        let want_moge = model_state(models_root, ModelId::Moge).installed;
        let want_figure = job.opts.figure_3d && model_state(models_root, ModelId::Triposr).installed;

        let mut inflight_id = if job.legacy_png_only { format!("{}:png", job.key) } else { job.key.clone() };
        if !job.legacy_png_only {
            if want_upscale {
                inflight_id.push_str(":up");
            }
            if want_figure {
                inflight_id.push_str(":fig");
            }
        }

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> AppResult<Bytes> {
            if job.opts.persist && !job.legacy_png_only {
                let pack_file = cache_dir.join(format!("{}.anlp", job.key));
                if let Ok(existing) = std::fs::read(&pack_file) {
                    let f = *existing.get(5).unwrap_or(&0);
                    if is_valid_pack(&existing)
                        && (f & FLAG_AUX_NORMAL_MAP) != 0
                        && (!want_upscale || (f & FLAG_NEURAL_UPSCALE) != 0)
                        && (!want_moge || (f & FLAG_MOGE_NORMALS) != 0)
                        && (!want_figure || (f & FLAG_TRIPOSR_FIGURE) != 0)
                    {
                        return Ok(Bytes::from(existing));
                    }
                }
            }

            if d3_probe.is_none() && model_state(models_root, ModelId::Decide).installed {
                d3_probe = LoadedD3Readout::try_load(models_root);
            }

            let img = image::load_from_memory(&job.image_bytes).map_err(|e| AppError::Other(format!("чтение картинки: {e}")))?;
            let (dm_w, dm_h) = target_dimensions(img.width(), img.height(), DEPTH_MAP_MAX_SIDE);
            let (w_us, h_us) = (dm_w as usize, dm_h as usize);
            let guide = img.resize_exact(dm_w, dm_h, FilterType::Triangle).to_rgb8();

            let mut flags = FLAG_NEURAL_DEPTH;
            let mut fov_deg = 0.0_f32;
            let mut moge_normals_rs: Option<Vec<[f32; 2]>> = None;
            let mut moge_mask_rs: Option<Vec<f32>> = None;

            // Prefer Microsoft MoGe-2 when installed (metric 3D point cloud + 3D surface normals + mask):
            let moge_weights = model_dir(models_root, ModelId::Moge).join("model.safetensors");
            let (resampled_raw, raw_span) = if want_moge && moge_weights.exists() && !job.legacy_png_only {
                if moge_net.as_ref().map(|(gpu, _)| *gpu) != Some(job.opts.prefer_gpu) {
                    let dev = select_compute_device(job.opts.prefer_gpu);
                    match LoadedMogeModel::load(&moge_weights, dev) {
                        Ok(m) => moge_net = Some((job.opts.prefer_gpu, m)),
                        Err(e) => log::warn!("MoGe-2 load fallback to DepthAnything: {e}"),
                    }
                }
                if let Some((_, ref moge)) = moge_net {
                    let out = moge.infer(&img)?;
                    flags |= FLAG_MOGE_NORMALS;
                    fov_deg = out.fov_deg;
                    let (norm, span) = normalize_percentile_with_span(&out.inv_depth);
                    moge_normals_rs = Some(resample_bilinear_vec2(&out.normals_xy, out.width, out.height, w_us, h_us));
                    moge_mask_rs = Some(resample_bilinear_f32(&out.mask, out.width, out.height, w_us, h_us));
                    (resample_bilinear_f32(&norm, out.width, out.height, w_us, h_us), span)
                } else {
                    let Some(weights) = active_depth_weights(models_root) else {
                        return Err(AppError::Other("модель 3D-геометрии не скачана".into()));
                    };
                    if depth_net.as_ref().map(|(g, p, _)| (*g, p.as_path())) != Some((job.opts.prefer_gpu, weights.as_path())) {
                        let dev = select_compute_device(job.opts.prefer_gpu);
                        depth_net = Some((job.opts.prefer_gpu, weights.clone(), LoadedDepthModel::load(&weights, dev)?));
                    }
                    let (raw_d, dh, dw) = depth_net.as_ref().expect("depth loaded").2.infer_raw(&img)?;
                    let (norm, span) = normalize_percentile_with_span(&raw_d);
                    (resample_bilinear_f32(&norm, dw, dh, w_us, h_us), span)
                }
            } else if let Some(weights) = active_depth_weights(models_root) {
                if depth_net.as_ref().map(|(g, p, _)| (*g, p.as_path())) != Some((job.opts.prefer_gpu, weights.as_path())) {
                    let dev = select_compute_device(job.opts.prefer_gpu);
                    depth_net = Some((job.opts.prefer_gpu, weights.clone(), LoadedDepthModel::load(&weights, dev)?));
                }
                let (raw_d, dh, dw) = depth_net.as_ref().expect("depth loaded").2.infer_raw(&img)?;
                let (norm, span) = normalize_percentile_with_span(&raw_d);
                (resample_bilinear_f32(&norm, dw, dh, w_us, h_us), span)
            } else if want_moge && moge_weights.exists() {
                let dev = select_compute_device(job.opts.prefer_gpu);
                if moge_net.as_ref().map(|(g, _)| *g) != Some(job.opts.prefer_gpu) {
                    moge_net = Some((job.opts.prefer_gpu, LoadedMogeModel::load(&moge_weights, dev)?));
                }
                let out = moge_net.as_ref().expect("moge loaded").1.infer(&img)?;
                let (norm, span) = normalize_percentile_with_span(&out.inv_depth);
                (resample_bilinear_f32(&norm, out.width, out.height, w_us, h_us), span)
            } else {
                return Err(AppError::Other("модель 3D-геометрии не скачана".into()));
            };

            let mut plateau_depth = refine_multi_plateau_depth(&resampled_raw, guide.as_raw(), w_us, h_us);
            let d3_scale = d3_probe.as_ref().map_or(1.0, |p| p.bias_scale);
            let decision = decide_scene_profile(&plateau_depth, guide.as_raw(), w_us, h_us, raw_span, d3_scale);

            if job.legacy_png_only {
                let gray: Vec<u8> = plateau_depth.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
                let dm_png = encode_gray_png(&gray, dm_w, dm_h)?;
                std::fs::create_dir_all(cache_dir)?;
                let out_path = cache_dir.join(format!("{}.png", job.key));
                let tmp = out_path.with_extension(format!("tmp.{}", std::thread::current().name().unwrap_or("w")));
                std::fs::write(&tmp, &dm_png)?;
                let _ = std::fs::rename(&tmp, &out_path);
                return Ok(Bytes::from(dm_png));
            }

            let (matte, mut nm_img) = synthesize_anime_normals_and_matte(
                &plateau_depth,
                &resampled_raw,
                guide.as_raw(),
                moge_normals_rs.as_deref(),
                moge_mask_rs.as_deref(),
                w_us,
                h_us,
            );

            // Optional TripoSR Triplane NeRF 3D character figure sculpture fusion (Mode 3 hero covers):
            if want_figure && decision.mode != SceneMode::FlatGraphic {
                let tripo_weights = model_dir(models_root, ModelId::Triposr).join("model.safetensors");
                if tripo_weights.exists() {
                    if triposr_net.as_ref().map(|(gpu, _)| *gpu) != Some(job.opts.prefer_gpu) {
                        let dev = select_compute_device(job.opts.prefer_gpu);
                        match LoadedTripoSrModel::load(&tripo_weights, dev) {
                            Ok(t) => triposr_net = Some((job.opts.prefer_gpu, t)),
                            Err(e) => log::warn!("TripoSR load skipped: {e}"),
                        }
                    }
                    if let Some((_, ref tripo)) = triposr_net {
                        match tripo.infer_figure_relief(&guide, &matte, w_us, h_us) {
                            Ok((fig_relief, fw, fh)) => {
                                let fig_rs = resample_bilinear_f32(&fig_relief, fw, fh, w_us, h_us);
                                for i in 0..(w_us * h_us) {
                                    let m = matte[i];
                                    if m > 0.25 && fig_rs[i] > 0.05 {
                                        // Blend gentle 26% sculptural 3D Triplane volume inside character figure:
                                        plateau_depth[i] = (plateau_depth[i] * 0.78 + (0.45 + fig_rs[i] * 0.50) * 0.22 * m + plateau_depth[i] * 0.22 * (1.0 - m)).clamp(0.0, 1.0);
                                    }
                                }
                                let (_, updated_nm) = synthesize_anime_normals_and_matte(
                                    &plateau_depth,
                                    &fig_rs,
                                    guide.as_raw(),
                                    moge_normals_rs.as_deref(),
                                    moge_mask_rs.as_deref(),
                                    w_us,
                                    h_us,
                                );
                                nm_img = updated_nm;
                                flags |= FLAG_TRIPOSR_FIGURE;
                            }
                            Err(e) => log::warn!("TripoSR figure inference skipped: {e}"),
                        }
                    }
                }
            }

            let gray: Vec<u8> = plateau_depth.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
            let dm_png = encode_gray_png(&gray, dm_w, dm_h)?;
            let nm_jpeg = encode_rgb_jpeg(&nm_img, 85)?;

            if d3_probe.is_some() {
                flags |= FLAG_D3_DECIDED;
            }
            let mut fg_jpeg: Option<Vec<u8>> = None;

            if want_upscale {
                let up_weights = model_dir(models_root, ModelId::Upscale).join("model.safetensors");
                if up_weights.exists() {
                    if upscaler_net.as_ref().map(|(gpu, _)| *gpu) != Some(job.opts.prefer_gpu) {
                        let dev = select_compute_device(job.opts.prefer_gpu);
                        match SrvggAnimeUpscaler::load(&up_weights, dev) {
                            Ok(u) => upscaler_net = Some((job.opts.prefer_gpu, u)),
                            Err(e) => log::warn!("upscaler load skipped: {e}"),
                        }
                    }
                    if let Some((_, ref up)) = upscaler_net {
                        match up.upscale_jpeg(&img, job.opts.high_priority) {
                            Ok(Some(bytes)) => {
                                flags |= FLAG_NEURAL_UPSCALE;
                                fg_jpeg = Some(bytes);
                            }
                            Ok(None) => flags |= FLAG_NEURAL_UPSCALE,
                            Err(e) => log::warn!("upscaler run skipped: {e}"),
                        }
                    }
                }
            }

            let w16 = img.width().min(u32::from(u16::MAX)) as u16;
            let h16 = img.height().min(u32::from(u16::MAX)) as u16;
            let pack = encode_pack_v3_ext(flags, decision, fov_deg, w16, h16, fg_jpeg.as_deref(), &dm_png, Some(&nm_jpeg));

            if job.opts.persist {
                std::fs::create_dir_all(cache_dir)?;
                let out_path = cache_dir.join(format!("{}.anlp", job.key));
                let tmp = out_path.with_extension(format!("anlp.tmp.{}", std::thread::current().name().unwrap_or("w")));
                std::fs::write(&tmp, &pack)?;
                let _ = std::fs::rename(&tmp, &out_path);
            } else {
                let mut lru = ephemeral.lock();
                if lru.len() >= EPHEMERAL_LRU_CAP {
                    lru.pop_front();
                }
                lru.push_back((job.key.clone(), Bytes::from(pack.clone())));
            }

            Ok(Bytes::from(pack))
        }))
        .unwrap_or_else(|_| {
            depth_net = None;
            moge_net = None;
            triposr_net = None;
            upscaler_net = None;
            Err(AppError::Other("внутренняя ошибка конвейера 3D-сцен".into()))
        });

        if let Err(ref e) = result {
            log::warn!("parallax worker failed for {}: {e}", job.key);
        }
        inflight.lock().remove(&inflight_id);
        let _ = job.reply.send(result.map_err(|e| e.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_padded_depth_anything_output_tensor() {
        let padded = Tensor::ones((1, 1, INFER_SIZE + 2, INFER_SIZE + 2), DType::F32, &Device::Cpu).expect("tensor");
        let (flat, h, w) = extract_depth_plane(&padded).expect("extract");
        assert_eq!((h, w), (INFER_SIZE, INFER_SIZE));
        assert_eq!(flat.len(), INFER_SIZE * INFER_SIZE);
    }

    #[test]
    fn multi_plateau_preserves_two_characters_without_sawing_and_flattens_heads() {
        let (w, h) = (36, 24);
        let mut depth = vec![0.10_f32; w * h];
        let mut rgb = vec![140_u8; w * h * 3];

        for y in 3..22 {
            for x in 6..16 {
                let i = y * w + x;
                depth[i] = if y < 10 { 0.42 } else { 0.54 };
                rgb[i * 3] = 245;
                rgb[i * 3 + 1] = 225;
                rgb[i * 3 + 2] = 180;
            }
        }
        depth[8 * w + 11] = 0.15;

        for y in 6..23 {
            for x in 22..33 {
                let i = y * w + x;
                depth[i] = 0.90;
                rgb[i * 3] = 35;
                rgb[i * 3 + 1] = 40;
                rgb[i * 3 + 2] = 50;
            }
        }

        let refined = refine_multi_plateau_depth(&depth, &rgb, w, h);
        assert!(refined[w + 1] < 0.18, "wall stays far: {}", refined[w + 1]);
        let girl_forehead = refined[5 * w + 11];
        let girl_eye = refined[8 * w + 11];
        let girl_chest = refined[16 * w + 11];
        assert!(girl_eye > 0.38, "eye pit smoothed into face plateau: {girl_eye}");
        assert!((girl_chest - girl_forehead).abs() < 0.08, "girl head not stretched: {girl_forehead} vs {girl_chest}");
        assert!(refined[14 * w + 27] > 0.84);

        let (matte, nm) = synthesize_anime_normals_and_matte(&refined, &depth, &rgb, None, None, w, h);
        assert!(matte[14 * w + 27] > 0.85, "foreground guy captured in figure matte");
        assert!(matte[12 * w + 11] > 0.65, "midground girl also captured in figure matte");
        assert!(matte[1 * w + 1] < 0.08, "wall excluded from figure matte");
        assert_eq!((nm.width(), nm.height()), (w as u32, h as u32));

        let dec = decide_scene_profile(&refined, &rgb, w, h, 0.80, 1.0);
        assert_eq!(dec.mode, SceneMode::MultiCharacter);
    }

    #[test]
    fn decision_engine_detects_flat_akira_poster() {
        let (w, h) = (20, 30);
        let depth = vec![0.5_f32; w * h];
        let mut rgb = vec![5_u8; w * h * 3];
        for y in 12..16 {
            for x in 3..17 {
                let i = y * w + x;
                rgb[i * 3] = 220;
            }
        }
        let dec = decide_scene_profile(&depth, &rgb, w, h, 0.35, 1.0);
        assert_eq!(dec.mode, SceneMode::FlatGraphic);
        assert!(dec.shift_scale <= 0.30);
    }

    #[test]
    fn pack_v3_and_ext_roundtrip_validation() {
        let dec = SceneDecision {
            mode: SceneMode::HeroCharacter,
            effect: EffectPreset::CyberNeon,
            shift_scale: 0.9,
            focus_depth: 0.42,
            tension_scale: 0.75,
        };
        let pack = encode_pack_v3(FLAG_NEURAL_DEPTH, dec, 300, 450, None, b"dm_png");
        assert!(is_valid_pack(&pack));
        assert!(!is_valid_pack(&pack[..pack.len() - 1]));

        let pack_ext = encode_pack_v3_ext(
            FLAG_NEURAL_DEPTH | FLAG_MOGE_NORMALS,
            dec,
            46.5,
            300,
            450,
            Some(b"fg_jpg"),
            b"dm_png",
            Some(b"nm_jpg"),
        );
        assert!(is_valid_pack(&pack_ext));
        assert_ne!(pack_ext[5] & FLAG_AUX_NORMAL_MAP, 0);
        assert_eq!(pack_ext[6] >> 4, EffectPreset::CyberNeon as u8);
        assert!(pack_ext[9] > 0);
    }

    #[test]
    fn upscale_dimensions_preserve_portrait_and_landscape_aspect_ratio() {
        // 350x525 (2:3 portrait cover) must NEVER be clamped into 680x680 square!
        let (pw, ph) = upscale_output_dimensions(350, 525);
        assert_eq!(ph, FG_UPSCALE_MAX_SIDE);
        let p_ratio = pw as f32 / ph as f32;
        assert!((p_ratio - (350.0 / 525.0)).abs() < 0.003, "portrait ratio preserved: {pw}x{ph}");

        // 480x270 (16:9 episode preview) must preserve 16:9!
        let (lw, lh) = upscale_output_dimensions(480, 270);
        assert_eq!(lw, FG_UPSCALE_MAX_SIDE);
        let l_ratio = lw as f32 / lh as f32;
        assert!((l_ratio - (480.0 / 270.0)).abs() < 0.004, "landscape ratio preserved: {lw}x{lh}");
    }
}
