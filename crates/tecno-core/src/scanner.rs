//! Folder scanner: walks music folders, reads tags and embedded artwork with
//! lofty, and indexes changed files only.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::prelude::*;
use lofty::tag::ItemKey;

use crate::library::Library;
use crate::model::{Source, Track, fnv1a};

pub const AUDIO_EXTENSIONS: [&str; 11] = [
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "wav", "aiff", "webm", "mka",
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

/// Folder names that hold recordings, voice notes or sound effects rather than music.
const CLIP_DIRS: [&str; 16] = [
    "sfx",
    "sound effects",
    "soundeffects",
    "sounds",
    "sound",
    "effects",
    "fx",
    "voice notes",
    "voice recorder",
    "recordings",
    "recorder",
    "call recordings",
    "callrecord",
    "ui",
    "game",
    "games",
];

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
                // Skip hidden folders, Android's notification/ringtone dirs,
                // app data, and any folder marked with `.nomedia`.
                let name = e.file_name().to_string_lossy();
                if e.depth() > 0 && name.starts_with('.') {
                    return false;
                }
                if matches!(
                    name.as_ref(),
                    "Notifications"
                        | "Ringtones"
                        | "Alarms"
                        | "Android"
                        | "DCIM"
                        | "Movies"
                        | "Pictures"
                        | "Screenshots"
                        | "Screen recordings"
                ) {
                    return false;
                }
                !(e.file_type().is_dir() && e.path().join(".nomedia").exists())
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
            match read_file(path, art_dir, source) {
                Some(f) => {
                    let clip = !f.tagged_as_music
                        && is_clip(path.strip_prefix(root).unwrap_or(path), f.track.duration_ms);
                    if lib.upsert_file(&f.track, mtime, size, clip).is_ok() {
                        report.added_or_updated += 1;
                    }
                }
                None => report.failed += 1,
            }
        }
    }
    report.removed = lib.prune_missing();
    if source == Source::Local {
        mark_sound_packs(lib);
    }
    lib.mark_duplicates();
    progress(report.seen);
    report
}

/// A short clip, recording or sound effect rather than a song. Files with real
/// music tags (title and artist) are never clips.
pub fn is_clip(rel_path: &Path, duration_ms: u32) -> bool {
    if duration_ms > 0 && duration_ms < 30_000 {
        return true;
    }
    let short = duration_ms > 0 && duration_ms < 120_000;
    if !short {
        return false;
    }
    let in_clip_dir = rel_path.parent().is_some_and(|dir| {
        dir.components().any(|c| {
            let n = c.as_os_str().to_string_lossy().to_lowercase();
            CLIP_DIRS.contains(&n.as_str())
                || n.contains("voice note")
                || n.contains("whatsapp audio")
                || n.contains("recording")
                || n.contains("voice recorder")
        })
    });
    let stem = rel_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    // `cindervane_grumble2`, `dive_loop`, `ui_click_03`: identifiers, not song names.
    let identifier = !stem.contains(' ')
        && stem.contains('_')
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let voice_note =
        stem.starts_with("PTT-") || stem.starts_with("AUD-") || stem.starts_with("Recording");
    in_clip_dir || voice_note || (identifier && duration_ms < 90_000)
}

/// A folder where most files are a few seconds long is a sound pack (game
/// assets, sample packs): every short file in it is a clip.
fn mark_sound_packs(lib: &Library) {
    use std::collections::HashMap;
    let files = lib.local_files();
    let mut dirs: HashMap<&Path, (usize, usize)> = HashMap::new();
    for (_, loc, dur, _) in &files {
        let Some(dir) = Path::new(loc).parent() else {
            continue;
        };
        let e = dirs.entry(dir).or_default();
        e.0 += 1;
        if *dur > 0 && *dur < 20_000 {
            e.1 += 1;
        }
    }
    for (id, loc, dur, clip) in &files {
        if *clip || *dur == 0 || *dur >= 120_000 {
            continue;
        }
        let Some(dir) = Path::new(loc).parent() else {
            continue;
        };
        if let Some(&(n, short)) = dirs.get(dir)
            && n >= 6
            && short * 2 >= n
        {
            lib.set_clip(id, true);
        }
    }
}

/// One scanned file.
pub struct ScannedFile {
    pub track: Track,
    /// Has a real title and artist in its tags.
    pub tagged_as_music: bool,
}

