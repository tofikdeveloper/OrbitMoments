//! Runs the ffmpeg replay buffer, saves clips from it, manual recordings and trimming.
use crate::audio::{AudioEngine, SourceSpec};
use crate::pipeline::{self, AudioLayout, PipelineConfig, Segment, Source};
use crate::settings::{Codec, Encoder, Settings, Target};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// ffmpeg.exe next to our exe, in ./ffmpeg/, or on PATH.
pub fn find_ffmpeg() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ORBIT_MOMENTS_FFMPEG") {
        return Some(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        let dir = exe.parent().unwrap_or(Path::new("."));
        for c in [dir.join("ffmpeg.exe"), dir.join("ffmpeg").join("ffmpeg.exe")] {
            if c.exists() {
                return Some(c);
            }
        }
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join("ffmpeg.exe")).find(|p| p.exists()))
}

/// Run ffmpeg to completion; returns stderr (or None if it failed to start / exited non-zero).
pub fn run_ffmpeg(ffmpeg: &Path, args: &[String]) -> Option<String> {
    let out = Command::new(ffmpeg).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr).to_string();
    // `ffmpeg -i file` alone exits with 1 but still prints the probe; callers parse what they need.
    if out.status.success() || args.len() <= 3 { Some(text) } else { None }
}

fn run_checked(ffmpeg: &Path, args: &[String]) -> Result<(), String> {
    let out = Command::new(ffmpeg).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").to_string())
    }
}

/// Encoders that actually work on this machine for each codec, best first (software last).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct EncoderSet {
    pub h264: Vec<Encoder>,
    pub hevc: Vec<Encoder>,
    pub av1: Vec<Encoder>,
}

impl EncoderSet {
    pub fn software_only() -> EncoderSet {
        EncoderSet { h264: vec![Encoder::X264], hevc: Vec::new(), av1: Vec::new() }
    }
    pub fn get(&self, codec: Codec) -> &[Encoder] {
        match codec {
            Codec::H264 => &self.h264,
            Codec::Hevc => &self.hevc,
            Codec::Av1 => &self.av1,
        }
    }
    fn get_mut(&mut self, codec: Codec) -> &mut Vec<Encoder> {
        match codec {
            Codec::H264 => &mut self.h264,
            Codec::Hevc => &mut self.hevc,
            Codec::Av1 => &mut self.av1,
        }
    }
}

pub fn detect_encoders(ffmpeg: &Path) -> EncoderSet {
    let mut set = EncoderSet::default();
    for codec in Codec::ALL {
        for enc in [Encoder::Nvenc, Encoder::Amf, Encoder::Qsv, Encoder::X264] {
            let name = pipeline::encoder_name(&enc, codec);
            let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=black:s=320x240:r=30", "-frames:v", "3", "-c:v", name].iter().map(|s| s.to_string()).collect();
            if enc == Encoder::X264 {
                args.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            args.extend(["-f".into(), "null".into(), "-".into()]);
            if run_checked(ffmpeg, &args).is_ok() {
                set.get_mut(codec).push(enc);
            }
        }
    }
    if set.h264.is_empty() {
        set.h264.push(Encoder::X264);
    }
    set
}

/// Concrete encoder + codec: the wanted ones if they work, else the best working encoder for the
/// codec, else H.264.
pub fn pick_encoder(wanted: &Encoder, codec: Codec, set: &EncoderSet, failed: &[(Encoder, Codec)]) -> (Encoder, Codec) {
    for c in [codec, Codec::H264] {
        let available = set.get(c);
        let usable = |e: &Encoder| available.contains(e) && !failed.contains(&(e.clone(), c));
        if *wanted != Encoder::Auto && usable(wanted) {
            return (wanted.clone(), c);
        }
        if let Some(e) = available.iter().find(|e| usable(e)) {
            return (e.clone(), c);
        }
    }
    (Encoder::X264, Codec::H264)
}

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    pub starting: bool,
    pub paused: bool,
    pub recording: bool,
    pub recording_seconds: u64,
    pub encoder: String,
    pub codec: Codec,
    pub gpu_scaling: bool,
    pub tracks: u32,
    /// Peak levels (0..1) of the game and microphone audio over the last second.
    pub levels: [f32; 2],
    pub source: String,
    pub width: u32,
    pub height: u32,
    pub error: String,
    pub buffered_seconds: f64,
    pub audio: bool,
}

