//! Online metadata for local files: fixes untagged songs (title, artist,
//! album, genre) and fetches missing cover art from MusicBrainz + the Cover Art
//! Archive, and synced lyrics from LRCLIB. Free, keyless, open-data services.
//! Every request goes through [`Net`], results are cached on disk, and each
//! lookup runs once per song.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::library::Library;
use crate::model::{Track, fnv1a};
use crate::net::{Net, NetResult, enc};
use crate::providers::normalize;

/// MusicBrainz allows one request per second per client.
static MB_LAST: Mutex<Option<Instant>> = Mutex::new(None);

fn mb_json(url: &str) -> NetResult<serde_json::Value> {
    let mut attempt = 0;
    loop {
        {
            let mut last = MB_LAST.lock();
            if let Some(t) = *last {
                let wait = Duration::from_millis(1100).saturating_sub(t.elapsed());
                std::thread::sleep(wait);
            }
            *last = Some(Instant::now());
        }
        match Net::get_json(url) {
            // 503 is MusicBrainz's "slow down": back off and retry.
            Err(crate::net::NetError::Http(e)) if e.contains("503") && attempt < 3 => {
                attempt += 1;
                std::thread::sleep(Duration::from_secs(2 * attempt));
            }
            other => return other,
        }
    }
}

/// Lucene query escaping for MusicBrainz search.
fn lucene(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '"' | '\\'))
        .collect::<String>()
}

/// A MusicBrainz match for a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub release_group: Option<String>,
    pub genre: Option<String>,
}

/// Best recording for (title, artist). `artist` may be empty.
pub fn find_recording(title: &str, artist: &str) -> NetResult<Option<Match>> {
    let mut q = format!("recording:\"{}\"", lucene(title));
    if !artist.is_empty() {
        q.push_str(&format!(" AND artist:\"{}\"", lucene(artist)));
    }
    let v = mb_json(&format!(
        "https://musicbrainz.org/ws/2/recording?query={}&fmt=json&limit=5",
        enc(&q)
    ))?;
    Ok(best_match(&v, title, artist))
}