/// Reads one file's tags into a Track (title falls back to the file name).
pub fn read_track(path: &Path, art_dir: &Path, source: Source) -> Option<Track> {
    read_file(path, art_dir, source).map(|f| f.track)
}

pub fn read_file(path: &Path, art_dir: &Path, source: Source) -> Option<ScannedFile> {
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
    let (name_artist, name_title) = parse_file_name(&stem);
    let mut t = Track::new(id, name_title, loc);
    t.source = source;
    let mut picture: Option<Vec<u8>> = None;
    let mut tag_title = None;
    let mut tag_artist = None;
    match lofty::read_from_path(path) {
        Ok(tagged) => {
            t.duration_ms = tagged.properties().duration().as_millis() as u32;
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                tag_title = tag
                    .title()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty());
                tag_artist = tag
                    .artist()
                    .or_else(|| tag.get_string(ItemKey::AlbumArtist).map(Into::into))
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty());
                t.album = tag
                    .album()
                    .map(|v| v.trim().to_string())
                    .unwrap_or_default();
                t.genre = tag
                    .genre()
                    .map(|v| v.to_string())
                    .filter(|v| !v.trim().is_empty());
                t.track_no = tag.track();
                t.year = tag.date().map(|d| d.year as u32);
                if let Some(lic) = tag.get_string(ItemKey::License) {
                    t.licence = Some(lic.to_string());
                }
                picture = tag.pictures().first().map(|p| p.data().to_vec());
            }
        }
        Err(e) => tracing::debug!("tags unreadable for {}: {e}", path.display()),
    }
    // The tag reader failed or found no duration: ask the demuxer.
    if (t.duration_ms == 0 || (tag_title.is_none() && picture.is_none()))
        && let Some(p) = crate::player::source::probe_file(path)
    {
        if t.duration_ms == 0 {
            t.duration_ms = p.duration_ms.min(u32::MAX as u64) as u32;
        }
        tag_title = tag_title.or(p.title.filter(|v| !v.trim().is_empty()));
        tag_artist = tag_artist.or(p.artist.filter(|v| !v.trim().is_empty()));
        if t.album.is_empty() {
            t.album = p.album.unwrap_or_default();
        }
        t.genre = t.genre.take().or(p.genre);
        picture = picture.or(p.picture);
    }
    let tagged_as_music = tag_title.is_some() && tag_artist.is_some();
    if let Some(v) = tag_title {
        t.title = clean_title(&v);
    }
    t.artist = tag_artist
        .or(name_artist)
        .unwrap_or_else(|| "Unknown artist".into());
    if let Some(data) = picture {
        let key = if t.album.is_empty() {
            t.id.clone()
        } else {
            format!("{}|{}", t.artist, t.album)
        };
        let file = art_dir.join(format!("{:016x}.jpg", fnv1a(key.as_bytes())));
        if file.exists() || save_artwork(&data, &file) {
            t.artwork = Some(file.to_string_lossy().to_string());
        }
    }
    t.art_hues = Track::hues_for(if t.album.is_empty() { &t.id } else { &t.album });
    Some(ScannedFile {
        track: t,
        tagged_as_music,
    })
}

/// Words downloaders and video uploads add to names; never part of the song title.
const JUNK: [&str; 26] = [
    "official music video",
    "official lyric video",
    "official video",
    "official audio",
    "lyric video",
    "lyrical video",
    "lyrics video",
    "with lyrics",
    "lyrics",
    "lyric",
    "visualizer",
    "visualiser",
    "audio",
    "video",
    "hd",
    "hq",
    "4k",
    "mv",
    "320kbps",
    "320 kbps",
    "128kbps",
    "320k",
    "128k",
    "mp3",
    "full song",
    "full audio",
];