struct Running {
    child: Arc<Mutex<Child>>,
    audio: Option<AudioEngine>,
    alive: Arc<AtomicBool>,
    started: Instant,
    encoder: Encoder,
    codec: Codec,
}

pub struct Recording {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Vec<PathBuf>>>,
    pub started: Instant,
    pub dir: PathBuf,
    pub auto_started_buffer: bool,
    pub game: String,
}

pub struct Capture {
    pub ffmpeg: PathBuf,
    pub buffer_dir: PathBuf,
    pub work_dir: PathBuf,
    pub encoders: EncoderSet,
    pub failed: Vec<(Encoder, Codec)>,
    /// Windows 11+: Graphics Capture can hide its yellow border, so monitors may scale on the GPU.
    pub win11: bool,
    pub status: Status,
    pub stderr_tail: Arc<Mutex<Vec<String>>>,
    running: Option<Running>,
    pub recording: Option<Recording>,
    job: Option<windows::Win32::Foundation::HANDLE>,
    pub config: Option<PipelineConfig>,
}

impl Capture {
    pub fn new(ffmpeg: PathBuf, data_dir: &Path) -> Capture {
        let buffer_dir = data_dir.join("buffer");
        let work_dir = data_dir.join("work");
        let _ = std::fs::create_dir_all(&work_dir);
        Capture {
            ffmpeg,
            buffer_dir,
            work_dir,
            encoders: EncoderSet::software_only(),
            failed: Vec::new(),
            win11: crate::native::windows_build() >= 22000,
            status: Status { paused: true, ..Default::default() },
            stderr_tail: Arc::new(Mutex::new(Vec::new())),
            running: None,
            recording: None,
            job: crate::native::kill_on_close_job(),
            config: None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Did ffmpeg exit on its own? Returns (exited, ran_for).
    pub fn check_exit(&mut self) -> Option<Duration> {
        let r = self.running.as_ref()?;
        let done = r.child.lock().ok().and_then(|mut c| c.try_wait().ok().flatten()).is_some();
        if !done {
            return None;
        }
        let ran = r.started.elapsed();
        let enc = (r.encoder.clone(), r.codec);
        if let Some(r) = self.running.take() {
            r.alive.store(false, Ordering::Relaxed);
            if let Some(a) = r.audio {
                a.stop();
            }
        }
        // a GPU encoder that dies right away is marked unusable so Auto falls back
        if ran < Duration::from_secs(6) && enc.0 != Encoder::X264 && !self.failed.contains(&enc) {
            self.failed.push(enc);
        }
        let tail = self.stderr_tail.lock().map(|t| t.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" · ")).unwrap_or_default();
        self.status.running = false;
        self.status.error = if tail.is_empty() { "ffmpeg stopped".into() } else { tail };
        Some(ran)
    }

    pub fn resolve_source(settings: &Settings) -> Result<(Source, String), String> {
        // QA guard: automated tests may only ever capture their own test window into a fixture folder.
        if std::env::var_os("ORBIT_MOMENTS_QA_WINDOW_ONLY").is_some()
            && (!matches!(settings.target, Target::Window { .. }) || settings.save_folder.trim().is_empty())
        {
            return Err("qa-window-only".into());
        }
        match &settings.target {
            Target::Window { exe } => {
                let w = crate::native::find_window(exe).ok_or_else(|| format!("window-not-found:{exe}"))?;
                Ok((Source::Window { hwnd: w.hwnd, width: w.width, height: w.height }, w.title))
            }
            Target::Screen | Target::Monitor { .. } => {
                let index = match settings.target {
                    Target::Monitor { index } => index,
                    _ => 0,
                };
                let mons = crate::native::monitors();
                let m = mons.iter().find(|m| m.index == index).or(mons.first()).ok_or("no-monitor")?;
                Ok((Source::Monitor { index: m.index, hmonitor: m.hmonitor, width: m.width, height: m.height }, m.name.clone()))
            }
        }
    }

    pub fn start(&mut self, settings: &Settings) -> Result<(), String> {
        self.stop();
        let (source, label) = match Self::resolve_source(settings) {
            Ok(s) => s,
            Err(e) => {
                self.status.error = e.clone();
                return Err(e);
            }
        };
        let _ = std::fs::remove_dir_all(&self.buffer_dir);
        std::fs::create_dir_all(&self.buffer_dir).map_err(|e| e.to_string())?;
        let (encoder, codec) = pick_encoder(&settings.encoder, settings.codec, &self.encoders, &self.failed);
        let (sw, sh) = source.size();
        let (ow, oh) = pipeline::output_size(sw, sh, settings.resolution);
        let layout = match (settings.system_audio, settings.microphone) {
            (false, false) => AudioLayout::None,
            (true, true) if settings.separate_tracks => AudioLayout::Split,
            _ => AudioLayout::Stereo,
        };
        let audio = layout != AudioLayout::None;
        let gpu_scale = settings.gpu_scaling && (self.win11 || matches!(source, Source::Window { .. }));
        let mut s2 = settings.clone();
        s2.codec = codec;
        // one moment shared by the audio writer (sample 0) and the video timestamps
        let origin = Instant::now();
        let origin_us = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as i64).unwrap_or(0);
        let cfg = PipelineConfig {
            source,
            target_height: settings.resolution,
            fps: settings.fps,
            bitrate_kbps: s2.effective_bitrate_kbps(oh),
            encoder: encoder.clone(),
            codec,
            gpu_scale,
            cursor: settings.capture_cursor,
            audio: layout,
            audio_offset_ms: settings.audio_offset_ms,
            clock_origin_us: if audio { origin_us } else { 0 },
            buffer_seconds: settings.buffer_seconds,
            dir: self.buffer_dir.to_string_lossy().to_string(),
        };
        let scaled = (ow, oh) != (sw & !1, sh & !1);
        let args = pipeline::buffer_args(&cfg);
        let mut child = Command::new(&self.ffmpeg)
            .args(&args)
            .stdin(if audio { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if let Some(job) = self.job {
            crate::native::assign_to_job(job, &child);
        }
        if let Some(err) = child.stderr.take() {
            let tail = self.stderr_tail.clone();
            if let Ok(mut t) = tail.lock() {
                t.clear();
            }
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    if line.contains("unavailable") {
                        continue; // Windows 10 gfxcapture notices
                    }
                    if let Ok(mut t) = tail.lock() {
                        t.push(line);
                        if t.len() > 30 {
                            t.remove(0);
                        }
                    }
                }
            });
        }
        let audio_engine = if audio {
            let mut sources = Vec::new();
            if settings.system_audio {
                sources.push(SourceSpec { loopback: true, device: settings.system_device.clone(), volume: settings.system_volume as f32 / 100.0, bus: 0 });
            }
            if settings.microphone {
                sources.push(SourceSpec { loopback: false, device: settings.microphone_device.clone(), volume: settings.microphone_volume as f32 / 100.0, bus: 1 });
            }
            child.stdin.take().map(|stdin| AudioEngine::start(sources, layout.pipe_channels(), stdin, origin))
        } else {
            None
        };
        self.status = Status {
            running: true,
            starting: true,
            paused: false,
            recording: self.recording.is_some(),
            encoder: pipeline::encoder_name(&encoder, codec).into(),
            codec,
            gpu_scaling: scaled && (cfg.gpu_scale || matches!(cfg.source, Source::Window { .. })),
            tracks: layout.tracks(),
            levels: [0.0, 0.0],
            source: label,
            width: ow,
            height: oh,
            error: String::new(),
            buffered_seconds: 0.0,
            audio,
            recording_seconds: 0,
        };
        self.running = Some(Running { child: Arc::new(Mutex::new(child)), audio: audio_engine, alive: Arc::new(AtomicBool::new(true)), started: Instant::now(), encoder, codec });
        self.config = Some(cfg);
        Ok(())
    }

    /// The captured game window was closed: Graphics Capture keeps running without frames, so the
    /// buffer has to be restarted to find the window again.
    pub fn window_gone(&self) -> bool {
        match (&self.running, self.config.as_ref().map(|c| &c.source)) {
            (Some(_), Some(Source::Window { hwnd, .. })) => !crate::native::window_alive(*hwnd),
            _ => false,
        }
    }

    pub fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.alive.store(false, Ordering::Relaxed);
            if let Ok(mut c) = r.child.lock() {
                let _ = c.kill();
                let _ = c.wait();
            }
            if let Some(a) = r.audio {
                a.stop();
            }
        }
        self.status.running = false;
        self.status.starting = false;
    }

    pub fn segments(&self) -> Vec<Segment> {
        std::fs::read_to_string(self.buffer_dir.join("list.csv")).map(|t| pipeline::parse_segment_list(&t)).unwrap_or_default()
    }

    fn ring(&self) -> (u32, &'static str) {
        self.config.as_ref().map(|c| (pipeline::wrap_count(c.buffer_seconds), pipeline::segment_ext(c.codec))).unwrap_or((10, "ts"))
    }

    /// Codec and audio-track count of what the buffer is producing now.
    pub fn output_format(&self) -> (Codec, u32) {
        self.config.as_ref().map(|c| (c.codec, c.audio.tracks())).unwrap_or((Codec::H264, 1))
    }

    pub fn refresh_status(&mut self, buffer_seconds: u32) {
        if let Some(r) = &self.running {
            self.status.levels = r.audio.as_ref().map(|a| a.levels()).unwrap_or_default();
            let list = self.segments();
            let done: f64 = list.iter().map(|s| s.duration()).sum();
            let (wrap, ext) = self.ring();
            let partial = partial_seconds(&self.buffer_dir, &list, wrap, ext);
            self.status.buffered_seconds = (done + partial).min(buffer_seconds as f64);
            self.status.starting = self.status.buffered_seconds < 0.5;
        } else {
            self.status.buffered_seconds = 0.0;
            self.status.levels = [0.0, 0.0];
        }
        self.status.recording = self.recording.is_some();
        self.status.recording_seconds = self.recording.as_ref().map(|r| r.started.elapsed().as_secs()).unwrap_or(0);
    }

    /// Snapshot the buffer into staging files that ffmpeg can't overwrite. Fast (file copies only).
    pub fn snapshot(&self, seconds: u32) -> Result<Vec<PathBuf>, String> {
        self.config.as_ref().ok_or("not-running")?;
        let (wrap, ext) = self.ring();
        let list = self.segments();
        let partial = partial_seconds(&self.buffer_dir, &list, wrap, ext);
        let files = pipeline::plan_clip(&list, wrap, ext, seconds as f64, partial);
        let staging = self.work_dir.join(format!("snap-{}", unix_millis()));
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for (i, f) in files.iter().enumerate() {
            let src = self.buffer_dir.join(f);
            let dst = staging.join(format!("{i:04}.{ext}"));
            if std::fs::copy(&src, &dst).map(|n| n > 0).unwrap_or(false) {
                out.push(dst);
            }
        }
        if out.is_empty() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("buffer-empty".into());
        }
        Ok(out)
    }

    pub fn start_recording(&mut self, auto_started_buffer: bool, game: String) {
        let dir = self.work_dir.join(format!("rec-{}", unix_millis()));
        let _ = std::fs::create_dir_all(&dir);
        let stop = Arc::new(AtomicBool::new(false));
        let buffer_dir = self.buffer_dir.clone();
        let stop2 = stop.clone();
        let dir2 = dir.clone();
        let (wrap, ext) = self.ring();
        let thread = std::thread::spawn(move || {
            let read = || std::fs::read_to_string(buffer_dir.join("list.csv")).map(|t| pipeline::parse_segment_list(&t)).unwrap_or_default();
            let mut last_end = read().last().map(|s| s.end).unwrap_or(-1.0);
            let mut files = Vec::new();
            let copy = |name: &str, files: &mut Vec<PathBuf>| {
                let dst = dir2.join(format!("{:05}.{ext}", files.len()));
                if std::fs::copy(buffer_dir.join(name), &dst).map(|n| n > 0).unwrap_or(false) {
                    files.push(dst);
                }
            };
            loop {
                let stopping = stop2.load(Ordering::Relaxed);
                let list = read();
                for s in pipeline::new_segments(&list, last_end) {
                    copy(&s.file, &mut files);
                    last_end = s.end;
                }
                if stopping {
                    let cur = pipeline::in_progress(&list, wrap, ext);
                    if partial_seconds(&buffer_dir, &list, wrap, ext) > 0.0 {
                        copy(&cur, &mut files);
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(400));
            }
            files
        });
        self.recording = Some(Recording { stop, thread: Some(thread), started: Instant::now(), dir, auto_started_buffer, game });
        self.status.recording = true;
    }

    /// Stop the manual recording; returns its segment files (oldest first), the recording dir and metadata.
    pub fn stop_recording(&mut self) -> Option<(Vec<PathBuf>, Recording)> {
        let mut rec = self.recording.take()?;
        rec.stop.store(true, Ordering::Relaxed);
        let files = rec.thread.take().and_then(|t| t.join().ok()).unwrap_or_default();
        self.status.recording = false;
        Some((files, rec))
    }
}

