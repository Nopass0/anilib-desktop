//! Built-in offline machine translation (no external server).
//!
//! Runs OPUS-MT Marian models with `candle` (pure Rust, CPU) on a dedicated worker thread.
//! Japanese text is translated Japanese → English → Russian; English directly English → Russian.
//! Short on-screen texts translate in tens of milliseconds; results are memoised by the caller.

pub mod glossary;
pub mod legacy_pth;
pub mod models;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::marian::{Config, MTModel};
use serde::Deserialize;
use tokenizers::Tokenizer;
use tokio::sync::oneshot;

use crate::error::{AppError, AppResult};
use models::{model_dir, ModelId};

/// Subset of the HF `config.json` of a Marian model; missing fields get Marian defaults.
#[derive(Debug, Clone, Deserialize)]
struct MarianJson {
    vocab_size: usize,
    #[serde(default)]
    decoder_vocab_size: Option<usize>,
    #[serde(default = "d512")]
    max_position_embeddings: usize,
    encoder_layers: usize,
    encoder_ffn_dim: usize,
    encoder_attention_heads: usize,
    decoder_layers: usize,
    decoder_ffn_dim: usize,
    decoder_attention_heads: usize,
    #[serde(default = "swish")]
    activation_function: String,
    d_model: usize,
    decoder_start_token_id: u32,
    #[serde(default = "yes")]
    scale_embedding: bool,
    pad_token_id: u32,
    eos_token_id: u32,
    #[serde(default)]
    forced_eos_token_id: Option<u32>,
    #[serde(default = "yes")]
    share_encoder_decoder_embeddings: bool,
}

/// Default for `max_position_embeddings`.
fn d512() -> usize {
    512
}
/// Default activation.
fn swish() -> String {
    "swish".into()
}
/// `true` default.
fn yes() -> bool {
    true
}

/// Converts the JSON config into candle's [`Config`].
///
/// # Arguments
/// * `raw` – `config.json` contents.
///
/// # Errors
/// [`AppError::Translate`] for malformed configs or unknown activations.
pub fn parse_config(raw: &str) -> AppResult<Config> {
    let j: MarianJson = serde_json::from_str(raw).map_err(|e| AppError::Translate(format!("config.json: {e}")))?;
    let activation = match j.activation_function.as_str() {
        "swish" | "silu" => candle_nn::Activation::Swish,
        "relu" => candle_nn::Activation::Relu,
        "gelu" => candle_nn::Activation::Gelu,
        other => return Err(AppError::Translate(format!("неизвестная активация {other}"))),
    };
    Ok(Config {
        vocab_size: j.vocab_size,
        decoder_vocab_size: j.decoder_vocab_size.or(Some(j.vocab_size)),
        max_position_embeddings: j.max_position_embeddings,
        encoder_layers: j.encoder_layers,
        encoder_ffn_dim: j.encoder_ffn_dim,
        encoder_attention_heads: j.encoder_attention_heads,
        decoder_layers: j.decoder_layers,
        decoder_ffn_dim: j.decoder_ffn_dim,
        decoder_attention_heads: j.decoder_attention_heads,
        use_cache: true,
        is_encoder_decoder: true,
        activation_function: activation,
        d_model: j.d_model,
        decoder_start_token_id: j.decoder_start_token_id,
        scale_embedding: j.scale_embedding,
        pad_token_id: j.pad_token_id,
        eos_token_id: j.eos_token_id,
        forced_eos_token_id: j.forced_eos_token_id.unwrap_or(j.eos_token_id),
        share_encoder_decoder_embeddings: j.share_encoder_decoder_embeddings,
    })
}

