//! WASAPI capture (system loopback + microphone), mixed to 48 kHz s16le and written to the ffmpeg
//! pipe on a wall-clock timeline (gaps become silence). With split tracks the pipe carries four
//! channels: game L/R then microphone L/R.
use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, PCWSTR};

pub const RATE: u32 = 48_000;
const CUSHION: f64 = CUSHION_FRAMES as f64 / RATE as f64; // seconds the writer lags behind real time
const CUSHION_FRAMES: usize = (RATE as usize) * 60 / 1000;
const PRIME_FRAMES: usize = (RATE as usize) * 30 / 1000;
const MAX_QUEUE_FRAMES: usize = (RATE as usize) * 200 / 1000;
const KEEP_FRAMES: usize = (RATE as usize) * 60 / 1000;

#[derive(Default)]
pub struct Queue {
    samples: VecDeque<f32>,
    primed: bool,
}

impl Queue {
    pub fn push(&mut self, data: &[f32], volume: f32) {
        self.samples.extend(data.iter().map(|s| s * volume));
        let frames = self.samples.len() / 2;
        if frames > MAX_QUEUE_FRAMES {
            let drop = (frames - KEEP_FRAMES) * 2;
            self.samples.drain(..drop);
        }
    }

    /// Mix up to `frames` frames into `out` (interleaved stereo). Starved queues wait until they
    /// have a small cushion again so jitter doesn't turn into crackle.
    pub fn mix_into(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        if !self.primed {
            if self.samples.len() / 2 < PRIME_FRAMES {
                return;
            }
            self.primed = true;
            // the writer runs CUSHION behind real time, but this audio waited only PRIME to start:
            // pad the difference so it lands where it was captured instead of early
            let pad = CUSHION_FRAMES.saturating_sub(PRIME_FRAMES) * 2;
            for _ in 0..pad {
                self.samples.push_front(0.0);
            }
        }
        let take = frames.min(self.samples.len() / 2);
        for (i, s) in self.samples.drain(..take * 2).enumerate() {
            out[i] += s;
        }
        if take < frames {
            self.primed = false;
        }
    }
}

/// Interleave the game and mic buses (stereo each) into the pipe layout.
pub fn interleave(game: &[f32], mic: &[f32], channels: u16, out: &mut Vec<f32>) {
    out.clear();
    if channels == 4 {
        for (g, m) in game.chunks(2).zip(mic.chunks(2)) {
            out.extend_from_slice(&[g[0], g[1], m[0], m[1]]);
        }
    } else {
        out.extend(game.iter().zip(mic.iter()).map(|(g, m)| g + m));
    }
}

