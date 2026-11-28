//! Clip library: metadata (library.json), collections (collections.json), scanning the save folder,
//! thumbnails and auto-cleanup. Items are MP4 clips and PNG screenshots.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ClipMeta {
    pub game: String,
    pub favorite: bool,
    /// Unix seconds.
    pub created: u64,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub size: u64,
    pub mtime: u64,
    pub thumb: String,
    pub tags: Vec<String>,
    /// Audio streams (3 = mix + game + microphone).
    pub tracks: u32,
    /// Video codec ("h264", "hevc", "av1", "png").
    pub codec: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Collection {
    pub name: String,
    pub clips: Vec<String>,
}

#[derive(Default)]
pub struct Library {
    pub path: PathBuf,
    pub thumbs: PathBuf,
    pub clips: BTreeMap<String, ClipMeta>,
    pub collections: Vec<Collection>,
}

/// Tags: trimmed, lower-case, no duplicates, at most 20 of up to 32 characters.
pub fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t: String = t.trim().trim_start_matches('#').to_lowercase().chars().filter(|c| !c.is_control()).take(32).collect();
        let t = t.trim().to_string();
        if !t.is_empty() && !out.contains(&t) && out.len() < 20 {
            out.push(t);
        }
    }
    out
}

pub fn is_image_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".png")
}

/// File name without its extension (".mp4" / ".png").
pub fn stem_of(name: &str) -> &str {
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

/// Small stable hash for thumbnail file names.
pub fn fnv(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub fn thumb_key(name: &str, size: u64, mtime: u64) -> String {
    fnv(&format!("{name}|{size}|{mtime}"))
}

/// Clips to delete (oldest first, favourites kept) so the total fits in `limit_bytes`.
pub fn cleanup_candidates(clips: &[(String, u64, u64, bool)], limit_bytes: u64) -> Vec<String> {
    if limit_bytes == 0 {
        return Vec::new();
    }
    let mut total: u64 = clips.iter().map(|c| c.1).sum();
    let mut order: Vec<&(String, u64, u64, bool)> = clips.iter().filter(|c| !c.3).collect();
    order.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
    let mut out = Vec::new();
    for c in order {
        if total <= limit_bytes {
            break;
        }
        total = total.saturating_sub(c.1);
        out.push(c.0.clone());
    }
    out
}

pub fn is_clip_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.ends_with(".mp4") || lower.ends_with(".png")) && !lower.starts_with('.') && !lower.contains(".part")
}

/// Accept only a bare file name (no directories) so IPC can't touch files outside the save folder.
pub fn safe_name(name: &str) -> Option<&str> {
    let ok = !name.is_empty()
        && !name.contains(['/', '\\', ':', '\0'])
        && name != "."
        && name != ".."
        && is_clip_name(name);
    ok.then_some(name)
}

fn mtime_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

