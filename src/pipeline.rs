//! Pure logic for the ffmpeg replay-buffer pipeline: argument building, segment-list parsing,
//! choosing which segments make up a clip, and clip file naming.
use crate::settings::{Codec, Encoder};

pub const SEGMENT_SECONDS: u32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A monitor: DXGI Desktop Duplication (ddagrab), or Windows.Graphics.Capture when scaling on the GPU.
    Monitor { index: u32, hmonitor: u64, width: u32, height: u32 },
    /// Windows.Graphics.Capture of one window (gfxcapture).
    Window { hwnd: u64, width: u32, height: u32 },
}

impl Source {
    pub fn size(&self) -> (u32, u32) {
        match self {
            Source::Monitor { width, height, .. } | Source::Window { width, height, .. } => (*width, *height),
        }
    }
}

/// What goes into the audio pipe and how it's split into tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioLayout {
    None,
    /// One stereo mix.
    Stereo,
    /// Four channels on the pipe (game L/R, mic L/R) → tracks: mix, game, microphone.
    Split,
}

impl AudioLayout {
    pub fn pipe_channels(self) -> u16 {
        if self == AudioLayout::Split { 4 } else { 2 }
    }
    pub fn tracks(self) -> u32 {
        match self {
            AudioLayout::None => 0,
            AudioLayout::Stereo => 1,
            AudioLayout::Split => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipelineConfig {
    pub source: Source,
    /// 0 = native
    pub target_height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    /// Concrete encoder (never Auto here).
    pub encoder: Encoder,
    pub codec: Codec,
    /// Monitors: scale with Windows.Graphics.Capture on the GPU instead of on the CPU.
    pub gpu_scale: bool,
    pub cursor: bool,
    pub audio: AudioLayout,
    pub audio_offset_ms: i32,
    /// Wall-clock time (µs since 1970) of the first audio sample on the pipe. The first video frame is
    /// placed relative to it, so audio and video share one clock however long ffmpeg takes to start.
    pub clock_origin_us: i64,
    pub buffer_seconds: u32,
    pub dir: String,
}

/// Output size for a source scaled to `target_height` (never upscaled, always even).
pub fn output_size(src_w: u32, src_h: u32, target_height: u32) -> (u32, u32) {
    let even = |v: u32| (v.max(2)) & !1;
    if target_height == 0 || target_height >= src_h || src_h == 0 {
        return (even(src_w), even(src_h));
    }
    let w = (src_w as f64 * target_height as f64 / src_h as f64).round() as u32;
    (even(w), even(target_height))
}

/// Number of files in the segment ring (enough for the buffer plus slack while saving).
pub fn wrap_count(buffer_seconds: u32) -> u32 {
    buffer_seconds.div_ceil(SEGMENT_SECONDS) + 6
}

/// Segment container: MPEG-TS for H.264/HEVC; Matroska for AV1 (ffmpeg's TS muxer drops AV1 video).
pub fn segment_ext(codec: Codec) -> &'static str {
    if codec == Codec::Av1 { "mkv" } else { "ts" }
}

pub fn encoder_name(encoder: &Encoder, codec: Codec) -> &'static str {
    match (codec, encoder) {
        (Codec::H264, Encoder::Nvenc) => "h264_nvenc",
        (Codec::H264, Encoder::Amf) => "h264_amf",
        (Codec::H264, Encoder::Qsv) => "h264_qsv",
        (Codec::H264, _) => "libx264",
        (Codec::Hevc, Encoder::Nvenc) => "hevc_nvenc",
        (Codec::Hevc, Encoder::Amf) => "hevc_amf",
        (Codec::Hevc, Encoder::Qsv) => "hevc_qsv",
        (Codec::Hevc, _) => "libx265",
        (Codec::Av1, Encoder::Nvenc) => "av1_nvenc",
        (Codec::Av1, Encoder::Amf) => "av1_amf",
        (Codec::Av1, Encoder::Qsv) => "av1_qsv",
        (Codec::Av1, _) => "libsvtav1",
    }
}

/// Encoders that take Direct3D 11 frames straight from the capture filter.
fn zero_copy(encoder: &Encoder) -> bool {
    matches!(encoder, Encoder::Nvenc | Encoder::Amf)
}

pub fn encoder_args(encoder: &Encoder, codec: Codec, fps: u32, kbps: u32) -> Vec<String> {
    let b = format!("{kbps}k");
    let max = format!("{}k", kbps * 3 / 2);
    let buf = format!("{}k", kbps * 2);
    let g = fps.to_string();
    let mut a: Vec<&str> = vec!["-c:v", encoder_name(encoder, codec)];
    match (encoder, codec) {
        (Encoder::Nvenc, _) => a.extend(["-preset", "p4", "-tune", "ll", "-rc", "vbr", "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-bf", "0", "-g", &g]),
        (Encoder::Amf, _) => a.extend(["-usage", "lowlatency", "-quality", "speed", "-rc", "vbr_peak", "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-bf", "0", "-g", &g]),
        (Encoder::Qsv, _) => a.extend(["-preset", "veryfast", "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-bf", "0", "-g", &g]),
        (_, Codec::H264) => a.extend(["-preset", "veryfast", "-tune", "zerolatency", "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-g", &g, "-pix_fmt", "yuv420p"]),
        (_, Codec::Hevc) => a.extend(["-preset", "ultrafast", "-tune", "zerolatency", "-x265-params", "log-level=error", "-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-g", &g, "-pix_fmt", "yuv420p"]),
        (_, Codec::Av1) => a.extend(["-preset", "11", "-b:v", &b, "-g", &g, "-pix_fmt", "yuv420p"]),
    }
    a.into_iter().map(String::from).collect()
}

/// Video tag for MP4 output: browsers (WebView2) only play HEVC tagged `hvc1`.
pub fn mp4_video_tag(codec: Codec) -> Option<&'static str> {
    (codec == Codec::Hevc).then_some("hvc1")
}

