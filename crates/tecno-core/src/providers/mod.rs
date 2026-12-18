//! Online catalogues. Official, documented APIs only: Jamendo, Audius and the
//! Internet Archive. No scraping, no unofficial APIs, no DRM-protected
//! services. Every request goes through [`crate::net::Net`], so Offline mode
//! blocks them all.

pub mod archive;
pub mod audius;
pub mod jamendo;
pub mod radio;

use crate::model::{Provider, Track};
use crate::net::{NetError, NetResult};

/// API credentials. Jamendo needs a client_id (free from devportal.jamendo.com);
/// Audius works without a key but accepts one.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    pub jamendo_client_id: Option<String>,
    pub audius_api_key: Option<String>,
}

mod baked {
    include!(concat!(env!("OUT_DIR"), "/keys.rs"));
}

fn unmask((data, mask): (&[u8], &[u8])) -> Option<String> {
    let bytes: Vec<u8> = data.iter().zip(mask).map(|(d, m)| d ^ m).collect();
    String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
}

impl Keys {
    /// The app's own keys, baked in at build time from the git-ignored `.env`
    /// (or CI secrets). Users never enter keys.
    pub fn from_build_env() -> Self {
        Keys {
            jamendo_client_id: unmask(baked::TECNO_JAMENDO_CLIENT_ID),
            audius_api_key: unmask(baked::TECNO_AUDIUS_API_KEY),
        }
    }
}

/// Genres offered on the Search screen; mapped per provider.
pub const GENRES: [(&str, u16, u16); 10] = [
    ("Electronic", 280, 330),
    ("Hip-Hop", 20, 350),
    ("Rock", 0, 20),
    ("Pop", 320, 280),
    ("Lo-fi", 200, 250),
    ("Jazz", 40, 10),
    ("Classical", 50, 200),
    ("Ambient", 180, 220),
    ("Folk", 90, 40),
    ("Metal", 350, 0),
];

/// Moods on Home and Search: (name, Jamendo/Archive tag, Audius genre, hue, hue).
pub const MOODS: [(&str, &str, &str, u16, u16); 8] = [
    ("Chill", "chillout", "Downtempo", 195, 230),
    ("Focus", "ambient", "Ambient", 215, 260),
    ("Workout", "electronic", "Electro", 12, 350),
    ("Party", "dance", "House", 320, 280),
    ("Late night", "synthwave", "Vaporwave", 275, 330),
    ("Sad", "piano", "Acoustic", 225, 250),
    ("Sleep", "relaxation", "Ambient", 240, 200),
    ("Gaming", "chiptune", "Trap", 130, 170),
];

/// Songs for a mood from one catalogue.
pub fn mood(p: Provider, keys: &Keys, mood: &str, limit: usize) -> NetResult<Vec<Track>> {
    let (_, tag, genre, _, _) = MOODS
        .iter()
        .find(|m| m.0.eq_ignore_ascii_case(mood))
        .copied()
        .ok_or_else(|| NetError::Decode(format!("unknown mood {mood}")))?;
    match p {
        Provider::Jamendo => jamendo::trending(keys, Some(tag), limit),
        Provider::Audius => audius::trending(keys, Some(genre), limit),
        Provider::InternetArchive => archive::popular(Some(tag), limit),
    }
}

pub fn search(p: Provider, keys: &Keys, q: &str, limit: usize) -> NetResult<Vec<Track>> {
    match p {
        Provider::Jamendo => jamendo::search(keys, q, limit),
        Provider::Audius => audius::search(keys, q, limit),
        Provider::InternetArchive => archive::search(q, limit),
    }
}

pub fn trending(p: Provider, keys: &Keys, limit: usize) -> NetResult<Vec<Track>> {
    match p {
        Provider::Jamendo => jamendo::trending(keys, None, limit),
        Provider::Audius => audius::trending(keys, None, limit),
        Provider::InternetArchive => archive::popular(None, limit),
    }
}

pub fn genre(p: Provider, keys: &Keys, genre: &str, limit: usize) -> NetResult<Vec<Track>> {
    match p {
        Provider::Jamendo => jamendo::trending(keys, Some(genre), limit),
        Provider::Audius => audius::trending(keys, Some(genre), limit),
        Provider::InternetArchive => archive::popular(Some(genre), limit),
    }
}

/// Searches every enabled provider in parallel and interleaves the results.
pub fn search_all(
    enabled: &[Provider],
    keys: &Keys,
    q: &str,
    per: usize,
) -> (Vec<Track>, Vec<String>) {
    let results: Vec<(Provider, NetResult<Vec<Track>>)> = std::thread::scope(|s| {
        let handles: Vec<_> = enabled
            .iter()
            .map(|p| (*p, s.spawn(move || search(*p, keys, q, per))))
            .collect();
        handles
            .into_iter()
            .map(|(p, h)| {
                (
                    p,
                    h.join()
                        .unwrap_or_else(|_| Err(NetError::Http("panicked".into()))),
                )
            })
            .collect()
    });
    let mut lists = Vec::new();
    let mut errors = Vec::new();
    for (p, r) in results {
        match r {
            Ok(v) => lists.push(v),
            Err(NetError::Offline) => {}
            Err(e) => errors.push(format!("{}: {e}", p.label())),
        }
    }
    let merged = interleave(lists);
    (rank(q, merged), errors)
}

