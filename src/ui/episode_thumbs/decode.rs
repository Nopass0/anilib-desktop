use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::{GUID, HSTRING, PROPVARIANT},
};

struct Startup;

impl Drop for Startup {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub(super) fn frame(url: &str, episode_id: i64) -> windows::core::Result<image::DynamicImage> {
    let hash = (episode_id as u32).wrapping_mul(2_654_435_761);
    let fraction = 0.3 + f64::from((hash ^ (hash >> 16)) % 1000) / 2500.0;
    decode(url, |duration| (duration as f64 * fraction) as i64)
        .map(|image| image.resize_to_fill(384, 216, image::imageops::FilterType::Triangle))
}

pub(in crate::ui) fn screenshot(
    url: &str,
    seconds: f64,
) -> windows::core::Result<image::DynamicImage> {
    decode(url, |duration| {
        ((seconds.max(0.0) * 10_000_000.0) as i64).min(duration.saturating_sub(1_000_000) as i64)
    })
}

fn decode(
    url: &str,
    position: impl FnOnce(u64) -> i64,
) -> windows::core::Result<image::DynamicImage> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        if let Err(error) = MFStartup(MF_VERSION, 0) {
            CoUninitialize();
            return Err(error);
        }
        let _startup = Startup;
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(url), &attrs)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(stream, true)?;
        let format = MFCreateMediaType()?;
        format.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        format.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(stream, None, &format)?;
        let duration = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
        let duration = u64::try_from(&duration)
            .or_else(|_| i64::try_from(&duration).map(|ticks| ticks.max(0) as u64))?;
        let target = position(duration);
        reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(target))?;
        for _ in 0..240 {
            let mut sample = None;
            let mut ticks = 0;
            let mut flags = 0;
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut ticks),
                Some(&mut sample),
            )?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            if let Some(sample) = sample
                && ticks >= target
            {
                let format = reader.GetCurrentMediaType(stream)?;
                let size = format.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (w, h) = ((size >> 32) as u32, size as u32);
                if w == 0 || h == 0 || w > 4096 || h > 4096 {
                    break;
                }
                let stride = format
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map(|stride| stride as i32)
                    .unwrap_or_else(|_| (w * 4) as i32);
                let pitch = stride.unsigned_abs() as usize;
                let buffer = sample.ConvertToContiguousBuffer()?;
                let mut pointer = std::ptr::null_mut();
                let mut len = 0;
                buffer.Lock(&mut pointer, None, Some(&mut len))?;
                let image = if !pointer.is_null()
                    && pitch >= w as usize * 4
                    && pitch * h as usize <= len as usize
                {
                    let pixels = std::slice::from_raw_parts(pointer, len as usize);
                    Some(image::RgbImage::from_fn(w, h, |x, y| {
                        let row = if stride < 0 { h - 1 - y } else { y } as usize;
                        let i = row * pitch + x as usize * 4;
                        image::Rgb([pixels[i + 2], pixels[i + 1], pixels[i]])
                    }))
                } else {
                    None
                };
                buffer.Unlock()?;
                if let Some(image) = image {
                    return Ok(image::DynamicImage::ImageRgb8(image));
                }
            }
        }
    }
    Err(windows::core::Error::empty())
}

#[cfg(test)]
#[test]
#[ignore = "requires ANILIB_SMOKE_MP4 pointing to a colorful local MP4"]
fn native_preview_uses_decoded_video_pixels() {
    use anilib_native::{
        events::NullSink,
        media::{MediaManager, MediaTuning},
    };
    let input = std::env::var("ANILIB_SMOKE_MP4").expect("test clip");
    let preview = frame(&input, 9001).unwrap().into_rgb8();
    assert_eq!(preview.dimensions(), (384, 216));
    assert!(
        preview
            .pixels()
            .filter(|pixel| { pixel.0.iter().max().unwrap() - pixel.0.iter().min().unwrap() > 50 })
            .count()
            > 500
    );
    let temp = tempfile::tempdir().unwrap();
    let manager = MediaManager::new(
        temp.path().join("video"),
        temp.path().join("downloads"),
        &temp.path().join("downloads.json"),
        MediaTuning::default(),
        std::sync::Arc::new(NullSink),
    );
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 74)
        .encode_image(&preview)
        .unwrap();
    manager.save_thumb(9001, &jpeg).unwrap();
    assert_eq!(manager.existing_thumbs(&[9001, 9002]), [9001]);
}
