//! Folder scanner: walks music folders, reads tags and embedded artwork with
//! lofty, and indexes changed files only.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::prelude::*;
use lofty::tag::ItemKey;

use crate::library::Library;
use crate::model::{Source, Track, fnv1a};

pub const AUDIO_EXTENSIONS: [&str; 10] = [
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "wav", "mp4", "aiff",
];

#[derive(Clone, Debug, Default)]
pub struct ScanReport {
    pub seen: usize,
    pub added_or_updated: usize,
    pub removed: usize,
    pub failed: usize,
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Scans `roots` into the library. `source` is Local for user folders and
/// Downloaded for the app's own download folder. `progress` gets file counts.
pub fn scan(
    lib: &Library,
    roots: &[PathBuf],
    art_dir: &Path,
    source: Source,
    mut progress: impl FnMut(usize),
) -> ScanReport {
    let mut report = ScanReport::default();
    let _ = std::fs::create_dir_all(art_dir);
    for root in roots {
        for entry in walkdir::WalkDir::new(root)
            .follow_links(true)
            .into_iter()
            .filter_entry(|e| {
                // Skip hidden folders and Android's notification/ringtone dirs.
                let name = e.file_name().to_string_lossy();
                !(name.starts_with('.') && e.depth() > 0)
                    && !matches!(name.as_ref(), "Notifications" | "Ringtones" | "Alarms")
            })
            .flatten()
        {
            let path = entry.path();
            if !entry.file_type().is_file() || !is_audio(path) {
                continue;
            }
            report.seen += 1;
            if report.seen % 25 == 0 {
                progress(report.seen);
            }
            let Ok(meta) = entry.metadata() else { continue };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let size = meta.len() as i64;
            let loc = path.to_string_lossy().to_string();
            if lib.file_stamp(&loc) == Some((mtime, size)) {
                continue;
            }
            match read_track(path, art_dir, source) {
                Some(t) => {
                    if lib.upsert(&t, mtime, size).is_ok() {
                        report.added_or_updated += 1;
                    }
                }
                None => report.failed += 1,
            }
        }
    }
    report.removed = lib.prune_missing();
    progress(report.seen);
    report
}

/// Reads one file's tags into a Track (title falls back to the file name).
pub fn read_track(path: &Path, art_dir: &Path, source: Source) -> Option<Track> {
    let loc = path.to_string_lossy().to_string();
    let id = format!(
        "{}:{:016x}",
        if source == Source::Downloaded {
            "dl"
        } else {
            "local"
        },
        fnv1a(loc.as_bytes())
    );
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut t = Track::new(id, stem, loc);
    t.source = source;
    let tagged = match lofty::read_from_path(path) {
        Ok(f) => f,
        Err(e) => {
            tracing::debug!("tags unreadable for {}: {e}", path.display());
            // Still playable: index by file name.
            return Some(t);
        }
    };
    t.duration_ms = tagged.properties().duration().as_millis() as u32;
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        if let Some(v) = tag.title().filter(|v| !v.trim().is_empty()) {
            t.title = v.trim().to_string();
        }
        t.artist = tag
            .artist()
            .or_else(|| tag.get_string(ItemKey::AlbumArtist).map(Into::into))
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        t.album = tag
            .album()
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        t.genre = tag.genre().map(|v| v.to_string());
        t.track_no = tag.track();
        t.year = tag.date().map(|d| d.year as u32);
        if let Some(lic) = tag.get_string(ItemKey::License) {
            t.licence = Some(lic.to_string());
        }
        if let Some(pic) = tag.pictures().first() {
            let key = if t.album.is_empty() {
                t.id.clone()
            } else {
                format!("{}|{}", t.artist, t.album)
            };
            let file = art_dir.join(format!("{:016x}.jpg", fnv1a(key.as_bytes())));
            if file.exists() || save_artwork(pic.data(), &file) {
                t.artwork = Some(file.to_string_lossy().to_string());
            }
        }
    }
    if t.artist.is_empty() {
        t.artist = "Unknown artist".into();
    }
    t.art_hues = Track::hues_for(if t.album.is_empty() { &t.id } else { &t.album });
    Some(t)
}

/// Decodes embedded art and stores a 512 px JPEG thumbnail.
pub fn save_artwork(bytes: &[u8], file: &Path) -> bool {
    let Ok(img) = image::load_from_memory(bytes) else {
        return false;
    };
    let thumb = img.thumbnail(512, 512).to_rgb8();
    let Ok(mut out) = std::fs::File::create(file) else {
        return false;
    };
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
    thumb.write_with_encoder(enc).is_ok()
}

/// Lyrics for a local file: an `.lrc` next to it, else embedded lyrics.
pub fn lyrics_for(path: &Path) -> Option<String> {
    let lrc = path.with_extension("lrc");
    if let Ok(s) = std::fs::read_to_string(&lrc) {
        return Some(s);
    }
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.get_string(ItemKey::Lyrics)
        .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_audio_extensions() {
        assert!(is_audio(Path::new("/a/b.MP3")));
        assert!(is_audio(Path::new("x.flac")));
        assert!(!is_audio(Path::new("cover.jpg")));
        assert!(!is_audio(Path::new("noext")));
    }

    #[test]
    fn scans_a_folder_and_skips_unchanged_files() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("My Song.wav");
        crate::testutil::write_sine_wav(&wav, 44_100, 1, 0.5, 440.0);
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        let lib = Library::open_in_memory().unwrap();
        let art = dir.path().join("art");
        let r = scan(
            &lib,
            &[dir.path().to_path_buf()],
            &art,
            Source::Local,
            |_| {},
        );
        assert_eq!((r.seen, r.added_or_updated), (1, 1));
        let tracks = lib.tracks(None, Default::default());
        assert_eq!(tracks[0].title, "My Song");
        assert!((450..=550).contains(&tracks[0].duration_ms));
        let r = scan(
            &lib,
            &[dir.path().to_path_buf()],
            &art,
            Source::Local,
            |_| {},
        );
        assert_eq!(r.added_or_updated, 0);
        std::fs::remove_file(&wav).unwrap();
        let r = scan(
            &lib,
            &[dir.path().to_path_buf()],
            &art,
            Source::Local,
            |_| {},
        );
        assert_eq!(r.removed, 1);
    }
}
