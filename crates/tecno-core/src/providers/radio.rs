//! Live internet radio from the open Radio Browser directory
//! (https://api.radio-browser.info): free, no key. Only plain HTTP(S) audio
//! streams the engine can decode (MP3, AAC, Ogg Vorbis, FLAC); HLS and Opus
//! stations are left out.

use crate::model::{Source, Track};
use crate::net::{Net, NetResult, enc};

const HOSTS: [&str; 2] = [
    "https://de1.api.radio-browser.info",
    "https://all.api.radio-browser.info",
];
/// Codecs Symphonia can decode here.
const CODECS: [&str; 5] = ["MP3", "AAC", "AAC+", "OGG", "FLAC"];

fn get(path: &str) -> NetResult<serde_json::Value> {
    let mut last = None;
    for h in HOSTS {
        match Net::get_json(&format!("{h}{path}")) {
            Ok(v) => return Ok(v),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("at least one host"))
}

fn list(query: &str, limit: usize) -> NetResult<Vec<Track>> {
    // Ask for extra: some stations are filtered out below.
    let v = get(&format!(
        "/json/stations/search?{query}&order=clickcount&reverse=true&hidebroken=true&limit={}",
        limit * 3
    ))?;
    Ok(v.as_array()
        .map(|a| a.iter().filter_map(parse).take(limit).collect())
        .unwrap_or_default())
}

/// Stations whose name matches `q`.
pub fn search(q: &str, limit: usize) -> NetResult<Vec<Track>> {
    list(&format!("name={}", enc(q)), limit)
}

/// Most popular stations for a style ("phonk", "lofi", "jazz"...).
pub fn by_tag(tag: &str, limit: usize) -> NetResult<Vec<Track>> {
    list(&format!("tag={}&tagExact=false", enc(tag)), limit)
}

/// Most popular stations overall.
pub fn popular(limit: usize) -> NetResult<Vec<Track>> {
    list("", limit)
}

/// Tells the directory a station was played (its popularity ranking asks
/// clients to do this). Best effort.
pub fn register_click(uuid: &str) {
    let _ = get(&format!("/json/url/{}", enc(uuid)));
}

fn text(v: &serde_json::Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").trim().to_string()
}

fn parse(v: &serde_json::Value) -> Option<Track> {
    let uuid = text(v, "stationuuid");
    let url = text(v, "url_resolved");
    let name = text(v, "name");
    let codec = text(v, "codec").to_ascii_uppercase();
    if uuid.is_empty() || name.is_empty() || !url.starts_with("http") {
        return None;
    }
    if v["hls"].as_i64() == Some(1)
        || url.contains(".m3u8")
        || !CODECS.contains(&codec.as_str())
        || v["lastcheckok"].as_i64() == Some(0)
    {
        return None;
    }
    let mut t = Track::new(format!("radio:{uuid}"), name, url);
    t.artist = "Live radio".into();
    t.album = match text(v, "country").as_str() {
        "" => String::new(),
        c => c.to_string(),
    };
    t.source = Source::Online;
    t.provider = None;
    let icon = text(v, "favicon");
    t.artwork = icon.starts_with("https://").then_some(icon);
    let tags: Vec<String> = text(v, "tags")
        .split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .take(8)
        .collect();
    t.genre = (!tags.is_empty()).then(|| tags.join(","));
    t.popularity = v["clickcount"].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32;
    t.art_hues = Track::hues_for(&t.id);
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_decodable_stations_only() {
        let ok = serde_json::json!({"stationuuid": "u1", "name": " Jazz FM ", "url_resolved": "https://x/stream",
            "codec": "mp3", "hls": 0, "lastcheckok": 1, "tags": "jazz,smooth jazz,", "country": "France",
            "favicon": "https://x/i.png", "clickcount": 120});
        let t = parse(&ok).unwrap();
        assert_eq!(t.id, "radio:u1");
        assert_eq!(t.title, "Jazz FM");
        assert!(t.is_live());
        assert_eq!(t.genre.as_deref(), Some("jazz,smooth jazz"));
        assert_eq!(t.popularity, 120);
        for (k, v) in [
            ("codec", "OPUS"),
            ("hls", "1"),
            ("url_resolved", "ftp://x"),
            ("lastcheckok", "0"),
        ] {
            let mut bad = ok.clone();
            bad[k] = if k == "hls" || k == "lastcheckok" {
                serde_json::json!(v.parse::<i64>().unwrap())
            } else {
                serde_json::json!(v)
            };
            assert!(parse(&bad).is_none(), "{k}={v}");
        }
        let mut m3u8 = ok.clone();
        m3u8["url_resolved"] = serde_json::json!("https://x/live.m3u8");
        assert!(parse(&m3u8).is_none());
    }
}