/// How much footage the segment ffmpeg is writing right now holds (estimated from timestamps).
/// The in-progress file is the one after the newest finished segment; with wrapping it may still hold
/// an old cycle's data until ffmpeg reopens it, so it must have been (re)written after list.csv changed.
pub fn partial_seconds(buffer_dir: &Path, list: &[Segment], wrap: u32, ext: &str) -> f64 {
    let name = pipeline::in_progress(list, wrap, ext);
    let Ok(meta) = std::fs::metadata(buffer_dir.join(&name)) else { return 0.0 };
    if meta.len() == 0 {
        return 0.0;
    }
    let list_mtime = std::fs::metadata(buffer_dir.join("list.csv")).and_then(|m| m.modified()).ok();
    let since = match (list_mtime, meta.modified().ok()) {
        (Some(l), Some(f)) => {
            if f + Duration::from_millis(1500) < l {
                return 0.0; // stale file from the previous wrap cycle
            }
            SystemTime::now().duration_since(l).unwrap_or_default().as_secs_f64()
        }
        (None, Some(f)) => SystemTime::now().duration_since(f).unwrap_or_default().as_secs_f64(),
        _ => 0.0,
    };
    since.clamp(0.1, pipeline::SEGMENT_SECONDS as f64 * 2.0)
}

