//! The microphone, only between `start` and `stop`.
use crate::hear::{LONGEST, RATE};
use crate::Post;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::*;

/// Which recording is running; any change ends it.
static NOW: AtomicU32 = AtomicU32::new(0);

/// Record until `stop`. `level` hears how loud it is, 0–1, some twelve times a second; `done` gets the samples.
pub fn start(level: Post<f32>, done: Post<Result<Vec<f32>>>) {
    let me = NOW.fetch_add(1, Relaxed) + 1;
    crate::util::thread("microphone", move || done(record(me, &level)));
}
pub fn stop() {
    NOW.fetch_add(1, Relaxed);
}

fn record(me: u32, level: &Post<f32>) -> Result<Vec<f32>> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = e.GetDefaultAudioEndpoint(eCapture, eCommunications)?.Activate(CLSCTX_ALL, None)?;
        // Windows turns whatever the microphone gives into what the recogniser wants.
        let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 };
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 5_000_000, 0, &f, None)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let mut all: Vec<f32> = Vec::with_capacity(RATE as usize * 10);
        let mut told = 0;
        loop {
            // What was said just before the end is still on its way.
            let last = NOW.load(Relaxed) != me || all.len() >= LONGEST;
            std::thread::sleep(Duration::from_millis(if last { 60 } else { 20 }));
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    all.resize(all.len() + n as usize, 0.0);
                } else {
                    all.extend_from_slice(std::slice::from_raw_parts(p as *const f32, n as usize));
                }
                cap.ReleaseBuffer(n)?;
            }
            if last {
                break;
            }
            if all.len() - told > RATE as usize / 12 {
                level(loudness(&all[told..]));
                told = all.len();
            }
        }
        c.Stop()?;
        all.truncate(LONGEST);
        Ok(all)
    }
}

/// How loud it seems: from -55 dB, where a quiet room is, to -15 dB.
fn loudness(s: &[f32]) -> f32 {
    let power = s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32;
    ((10.0 * power.max(1e-9).log10() + 55.0) / 40.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn louder_is_more() {
        let tone = |a: f32| (0..1600).map(|i| (i as f32 * 0.2).sin() * a).collect::<Vec<_>>();
        assert_eq!((loudness(&[]), loudness(&tone(0.0)), loudness(&tone(1.0))), (0.0, 0.0, 1.0));
        assert!(loudness(&tone(0.02)) > 0.1 && loudness(&tone(0.1)) > loudness(&tone(0.02)));
    }
}