/// The capture filter graph, ending in the `[v]` label (plus audio labels when splitting tracks).
pub fn filter_graph(cfg: &PipelineConfig) -> String {
    let cursor = if cfg.cursor { 1 } else { 0 };
    let sw_tail = |scale: Option<(u32, u32)>, fmt: &str| {
        let mut s = String::from(",hwdownload,format=bgra");
        if let Some((w, h)) = scale {
            s.push_str(&format!(",scale={w}:{h}:flags=bilinear"));
        }
        s.push_str(&format!(",format={fmt}"));
        s
    };
    let fmt = if cfg.encoder == Encoder::Qsv { "nv12" } else { "yuv420p" };
    let mut g = match &cfg.source {
        Source::Monitor { index, hmonitor, width, height } => {
            let (w, h) = output_size(*width, *height, cfg.target_height);
            let scaled = (w, h) != (*width & !1, *height & !1);
            if scaled && cfg.gpu_scale && *hmonitor != 0 {
                let mut g = format!(
                    "gfxcapture=hmonitor={hmonitor}:capture_cursor={cursor}:max_framerate={}:width={w}:height={h}:resize_mode=scale_aspect:scale_mode=bicubic",
                    cfg.fps
                );
                if !zero_copy(&cfg.encoder) {
                    g.push_str(&sw_tail(None, fmt));
                }
                g.push_str(&format!(",fps={}", cfg.fps));
                g
            } else {
                let mut g = format!("ddagrab=output_idx={index}:framerate={}:draw_mouse={cursor}", cfg.fps);
                if *width % 2 == 1 || *height % 2 == 1 {
                    g.push_str(&format!(":video_size={}x{}", width & !1, height & !1));
                }
                if scaled || !zero_copy(&cfg.encoder) {
                    g.push_str(&sw_tail(if scaled { Some((w, h)) } else { None }, fmt));
                }
                g
            }
        }
        Source::Window { hwnd, width, height } => {
            let (w, h) = output_size(*width, *height, cfg.target_height);
            let mut g = format!(
                "gfxcapture=hwnd={hwnd}:capture_cursor={cursor}:max_framerate={}:width={w}:height={h}:resize_mode=scale_aspect:scale_mode=bicubic",
                cfg.fps
            );
            if !zero_copy(&cfg.encoder) {
                g.push_str(&sw_tail(None, fmt));
            }
            g.push_str(&format!(",fps={}", cfg.fps));
            g
        }
    };
    if cfg.audio != AudioLayout::None && cfg.clock_origin_us > 0 {
        // capture sources start their timestamps at 0 on the first frame; shift them by the time that
        // passed since the audio started (ld(0) keeps the value measured on frame 0)
        let sync = format!("setpts='if(eq(N,0),st(0,RTCTIME-{}));PTS+ld(0)/1000000/TB'", cfg.clock_origin_us);
        match g.find(',') {
            Some(i) => g.insert_str(i, &format!(",{sync}")),
            None => g.push_str(&format!(",{sync}")),
        }
    }
    g.push_str("[v]");
    if cfg.audio == AudioLayout::Split {
        g.push_str(";[0:a]asplit=3[sa][sb][sc];[sa]pan=stereo|c0=c0+c2|c1=c1+c3[amix];[sb]pan=stereo|c0=c0|c1=c1[agame];[sc]pan=stereo|c0=c2|c1=c3[amic]");
    }
    g
}