/// Makes Xenova `tokenizer.json` files loadable by the `tokenizers` crate.
///
/// How it works: those files carry a `Precompiled` normalizer with `precompiled_charsmap: null`
/// (the crate panics on it) — it is replaced by NFKC, which is what Marian's SentencePiece models
/// use; legacy `Metaspace { add_prefix_space }` entries are converted to `prepend_scheme`.
///
/// # Arguments
/// * `v` – parsed tokenizer JSON (modified in place).
pub fn sanitize_tokenizer_json(v: &mut serde_json::Value) {
    use serde_json::{json, Value};
    /// Fixes one Metaspace object.
    fn fix_metaspace(node: &mut Value) {
        if node.get("type").and_then(Value::as_str) != Some("Metaspace") {
            return;
        }
        if let Some(obj) = node.as_object_mut() {
            let prepend = obj.remove("add_prefix_space").and_then(|b| b.as_bool()).unwrap_or(true);
            obj.entry("prepend_scheme").or_insert_with(|| json!(if prepend { "always" } else { "never" }));
            obj.entry("split").or_insert(json!(true));
        }
    }
    /// Walks a (possibly nested Sequence) pre-tokenizer/decoder.
    fn walk(node: &mut Value) {
        fix_metaspace(node);
        for key in ["pretokenizers", "decoders"] {
            if let Some(list) = node.get_mut(key).and_then(Value::as_array_mut) {
                list.iter_mut().for_each(walk);
            }
        }
    }
    if let Some(n) = v.get_mut("normalizer") {
        let broken = n.get("type").and_then(Value::as_str) == Some("Precompiled") && n.get("precompiled_charsmap").is_none_or(Value::is_null);
        if broken {
            *n = json!({ "type": "NFKC" });
        }
    }
    if let Some(p) = v.get_mut("pre_tokenizer") {
        walk(p);
    }
    if let Some(d) = v.get_mut("decoder") {
        walk(d);
    }
}

/// Loads a tokenizer file, repairing known incompatibilities first.
///
/// # Errors
/// [`AppError::Translate`] for unreadable or invalid files.
pub fn load_tokenizer(path: &Path) -> AppResult<Tokenizer> {
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?).map_err(|e| AppError::Translate(format!("tokenizer.json: {e}")))?;
    sanitize_tokenizer_json(&mut v);
    let text = serde_json::to_string(&v)?;
    // The crate may panic on unexpected shapes; never let that kill the worker.
    std::panic::catch_unwind(|| text.parse::<Tokenizer>())
        .map_err(|_| AppError::Translate("tokenizer.json: несовместимый формат".into()))?
        .map_err(|e| AppError::Translate(format!("tokenizer.json: {e}")))
}

/// A loaded model with its tokenizer.
struct Loaded {
    model: MTModel,
    tokenizer: Tokenizer,
    cfg: Config,
}