pub fn unix_millis() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Output options shared by every MP4 we write: all streams, HEVC tag for browsers, track titles.
fn mp4_tail(codec: Codec, tracks: u32) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(tag) = pipeline::mp4_video_tag(codec) {
        a.extend(["-tag:v".to_string(), tag.to_string()]);
    }
    a.extend(pipeline::track_titles(tracks));
    a.extend(["-movflags".to_string(), "+faststart".to_string(), "-f".to_string(), "mp4".to_string()]);
    a
}

/// Join segment files into `out` (MP4). If `keep_last` is set, only the last N seconds are kept.
pub fn join_segments(ffmpeg: &Path, files: &[PathBuf], out: &Path, keep_last: Option<f64>, codec: Codec, tracks: u32) -> Result<(), String> {
    let dir = files.first().and_then(|f| f.parent()).ok_or("no-files")?.to_path_buf();
    let list = dir.join("concat.txt");
    let paths: Vec<String> = files.iter().map(|p| p.to_string_lossy().to_string()).collect();
    std::fs::write(&list, pipeline::concat_list(&paths)).map_err(|e| e.to_string())?;
    let joined = dir.join("joined.mp4");
    let s = |v: &str| v.to_string();
    let mut args = vec![s("-hide_banner"), s("-loglevel"), s("error"), s("-y"), s("-f"), s("concat"), s("-safe"), s("0"), s("-i"), list.to_string_lossy().to_string(), s("-map"), s("0"), s("-c"), s("copy")];
    args.extend(mp4_tail(codec, tracks));
    args.push(joined.to_string_lossy().to_string());
    run_checked(ffmpeg, &args)?;
    let total = run_ffmpeg(ffmpeg, &[s("-hide_banner"), s("-i"), joined.to_string_lossy().to_string()]).and_then(|e| pipeline::parse_duration(&e)).unwrap_or(0.0);
    match keep_last {
        Some(n) if total > n + 0.5 => {
            let mut args = vec![s("-hide_banner"), s("-loglevel"), s("error"), s("-y"), s("-ss"), format!("{:.3}", total - n), s("-i"), joined.to_string_lossy().to_string(), s("-map"), s("0"), s("-c"), s("copy"), s("-avoid_negative_ts"), s("make_zero")];
            args.extend(mp4_tail(codec, tracks));
            args.push(out.to_string_lossy().to_string());
            run_checked(ffmpeg, &args)?;
        }
        _ => {
            std::fs::rename(&joined, out).or_else(|_| std::fs::copy(&joined, out).map(|_| ())).map_err(|e| e.to_string())?;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// What an export changes: a time range (re-encodes video) and/or new game/mic volumes (re-mixes track 1).
#[derive(Clone, Debug, Default)]
pub struct ExportJob {
    pub range: Option<(f64, f64)>,
    pub mix: Option<(f32, f32)>,
}

/// Write a trimmed and/or re-mixed copy of `input` to `out`.
pub fn export(ffmpeg: &Path, input: &Path, out: &Path, job: &ExportJob, encoder: &Encoder, kbps: u32) -> Result<(), String> {
    let s = |v: &str| v.to_string();
    let probe = run_ffmpeg(ffmpeg, &[s("-hide_banner"), s("-i"), input.to_string_lossy().to_string()]).unwrap_or_default();
    let tracks = pipeline::count_audio_streams(&probe);
    let codec = match pipeline::parse_video_codec(&probe).as_deref() {
        Some("hevc") => Codec::Hevc,
        Some("av1") => Codec::Av1,
        _ => Codec::H264,
    };
    let mut args = vec![s("-hide_banner"), s("-loglevel"), s("error"), s("-y")];
    if let Some((start, _)) = job.range {
        args.extend([s("-ss"), format!("{start:.3}")]);
    }
    args.extend([s("-i"), input.to_string_lossy().to_string()]);
    if let Some((start, end)) = job.range {
        args.extend([s("-t"), format!("{:.3}", (end - start).max(0.1))]);
    }
    let remix = job.mix.filter(|_| tracks >= 3);
    if let Some((g, m)) = remix {
        args.extend([s("-filter_complex"), pipeline::remix_filter(g, m), s("-map"), s("0:v:0"), s("-map"), s("[a]"), s("-map"), s("0:a:1"), s("-map"), s("0:a:2")]);
    } else {
        args.extend([s("-map"), s("0:v:0"), s("-map"), s("0:a?")]);
    }
    if job.range.is_some() {
        args.extend(pipeline::encoder_args(encoder, codec, 60, kbps).into_iter().filter(|a| a != "-g" && a != "60"));
        if *encoder != Encoder::X264 {
            args.extend([s("-pix_fmt"), s("yuv420p")]);
        }
        args.extend([s("-c:a"), s("aac"), s("-b:a"), s("192k")]);
    } else {
        args.extend([s("-c:v"), s("copy"), s("-c:a"), s("aac"), s("-b:a"), s("192k")]);
        if remix.is_some() {
            // the untouched game/mic tracks can be copied as they are
            args.extend([s("-c:a:1"), s("copy"), s("-c:a:2"), s("copy")]);
        }
    }
    args.extend(mp4_tail(codec, tracks));
    args.push(out.to_string_lossy().to_string());
    run_checked(ffmpeg, &args).or_else(|e| {
        if *encoder == Encoder::X264 || job.range.is_none() {
            return Err(e);
        }
        export(ffmpeg, input, out, job, &Encoder::X264, kbps)
    })
}

/// Grab one frame of `source` at native resolution as a PNG.
pub fn screenshot(ffmpeg: &Path, source: &Source, cursor: bool, out: &Path) -> Result<(), String> {
    let c = if cursor { 1 } else { 0 };
    let graph = match source {
        Source::Monitor { index, width, height, .. } => {
            let mut g = format!("ddagrab=output_idx={index}:framerate=30:draw_mouse={c}");
            if width % 2 == 1 || height % 2 == 1 {
                g.push_str(&format!(":video_size={}x{}", width & !1, height & !1));
            }
            g + ",hwdownload,format=bgra,format=rgb24"
        }
        Source::Window { hwnd, .. } => format!("gfxcapture=hwnd={hwnd}:capture_cursor={c}:max_framerate=30,hwdownload,format=bgra,format=rgb24"),
    };
    let s = |v: &str| v.to_string();
    run_checked(
        ffmpeg,
        &[s("-hide_banner"), s("-loglevel"), s("error"), s("-y"), s("-filter_complex"), graph, s("-frames:v"), s("1"), s("-update"), s("1"), s("-f"), s("image2"), s("-c:v"), s("png"), out.to_string_lossy().to_string()],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_choice() {
        let set = EncoderSet { h264: vec![Encoder::Nvenc, Encoder::X264], hevc: vec![Encoder::Nvenc], av1: vec![] };
        let h = Codec::H264;
        assert_eq!(pick_encoder(&Encoder::Auto, h, &set, &[]), (Encoder::Nvenc, h));
        assert_eq!(pick_encoder(&Encoder::Auto, h, &set, &[(Encoder::Nvenc, h)]), (Encoder::X264, h));
        assert_eq!(pick_encoder(&Encoder::Amf, h, &set, &[]), (Encoder::Nvenc, h));
        assert_eq!(pick_encoder(&Encoder::X264, h, &set, &[]), (Encoder::X264, h));
        assert_eq!(pick_encoder(&Encoder::Auto, Codec::Hevc, &set, &[]), (Encoder::Nvenc, Codec::Hevc));
        // HEVC encoder failed → H.264 on the same GPU
        assert_eq!(pick_encoder(&Encoder::Auto, Codec::Hevc, &set, &[(Encoder::Nvenc, Codec::Hevc)]), (Encoder::Nvenc, h));
        // no AV1 encoder at all → H.264
        assert_eq!(pick_encoder(&Encoder::Auto, Codec::Av1, &set, &[]), (Encoder::Nvenc, h));
        assert_eq!(pick_encoder(&Encoder::Qsv, h, &EncoderSet::software_only(), &[]), (Encoder::X264, h));
    }
}