pub fn to_s16le(mix: &[f32], out: &mut Vec<u8>) {
    out.clear();
    for s in mix {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
}

#[derive(Clone)]
pub struct SourceSpec {
    pub loopback: bool,
    /// Endpoint id; empty = default device (followed when it changes).
    pub device: String,
    pub volume: f32,
    /// 0 = game/system bus, 1 = microphone bus.
    pub bus: usize,
}

pub struct AudioEngine {
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
    /// Peak level per bus since the last `levels()` call.
    peak: Arc<Mutex<[f32; 2]>>,
}

impl AudioEngine {
    /// `origin` is the moment that sample 0 stands for (the video timestamps use the same moment).
    pub fn start(sources: Vec<SourceSpec>, channels: u16, mut sink: impl Write + Send + 'static, origin: Instant) -> AudioEngine {
        let stop = Arc::new(AtomicBool::new(false));
        let queues: Vec<(usize, Arc<Mutex<Queue>>)> = sources.iter().map(|s| (s.bus.min(1), Arc::new(Mutex::new(Queue::default())))).collect();
        let peak = Arc::new(Mutex::new([0f32; 2]));
        let mut threads = Vec::new();
        for (i, spec) in sources.into_iter().enumerate() {
            let q = queues[i].1.clone();
            let stop = stop.clone();
            let peak = peak.clone();
            threads.push(std::thread::spawn(move || capture_loop(spec, q, stop, peak)));
        }
        let stop2 = stop.clone();
        threads.push(std::thread::spawn(move || {
            let start = origin;
            let mut written: u64 = 0;
            let mut buses: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
            let mut mix: Vec<f32> = Vec::new();
            let mut bytes: Vec<u8> = Vec::new();
            while !stop2.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let t = start.elapsed().as_secs_f64() - CUSHION;
                if t <= 0.0 {
                    continue;
                }
                let target = (t * RATE as f64) as u64;
                let frames = target.saturating_sub(written) as usize;
                if frames == 0 {
                    continue;
                }
                for b in buses.iter_mut() {
                    b.clear();
                    b.resize(frames * 2, 0.0);
                }
                for (bus, q) in &queues {
                    if let Ok(mut q) = q.lock() {
                        q.mix_into(&mut buses[*bus]);
                    }
                }
                interleave(&buses[0], &buses[1], channels, &mut mix);
                to_s16le(&mix, &mut bytes);
                if sink.write_all(&bytes).is_err() {
                    break;
                }
                written += frames as u64;
            }
            stop2.store(true, Ordering::Relaxed);
        }));
        AudioEngine { stop, threads, peak }
    }

    /// Peak levels (0..1) of the game and microphone buses since the last call.
    pub fn levels(&self) -> [f32; 2] {
        self.peak.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default()
    }

    pub fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads {
            let _ = t.join();
        }
    }
}

fn capture_loop(spec: SourceSpec, queue: Arc<Mutex<Queue>>, stop: Arc<AtomicBool>, peak: Arc<Mutex<[f32; 2]>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    while !stop.load(Ordering::Relaxed) {
        // run until the device goes away, then retry (default device switch, unplug, ...)
        let _ = unsafe { run_device(&spec, &queue, &stop, &peak) };
        for _ in 0..20 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    unsafe { CoUninitialize() };
}

unsafe fn device_id(device: &IMMDevice) -> String {
    unsafe {
        match device.GetId() {
            Ok(id) => {
                let s = id.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id.0 as *const _));
                s
            }
            Err(_) => String::new(),
        }
    }
}

unsafe fn default_id(enumerator: &IMMDeviceEnumerator, flow: EDataFlow) -> String {
    unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole).map(|d| device_id(&d)).unwrap_or_default() }
}

unsafe fn run_device(spec: &SourceSpec, queue: &Mutex<Queue>, stop: &AtomicBool, peak: &Mutex<[f32; 2]>) -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let flow = if spec.loopback { eRender } else { eCapture };
        let follow_default = spec.device.is_empty();
        let device = if follow_default {
            enumerator.GetDefaultAudioEndpoint(flow, eConsole)?
        } else {
            enumerator.GetDevice(&HSTRING::from(spec.device.as_str()))?
        };
        let opened = device_id(&device);
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = windows::Win32::Media::Audio::WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if spec.loopback {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut scratch: Vec<f32> = Vec::new();
        let mut checked = Instant::now();
        let result = loop {
            if stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            // Windows doesn't move a running stream when the default device changes: reopen on the new one.
            if follow_default && checked.elapsed() >= Duration::from_secs(2) {
                checked = Instant::now();
                let now = default_id(&enumerator, flow);
                if !now.is_empty() && now != opened {
                    break Ok(());
                }
            }
            std::thread::sleep(Duration::from_millis(5));
            let mut next = match capture.GetNextPacketSize() {
                Ok(n) => n,
                Err(e) => break Err(e),
            };
            while next > 0 {
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut bflags = 0u32;
                if let Err(e) = capture.GetBuffer(&mut data, &mut frames, &mut bflags, None, None) {
                    let _ = client.Stop();
                    return Err(e);
                }
                let n = frames as usize * 2;
                scratch.clear();
                if bflags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null() {
                    scratch.resize(n, 0.0);
                } else {
                    scratch.extend_from_slice(std::slice::from_raw_parts(data as *const f32, n));
                }
                let _ = capture.ReleaseBuffer(frames);
                let level = scratch.iter().fold(0f32, |m, s| m.max(s.abs())) * spec.volume;
                if let Ok(mut p) = peak.lock() {
                    let i = spec.bus.min(1);
                    p[i] = p[i].max(level);
                }
                if let Ok(mut q) = queue.lock() {
                    q.push(&scratch, spec.volume);
                }
                next = match capture.GetNextPacketSize() {
                    Ok(n) => n,
                    Err(_) => 0,
                };
            }
        };
        let _ = client.Stop();
        result
    }
}

