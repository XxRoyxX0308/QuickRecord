//! Hears what the computer plays, or what a microphone picks up.

use crate::clock::{Clock, SECOND, now};
use crate::system::{self, explain, text};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{HSTRING, Result};

/// Samples per second. All sound is in stereo.
pub const RATE: u32 = 48_000;

pub type Sample = [f32; 2];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Everything that comes out of the speakers.
    Computer,
    /// The one with this id, or the one that Windows uses by default.
    Microphone(Option<String>),
}

/// Listens until it is dropped.
pub struct Listener(Arc<Shared>);

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// The loudest sample since somebody asked.
    peak: Mutex<f32>,
    problem: Mutex<Option<String>>,
    recording: Mutex<Option<(Arc<Clock>, Track)>>,
}

impl Listener {
    pub fn open(source: Source) -> Listener {
        let shared = Arc::new(Shared::default());
        let listener = Listener(shared.clone());
        std::thread::spawn(move || {
            system::start();
            while !shared.stop.load(Relaxed) {
                // Comes back when the device is gone, or when another one is the default now.
                let result = listen(&source, &shared);
                let problem = result.err().map(|error| match source {
                    Source::Computer => explain("Could not hear the computer", &error),
                    Source::Microphone(_) => explain("Could not use the microphone", &error),
                });
                if problem.is_some() {
                    std::thread::sleep(Duration::from_millis(500));
                }
                *shared.problem.lock().unwrap() = problem;
            }
        });
        listener
    }

    /// The loudest it has been since the last call, from 0 to 1.
    pub fn take_peak(&self) -> f32 {
        std::mem::take(&mut *self.0.peak.lock().unwrap())
    }

    pub fn problem(&self) -> Option<String> {
        self.0.problem.lock().unwrap().clone()
    }

    /// From now on, keeps all sound for a recording.
    pub fn record(&self, clock: Arc<Clock>) {
        *self.0.recording.lock().unwrap() = Some((clock, Track::default()));
    }

    /// Adds the sound of this part of the recording to `out`, and forgets it.
    pub fn mix_into(&self, from: i64, out: &mut [Sample]) {
        if let Some((_, track)) = &mut *self.0.recording.lock().unwrap() {
            track.mix_into(from, out);
        }
    }

    pub fn stop_recording(&self) {
        *self.0.recording.lock().unwrap() = None;
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

impl Shared {
    fn hear(&self, moment: i64, sound: &[Sample]) {
        let loudest = sound.iter().flatten().fold(0.0f32, |a, b| a.max(b.abs()));
        let mut peak = self.peak.lock().unwrap();
        *peak = peak.max(loudest);
        drop(peak);
        if let Some((clock, track)) = &mut *self.recording.lock().unwrap()
            && let Some(time) = clock.at(moment)
        {
            track.push(time * RATE as i64 / SECOND, sound);
        }
    }
}

fn listen(source: &Source, shared: &Shared) -> Result<()> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let (direction, own_choice, flags) = match source {
            Source::Computer => (eRender, None, AUDCLNT_STREAMFLAGS_LOOPBACK),
            Source::Microphone(id) => (eCapture, id.as_ref(), 0),
        };
        let device = match own_choice {
            Some(id) => devices.GetDevice(&HSTRING::from(id))?,
            None => devices.GetDefaultAudioEndpoint(direction, eConsole)?,
        };
        let id = text(device.GetId()?);

        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // Windows turns whatever the device uses into this format.
        let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            flags | convert,
            SECOND / 5,
            0,
            &format,
            None,
        )?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        *shared.problem.lock().unwrap() = None;

