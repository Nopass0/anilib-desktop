//! Windows OCR backend (`Windows.Media.Ocr`) running on a dedicated worker thread.
//!
//! WinRT objects are created once per language and reused; all calls happen on one thread that
//! initialised the Windows Runtime, so no apartment juggling is needed by callers.

use std::collections::HashMap;
use std::sync::mpsc;

use tokio::sync::oneshot;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

use super::{OcrLang, RawLine, Rect};
use crate::error::{AppError, AppResult};

/// Work items for the OCR thread.
enum Job {
    /// Recognise a grayscale image.
    Recognize { gray: Vec<u8>, width: u32, height: u32, langs: Vec<OcrLang>, reply: oneshot::Sender<AppResult<Vec<RawLine>>> },
    /// List installed recogniser languages.
    Languages { reply: oneshot::Sender<AppResult<Vec<String>>> },
}

/// Handle to the OCR worker thread.
pub struct Worker {
    tx: mpsc::Sender<Job>,
}

/// Converts a WinRT error into [`AppError::Ocr`].
fn ocr_err(e: windows::core::Error) -> AppError {
    AppError::Ocr(e.message().to_string())
}

impl Worker {
    /// Spawns the worker thread.
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("ocr-worker".into())
            .spawn(move || {
                // SAFETY: initialising the Windows Runtime for this thread; called once before any WinRT use.
                let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
                let mut engines: HashMap<OcrLang, Option<OcrEngine>> = HashMap::new();
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Languages { reply } => {
                            let _ = reply.send(languages());
                        }
                        Job::Recognize { gray, width, height, langs, reply } => {
                            let _ = reply.send(recognize(&mut engines, &gray, width, height, &langs));
                        }
                    }
                }
            })
            .expect("spawn OCR thread");
        Self { tx }
    }

    /// Installed recogniser languages.
    pub async fn languages(&self) -> AppResult<Vec<String>> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Job::Languages { reply }).map_err(|_| AppError::Ocr("OCR-поток остановлен".into()))?;
        rx.await.map_err(|_| AppError::Ocr("OCR-поток не ответил".into()))?
    }

    /// Recognises lines in a grayscale image with each requested language.
    ///
    /// # Arguments
    /// * `gray` – 8-bit grayscale pixels (`width * height`).
    /// * `width`, `height` – image size.
    /// * `langs` – recognisers to run (missing ones are skipped; error if none is available).
    pub async fn recognize(&self, gray: Vec<u8>, width: u32, height: u32, langs: Vec<OcrLang>) -> AppResult<Vec<RawLine>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Job::Recognize { gray, width, height, langs, reply })
            .map_err(|_| AppError::Ocr("OCR-поток остановлен".into()))?;
        rx.await.map_err(|_| AppError::Ocr("OCR-поток не ответил".into()))?
    }
}

/// Lists `OcrEngine::AvailableRecognizerLanguages`.
fn languages() -> AppResult<Vec<String>> {
    let langs = OcrEngine::AvailableRecognizerLanguages().map_err(ocr_err)?;
    Ok(langs.into_iter().filter_map(|l| l.LanguageTag().ok()).map(|t| t.to_string()).collect())
}

/// Creates the engine for `lang` if the recogniser is installed.
fn make_engine(lang: OcrLang) -> Option<OcrEngine> {
    let l = Language::CreateLanguage(&HSTRING::from(lang.tag())).ok()?;
    if !OcrEngine::IsLanguageSupported(&l).ok()? {
        return None;
    }
    OcrEngine::TryCreateFromLanguage(&l).ok()
}

/// Runs every requested engine on the image.
fn recognize(engines: &mut HashMap<OcrLang, Option<OcrEngine>>, gray: &[u8], width: u32, height: u32, langs: &[OcrLang]) -> AppResult<Vec<RawLine>> {
    let max = OcrEngine::MaxImageDimension().map_err(ocr_err)?;
    if width > max || height > max {
        return Err(AppError::Ocr(format!("кадр больше {max}px")));
    }
    let writer = DataWriter::new().map_err(ocr_err)?;
    writer.WriteBytes(gray).map_err(ocr_err)?;
    let buffer = writer.DetachBuffer().map_err(ocr_err)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Gray8, width as i32, height as i32).map_err(ocr_err)?;

    let mut out = Vec::new();
    let mut any = false;
    for &lang in langs {
        let engine = engines.entry(lang).or_insert_with(|| make_engine(lang));
        let Some(engine) = engine.as_ref() else { continue };
        any = true;
        let result = engine.RecognizeAsync(&bitmap).map_err(ocr_err)?.get().map_err(ocr_err)?;
        for line in result.Lines().map_err(ocr_err)? {
            let text = line.Text().map_err(ocr_err)?.to_string();
            let mut rect: Option<Rect> = None;
            for w in line.Words().map_err(ocr_err)? {
                let b = w.BoundingRect().map_err(ocr_err)?;
                let r = Rect { x: b.X, y: b.Y, w: b.Width, h: b.Height };
                rect = Some(rect.map_or(r, |acc| acc.union(&r)));
            }
            if let Some(rect) = rect {
                out.push(RawLine { text, rect, lang });
            }
        }
    }
    if !any {
        return Err(AppError::Ocr("не установлен ни один нужный OCR-язык (см. Настройки → Распознавание)".into()));
    }
    Ok(out)
}
