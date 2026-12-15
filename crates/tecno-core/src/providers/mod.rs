//! Online catalogues. Official, documented APIs only: Jamendo, Audius and the
//! Internet Archive. No scraping, no unofficial APIs, no DRM-protected
//! services. Every request goes through [`crate::net::Net`], so Offline mode
//! blocks them all.

pub mod archive;
pub mod audius;
pub mod jamendo;

use crate::model::{Provider, Track};
use crate::net::{NetError, NetResult};

/// API credentials. Jamendo needs a client_id (free from devportal.jamendo.com);
/// Audius works without a key but accepts one.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    pub jamendo_client_id: Option<String>,
    pub audius_api_key: Option<String>,
}

impl Keys {
    /// Build-time defaults from the git-ignored `.env` (passed in by xtask as
    /// env vars at compile time). Users can override them in Settings.
    pub fn from_build_env() -> Self {
        Keys {
            jamendo_client_id: option_env!("TECNO_JAMENDO_CLIENT_ID")
                .filter(|s| !s.is_empty())
                .map(Into::into),
            audius_api_key: option_env!("TECNO_AUDIUS_API_KEY")
                .filter(|s| !s.is_empty())
                .map(Into::into),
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
    (interleave(lists), errors)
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
    fn interleaves_round_robin() {
        let t = |i: &str| Track::new(i, i, "");
        let out = interleave(vec![vec![t("a1"), t("a2"), t("a3")], vec![t("b1")]]);
        let ids: Vec<_> = out.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a1", "b1", "a2", "a3"]);
    }
}