        let mut checked = Instant::now();
        while !shared.stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                let mut moment = 0;
                capture.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut moment))?;
                if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 || moment == 0 {
                    moment = now() as u64;
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    shared.hear(moment as i64, &vec![[0.0; 2]; count as usize]);
                } else {
                    let sound = std::slice::from_raw_parts(data.cast::<Sample>(), count as usize);
                    shared.hear(moment as i64, sound);
                }
                capture.ReleaseBuffer(count)?;
            }
            // Follows along when headphones are plugged in.
            if own_choice.is_none() && checked.elapsed() > Duration::from_secs(1) {
                checked = Instant::now();
                let device = devices.GetDefaultAudioEndpoint(direction, eConsole)?;
                if text(device.GetId()?) != id {
                    break;
                }
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

/// Sound on its way into the recording. Every packet is put where it belongs in time, because
/// speakers are silent now and then, and because no two devices count seconds equally fast.
#[derive(Default)]
struct Track {
    /// Position of the first sample that is kept, in samples since the recording began.
    start: i64,
    samples: VecDeque<Sample>,
    /// How much later than its place the sound arrives, on average.
    late: f32,
}

impl Track {
    /// More than this is a real gap, and not just a device that counts differently.
    const GAP: i64 = RATE as i64 / 25;
    /// Less than this cannot be noticed.
    const NEAR: f32 = RATE as f32 / 250.0;

    fn push(&mut self, at: i64, sound: &[Sample]) {
        let late = at - (self.start + self.samples.len() as i64);
        if late.abs() > Track::GAP {
            self.late = 0.0;
            if late > 0 {
                let silence = std::iter::repeat_n([0.0; 2], late as usize);
                self.samples.extend(silence);
            }
            let skip = (-late).clamp(0, sound.len() as i64) as usize;
            self.samples.extend(&sound[skip..]);
            return;
        }
        self.late += (late as f32 - self.late) * 0.05;
        if self.late.abs() < Track::NEAR || sound.len() < 2 {
            self.samples.extend(sound);
            return;
        }
        // Plays this packet one sample longer or shorter, which nobody can hear.
        let change = self.late.signum();
        self.late -= change;
        let length = (sound.len() as i64 + change as i64) as usize;
        let step = (sound.len() - 1) as f32 / (length - 1).max(1) as f32;
        self.samples.extend((0..length).map(|i| {
            let place = i as f32 * step;
            let first = (place as usize).min(sound.len() - 2);
            let (a, b, share) = (sound[first], sound[first + 1], place - first as f32);
            [0, 1].map(|side| a[side] + (b[side] - a[side]) * share)
        }));
    }

    fn mix_into(&mut self, from: i64, out: &mut [Sample]) {
        let old = (from - self.start).clamp(0, self.samples.len() as i64);
        self.samples.drain(..old as usize);
        self.start = self.start.max(from).max(self.start + old);
        let skip = (self.start - from).clamp(0, out.len() as i64) as usize;
        let count = (out.len() - skip).min(self.samples.len());
        for (sum, sample) in out[skip..].iter_mut().zip(self.samples.drain(..count)) {
            sum[0] += sample[0];
            sum[1] += sample[1];
        }
        self.start = self.start.max(from + out.len() as i64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKET: usize = 480;

    fn packet(value: f32) -> Vec<Sample> {
        vec![[value; 2]; PACKET]
    }

    fn take(track: &mut Track, from: i64, count: usize) -> Vec<f32> {
        let mut out = vec![[0.0; 2]; count];
        track.mix_into(from, &mut out);
        out.iter().map(|sample| sample[0]).collect()
    }

    #[test]
    fn silence_fills_gaps() {
        let mut track = Track::default();
        track.push(0, &packet(0.5));
        track.push(10_000, &packet(0.25));
        let sound = take(&mut track, 0, 12_000);
        assert!(sound[..480].iter().all(|s| *s == 0.5));
        assert!(sound[480..10_000].iter().all(|s| *s == 0.0));
        assert!(sound[10_000..10_480].iter().all(|s| *s == 0.25));
        assert!(sound[10_480..].iter().all(|s| *s == 0.0));
        // Whatever comes too late is left out, and the rest stays in place.
        track.push(9_000, &packet(1.0));
        track.push(20_000, &packet(0.75));
        let sound = take(&mut track, 12_000, 9_000);
        assert!(sound[..8_000].iter().all(|s| *s == 0.0));
        assert!(sound[8_000..8_480].iter().all(|s| *s == 0.75));
    }

    #[test]
    fn sound_from_before_the_start_is_cut_off() {
        let mut track = Track::default();
        track.push(-5_000, &packet(1.0));
        track.push(0, &packet(0.5));
        assert_eq!(take(&mut track, 0, 480), vec![0.5; 480]);
    }

    #[test]
    fn a_device_that_counts_differently_stays_in_time() {
        for speed in [0.9998, 1.0002] {
            let mut track = Track::default();
            let mut read = 0;
            // Ten minutes of a tone, whose place in time is known everywhere.
            for i in 0..60_000 {
                let tone = |n: usize| {
                    let time = (i * PACKET + n) as f64 * speed;
                    [(time / 2000.0 * std::f64::consts::TAU).sin() as f32; 2]
                };
                let sound: Vec<_> = (0..PACKET).map(tone).collect();
                let jitter = (i * 7919 % 97) as i64 - 48;
                track.push(((i * PACKET) as f64 * speed) as i64 + jitter, &sound);
                if i % 100 == 99 {
                    let sound = take(&mut track, read, 30_000);
                    let wrong = |(n, sample): (usize, &f32)| {
                        let time = (read + n as i64) as f64;
                        (time / 2000.0 * std::f64::consts::TAU).sin() as f32 - sample
                    };
                    let worst = sound
                        .iter()
                        .enumerate()
                        .map(wrong)
                        .fold(0.0f32, |a, b| a.max(b.abs()));
                    // The tone moves by this much in 8 milliseconds.
                    assert!(worst < 1.2, "{worst} after {i}");
                    read += 30_000;
                }
            }
            let left = track.start + track.samples.len() as i64;
            let expected = (60_000 * PACKET) as f64 * speed;
            assert!((left as f64 - expected).abs() < 400.0, "{left} {expected}");
        }
    }
}