/// Removes downloader junk: `(Official Video)`, `[Lyrics]`, `y2mate.com - `,
/// trailing `Lyrics`, doubled spaces.
pub fn clean_title(raw: &str) -> String {
    let s = strip_sites(&raw.replace('_', " "));
    // Bracketed junk.
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open) = rest.find(['(', '[']) {
        let close_ch = if rest.as_bytes()[open] == b'(' {
            ')'
        } else {
            ']'
        };
        let Some(close) = rest[open..].find(close_ch).map(|c| c + open) else {
            break;
        };
        let inner = rest[open + 1..close].trim().to_lowercase();
        out.push_str(&rest[..open]);
        if !JUNK
            .iter()
            .any(|j| inner == *j || inner.trim_end_matches(" version") == *j)
            && !inner.contains(".com")
        {
            out.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    // Trailing bare junk words ("Sahiba Lyrics").
    let mut t = out.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let lower = t.to_lowercase();
        let Some(j) = JUNK.iter().find(|j| lower.ends_with(&format!(" {j}"))) else {
            break;
        };
        t.truncate(t.len() - j.len() - 1);
    }
    strip_stamp(t.trim_matches(|c: char| c == '-' || c == '|' || c.is_whitespace())).to_string()
}

/// Removes the time some downloaders add to a name: a last word of 13 digits
/// (milliseconds since 1970), as in "Song Name 1798037666914".
pub fn strip_stamp(title: &str) -> &str {
    match title.rsplit_once(' ') {
        Some((name, n))
            if n.len() == 13
                && n.starts_with('1')
                && n.bytes().all(|b| b.is_ascii_digit())
                && !name.trim().is_empty() =>
        {
            name.trim_end_matches([' ', '-', '|'])
        }
        _ => title,
    }
}

/// Removes downloader site names such as "y2mate.com - " or "(SpotiDownloader.com)".
fn strip_sites(raw: &str) -> String {
    let mut s = raw.to_string();
    for site in [
        "y2mate.com",
        "spotidownloader.com",
        "spotifydown.com",
        "savefrom.net",
        "ytmp3.cc",
        "mp3juices",
    ] {
        if let Some(i) = s.to_lowercase().find(site) {
            s = format!("{}{}", &s[..i], &s[i + site.len()..]);
            s = s.trim_start_matches([' ', '-', '_', '|']).to_string();
        }
    }
    s.replace("()", "").replace("[]", "")
}