/// Active capture (microphone) endpoints: (id, friendly name).
pub fn microphones() -> Vec<(String, String)> {
    endpoints(eCapture, "Microphone")
}

/// Active render (speaker/headphone) endpoints for loopback: (id, friendly name).
pub fn outputs() -> Vec<(String, String)> {
    endpoints(eRender, "Speakers")
}

fn endpoints(flow: EDataFlow, fallback: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return out;
        };
        let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
            return out;
        };
        let count = collection.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(device) = collection.Item(i) else { continue };
            let id_string = device_id(&device);
            if id_string.is_empty() {
                continue;
            }
            let name = device
                .OpenPropertyStore(STGM_READ)
                .and_then(|store| store.GetValue(&windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName))
                .map(|v| v.to_string())
                .unwrap_or_default();
            out.push((id_string, if name.is_empty() { fallback.into() } else { name }));
        }
    }
    let _ = PCWSTR::null();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_primes_before_playing() {
        let mut q = Queue::default();
        q.push(&vec![0.5; 2 * 100], 1.0); // 100 frames < prime
        let mut out = vec![0.0; 20];
        q.mix_into(&mut out);
        assert!(out.iter().all(|s| *s == 0.0));
        q.push(&vec![0.5; 2 * PRIME_FRAMES], 1.0);
        // after starting it first plays the padding that puts the audio back on the wall clock
        let pad = CUSHION_FRAMES - PRIME_FRAMES;
        let mut out = vec![0.0; 2 * (pad + 10)];
        q.mix_into(&mut out);
        assert!(out[..2 * pad].iter().all(|s| *s == 0.0));
        assert!(out[2 * pad..].iter().all(|s| (*s - 0.5).abs() < 1e-6));
    }

    #[test]
    fn queue_mixes_and_applies_volume() {
        let mut a = Queue::default();
        let mut b = Queue::default();
        a.push(&vec![0.25; 2 * PRIME_FRAMES], 2.0);
        b.push(&vec![0.1; 2 * PRIME_FRAMES], 1.0);
        let pad = 2 * (CUSHION_FRAMES - PRIME_FRAMES);
        let mut out = vec![0.0; pad + 8];
        a.mix_into(&mut out);
        b.mix_into(&mut out);
        assert!(out[pad..].iter().all(|s| (*s - 0.6).abs() < 1e-6));
    }

    #[test]
    fn queue_drops_excess_latency() {
        let mut q = Queue::default();
        q.push(&vec![0.0; 2 * (MAX_QUEUE_FRAMES + 10)], 1.0);
        assert_eq!(q.samples.len() / 2, KEEP_FRAMES);
    }

    #[test]
    fn interleave_split_and_mixed() {
        let game = [0.1, 0.2, 0.3, 0.4];
        let mic = [0.5, 0.6, 0.7, 0.8];
        let mut out = Vec::new();
        interleave(&game, &mic, 4, &mut out);
        assert_eq!(out, vec![0.1, 0.2, 0.5, 0.6, 0.3, 0.4, 0.7, 0.8]);
        interleave(&game, &mic, 2, &mut out);
        let want = [0.6, 0.8, 1.0, 1.2];
        assert!(out.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn s16_conversion_clamps() {
        let mut out = Vec::new();
        to_s16le(&[0.0, 1.5, -2.0, 0.5], &mut out);
        let v: Vec<i16> = out.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(v, vec![0, 32767, -32767, 16384]);
    }
}
