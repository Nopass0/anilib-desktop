//! Realtime on-screen text recognition (Japanese + English) for the player.
//!
//! Pipeline per frame (≈10–60 ms on a typical PC):
//! 1. The player draws the current video frame to a canvas and sends raw RGBA bytes.
//! 2. [`frame_signature`] compares a tiny thumbnail with the previous frame: if the picture barely
//!    changed, the previous result is returned instantly (no OCR work at all).
//! 3. The Windows OCR engine (`Windows.Media.Ocr`, runs locally, no network) recognises lines
//!    with the Japanese and/or English recogniser.
//! 4. Lines are filtered by script, cleaned (Japanese OCR inserts spaces between characters),
//!    grouped into blocks and annotated with the estimated text/background colour so the
//!    translation can be drawn "in the same style" next to the original.

#[cfg(windows)]
mod winrt;

use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Recogniser language.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum OcrLang {
    /// Japanese (`ja`).
    Ja,
    /// English (`en-US`).
    En,
}

impl OcrLang {
    /// BCP-47 tag used by the OCR engine.
    pub fn tag(self) -> &'static str {
        match self {
            OcrLang::Ja => "ja",
            OcrLang::En => "en-US",
        }
    }
}

/// Axis-aligned rectangle; in results the values are fractions (0..1) of the frame.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// Right edge.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// Bottom edge.
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    /// Smallest rectangle containing both.
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    /// Horizontal overlap length.
    pub fn x_overlap(&self, o: &Rect) -> f32 {
        (self.right().min(o.right()) - self.x.max(o.x)).max(0.0)
    }
    /// Intersection area divided by the smaller area (0..1).
    pub fn overlap_ratio(&self, o: &Rect) -> f32 {
        let iy = (self.bottom().min(o.bottom()) - self.y.max(o.y)).max(0.0);
        let inter = self.x_overlap(o) * iy;
        let min_area = (self.w * self.h).min(o.w * o.h);
        if min_area <= 0.0 {
            0.0
        } else {
            inter / min_area
        }
    }
}

/// One recognised line in pixel coordinates (engine output).
#[derive(Debug, Clone, PartialEq)]
pub struct RawLine {
    /// Recognised text as returned by the engine.
    pub text: String,
    /// Bounding box in pixels.
    pub rect: Rect,
    /// Recogniser that produced it.
    pub lang: OcrLang,
}

/// A block of text ready for display/translation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrBlock {
    /// Cleaned text (lines joined with `\n`).
    pub text: String,
    /// Language of the text.
    pub lang: OcrLang,
    /// Bounding box as fractions of the frame.
    pub rect: Rect,
    /// Average line height as a fraction of the frame height (used for font size).
    pub line_height: f32,
    /// Estimated text colour `#rrggbb`.
    pub color: String,
    /// Estimated background/outline colour `#rrggbb`.
    pub outline: String,
}

/// Result returned to the player.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrResult {
    /// Recognised blocks.
    pub blocks: Vec<OcrBlock>,
    /// `true` when the frame was unchanged and the previous result was reused.
    pub unchanged: bool,
    /// Processing time in milliseconds.
    pub elapsed_ms: u32,
}

/// OCR availability report for the settings page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrStatus {
    /// Whether the platform has an OCR engine at all.
    pub supported: bool,
    /// Installed recogniser languages (BCP-47).
    pub installed: Vec<String>,
    /// Japanese recogniser present.
    pub japanese: bool,
    /// English recogniser present.
    pub english: bool,
}

/// Frame size and pixels.
pub struct Frame<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGBA bytes (`width * height * 4`).
    pub rgba: &'a [u8],
}