/// Full ffmpeg argument list for the replay buffer. Audio (if any) is raw s16le 48 kHz on stdin.
pub fn buffer_args(cfg: &PipelineConfig) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "warning", "-nostdin", "-y"].iter().map(|s| s.to_string()).collect();
    if cfg.audio != AudioLayout::None {
        if cfg.audio_offset_ms != 0 {
            a.push("-itsoffset".into());
            a.push(format!("{:.3}", cfg.audio_offset_ms as f64 / 1000.0));
        }
        let ch = cfg.audio.pipe_channels().to_string();
        a.extend(["-f", "s16le", "-ar", "48000", "-ac", &ch, "-thread_queue_size", "4096", "-i", "pipe:0"].map(String::from));
    }
    a.push("-filter_complex".into());
    a.push(filter_graph(cfg));
    a.extend(["-map", "[v]"].map(String::from));
    match cfg.audio {
        AudioLayout::None => {}
        AudioLayout::Stereo => a.extend(["-map", "0:a", "-c:a", "aac", "-b:a", "192k"].map(String::from)),
        AudioLayout::Split => a.extend(["-map", "[amix]", "-map", "[agame]", "-map", "[amic]", "-c:a", "aac", "-b:a", "192k"].map(String::from)),
    }
    a.extend(encoder_args(&cfg.encoder, cfg.codec, cfg.fps, cfg.bitrate_kbps));
    let wrap = wrap_count(cfg.buffer_seconds).to_string();
    let dir = cfg.dir.trim_end_matches(['\\', '/']);
    let ext = segment_ext(cfg.codec);
    a.extend([
        "-f".into(), "segment".into(),
        "-segment_time".into(), SEGMENT_SECONDS.to_string(),
        "-segment_wrap".into(), wrap.clone(),
        "-segment_list".into(), format!("{dir}\\list.csv"),
        "-segment_list_type".into(), "csv".into(),
        "-segment_list_size".into(), wrap,
        "-reset_timestamps".into(), "1".into(),
    ]);
    if ext == "mkv" {
        a.extend(["-segment_format".into(), "matroska".into(), "-segment_format_options".into(), "live=1".into()]);
    } else {
        a.extend(["-segment_format".into(), "mpegts".into()]);
    }
    a.push(format!("{dir}\\seg%03d.{ext}"));
    a
}

/// Audio track titles written into MP4 files.
pub fn track_titles(tracks: u32) -> Vec<String> {
    if tracks >= 3 {
        let names = ["Mix", "Game", "Microphone"];
        // MP4 keeps the name in handler_name (what players show); title is kept for MKV-style tools
        names.iter().enumerate().flat_map(|(i, n)| [format!("-metadata:s:a:{i}"), format!("title={n}"), format!("-metadata:s:a:{i}"), format!("handler_name={n}")]).collect()
    } else {
        Vec::new()
    }
}