impl Loaded {
    /// Loads a model directory.
    fn load(dir: &Path) -> AppResult<Self> {
        let err = |e: &dyn std::fmt::Display| AppError::Translate(e.to_string());
        let cfg = parse_config(&std::fs::read_to_string(dir.join("config.json"))?)?;
        let tokenizer = load_tokenizer(&dir.join("tokenizer.json"))?;
        // Legacy checkpoints are converted to safetensors once, then memory-mapped on every start.
        let st = legacy_pth::ensure_safetensors(dir)?;
        // SAFETY: the file is written atomically by us and not modified while mapped.
        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[st], DType::F32, &Device::Cpu) }.map_err(|e| err(&e))?;
        let model = MTModel::new(&cfg, vb).map_err(|e| err(&e))?;
        Ok(Self { model, tokenizer, cfg })
    }

    /// Greedy decoding of one text.
    ///
    /// How it works: encode the source once, then feed the decoder one token at a time using the
    /// KV cache, picking the most likely token, with a light repetition penalty, until EOS.
    fn translate(&mut self, text: &str) -> AppResult<String> {
        let err = |e: &dyn std::fmt::Display| AppError::Translate(e.to_string());
        let enc = self.tokenizer.encode(text, true).map_err(|e| err(&e))?;
        let mut ids = enc.get_ids().to_vec();
        if ids.last() != Some(&self.cfg.eos_token_id) {
            ids.push(self.cfg.eos_token_id);
        }
        let input = Tensor::new(ids.as_slice(), &Device::Cpu).and_then(|t| t.unsqueeze(0)).map_err(|e| err(&e))?;
        self.model.reset_kv_cache();
        let encoded = self.model.encoder().forward(&input, 0).map_err(|e| err(&e))?;
        let mut out: Vec<u32> = vec![self.cfg.decoder_start_token_id];
        let max_len = (ids.len() * 3 + 16).min(256);
        for step in 0..max_len {
            let context = if step >= 1 { 1 } else { out.len() };
            let start = out.len().saturating_sub(context);
            let inp = Tensor::new(&out[start..], &Device::Cpu).and_then(|t| t.unsqueeze(0)).map_err(|e| err(&e))?;
            let logits = self.model.decode(&inp, &encoded, start).map_err(|e| err(&e))?;
            let logits = logits.squeeze(0).and_then(|l| l.get(l.dim(0)? - 1)).map_err(|e| err(&e))?;
            let mut scores: Vec<f32> = logits.to_vec1().map_err(|e| err(&e))?;
            // Never emit padding; discourage loops.
            if let Some(s) = scores.get_mut(self.cfg.pad_token_id as usize) {
                *s = f32::NEG_INFINITY;
            }
            for &t in &out[1..] {
                if let Some(s) = scores.get_mut(t as usize) {
                    *s = if *s > 0.0 { *s / 1.2 } else { *s * 1.2 };
                }
            }
            let next = argmax(&scores);
            if next == self.cfg.eos_token_id || next == self.cfg.forced_eos_token_id {
                break;
            }
            out.push(next);
        }
        self.model.reset_kv_cache();
        let text = self.tokenizer.decode(&out[1..], true).map_err(|e| err(&e))?;
        Ok(clean_output(&text))
    }
}

/// Index of the largest value (0 for empty input).
pub fn argmax(v: &[f32]) -> u32 {
    v.iter().enumerate().fold((0usize, f32::NEG_INFINITY), |best, (i, &x)| if x > best.1 { (i, x) } else { best }).0 as u32
}

/// Normalises decoder output: trims, removes the SentencePiece marker and doubled spaces.
pub fn clean_output(s: &str) -> String {
    s.replace('▁', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Splits multi-line OCR blocks so each line is translated as a sentence.
pub fn split_lines(text: &str) -> Vec<&str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

/// Job for the translation thread.
struct Job {
    texts: Vec<String>,
    source: String,
    reply: oneshot::Sender<AppResult<Vec<String>>>,
}

/// Handle to the translation worker.
pub struct BuiltinTranslator {
    tx: mpsc::Sender<Job>,
    root: PathBuf,
}

impl BuiltinTranslator {
    /// Spawns the worker; models are loaded lazily on first use.
    ///
    /// # Arguments
    /// * `root` – models root directory.
    pub fn spawn(root: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let worker_root = root.clone();
        std::thread::Builder::new()
            .name("mt-worker".into())
            .spawn(move || {
                let mut loaded: HashMap<ModelId, Loaded> = HashMap::new();
                while let Ok(job) = rx.recv() {
                    // A panic inside candle/tokenizers must not kill the worker thread.
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_job(&worker_root, &mut loaded, &job.texts, &job.source)))
                        .unwrap_or_else(|_| {
                            loaded.clear();
                            Err(AppError::Translate("внутренняя ошибка модели перевода".into()))
                        });
                    let _ = job.reply.send(r);
                }
            })
            .expect("spawn MT thread");
        Self { tx, root }
    }

    /// Models root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether all required models are on disk.
    pub fn ready(&self) -> bool {
        models::status(&self.root).iter().all(|m| m.installed)
    }

    /// Translates texts (`source` = `ja` or `en`) into Russian.
    ///
    /// # Errors
    /// [`AppError::Translate`] if models are missing or inference fails.
    pub async fn translate(&self, texts: Vec<String>, source: &str) -> AppResult<Vec<String>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Job { texts, source: source.to_owned(), reply })
            .map_err(|_| AppError::Translate("поток перевода остановлен".into()))?;
        rx.await.map_err(|_| AppError::Translate("поток перевода не ответил".into()))?
    }
}