impl Frame<'_> {
    /// Validates dimensions against the buffer length.
    ///
    /// # Errors
    /// [`AppError::Ocr`] when the buffer does not match.
    pub fn validate(&self) -> AppResult<()> {
        let need = self.width as usize * self.height as usize * 4;
        if self.width == 0 || self.height == 0 || self.rgba.len() != need {
            return Err(AppError::Ocr(format!("кадр {}x{}: ожидалось {need} байт, пришло {}", self.width, self.height, self.rgba.len())));
        }
        Ok(())
    }

    /// Luminance of pixel `(x, y)` (BT.601, 0..255).
    fn luma(&self, x: u32, y: u32) -> f32 {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        0.299 * f32::from(self.rgba[i]) + 0.587 * f32::from(self.rgba[i + 1]) + 0.114 * f32::from(self.rgba[i + 2])
    }

    /// Converts to an 8-bit grayscale buffer (input of the OCR engine).
    pub fn to_gray(&self) -> Vec<u8> {
        self.rgba
            .chunks_exact(4)
            .map(|p| (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) as u8)
            .collect()
    }
}

/// Thumbnail size of [`frame_signature`].
const SIG_W: u32 = 32;
/// Thumbnail size of [`frame_signature`].
const SIG_H: u32 = 18;

/// Computes a 32×18 grayscale thumbnail (area average) used to detect unchanged frames.
///
/// # Arguments
/// * `f` – validated frame.
pub fn frame_signature(f: &Frame<'_>) -> Vec<u8> {
    let mut out = Vec::with_capacity((SIG_W * SIG_H) as usize);
    for sy in 0..SIG_H {
        for sx in 0..SIG_W {
            let x0 = sx * f.width / SIG_W;
            let x1 = ((sx + 1) * f.width / SIG_W).max(x0 + 1).min(f.width);
            let y0 = sy * f.height / SIG_H;
            let y1 = ((sy + 1) * f.height / SIG_H).max(y0 + 1).min(f.height);
            // Sample a sparse 4×4 grid inside the cell – fast and good enough.
            let mut sum = 0.0;
            let mut n = 0.0;
            for yy in 0..4 {
                for xx in 0..4 {
                    let x = x0 + (x1 - x0) * xx / 4;
                    let y = y0 + (y1 - y0) * yy / 4;
                    sum += f.luma(x.min(f.width - 1), y.min(f.height - 1));
                    n += 1.0;
                }
            }
            out.push((sum / n) as u8);
        }
    }
    out
}

/// Mean absolute difference of two signatures (0..255); `f32::MAX` when sizes differ.
pub fn signature_diff(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return f32::MAX;
    }
    a.iter().zip(b).map(|(x, y)| (i16::from(*x) - i16::from(*y)).unsigned_abs() as f32).sum::<f32>() / a.len() as f32
}

/// Whether `c` is a Japanese/CJK character (kana, kanji, CJK punctuation, full-width forms).
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x303F | 0x3040..=0x309F | 0x30A0..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x31F0..=0x31FF)
}

/// Removes spaces that the Japanese recogniser inserts between characters.
///
/// # Arguments
/// * `s` – raw line text.
///
/// # Returns
/// Text where whitespace adjacent to a CJK character is dropped; other spaces are kept.
pub fn clean_japanese(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, c) in chars.iter().enumerate() {
        if c.is_whitespace() {
            let prev = out.chars().last();
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if prev.is_some_and(is_cjk) || next.is_some_and(|n| is_cjk(*n)) || prev.is_none() {
                continue;
            }
        }
        out.push(*c);
    }
    out.trim().to_owned()
}

/// Decides whether a line from a given recogniser looks like real text.
///
/// * Japanese: at least 2 characters and ≥ 50 % CJK.
/// * English: at least 3 ASCII letters and ≥ 60 % letters among non-space characters.
pub fn plausible(text: &str, lang: OcrLang) -> bool {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.is_empty() {
        return false;
    }
    match lang {
        OcrLang::Ja => {
            let cjk = chars.iter().filter(|c| is_cjk(**c)).count();
            chars.len() >= 2 && cjk * 2 >= chars.len()
        }
        OcrLang::En => {
            let letters = chars.iter().filter(|c| c.is_ascii_alphabetic()).count();
            letters >= 3 && letters * 10 >= chars.len() * 6
        }
    }
}

