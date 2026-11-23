//! Loader for PyTorch checkpoints saved in the *legacy* (pre-1.6, non-zip) format, which is what
//! the Helsinki-NLP OPUS-MT `pytorch_model.bin` files use. candle only reads the zip format.
//!
//! Legacy layout (see `torch/serialization.py::_legacy_save`):
//! 1. pickle: magic number, 2. pickle: protocol version, 3. pickle: sys info,
//! 4. pickle: the state dict (tensors reference storages through persistent ids),
//! 5. pickle: list of storage keys in file order,
//! 6. for every key: `i64` little-endian element count followed by the raw bytes.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use candle_core::pickle::{Object, Stack, TensorInfo};
use candle_core::{DType, Device, Tensor};

use crate::error::{AppError, AppResult};

/// Maps any displayable error into [`AppError::Translate`].
fn err(e: impl std::fmt::Display) -> AppError {
    AppError::Translate(format!("веса модели: {e}"))
}

/// Reads one pickle object from the stream.
fn read_pickle<R: BufRead>(r: &mut R) -> AppResult<Object> {
    let mut stack = Stack::empty();
    stack.read_loop(r).map_err(err)?;
    stack.finalize().map_err(err)
}

/// The PyTorch legacy magic number `0x1950a86a20f9469cfc6c` as little-endian bytes.
const MAGIC: [u8; 10] = [0x6c, 0xfc, 0x9c, 0x46, 0xf9, 0x20, 0x6a, 0xa8, 0x50, 0x19];

/// Validates the first pickle (the magic number) by hand.
///
/// It is a 10-byte `LONG1` integer, which overflows candle's pickle parser, so it is matched
/// byte-by-byte: `PROTO 2`, `LONG1 n=10 <bytes>`, `STOP`.
fn check_magic<R: Read>(r: &mut R) -> AppResult<()> {
    let mut head = [0u8; 15];
    r.read_exact(&mut head).map_err(|_| err("файл слишком короткий"))?;
    let ok = head[0] == 0x80 && head[2] == 0x8a && head[3] == 10 && head[4..14] == MAGIC && head[14] == b'.';
    if ok {
        Ok(())
    } else {
        Err(err("это не legacy-чекпоинт PyTorch"))
    }
}

/// Extracts `(name, value)` pairs from the state dict object (plain dict or `OrderedDict` build).
fn state_dict_entries(obj: Object) -> AppResult<Vec<(Object, Object)>> {
    match obj {
        Object::Dict(entries) => Ok(entries),
        Object::Build { args, .. } => match *args {
            Object::Dict(entries) => Ok(entries),
            other => Err(err(format!("неожиданный state dict: {other:?}").chars().take(200).collect::<String>())),
        },
        other => Err(err(format!("неожиданный объект: {other:?}").chars().take(200).collect::<String>())),
    }
}

/// Reads all tensors of a legacy checkpoint.
///
/// # Arguments
/// * `path` – `pytorch_model.bin`.
///
/// # Returns
/// Tensor name → tensor (CPU).
///
/// # Errors
/// [`AppError::Translate`] if the file is not a legacy checkpoint or is truncated.
pub fn read_legacy(path: &Path) -> AppResult<HashMap<String, Tensor>> {
    let mut r = BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    check_magic(&mut r)?;
    let _protocol = read_pickle(&mut r)?;
    let _sys_info = read_pickle(&mut r)?;
    let state = read_pickle(&mut r)?;

    let mut infos: Vec<TensorInfo> = Vec::new();
    for (name, value) in state_dict_entries(state)? {
        if let Some(info) = value.into_tensor_info(name, Path::new("")).map_err(err)? {
            infos.push(info);
        }
    }
    // Storage key → dtype (element size) as referenced by the tensors.
    let key_of = |info: &TensorInfo| info.path.trim_start_matches('/').to_owned();
    let dtypes: HashMap<String, DType> = infos.iter().map(|i| (key_of(i), i.dtype)).collect();

    let keys: Vec<String> = match read_pickle(&mut r)? {
        Object::List(items) | Object::Tuple(items) => items.into_iter().map(|o| o.unicode().map_err(|_| err("ключ хранилища не строка"))).collect::<AppResult<_>>()?,
        other => return Err(err(format!("список хранилищ: {other:?}").chars().take(160).collect::<String>())),
    };

    let mut storages: HashMap<String, Vec<u8>> = HashMap::new();
    for key in keys {
        let mut n = [0u8; 8];
        r.read_exact(&mut n)?;
        let count = i64::from_le_bytes(n);
        if count < 0 {
            return Err(err("отрицательный размер хранилища"));
        }
        let elem = dtypes.get(&key).map(|d| d.size_in_bytes()).unwrap_or(4);
        let mut buf = vec![0u8; count as usize * elem];
        r.read_exact(&mut buf)?;
        storages.insert(key, buf);
    }

    let mut out = HashMap::with_capacity(infos.len());
    for info in infos {
        if !info.layout.is_contiguous() {
            return Err(err(format!("несмежный тензор {}", info.name)));
        }
        let storage = storages.get(&key_of(&info)).ok_or_else(|| err(format!("нет хранилища для {}", info.name)))?;
        let start = info.layout.start_offset();
        let len = info.layout.shape().elem_count() * info.dtype.size_in_bytes();
        let bytes = storage.get(start..start + len).ok_or_else(|| err(format!("обрезанный тензор {}", info.name)))?;
        let t = Tensor::from_raw_buffer(bytes, info.dtype, info.layout.dims(), &Device::Cpu).map_err(err)?;
        out.insert(info.name, t);
    }
    Ok(out)
}

/// Returns a safetensors file for the model, converting the legacy checkpoint once.
///
/// # Arguments
/// * `dir` – model directory containing `pytorch_model.bin`.
///
/// # Returns
/// Path of `model.safetensors` (created next to the original on first use).
pub fn ensure_safetensors(dir: &Path) -> AppResult<std::path::PathBuf> {
    let st = dir.join("model.safetensors");
    if st.exists() {
        return Ok(st);
    }
    let tensors = read_legacy(&dir.join("pytorch_model.bin"))?;
    let tmp = dir.join("model.safetensors.tmp");
    candle_core::safetensors::save(&tensors, &tmp).map_err(err)?;
    std::fs::rename(&tmp, &st)?;
    Ok(st)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_checkpoints() {
        let dir = tempfile::tempdir().expect("tmp");
        let p = dir.path().join("x.bin");
        std::fs::write(&p, b"definitely not a pickle").expect("write");
        assert!(read_legacy(&p).is_err());
    }

    /// Real-model check (needs the downloaded models): `cargo test -- --ignored legacy`.
    #[test]
    #[ignore]
    fn legacy_real_model_loads() {
        let appdata = std::env::var("APPDATA").expect("APPDATA");
        let p = Path::new(&appdata).join("org.anilib.desktop/models/opus-mt-en-ru/pytorch_model.bin");
        let t = read_legacy(&p).expect("load");
        assert!(t.contains_key("final_logits_bias"));
        assert!(t.keys().any(|k| k.starts_with("model.encoder.layers.0")));
    }
}