/// Ensures a model is loaded and returns it.
fn get<'a>(root: &Path, loaded: &'a mut HashMap<ModelId, Loaded>, id: ModelId) -> AppResult<&'a mut Loaded> {
    use std::collections::hash_map::Entry;
    match loaded.entry(id) {
        Entry::Occupied(e) => Ok(e.into_mut()),
        Entry::Vacant(slot) => {
            let dir = model_dir(root, id);
            if !dir.join("pytorch_model.bin").exists() {
                return Err(AppError::Translate("встроенные модели перевода не скачаны (Настройки → Перевод надписей)".into()));
            }
            Ok(slot.insert(Loaded::load(&dir)?))
        }
    }
}

/// Translates a batch on the worker thread.
fn run_job(root: &Path, loaded: &mut HashMap<ModelId, Loaded>, texts: &[String], source: &str) -> AppResult<Vec<String>> {
    let mut out = Vec::with_capacity(texts.len());
    for t in texts {
        let mut lines_out = Vec::new();
        for line in split_lines(t) {
            if let Some(known) = glossary::lookup(line) {
                lines_out.push(known.to_owned());
                continue;
            }
            let english = if source == "ja" { get(root, loaded, ModelId::JaEn)?.translate(line)? } else { line.to_owned() };
            lines_out.push(get(root, loaded, ModelId::EnRu)?.translate(&english)?);
        }
        out.push(lines_out.join("\n"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helsinki_config_with_defaults() {
        let raw = r#"{"vocab_size":62518,"encoder_layers":6,"encoder_ffn_dim":2048,"encoder_attention_heads":8,
            "decoder_layers":6,"decoder_ffn_dim":2048,"decoder_attention_heads":8,"d_model":512,
            "decoder_start_token_id":62517,"pad_token_id":62517,"eos_token_id":0,"activation_function":"swish"}"#;
        let c = parse_config(raw).expect("cfg");
        assert_eq!(c.decoder_vocab_size, Some(62518));
        assert_eq!(c.forced_eos_token_id, 0);
        assert!(c.share_encoder_decoder_embeddings);
        assert!(parse_config(&raw.replace("swish", "tanh")).is_err());
    }

    #[test]
    fn repairs_xenova_tokenizer_json() {
        let mut v = serde_json::json!({
            "normalizer": {"type": "Precompiled", "precompiled_charsmap": null},
            "pre_tokenizer": {"type": "Sequence", "pretokenizers": [{"type": "WhitespaceSplit"}, {"type": "Metaspace", "replacement": "▁", "add_prefix_space": true}]},
            "decoder": {"type": "Metaspace", "replacement": "▁", "add_prefix_space": true}
        });
        sanitize_tokenizer_json(&mut v);
        assert_eq!(v["normalizer"]["type"], "NFKC");
        assert_eq!(v["pre_tokenizer"]["pretokenizers"][1]["prepend_scheme"], "always");
        assert!(v["decoder"].get("add_prefix_space").is_none());
    }

    #[test]
    fn helpers() {
        assert_eq!(argmax(&[0.1, 3.0, -1.0]), 1);
        assert_eq!(argmax(&[]), 0);
        assert_eq!(clean_output("▁Привет ,  мир "), "Привет , мир");
        assert_eq!(split_lines("つづく\n\n次回予告 "), vec!["つづく", "次回予告"]);
    }

    #[tokio::test]
    async fn reports_missing_models() {
        let dir = tempfile::tempdir().expect("tmp");
        let t = BuiltinTranslator::spawn(dir.path().to_path_buf());
        assert!(!t.ready());
        let r = t.translate(vec!["hello".into()], "en").await;
        assert!(matches!(r, Err(AppError::Translate(_))));
    }
}