/// Turns raw engine lines into display blocks.
///
/// How it works:
/// 1. Clean and filter every line by [`plausible`]; drop English lines that overlap a Japanese one
///    (the English engine also "reads" kanji as garbage).
/// 2. Sort by top edge and greedily merge a line into the last block of the same language when
///    they overlap horizontally, the vertical gap is small and line heights are similar.
/// 3. Normalise coordinates to fractions of the frame.
///
/// # Arguments
/// * `lines` – engine output in pixels.
/// * `width`, `height` – frame size in pixels.
/// * `ignore_bottom` – fraction of the frame height at the bottom to ignore (existing subtitles).
/// Joins fragments of one visual text row that the engine reported as separate lines (wide letter
/// spacing, gaps between words of a sign) so translation sees the whole line.
///
/// How it works: fragments of the same language whose vertical extents overlap by ≥ 55 % of the
/// smaller height, with similar heights (0.7–1.45×) and a horizontal gap below 2.2 line heights are
/// merged left-to-right; Japanese is concatenated without spaces, other text with one space.
///
/// # Arguments
/// * `lines` – fragments in pixels.
///
/// # Returns
/// Rows (unordered).
pub fn join_row_fragments(mut lines: Vec<RawLine>) -> Vec<RawLine> {
    lines.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    let mut out: Vec<RawLine> = Vec::new();
    for l in lines {
        let h = l.rect.h.max(1.0);
        let row = out.iter_mut().find(|r| {
            let rh = r.rect.h.max(1.0);
            let v_overlap = (r.rect.bottom().min(l.rect.bottom()) - r.rect.y.max(l.rect.y)).max(0.0);
            let gap = l.rect.x - r.rect.right();
            r.lang == l.lang && v_overlap >= 0.55 * rh.min(h) && (0.7..=1.45).contains(&(h / rh)) && gap < 2.2 * rh.max(h) && gap > -0.5 * rh
        });
        match row {
            Some(r) => {
                let sep = if l.lang == OcrLang::Ja { "" } else { " " };
                r.text = format!("{}{sep}{}", r.text, l.text);
                r.rect = r.rect.union(&l.rect);
            }
            None => out.push(l),
        }
    }
    out
}

pub fn group_lines(lines: Vec<RawLine>, width: u32, height: u32, ignore_bottom: f32) -> Vec<(String, OcrLang, Rect, f32)> {
    let cut = height as f32 * (1.0 - ignore_bottom.clamp(0.0, 0.9));
    let mut cleaned: Vec<RawLine> = join_row_fragments(lines)
        .into_iter()
        .filter(|l| l.rect.y + l.rect.h * 0.5 < cut)
        .map(|l| RawLine { text: if l.lang == OcrLang::Ja { clean_japanese(&l.text) } else { l.text.split_whitespace().collect::<Vec<_>>().join(" ") }, ..l })
        .filter(|l| plausible(&l.text, l.lang))
        .collect();
    let ja: Vec<Rect> = cleaned.iter().filter(|l| l.lang == OcrLang::Ja).map(|l| l.rect).collect();
    cleaned.retain(|l| l.lang == OcrLang::Ja || !ja.iter().any(|r| r.overlap_ratio(&l.rect) > 0.3));
    cleaned.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));

    struct B {
        lines: Vec<String>,
        lang: OcrLang,
        rect: Rect,
        heights: Vec<f32>,
    }
    let mut blocks: Vec<B> = Vec::new();
    for l in cleaned {
        let h = l.rect.h.max(1.0);
        let merged = blocks.iter_mut().rev().take(4).find(|b| {
            let last_h = *b.heights.last().unwrap_or(&h);
            let gap = l.rect.y - b.rect.bottom();
            let ratio = h / last_h;
            b.lang == l.lang
                && gap < last_h * 0.9
                && gap > -last_h * 0.5
                && (0.6..=1.65).contains(&ratio)
                && b.rect.x_overlap(&l.rect) > 0.3 * b.rect.w.min(l.rect.w)
        });
        match merged {
            Some(b) => {
                b.rect = b.rect.union(&l.rect);
                b.lines.push(l.text);
                b.heights.push(h);
            }
            None => blocks.push(B { lines: vec![l.text], lang: l.lang, rect: l.rect, heights: vec![h] }),
        }
    }
    let (w, hgt) = (width.max(1) as f32, height.max(1) as f32);
    blocks
        .into_iter()
        .map(|b| {
            let lh = b.heights.iter().sum::<f32>() / b.heights.len() as f32;
            (
                b.lines.join("\n"),
                b.lang,
                Rect { x: b.rect.x / w, y: b.rect.y / hgt, w: b.rect.w / w, h: b.rect.h / hgt },
                lh / hgt,
            )
        })
        .collect()
}