/// `Artist - Title (Official Video)` -> (Some(artist), title). `Title Lyrics - Artist`
/// (the lyric-channel pattern) is swapped round.
pub fn parse_file_name(stem: &str) -> (Option<String>, String) {
    let stripped = strip_sites(stem.trim());
    let stem = stripped.trim();
    for sep in [" - ", " – ", " — ", " | ", " -- "] {
        if let Some((left, right)) = stem.split_once(sep) {
            let (l, r) = (clean_title(left), clean_title(right));
            if l.is_empty() || r.is_empty() {
                continue;
            }
            let left_lower = left.to_lowercase();
            if left_lower.contains("lyric") && !right.to_lowercase().contains("lyric") {
                return (Some(r), l);
            }
            return (Some(l), r);
        }
    }
    let title = clean_title(stem);
    (
        None,
        if title.is_empty() {
            stem.to_string()
        } else {
            title
        },
    )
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

/// A small copy of a cached cover, made on first use. A row shows 48 px: giving
/// the page the full cover there costs over ten times the memory.
pub fn thumbnail(cover: &Path, size: u32) -> Option<std::path::PathBuf> {
    let name = cover.file_name()?.to_str()?;
    let file = cover.with_file_name(format!("t{size}-{name}"));
    if file.exists() {
        return Some(file);
    }
    let img = image::load_from_memory(&std::fs::read(cover).ok()?).ok()?;
    if img.width().max(img.height()) <= size {
        return Some(cover.to_path_buf());
    }
    // Written aside and renamed, so a half-written file is never served.
    let part = file.with_extension(format!("{:?}.part", std::thread::current().id()));
    let mut out = std::fs::File::create(&part).ok()?;
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    img.thumbnail(size, size)
        .to_rgb8()
        .write_with_encoder(enc)
        .ok()?;
    std::fs::rename(&part, &file).ok()?;
    Some(file)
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
    fn makes_small_covers_once_and_never_enlarges() {
        let dir = tempfile::tempdir().unwrap();
        let cover = dir.path().join("c.jpg");
        let mut png = Vec::new();
        image::RgbImage::from_pixel(600, 600, image::Rgb([200, 20, 30]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(save_artwork(&png, &cover));
        let small = thumbnail(&cover, 144).unwrap();
        let size = |p: &Path| {
            image::load_from_memory(&std::fs::read(p).unwrap())
                .unwrap()
                .width()
        };
        assert_eq!((size(&cover), size(&small)), (512, 144));
        assert_eq!(thumbnail(&cover, 144), Some(small));
        assert_eq!(thumbnail(&cover, 900), Some(cover));
    }

    #[test]
    fn parses_downloader_file_names() {
        assert_eq!(
            parse_file_name("Alok, Alan Walker - Headlights (feat. KIDDO) [Official Video]"),
            (
                Some("Alok, Alan Walker".into()),
                "Headlights (feat. KIDDO)".into()
            )
        );
        assert_eq!(
            parse_file_name("Sahiba Lyrics - Aditya Rikhari"),
            (Some("Aditya Rikhari".into()), "Sahiba".into())
        );
        assert_eq!(
            parse_file_name("y2mate.com - FENOMENAL - Ultra Slowed"),
            (Some("FENOMENAL".into()), "Ultra Slowed".into())
        );
        assert_eq!(parse_file_name("dive_loop"), (None, "dive loop".into()));
        assert_eq!(
            clean_title("NO BATIDÃO (Slowed + Reverb) (Lyrics)"),
            "NO BATIDÃO (Slowed + Reverb)"
        );
        assert_eq!(
            clean_title("Raatan_Lambiyan_1798037666914"),
            "Raatan Lambiyan"
        );
        assert_eq!(clean_title("Summer of 1999"), "Summer of 1999");
        assert_eq!(clean_title("1798037666914"), "1798037666914");
    }

    #[test]
    fn detects_clips_and_sound_effects() {
        let p = Path::new;
        assert!(is_clip(p("game/cindervane_grumble1.ogg"), 1_000));
        assert!(is_clip(p("Download/dive_loop.ogg"), 33_000));
        assert!(is_clip(
            p("Download/draconic_crucible_smelting.ogg"),
            46_000
        ));
        assert!(is_clip(
            p("WhatsApp/Media/WhatsApp Voice Notes/PTT-20261209.opus"),
            40_000
        ));
        assert!(!is_clip(p("Music/Headlights.mp3"), 158_000));
        assert!(!is_clip(p("Music/Short Interlude.mp3"), 75_000));
        assert!(!is_clip(p("Music/unknown_length.mp3"), 0));
    }

    #[test]
    fn sound_pack_folders_become_clips() {
        let lib = Library::open_in_memory().unwrap();
        for i in 0..8 {
            let mut t = Track::new(
                format!("local:{i}"),
                format!("s{i}"),
                format!("/pack/s {i}.ogg"),
            );
            t.duration_ms = if i < 6 { 2_000 } else { 60_000 };
            lib.upsert(&t, 0, 0).unwrap();
        }
        let mut song = Track::new("local:song", "Song", "/music/Song.mp3");
        song.duration_ms = 60_000;
        lib.upsert(&song, 0, 0).unwrap();
        mark_sound_packs(&lib);
        assert_eq!(lib.count(None), 1, "only the real song stays visible");
    }

    #[test]
    fn copies_of_one_song_show_once() {
        let lib = Library::open_in_memory().unwrap();
        let mk = |id: &str, title: &str, loc: &str, ms: u32| {
            let mut t = Track::new(id, title, loc);
            t.duration_ms = ms;
            t
        };
        lib.upsert(
            &mk("a", "Sahiba", "/Music/Sahiba.mp3", 200_000),
            0,
            5_000_000,
        )
        .unwrap();
        lib.upsert(
            &mk("b", "Sahiba", "/Download/Sahiba (1).mp3", 201_500),
            0,
            3_000_000,
        )
        .unwrap();
        // Same title but a different length is another version, not a copy.
        lib.upsert(
            &mk("c", "Sahiba", "/Music/Sahiba long.mp3", 320_000),
            0,
            4_000_000,
        )
        .unwrap();
        lib.upsert(&mk("d", "Other", "/Music/Other.mp3", 200_000), 0, 1_000_000)
            .unwrap();
        assert_eq!(lib.mark_duplicates(), 1);
        let ids: Vec<String> = lib
            .tracks(None, Default::default())
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert!(ids.contains(&"a".to_string()), "biggest copy is kept");
        assert!(!ids.contains(&"b".to_string()));
        assert!(ids.contains(&"c".to_string()) && ids.contains(&"d".to_string()));
    }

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
        crate::testutil::write_sine_wav(&wav, 8_000, 1, 35.0, 440.0);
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
        assert!((34_500..=35_500).contains(&tracks[0].duration_ms));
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
