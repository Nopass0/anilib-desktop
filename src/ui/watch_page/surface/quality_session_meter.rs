//! Read-only stereo peak samples from this fixture process on Windows.
//! Never reads the device-wide mix and never captures or saves audio.

use windows::{
    Win32::{
        Media::Audio::{
            AudioSessionStateActive, Endpoints::IAudioMeterInformation, IAudioSessionControl2,
            IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{HRESULT, Interface},
};

pub(super) fn own_stereo_peaks() -> Result<[f32; 2], &'static str> {
    // All COM handles stay on the same initialized UI thread for this sample.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|_| "device enumerator not available")?;
        let device = devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(|_| "no default multimedia render endpoint")?;
        let manager: IAudioSessionManager2 = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|_| "audio session manager not available")?;
        let sessions = manager
            .GetSessionEnumerator()
            .map_err(|_| "audio sessions not available")?;
        let count = sessions
            .GetCount()
            .map_err(|_| "session count not available")?;
        if !(0..=128).contains(&count) {
            return Err("too many audio sessions for the fixture");
        }
        let mut meter: Option<IAudioMeterInformation> = None;
        for i in 0..count {
            let Ok(session) = sessions.GetSession(i) else {
                continue;
            };
            if session.GetState().ok() != Some(AudioSessionStateActive) {
                continue;
            }
            let Ok(owner) = session.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let mut pid = 0;
            let status = (owner.vtable().GetProcessId)(owner.as_raw(), &mut pid);
            // Success-class AUDCLNT_S_NO_SINGLE_PROCESS is not ownership proof.
            if status != HRESULT(0) || pid != std::process::id() {
                continue;
            }
            if meter.is_some() {
                return Err("multiple active sessions belong to the fixture");
            }
            meter = Some(
                session
                    .cast()
                    .map_err(|_| "fixture session has no peak meter")?,
            );
        }
        let meter = meter.ok_or("no active render session belongs to the fixture")?;
        if meter.GetMeteringChannelCount().ok() != Some(2) {
            return Err("fixture session meter is not stereo");
        }
        let mut peaks = [0.0; 2];
        meter
            .GetChannelsPeakValues(&mut peaks)
            .map_err(|_| "fixture channel peaks not available")?;
        if peaks
            .iter()
            .all(|peak| peak.is_finite() && (0.0..=1.0).contains(peak))
        {
            Ok(peaks)
        } else {
            Err("fixture channel peaks are invalid")
        }
    }
}