/// Estimates text and background colours inside a pixel rectangle.
///
/// How it works: pixels are split by the median luminance; text strokes cover less area than the
/// background, so the *smaller* group is the text and the larger one the background.
///
/// # Arguments
/// * `f` – frame.
/// * `r` – rectangle in pixels.
///
/// # Returns
/// `(text "#rrggbb", background "#rrggbb")`; white on black when the area is empty.
pub fn estimate_colors(f: &Frame<'_>, r: Rect) -> (String, String) {
    let x0 = r.x.max(0.0) as u32;
    let y0 = r.y.max(0.0) as u32;
    let x1 = (r.right() as u32).min(f.width);
    let y1 = (r.bottom() as u32).min(f.height);
    if x1 <= x0 || y1 <= y0 {
        return ("#ffffff".into(), "#000000".into());
    }
    let step = (((x1 - x0) * (y1 - y0)) as f32 / 6000.0).sqrt().max(1.0) as usize;
    let mut px: Vec<(f32, [f32; 3])> = Vec::new();
    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let i = (y as usize * f.width as usize + x as usize) * 4;
            let c = [f32::from(f.rgba[i]), f32::from(f.rgba[i + 1]), f32::from(f.rgba[i + 2])];
            px.push((0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2], c));
        }
    }
    let mut lumas: Vec<f32> = px.iter().map(|p| p.0).collect();
    lumas.sort_by(f32::total_cmp);
    // 2nd/98th percentiles: thin strokes may cover well under 10 % of the box.
    let lo = lumas[lumas.len() / 50];
    let hi = lumas[(lumas.len() * 49 / 50).min(lumas.len() - 1)];
    let mid = (lo + hi) / 2.0;
    let avg = |sel: &dyn Fn(f32) -> bool| -> Option<[f32; 3]> {
        let v: Vec<[f32; 3]> = px.iter().filter(|p| sel(p.0)).map(|p| p.1).collect();
        (!v.is_empty()).then(|| {
            let n = v.len() as f32;
            [v.iter().map(|c| c[0]).sum::<f32>() / n, v.iter().map(|c| c[1]).sum::<f32>() / n, v.iter().map(|c| c[2]).sum::<f32>() / n]
        })
    };
    let dark_n = px.iter().filter(|p| p.0 < mid).count();
    let light_n = px.len() - dark_n;
    let dark = avg(&|l| l < mid).unwrap_or([0.0; 3]);
    let light = avg(&|l| l >= mid).unwrap_or([255.0; 3]);
    let hex = |c: [f32; 3]| format!("#{:02x}{:02x}{:02x}", c[0] as u8, c[1] as u8, c[2] as u8);
    if hi - lo < 25.0 {
        // Low contrast area: fall back to readable defaults.
        return ("#ffffff".into(), "#000000".into());
    }
    if light_n <= dark_n {
        (hex(light), hex(dark))
    } else {
        (hex(dark), hex(light))
    }
}

/// Per-session OCR state: last signature and result for change detection.
#[derive(Default)]
struct Memo {
    signature: Vec<u8>,
    result: Option<OcrResult>,
    /// Recently recognised frames (also from look-ahead): signature → blocks. Newest last.
    cache: std::collections::VecDeque<(Vec<u8>, Vec<OcrBlock>)>,
}

/// How many recognised frames are kept for instant reuse.
const CACHE_FRAMES: usize = 96;

/// Signature distance under which two frames are considered the same picture.
const SAME_FRAME: f32 = 2.5;

/// OCR service (engine worker + memo). Cheap to share via `Arc`.
pub struct OcrService {
    memo: Mutex<Memo>,
    #[cfg(windows)]
    engine: winrt::Worker,
}