fn best_match(v: &serde_json::Value, title: &str, artist: &str) -> Option<Match> {
    let want_title = normalize(title);
    let want_artist = normalize(artist);
    for r in v["recordings"].as_array()? {
        let score = r["score"].as_u64().unwrap_or(0);
        if score < 90 {
            continue;
        }
        let rec_title = r["title"].as_str().unwrap_or_default().to_string();
        // The words we searched for must really be the title (MusicBrainz is fuzzy).
        let nt = normalize(&rec_title);
        if !(nt == want_title || nt.starts_with(&want_title) || want_title.starts_with(&nt)) {
            continue;
        }
        let credit: String = r["artist-credit"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| {
                        format!(
                            "{}{}",
                            c["name"].as_str().unwrap_or_default(),
                            c["joinphrase"].as_str().unwrap_or_default()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !want_artist.is_empty() {
            let na = normalize(&credit);
            let first = want_artist.split(' ').next().unwrap_or_default();
            if !na.contains(first) {
                continue;
            }
        }
        // Prefer the artist's own album or single over compilations.
        let releases = r["releases"].as_array().cloned().unwrap_or_default();
        let own = releases
            .iter()
            .find(|rel| {
                let rg = &rel["release-group"];
                rg["secondary-types"]
                    .as_array()
                    .is_none_or(|s| s.is_empty())
                    && matches!(rg["primary-type"].as_str(), Some("Album" | "Single" | "EP"))
            })
            .or_else(|| releases.first());
        let genre = r["tags"]
            .as_array()
            .and_then(|t| t.iter().max_by_key(|x| x["count"].as_i64().unwrap_or(0)))
            .and_then(|t| t["name"].as_str())
            .map(str::to_string);
        return Some(Match {
            title: rec_title,
            artist: credit.trim().to_string(),
            album: own
                .and_then(|r| r["release-group"]["title"].as_str().or(r["title"].as_str()))
                .unwrap_or_default()
                .to_string(),
            release_group: own
                .and_then(|r| r["release-group"]["id"].as_str())
                .map(str::to_string),
            genre,
        });
    }
    None
}

/// Front cover (250 px) of a release group, saved as a local thumbnail.
pub fn fetch_cover(release_group: &str, art_dir: &Path) -> Option<PathBuf> {
    let file = art_dir.join(format!("mb-{:016x}.jpg", fnv1a(release_group.as_bytes())));
    if file.exists() {
        return Some(file);
    }
    let bytes = Net::get_bytes(
        &format!("https://coverartarchive.org/release-group/{release_group}/front-250"),
        4 * 1024 * 1024,
    )
    .ok()?;
    crate::scanner::save_artwork(&bytes, &file).then_some(file)
}

/// Fixes up to `max` local songs that lack artwork or tags. Returns how many changed.
pub fn fix_library(lib: &Library, art_dir: &Path, max: usize) -> usize {
    let mut changed = 0;
    for t in lib.needing_metadata(max) {
        if Net::is_offline() {
            break;
        }
        let key = format!("meta:{}", t.id);
        let untagged = t.artist == "Unknown artist";
        // Untagged files were named from the file name: try both orders of
        // "A - B", since uploads disagree on which side is the artist.
        let mut candidates = vec![(
            t.title.clone(),
            if untagged {
                String::new()
            } else {
                t.artist.clone()
            },
        )];
        if untagged {
            let stem = Path::new(&t.location)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if let (Some(a), title) = crate::scanner::parse_file_name(&stem) {
                candidates.insert(0, (title.clone(), a.clone()));
                candidates.insert(1, (a, title));
            }
        }
        let mut found = None;
        for (title, artist) in candidates {
            match find_recording(&title, &artist) {
                Ok(Some(m)) => {
                    found = Some(m);
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::debug!("metadata lookup failed: {e}");
                    return changed; // network trouble: try again later
                }
            }
        }
        let ok = found.is_some();
        if let Some(m) = found {
            let art = if t.artwork.is_none() {
                m.release_group
                    .as_deref()
                    .and_then(|rg| fetch_cover(rg, art_dir))
                    .map(|p| p.to_string_lossy().to_string())
            } else {
                None
            };
            // Tagged files keep their own names; only artwork is added.
            let (title, artist, album) = if untagged {
                (m.title.as_str(), m.artist.as_str(), m.album.as_str())
            } else {
                (t.title.as_str(), t.artist.as_str(), "")
            };
            lib.apply_metadata(
                &t.id,
                title,
                artist,
                album,
                art.as_deref(),
                m.genre.as_deref(),
            );
            changed += 1;
        }
        lib.mark_lookup(&key, ok);
    }
    changed
}

/// Synced (LRC) or plain lyrics from LRCLIB, cached under `cache_dir`. Only the
/// cache is used unless `online`.
pub fn lyrics(t: &Track, lib: &Library, cache_dir: &Path, online: bool) -> Option<String> {
    // Keyed by the song, not the file: survives renames by the fixer and is
    // shared by a downloaded copy and its online original.
    let song = format!("{}|{}", normalize(&t.artist), normalize(&t.title));
    let file = cache_dir.join(format!("{:016x}.lrc", fnv1a(song.as_bytes())));
    if let Ok(s) = std::fs::read_to_string(&file) {
        return Some(s);
    }
    let key = format!("lyrics:{song}");
    if !online || Net::is_offline() || lib.lookup_done(&key) || t.artist == "Unknown artist" {
        return None;
    }
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        enc(&t.title),
        enc(&t.artist)
    );
    if t.duration_ms > 0 {
        url.push_str(&format!("&duration={}", t.duration_ms / 1000));
    }
    // "Not found" is an answer; anything else is network trouble, tried again
    // the next time the lyrics are opened.
    let ask = |url: &str| match Net::get_json(url) {
        Ok(v) => Ok(Some(v)),
        Err(crate::net::NetError::Http(e)) if e.contains("404") => Ok(None),
        Err(e) => Err(e),
    };
    let mut hit = ask(&url).ok()?.filter(|v| v.is_object());
    if hit.is_none() {
        let found = ask(&format!(
            "https://lrclib.net/api/search?track_name={}&artist_name={}",
            enc(&t.title),
            enc(&t.artist)
        ))
        .ok()?;
        hit = found.as_ref().and_then(|v| {
            let list = v.as_array()?;
            list.iter()
                .find(|x| x["syncedLyrics"].is_string())
                .or_else(|| list.first())
                .cloned()
        });
    }
    let text = hit.and_then(|v| {
        v["syncedLyrics"]
            .as_str()
            .or(v["plainLyrics"].as_str())
            .map(str::to_string)
    });
    lib.mark_lookup(&key, text.is_some());
    let text = text?;
    let _ = std::fs::create_dir_all(cache_dir);
    let _ = std::fs::write(&file, &text);
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_artists_own_release_over_compilations() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"recordings":[{"score":100,"title":"Headlights",
              "artist-credit":[{"name":"Alok","joinphrase":" & "},{"name":"Alan Walker","joinphrase":" feat. "},{"name":"KIDDO"}],
              "tags":[{"name":"dance","count":2},{"name":"edm","count":5}],
              "releases":[
                {"title":"The Dome 101","release-group":{"id":"comp","title":"The Dome 101","primary-type":"Album","secondary-types":["Compilation"]}},
                {"title":"Headlights","release-group":{"id":"single","title":"Headlights","primary-type":"Single"}}]}]}"#,
        )
        .unwrap();
        let m = best_match(&v, "Headlights", "Alok").unwrap();
        assert_eq!(m.artist, "Alok & Alan Walker feat. KIDDO");
        assert_eq!(m.release_group.as_deref(), Some("single"));
        assert_eq!(m.genre.as_deref(), Some("edm"));
        assert!(best_match(&v, "Headlights", "Someone Else").is_none());
        assert!(best_match(&v, "Other Song", "Alok").is_none());
    }
}
