//! Audius public API (https://docs.audius.org). Streams via the official
//! `/stream` endpoint; downloads only for tracks the artist marked downloadable.

use super::{Keys, s};
use crate::model::{Provider, Source, Track};
use crate::net::{Net, NetResult, enc};

const BASE: &str = "https://api.audius.co/v1";
const APP: &str = "TecnoMusic";

fn auth(keys: &Keys) -> String {
    keys.audius_api_key
        .as_deref()
        .map(|k| format!("&api_key={}", enc(k)))
        .unwrap_or_default()
}

fn list(keys: &Keys, url: String) -> NetResult<Vec<Track>> {
    let v = Net::get_json(&format!("{url}&app_name={APP}{}", auth(keys)))?;
    Ok(v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| parse(t, keys)).collect())
        .unwrap_or_default())
}

pub fn search(keys: &Keys, q: &str, limit: usize) -> NetResult<Vec<Track>> {
    list(
        keys,
        format!("{BASE}/tracks/search?query={}&limit={limit}", enc(q)),
    )
}

pub fn trending(keys: &Keys, genre: Option<&str>, limit: usize) -> NetResult<Vec<Track>> {
    let g = genre
        .map(|g| format!("&genre={}", enc(g)))
        .unwrap_or_default();
    list(
        keys,
        format!("{BASE}/tracks/trending?limit={limit}&time=week{g}"),
    )
}

fn parse(v: &serde_json::Value, keys: &Keys) -> Option<Track> {
    let id = s(v, "id");
    if id.is_empty()
        || v["is_streamable"].as_bool() == Some(false)
        || v["is_delete"].as_bool() == Some(true)
    {
        return None;
    }
    // Gated (premium / stream-conditioned) tracks are not ours to play.
    if !v["stream_conditions"].is_null() {
        return None;
    }
    let stream = format!("{BASE}/tracks/{id}/stream?app_name={APP}{}", auth(keys));
    let mut t = Track::new(format!("audius:{id}"), s(v, "title"), stream);
    t.artist = s(&v["user"], "name");
    t.album = v["album_backlink"]["playlist_name"]
        .as_str()
        .unwrap_or("")
        .to_string();
    t.duration_ms = v["duration"].as_u64().unwrap_or(0) as u32 * 1000;
    t.source = Source::Online;
    t.provider = Some(Provider::Audius);
    t.artwork = v["artwork"]["480x480"].as_str().map(Into::into);
    t.licence = v["license"].as_str().map(Into::into);
    t.download_allowed =
        v["is_downloadable"].as_bool().unwrap_or(false) && v["download_conditions"].is_null();
    t.download_url = t
        .download_allowed
        .then(|| format!("{BASE}/tracks/{id}/download?app_name={APP}{}", auth(keys)));
    // Genre, mood and the uploader's tags, comma separated, for the taste engine.
    let tags: Vec<String> = [s(v, "genre"), s(v, "mood")]
        .into_iter()
        .chain(s(v, "tags").split(',').map(|x| x.trim().to_string()))
        .filter(|x| !x.is_empty())
        .take(8)
        .collect();
    t.genre = (!tags.is_empty()).then(|| tags.join(","));
    t.popularity = v["play_count"].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32;
    t.art_hues = Track::hues_for(&t.id);
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_skips_gated_tracks() {
        let keys = Keys::default();
        let ok = serde_json::json!({"id": "bpP18AM", "title": "Baila", "duration": 252,
            "is_downloadable": true, "user": {"name": "Rixx"}, "genre": "Electronic",
            "artwork": {"480x480": "https://x/480.jpg"}});
        let t = parse(&ok, &keys).unwrap();
        assert_eq!(t.id, "audius:bpP18AM");
        assert!(
            t.location
                .ends_with("/tracks/bpP18AM/stream?app_name=TecnoMusic")
        );
        assert!(t.download_allowed);
        let gated = serde_json::json!({"id": "x", "title": "x", "stream_conditions": {"usdc_purchase": {}}});
        assert!(parse(&gated, &keys).is_none());
        let no_dl = serde_json::json!({"id": "y", "title": "y", "is_downloadable": false});
        assert!(!parse(&no_dl, &keys).unwrap().download_allowed);
    }
}