/// Lowercase words, punctuation dropped: "Headlights (feat. KIDDO)" -> "headlights feat kiddo".
pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// How well `t` answers the query `q` (already normalised).
pub fn relevance(q: &str, t: &Track) -> f32 {
    if q.is_empty() {
        return 0.0;
    }
    let title = normalize(&t.title);
    let artist = normalize(&t.artist);
    let words: Vec<&str> = q.split(' ').collect();
    let in_text = |text: &str| {
        let tw: Vec<&str> = text.split(' ').collect();
        words
            .iter()
            .filter(|w| tw.iter().any(|x| x.starts_with(**w)))
            .count() as f32
            / words.len() as f32
    };
    let mut score: f32 = if title == q {
        100.0
    } else if title.starts_with(q) {
        82.0
    } else if title.contains(q) {
        68.0
    } else {
        50.0 * in_text(&title)
    };
    let both = format!("{title} {artist}");
    if in_text(&both) >= 1.0 {
        score += 25.0;
    }
    if artist == q {
        score += 60.0;
    } else if artist.contains(q) {
        score += 30.0;
    }
    if in_text(&both) == 0.0 {
        return 0.0;
    }
    score += (8.0 * (1.0 + t.popularity as f32).log10()).min(30.0);
    let raw = t.title.to_lowercase();
    if raw.contains('_') || raw.contains("mp3") || raw.contains("kbps") || raw.contains("64kb") {
        score -= 40.0;
    }
    if t.duration_ms > 0 && t.duration_ms < 45_000 {
        score -= 25.0;
    }
    score
}

/// Sorts by relevance, drops results unrelated to the query and duplicates
/// (same title and artist from two sources).
pub fn rank(query: &str, tracks: Vec<Track>) -> Vec<Track> {
    let q = normalize(query);
    let mut scored: Vec<(f32, Track)> = tracks
        .into_iter()
        .map(|t| (relevance(&q, &t), t))
        .filter(|(s, _)| *s > 12.0)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = std::collections::HashSet::new();
    scored
        .into_iter()
        .filter(|(_, t)| seen.insert((normalize(&t.title), normalize(&t.artist))))
        .map(|(_, t)| t)
        .collect()
}

fn interleave(lists: Vec<Vec<Track>>) -> Vec<Track> {
    let mut iters: Vec<_> = lists.into_iter().map(|v| v.into_iter()).collect();
    let mut out = Vec::new();
    loop {
        let mut any = false;
        for it in iters.iter_mut() {
            if let Some(t) = it.next() {
                out.push(t);
                any = true;
            }
        }
        if !any {
            return out;
        }
    }
}

/// "http://creativecommons.org/licenses/by-nc-sa/3.0/" -> "CC BY-NC-SA 3.0".
pub fn licence_label(url: &str) -> Option<String> {
    let u = url.to_ascii_lowercase();
    if u.contains("publicdomain/zero") {
        return Some("CC0".into());
    }
    if u.contains("publicdomain") {
        return Some("Public domain".into());
    }
    let rest = u.split("/licenses/").nth(1)?;
    let mut parts = rest.trim_matches('/').split('/');
    let kind = parts.next()?.to_ascii_uppercase();
    let ver = parts.next().unwrap_or("");
    Some(if ver.is_empty() {
        format!("CC {kind}")
    } else {
        format!("CC {kind} {ver}")
    })
}

pub(crate) fn s(v: &serde_json::Value, k: &str) -> String {
    match &v[k] {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licence_labels() {
        assert_eq!(
            licence_label("http://creativecommons.org/licenses/by-nc-sa/3.0/").as_deref(),
            Some("CC BY-NC-SA 3.0")
        );
        assert_eq!(
            licence_label("https://creativecommons.org/licenses/by/4.0").as_deref(),
            Some("CC BY 4.0")
        );
        assert_eq!(
            licence_label("http://creativecommons.org/publicdomain/zero/1.0/").as_deref(),
            Some("CC0")
        );
        assert_eq!(licence_label("http://example.com"), None);
    }

    #[test]
    fn ranks_exact_titles_first_and_drops_junk() {
        let mk = |id: &str, title: &str, artist: &str, pop: u32| {
            let mut t = Track::new(id, title, "");
            t.artist = artist.into();
            t.popularity = pop;
            t.duration_ms = 150_000;
            t
        };
        let out = rank(
            "Montagem Xonada",
            vec![
                mk("a", "montagem_xonada_mp3_64kb", "someone", 0),
                mk("b", "Unrelated Song", "Nobody", 900_000),
                mk("c", "MONTAGEM XONADA", "MXZI", 5_000),
                mk("d", "Montagem Xonada (Slowed)", "Fan", 100),
                mk("e", "Montagem Xonada", "MXZI", 10),
            ],
        );
        let ids: Vec<_> = out.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            ["c", "d", "a"],
            "exact first, duplicate merged, unrelated dropped"
        );
    }

    #[test]
    fn interleaves_round_robin() {
        let t = |i: &str| Track::new(i, i, "");
        let out = interleave(vec![vec![t("a1"), t("a2"), t("a3")], vec![t("b1")]]);
        let ids: Vec<_> = out.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a1", "b1", "a2", "a3"]);
    }
}