/// Filter that remixes the game (a:1) and microphone (a:2) tracks into a new mix track `[a]`.
pub fn remix_filter(game: f32, mic: f32) -> String {
    format!("[0:a:1]volume={game:.3}[rg];[0:a:2]volume={mic:.3}[rm];[rg][rm]amix=inputs=2:normalize=0:duration=longest[a]")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub file: String,
    pub start: f64,
    pub end: f64,
}

impl Segment {
    pub fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

pub fn parse_segment_list(text: &str) -> Vec<Segment> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().rsplitn(3, ',');
            let end = parts.next()?.parse::<f64>().ok()?;
            let start = parts.next()?.parse::<f64>().ok()?;
            let file = parts.next()?.trim_matches('"').to_string();
            (!file.is_empty()).then_some(Segment { file, start, end })
        })
        .collect()
}

pub fn segment_name(index: u32, ext: &str) -> String {
    format!("seg{index:03}.{ext}")
}

pub fn segment_index(name: &str) -> Option<u32> {
    let (stem, _) = name.strip_prefix("seg")?.split_once('.')?;
    stem.parse().ok()
}

/// The segment ffmpeg is currently writing: the one after the newest finished segment.
pub fn in_progress(list: &[Segment], wrap: u32, ext: &str) -> String {
    match list.last().and_then(|s| segment_index(&s.file)) {
        Some(i) => segment_name((i + 1) % wrap, ext),
        None => segment_name(0, ext),
    }
}

/// Files (oldest first) covering at least `seconds` of footage ending now.
/// `partial_seconds` is how much the in-progress segment already holds (it's always included when > 0).
pub fn plan_clip(list: &[Segment], wrap: u32, ext: &str, seconds: f64, partial_seconds: f64) -> Vec<String> {
    let mut picked = Vec::new();
    let mut total = 0.0;
    if partial_seconds > 0.0 {
        picked.push(in_progress(list, wrap, ext));
        total += partial_seconds;
    }
    for seg in list.iter().rev() {
        if total >= seconds {
            break;
        }
        picked.push(seg.file.clone());
        total += seg.duration();
    }
    picked.reverse();
    picked
}

/// Segments that finished after `after_end` (stream time), for manual recordings.
pub fn new_segments<'a>(list: &'a [Segment], after_end: f64) -> Vec<&'a Segment> {
    list.iter().filter(|s| s.end > after_end + 1e-6).collect()
}

/// ffmpeg concat-demuxer list for the given absolute paths.
pub fn concat_list(paths: &[String]) -> String {
    paths
        .iter()
        .map(|p| format!("file '{}'\n", p.replace('\'', "'\\''")))
        .collect()
}

/// Filesystem-safe clip base name, e.g. "Rocket League 2026-11-28 14-03-22".
pub fn clip_base_name(game: &str, stamp: &str) -> String {
    let clean = sanitize_file_stem(game);
    if clean.is_empty() {
        stamp.to_string()
    } else {
        format!("{clean} {stamp}")
    }
}

pub fn sanitize_file_stem(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = out.trim_matches(['.', ' ']).to_string();
    let upper = out.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    let base = upper.split('.').next().unwrap_or("");
    if reserved.contains(&base)
        || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.as_bytes()[3].is_ascii_digit())
    {
        out.insert(0, '_');
    }
    out.chars().take(120).collect()
}

/// Pick a name that doesn't collide: "x.mp4", "x (2).mp4", ...
pub fn unique_name(stem: &str, exists: impl Fn(&str) -> bool) -> String {
    unique_name_ext(stem, "mp4", exists)
}

pub fn unique_name_ext(stem: &str, ext: &str, exists: impl Fn(&str) -> bool) -> String {
    let first = format!("{stem}.{ext}");
    if !exists(&first) {
        return first;
    }
    (2..)
        .map(|n| format!("{stem} ({n}).{ext}"))
        .find(|n| !exists(n))
        .unwrap()
}