impl Library {
    pub fn load(data_dir: &Path) -> Library {
        let path = data_dir.join("library.json");
        let clips = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let collections = std::fs::read_to_string(data_dir.join("collections.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let thumbs = data_dir.join("thumbs");
        let _ = std::fs::create_dir_all(&thumbs);
        Library { path, thumbs, clips, collections }
    }

    pub fn save(&self) {
        let write = |path: &Path, bytes: Vec<u8>| {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        };
        write(&self.path, serde_json::to_vec(&self.clips).unwrap_or_default());
        write(&self.path.with_file_name("collections.json"), serde_json::to_vec(&self.collections).unwrap_or_default());
    }

    /// Drop collection entries whose clips no longer exist.
    fn prune_collections(&mut self) {
        let clips = &self.clips;
        for c in &mut self.collections {
            c.clips.retain(|n| clips.contains_key(n));
        }
    }

    pub fn create_collection(&mut self, name: &str) -> bool {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        if name.is_empty() || self.collections.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
            return false;
        }
        self.collections.push(Collection { name, clips: Vec::new() });
        self.save();
        true
    }

    pub fn delete_collection(&mut self, name: &str) {
        self.collections.retain(|c| c.name != name);
        self.save();
    }

    pub fn rename_collection(&mut self, old: &str, new: &str) -> bool {
        let new: String = new.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        if new.is_empty() || self.collections.iter().any(|c| c.name != old && c.name.eq_ignore_ascii_case(&new)) {
            return false;
        }
        let Some(c) = self.collections.iter_mut().find(|c| c.name == old) else { return false };
        c.name = new;
        self.save();
        true
    }

    /// Put a clip into a collection (or take it out).
    pub fn set_in_collection(&mut self, collection: &str, clip: &str, member: bool) -> bool {
        if !self.clips.contains_key(clip) {
            return false;
        }
        let Some(c) = self.collections.iter_mut().find(|c| c.name == collection) else { return false };
        let has = c.clips.iter().any(|n| n == clip);
        if member && !has {
            c.clips.push(clip.to_string());
        } else if !member && has {
            c.clips.retain(|n| n != clip);
        }
        self.save();
        true
    }

    pub fn collections_json(&self) -> Value {
        json!(self.collections)
    }

    /// Bring metadata in line with the folder; probes new/changed files with ffmpeg.
    pub fn scan(&mut self, folder: &Path, ffmpeg: &Path) -> bool {
        let mut seen = Vec::new();
        let mut changed = false;
        if let Ok(entries) = std::fs::read_dir(folder) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !is_clip_name(&name) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                seen.push(name.clone());
                let size = meta.len();
                let mtime = mtime_secs(&meta);
                let known = self.clips.get(&name);
                let thumb_ok = known.map(|k| self.thumbs.join(format!("{}.jpg", k.thumb)).exists()).unwrap_or(false);
                if known.map(|k| k.size == size && k.mtime == mtime && k.duration > 0.0 && thumb_ok).unwrap_or(false) {
                    continue;
                }
                let mut m = known.cloned().unwrap_or_default();
                if m.created == 0 {
                    m.created = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(mtime);
                }
                m.size = size;
                m.mtime = mtime;
                self.probe(&entry.path(), &name, &mut m, ffmpeg);
                self.clips.insert(name, m);
                changed = true;
            }
        }
        let before = self.clips.len();
        self.clips.retain(|k, _| seen.contains(k));
        changed |= before != self.clips.len();
        if changed {
            self.prune_collections();
        }
        if changed {
            self.save();
        }
        changed
    }

    pub fn probe(&self, file: &Path, name: &str, m: &mut ClipMeta, ffmpeg: &Path) {
        if let Some(out) = crate::capture::run_ffmpeg(ffmpeg, &["-hide_banner".into(), "-i".into(), file.to_string_lossy().to_string()]) {
            if let Some(d) = crate::pipeline::parse_duration(&out) {
                m.duration = d;
            }
            if let Some((w, h)) = crate::pipeline::parse_dimensions(&out) {
                m.width = w;
                m.height = h;
            }
            m.tracks = crate::pipeline::count_audio_streams(&out);
            m.codec = crate::pipeline::parse_video_codec(&out).unwrap_or_default();
        }
        if is_image_name(name) {
            m.duration = 0.0;
        }
        let key = thumb_key(name, m.size, m.mtime);
        let thumb = self.thumbs.join(format!("{key}.jpg"));
        if !thumb.exists() {
            let at = if m.duration > 2.0 { (m.duration / 2.0).min(3.0) } else { 0.0 };
            let image = is_image_name(name);
            let _ = crate::capture::run_ffmpeg(
                ffmpeg,
                &[
                    "-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(),
                    "-ss".into(), format!("{:.2}", if image { 0.0 } else { at }),
                    "-i".into(), file.to_string_lossy().to_string(),
                    "-frames:v".into(), "1".into(),
                    "-vf".into(), "scale=480:-2".into(),
                    "-q:v".into(), "4".into(),
                    thumb.to_string_lossy().to_string(),
                ],
            );
        }
        if !m.thumb.is_empty() && m.thumb != key {
            let _ = std::fs::remove_file(self.thumbs.join(format!("{}.jpg", m.thumb)));
        }
        m.thumb = key;
    }

    pub fn json(&self) -> Value {
        let mut rows: Vec<Value> = self
            .clips
            .iter()
            .map(|(name, m)| {
                json!({
                    "name": name,
                    "title": stem_of(name),
                    "kind": if is_image_name(name) { "image" } else { "video" },
                    "tags": m.tags,
                    "tracks": m.tracks,
                    "codec": m.codec,
                    "game": m.game,
                    "favorite": m.favorite,
                    "created": m.created,
                    "duration": m.duration,
                    "width": m.width,
                    "height": m.height,
                    "size": m.size,
                    "thumb": if self.thumbs.join(format!("{}.jpg", m.thumb)).exists() { format!("{}.jpg", m.thumb) } else { String::new() },
                })
            })
            .collect();
        rows.sort_by(|a, b| b["created"].as_u64().cmp(&a["created"].as_u64()));
        Value::Array(rows)
    }

    pub fn total_bytes(&self) -> u64 {
        self.clips.values().map(|m| m.size).sum()
    }

    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(m) = self.clips.remove(old) {
            self.clips.insert(new.to_string(), m);
            for c in &mut self.collections {
                for n in c.clips.iter_mut() {
                    if n == old {
                        *n = new.to_string();
                    }
                }
            }
            self.save();
        }
    }

    pub fn remove(&mut self, name: &str) {
        if let Some(m) = self.clips.remove(name) {
            let _ = std::fs::remove_file(self.thumbs.join(format!("{}.jpg", m.thumb)));
        }
        self.prune_collections();
        self.save();
    }

    pub fn set_tags(&mut self, name: &str, tags: &[String]) -> Option<Vec<String>> {
        let m = self.clips.get_mut(name)?;
        m.tags = clean_tags(tags);
        let out = m.tags.clone();
        self.save();
        Some(out)
    }

    pub fn cleanup(&mut self, folder: &Path, limit_gb: u32) -> Vec<String> {
        let rows: Vec<(String, u64, u64, bool)> = self.clips.iter().map(|(n, m)| (n.clone(), m.size, m.created, m.favorite)).collect();
        let victims = cleanup_candidates(&rows, limit_gb as u64 * 1024 * 1024 * 1024);
        for v in &victims {
            if std::fs::remove_file(folder.join(v)).is_ok() {
                if let Some(m) = self.clips.remove(v) {
                    let _ = std::fs::remove_file(self.thumbs.join(format!("{}.jpg", m.thumb)));
                }
            }
        }
        if !victims.is_empty() {
            self.prune_collections();
            self.save();
        }
        victims
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_keeps_favourites_and_newest() {
        let gb = 1024 * 1024 * 1024u64;
        let clips = vec![
            ("old.mp4".to_string(), 2 * gb, 100, false),
            ("fav.mp4".to_string(), 2 * gb, 50, true),
            ("mid.mp4".to_string(), 2 * gb, 200, false),
            ("new.mp4".to_string(), 2 * gb, 300, false),
        ];
        assert_eq!(cleanup_candidates(&clips, 5 * gb), vec!["old.mp4", "mid.mp4"]);
        assert_eq!(cleanup_candidates(&clips, 8 * gb), Vec::<String>::new());
        assert_eq!(cleanup_candidates(&clips, 0), Vec::<String>::new());
        // can't go below the favourites
        assert_eq!(cleanup_candidates(&clips, 1), vec!["old.mp4", "mid.mp4", "new.mp4"]);
    }

    #[test]
    fn safe_names_only() {
        assert_eq!(safe_name("clip.mp4"), Some("clip.mp4"));
        assert_eq!(safe_name("shot.png"), Some("shot.png"));
        for bad in ["..\\x.mp4", "a/b.mp4", "C:x.mp4", "x.txt", "", ".mp4", "x.mp4.part"] {
            assert_eq!(safe_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn thumb_key_changes_with_file() {
        assert_ne!(thumb_key("a.mp4", 1, 2), thumb_key("a.mp4", 1, 3));
        assert_eq!(thumb_key("a.mp4", 1, 2), thumb_key("a.mp4", 1, 2));
        assert_eq!(fnv("").len(), 16);
    }

    #[test]
    fn json_sorted_newest_first_and_rename() {
        let dir = std::env::temp_dir().join(format!("om-lib-{}", std::process::id()));
        let mut lib = Library::load(&dir);
        lib.clips.insert("a.mp4".into(), ClipMeta { created: 1, ..Default::default() });
        lib.clips.insert("b.mp4".into(), ClipMeta { created: 2, favorite: true, ..Default::default() });
        lib.clips.insert("s.png".into(), ClipMeta { created: 0, ..Default::default() });
        let rows = lib.json();
        assert_eq!(rows[0]["name"], "b.mp4");
        assert_eq!(rows[0]["title"], "b");
        assert_eq!(rows[0]["kind"], "video");
        assert_eq!(rows[2]["kind"], "image");
        assert!(lib.create_collection("Best"));
        assert!(!lib.create_collection(" best "));
        assert!(lib.set_in_collection("Best", "a.mp4", true));
        assert!(!lib.set_in_collection("Best", "missing.mp4", true));
        lib.rename("a.mp4", "c.mp4");
        assert!(lib.clips.contains_key("c.mp4"));
        assert_eq!(lib.collections[0].clips, vec!["c.mp4"]);
        assert_eq!(lib.set_tags("c.mp4", &["  #Clutch ".into(), "clutch".into(), "".into(), "ACE".into()]), Some(vec!["clutch".to_string(), "ace".to_string()]));
        let again = Library::load(&dir);
        assert!(again.clips.contains_key("c.mp4"));
        assert_eq!(again.collections[0].clips, vec!["c.mp4"]);
        assert_eq!(again.clips["c.mp4"].tags, vec!["clutch", "ace"]);
        lib.remove("c.mp4");
        assert!(lib.collections[0].clips.is_empty());
        assert!(lib.rename_collection("Best", "Top"));
        lib.delete_collection("Top");
        assert!(lib.collections.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stems_and_tags() {
        assert_eq!(stem_of("a.b.mp4"), "a.b");
        assert_eq!(stem_of("x.png"), "x");
        assert!(is_image_name("X.PNG"));
        let many: Vec<String> = (0..30).map(|i| format!("t{i}")).collect();
        assert_eq!(clean_tags(&many).len(), 20);
    }
}