impl OcrService {
    /// Starts the OCR worker thread (Windows) or a stub (other platforms).
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            memo: Mutex::new(Memo::default()),
            #[cfg(windows)]
            engine: winrt::Worker::spawn(),
        })
    }

    /// Reports installed recognisers.
    pub async fn status(&self) -> OcrStatus {
        #[cfg(windows)]
        {
            let installed = self.engine.languages().await.unwrap_or_default();
            let has = |p: &str| installed.iter().any(|t| t.to_lowercase().starts_with(p));
            OcrStatus { supported: true, japanese: has("ja"), english: has("en"), installed }
        }
        #[cfg(not(windows))]
        {
            OcrStatus { supported: false, installed: vec![], japanese: false, english: false }
        }
    }

    /// Recognises text in a frame.
    ///
    /// # Arguments
    /// * `frame` – RGBA frame.
    /// * `langs` – recognisers to run.
    /// * `ignore_bottom` – fraction of the frame bottom to skip.
    /// * `force` – bypass the unchanged-frame shortcut.
    /// * `ahead` – look-ahead frame: recognise into the cache without touching the live "last frame".
    ///
    /// # Errors
    /// [`AppError::Ocr`] on invalid frames, missing recognisers or engine failures.
    pub async fn recognize(&self, frame: Frame<'_>, langs: &[OcrLang], ignore_bottom: f32, force: bool, ahead: bool) -> AppResult<OcrResult> {
        let started = Instant::now();
        frame.validate()?;
        let sig = frame_signature(&frame);
        {
            let mut memo = self.memo.lock();
            if !force && !ahead && signature_diff(&memo.signature, &sig) < SAME_FRAME {
                if let Some(prev) = &memo.result {
                    return Ok(OcrResult { unchanged: true, elapsed_ms: started.elapsed().as_millis() as u32, ..prev.clone() });
                }
            }
            // A frame already recognised (typically by look-ahead) is answered instantly.
            if let Some(blocks) = memo.cache.iter().rev().find(|(s, _)| signature_diff(s, &sig) < SAME_FRAME).map(|(_, b)| b.clone()) {
                let result = OcrResult { blocks, unchanged: false, elapsed_ms: started.elapsed().as_millis() as u32 };
                if !ahead {
                    memo.signature = sig;
                    memo.result = Some(result.clone());
                }
                return Ok(result);
            }
        }
        let raw = self.run_engine(&frame, langs).await?;
        let blocks: Vec<OcrBlock> = group_lines(raw, frame.width, frame.height, ignore_bottom)
            .into_iter()
            .map(|(text, lang, rect, line_height)| {
                let px = Rect { x: rect.x * frame.width as f32, y: rect.y * frame.height as f32, w: rect.w * frame.width as f32, h: rect.h * frame.height as f32 };
                let (color, outline) = estimate_colors(&frame, px);
                OcrBlock { text, lang, rect, line_height, color, outline }
            })
            .collect();
        let result = OcrResult { blocks: blocks.clone(), unchanged: false, elapsed_ms: started.elapsed().as_millis() as u32 };
        let mut memo = self.memo.lock();
        memo.cache.push_back((sig.clone(), blocks));
        while memo.cache.len() > CACHE_FRAMES {
            memo.cache.pop_front();
        }
        if !ahead {
            memo.signature = sig;
            memo.result = Some(result.clone());
        }
        Ok(result)
    }

    /// Forgets the previous frame (call when switching episodes).
    pub fn reset(&self) {
        *self.memo.lock() = Memo::default();
    }

    /// Runs the platform engine.
    #[cfg(windows)]
    async fn run_engine(&self, frame: &Frame<'_>, langs: &[OcrLang]) -> AppResult<Vec<RawLine>> {
        self.engine.recognize(frame.to_gray(), frame.width, frame.height, langs.to_vec()).await
    }

    /// Stub for non-Windows platforms.
    #[cfg(not(windows))]
    async fn run_engine(&self, _frame: &Frame<'_>, _langs: &[OcrLang]) -> AppResult<Vec<RawLine>> {
        Err(AppError::Ocr("OCR доступен только в Windows".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f32, y: f32, w: f32, h: f32, lang: OcrLang) -> RawLine {
        RawLine { text: text.into(), rect: Rect { x, y, w, h }, lang }
    }

    #[test]
    fn cleans_japanese_spacing() {
        assert_eq!(clean_japanese(" 東 京 タ ワー "), "東京タワー");
        assert_eq!(clean_japanese("第 3 話"), "第3話");
        assert_eq!(clean_japanese("ABC DEF"), "ABC DEF");
    }

    #[test]
    fn plausibility_filters() {
        assert!(plausible("東京", OcrLang::Ja));
        assert!(!plausible("ab", OcrLang::Ja));
        assert!(plausible("Hello world", OcrLang::En));
        assert!(!plausible("1|!l", OcrLang::En));
        assert!(!plausible("   ", OcrLang::En));
    }

    #[test]
    fn joins_fragments_of_one_row() {
        let rows = join_row_fragments(vec![
            line("WORLD", 260.0, 102.0, 120.0, 38.0, OcrLang::En),
            line("HELLO", 100.0, 100.0, 130.0, 40.0, OcrLang::En),
            line("東京", 100.0, 300.0, 80.0, 40.0, OcrLang::Ja),
            line("タワー", 200.0, 300.0, 120.0, 40.0, OcrLang::Ja),
            line("far away", 1000.0, 100.0, 100.0, 40.0, OcrLang::En),
        ]);
        let mut texts: Vec<_> = rows.iter().map(|r| r.text.as_str()).collect();
        texts.sort();
        assert_eq!(texts, vec!["HELLO WORLD", "far away", "東京タワー"]);
    }

    #[test]
    fn groups_adjacent_lines_and_drops_overlapping_english() {
        let lines = vec![
            line("つ づ く", 100.0, 100.0, 200.0, 40.0, OcrLang::Ja),
            line("次 回 予 告", 110.0, 145.0, 180.0, 40.0, OcrLang::Ja),
            line("junk text here", 100.0, 100.0, 200.0, 40.0, OcrLang::En),
            line("NEXT EPISODE", 600.0, 500.0, 300.0, 30.0, OcrLang::En),
            line("subtitle at bottom", 300.0, 680.0, 400.0, 30.0, OcrLang::En),
        ];
        let blocks = group_lines(lines, 1280, 720, 0.1);
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(blocks[0].0, "つづく\n次回予告");
        assert_eq!(blocks[0].1, OcrLang::Ja);
        assert!((blocks[0].2.y - 100.0 / 720.0).abs() < 1e-4);
        assert_eq!(blocks[1].0, "NEXT EPISODE");
    }

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        (0..w * h).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect()
    }

    #[test]
    fn signatures_detect_change() {
        let a = solid(64, 36, [10, 10, 10]);
        let b = solid(64, 36, [200, 200, 200]);
        let fa = Frame { width: 64, height: 36, rgba: &a };
        let fb = Frame { width: 64, height: 36, rgba: &b };
        assert_eq!(signature_diff(&frame_signature(&fa), &frame_signature(&fa)), 0.0);
        assert!(signature_diff(&frame_signature(&fa), &frame_signature(&fb)) > 100.0);
        assert_eq!(signature_diff(&[1], &[1, 2]), f32::MAX);
    }

    #[test]
    fn estimates_minority_colour_as_text() {
        // Dark-blue background with a thin yellow stripe ("text").
        let (w, h) = (100u32, 40u32);
        let mut px = solid(w, h, [10, 20, 80]);
        for y in 18..22 {
            for x in 10..90 {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 3].copy_from_slice(&[250, 220, 40]);
            }
        }
        let f = Frame { width: w, height: h, rgba: &px };
        let (fg, bg) = estimate_colors(&f, Rect { x: 0.0, y: 0.0, w: 100.0, h: 40.0 });
        assert_eq!(fg, "#fadc28");
        assert_eq!(bg, "#0a1450");
        let flat = solid(10, 10, [128, 128, 128]);
        let f = Frame { width: 10, height: 10, rgba: &flat };
        assert_eq!(estimate_colors(&f, Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }).0, "#ffffff");
    }

    #[test]
    fn frame_validation() {
        let px = vec![0u8; 15];
        assert!(Frame { width: 2, height: 2, rgba: &px }.validate().is_err());
        let px = vec![0u8; 16];
        assert!(Frame { width: 2, height: 2, rgba: &px }.validate().is_ok());
    }
}