/// Parse "Duration: 00:01:02.50" from ffmpeg's stderr.
pub fn parse_duration(stderr: &str) -> Option<f64> {
    let at = stderr.find("Duration: ")? + 10;
    let text = stderr.get(at..at + 11)?;
    let mut parts = text.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Parse "Video: h264 ..., 1920x1080" dimensions from ffmpeg's stderr.
pub fn parse_dimensions(stderr: &str) -> Option<(u32, u32)> {
    let line = stderr.lines().find(|l| l.contains("Video:"))?;
    line.split([',', ' '])
        .filter_map(|tok| {
            let (w, h) = tok.split_once('x')?;
            Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
        })
        .find(|(w, h)| *w >= 16 && *h >= 16)
}

/// Video codec name ("h264", "hevc", "av1", "png", ...) from ffmpeg's stderr.
pub fn parse_video_codec(stderr: &str) -> Option<String> {
    let line = stderr.lines().find(|l| l.contains("Video: "))?;
    let after = &line[line.find("Video: ")? + 7..];
    let codec: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    (!codec.is_empty()).then_some(codec)
}

/// Number of audio streams in ffmpeg's stderr probe.
pub fn count_audio_streams(stderr: &str) -> u32 {
    stderr.lines().filter(|l| l.trim_start().starts_with("Stream #") && l.contains("Audio:")).count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(source: Source, encoder: Encoder, target_height: u32) -> PipelineConfig {
        PipelineConfig {
            source,
            target_height,
            fps: 60,
            bitrate_kbps: 20000,
            encoder,
            codec: Codec::H264,
            gpu_scale: false,
            cursor: true,
            audio: AudioLayout::Stereo,
            audio_offset_ms: 0,
            clock_origin_us: 0,
            buffer_seconds: 60,
            dir: "C:\\buf".into(),
        }
    }

    fn mon(index: u32, width: u32, height: u32) -> Source {
        Source::Monitor { index, hmonitor: 65537, width, height }
    }

    #[test]
    fn video_timestamps_follow_the_audio_clock() {
        let sync = "setpts='if(eq(N,0),st(0,RTCTIME-1700000000000000));PTS+ld(0)/1000000/TB'";
        let mut c = cfg(Source::Window { hwnd: 42, width: 1280, height: 720 }, Encoder::Nvenc, 0);
        c.clock_origin_us = 1_700_000_000_000_000;
        let g = filter_graph(&c);
        assert!(g.starts_with("gfxcapture=hwnd=42:"), "{g}");
        assert!(g.contains(&format!("scale_mode=bicubic,{sync},fps=60[v]")), "{g}");
        // zero-copy desktop duplication has no other filter after the source
        let mut c = cfg(mon(0, 1920, 1080), Encoder::Nvenc, 0);
        c.clock_origin_us = 1_700_000_000_000_000;
        assert!(filter_graph(&c).ends_with(&format!(":draw_mouse=1,{sync}[v]")));
        // without audio there is nothing to line up with
        c.audio = AudioLayout::None;
        assert!(!filter_graph(&c).contains("setpts"));
    }

    #[test]
    fn output_size_scales_down_only() {
        assert_eq!(output_size(2560, 1440, 1080), (1920, 1080));
        assert_eq!(output_size(1920, 1080, 1440), (1920, 1080));
        assert_eq!(output_size(1920, 1080, 0), (1920, 1080));
        assert_eq!(output_size(1001, 751, 0), (1000, 750));
        assert_eq!(output_size(3440, 1440, 720), (1720, 720));
        assert_eq!(output_size(1366, 768, 720), (1280, 720));
    }

    #[test]
    fn monitor_native_nvenc_is_zero_copy() {
        let g = filter_graph(&cfg(mon(0, 1920, 1080), Encoder::Nvenc, 0));
        assert_eq!(g, "ddagrab=output_idx=0:framerate=60:draw_mouse=1[v]");
        // GPU scaling only matters when scaling
        let mut c = cfg(mon(0, 1920, 1080), Encoder::Nvenc, 0);
        c.gpu_scale = true;
        assert_eq!(filter_graph(&c), "ddagrab=output_idx=0:framerate=60:draw_mouse=1[v]");
    }

    #[test]
    fn monitor_scaled_on_cpu_downloads_and_scales() {
        let g = filter_graph(&cfg(mon(1, 2560, 1440), Encoder::Nvenc, 1080));
        assert_eq!(g, "ddagrab=output_idx=1:framerate=60:draw_mouse=1,hwdownload,format=bgra,scale=1920:1080:flags=bilinear,format=yuv420p[v]");
    }

    #[test]
    fn monitor_scaled_on_gpu_uses_graphics_capture() {
        let mut c = cfg(mon(1, 2560, 1440), Encoder::Nvenc, 1080);
        c.gpu_scale = true;
        assert_eq!(
            filter_graph(&c),
            "gfxcapture=hmonitor=65537:capture_cursor=1:max_framerate=60:width=1920:height=1080:resize_mode=scale_aspect:scale_mode=bicubic,fps=60[v]"
        );
        c.encoder = Encoder::X264;
        assert!(filter_graph(&c).contains("scale_mode=bicubic,hwdownload,format=bgra,format=yuv420p,fps=60[v]"));
    }

    #[test]
    fn window_uses_gfxcapture_with_fps() {
        let g = filter_graph(&cfg(Source::Window { hwnd: 4242, width: 1280, height: 720 }, Encoder::X264, 1080));
        assert!(g.starts_with("gfxcapture=hwnd=4242:capture_cursor=1:max_framerate=60:width=1280:height=720"));
        assert!(g.contains(",hwdownload,format=bgra,format=yuv420p"));
        assert!(g.ends_with(",fps=60[v]"));
    }

    #[test]
    fn buffer_args_include_audio_and_segments() {
        let a = buffer_args(&cfg(mon(0, 1920, 1080), Encoder::Nvenc, 0));
        let s = a.join(" ");
        assert!(s.contains("-f s16le -ar 48000 -ac 2"));
        assert!(s.contains("-map 0:a -c:a aac"));
        assert!(s.contains("-c:v h264_nvenc"));
        assert!(s.contains("-segment_wrap 36"));
        assert!(s.contains("-segment_format mpegts"));
        assert!(!s.contains("-itsoffset"));
        assert!(s.ends_with("C:\\buf\\seg%03d.ts"));
        let mut c = cfg(mon(0, 1920, 1080), Encoder::X264, 0);
        c.audio = AudioLayout::None;
        c.audio_offset_ms = 120;
        let s = buffer_args(&c).join(" ");
        assert!(!s.contains("pipe:0"));
        assert!(!s.contains("0:a"));
        assert!(!s.contains("-itsoffset"));
    }

    #[test]
    fn split_audio_makes_three_tracks_and_offset_applies() {
        let mut c = cfg(mon(0, 1920, 1080), Encoder::Nvenc, 0);
        c.audio = AudioLayout::Split;
        c.audio_offset_ms = -40;
        let a = buffer_args(&c);
        let s = a.join(" ");
        assert!(s.contains("-itsoffset -0.040 -f s16le -ar 48000 -ac 4"));
        assert!(s.contains("[sa]pan=stereo|c0=c0+c2|c1=c1+c3[amix]"));
        assert!(s.contains("-map [amix] -map [agame] -map [amic]"));
        assert_eq!(AudioLayout::Split.tracks(), 3);
        assert_eq!(
            track_titles(3).join(" "),
            "-metadata:s:a:0 title=Mix -metadata:s:a:0 handler_name=Mix -metadata:s:a:1 title=Game -metadata:s:a:1 handler_name=Game -metadata:s:a:2 title=Microphone -metadata:s:a:2 handler_name=Microphone"
        );
        assert!(track_titles(1).is_empty());
        assert!(remix_filter(1.0, 0.5).contains("[0:a:2]volume=0.500[rm]"));
    }

    #[test]
    fn codecs_pick_encoders_and_containers() {
        assert_eq!(encoder_name(&Encoder::Nvenc, Codec::Hevc), "hevc_nvenc");
        assert_eq!(encoder_name(&Encoder::Amf, Codec::Av1), "av1_amf");
        assert_eq!(encoder_name(&Encoder::X264, Codec::Av1), "libsvtav1");
        assert_eq!(encoder_name(&Encoder::X264, Codec::Hevc), "libx265");
        let mut c = cfg(mon(0, 1920, 1080), Encoder::Nvenc, 0);
        c.codec = Codec::Av1;
        let s = buffer_args(&c).join(" ");
        assert!(s.contains("-c:v av1_nvenc"));
        assert!(s.contains("-segment_format matroska -segment_format_options live=1"));
        assert!(s.ends_with("seg%03d.mkv"));
        assert_eq!(mp4_video_tag(Codec::Hevc), Some("hvc1"));
        assert_eq!(mp4_video_tag(Codec::H264), None);
        assert!(encoder_args(&Encoder::X264, Codec::Av1, 60, 9000).join(" ").contains("-preset 11"));
    }

    #[test]
    fn parses_segment_list() {
        let l = parse_segment_list("seg000.ts,0.000000,2.021333\nseg001.ts,2.021333,4.021333\r\nbroken\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].file, "seg001.ts");
        assert!((l[0].duration() - 2.021333).abs() < 1e-9);
    }

    #[test]
    fn plan_takes_newest_segments_across_wrap() {
        let wrap = 5;
        // ring wrapped: seg003, seg004, seg000, seg001 finished; seg002 in progress
        let list = parse_segment_list("seg003.ts,6,8\nseg004.ts,8,10\nseg000.ts,10,12\nseg001.ts,12,14\n");
        assert_eq!(in_progress(&list, wrap, "ts"), "seg002.ts");
        assert_eq!(plan_clip(&list, wrap, "ts", 5.0, 1.0), vec!["seg000.ts", "seg001.ts", "seg002.ts"]);
        assert_eq!(plan_clip(&list, wrap, "ts", 100.0, 0.0), vec!["seg003.ts", "seg004.ts", "seg000.ts", "seg001.ts"]);
        assert_eq!(plan_clip(&[], wrap, "mkv", 10.0, 1.5), vec!["seg000.mkv"]);
        assert_eq!(segment_index("seg012.mkv"), Some(12));
    }

    #[test]
    fn new_segments_after_mark() {
        let list = parse_segment_list("seg000.ts,0,2\nseg001.ts,2,4\nseg002.ts,4,6\n");
        let n: Vec<_> = new_segments(&list, 2.0).iter().map(|s| s.file.clone()).collect();
        assert_eq!(n, vec!["seg001.ts", "seg002.ts"]);
    }

    #[test]
    fn concat_list_escapes_quotes() {
        assert_eq!(concat_list(&["C:\\a\\it's.ts".into()]), "file 'C:\\a\\it'\\''s.ts'\n");
    }

    #[test]
    fn names_are_safe_and_unique() {
        assert_eq!(sanitize_file_stem("  Half-Life: Alyx?  "), "Half-Life Alyx");
        assert_eq!(sanitize_file_stem("con"), "_con");
        assert_eq!(sanitize_file_stem("COM1.game"), "_COM1.game");
        assert_eq!(sanitize_file_stem("..."), "");
        assert_eq!(clip_base_name("Game<1>", "2026-11-28 10-00-00"), "Game 1 2026-11-28 10-00-00");
        assert_eq!(clip_base_name("", "2026-11-28 10-00-00"), "2026-11-28 10-00-00");
        let taken = ["a.mp4", "a (2).mp4", "s.png"];
        assert_eq!(unique_name("a", |n| taken.contains(&n)), "a (3).mp4");
        assert_eq!(unique_name("b", |n| taken.contains(&n)), "b.mp4");
        assert_eq!(unique_name_ext("s", "png", |n| taken.contains(&n)), "s (2).png");
    }

    #[test]
    fn parses_probe_output() {
        let err = "Input #0, mov,mp4, from 'x.mp4':\n  Duration: 00:01:02.50, start: 0.000000, bitrate: 7604 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 7598 kb/s, 60 fps\n  Stream #0:1[0x2](und): Audio: aac (LC), 48000 Hz, stereo\n  Stream #0:2[0x3](und): Audio: aac (LC), 48000 Hz, stereo\n";
        assert_eq!(parse_duration(err), Some(62.5));
        assert_eq!(parse_dimensions(err), Some((1920, 1080)));
        assert_eq!(parse_video_codec(err).as_deref(), Some("h264"));
        assert_eq!(count_audio_streams(err), 2);
        assert_eq!(parse_duration("nothing"), None);
    }
}
