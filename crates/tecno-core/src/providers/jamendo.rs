//! Jamendo API v3.0 (https://developer.jamendo.com/v3.0). Creative Commons
//! catalogue; streaming and, where `audiodownload_allowed`, downloads.

use super::{Keys, licence_label, s};
use crate::model::{Provider, Source, Track};
use crate::net::{Net, NetError, NetResult, enc};

const BASE: &str = "https://api.jamendo.com/v3.0/tracks/";

fn client_id(keys: &Keys) -> NetResult<&str> {
    keys.jamendo_client_id
        .as_deref()
        .ok_or_else(|| NetError::Http("add a Jamendo client ID in Settings".into()))
}

fn fetch(keys: &Keys, extra: &str, limit: usize) -> NetResult<Vec<Track>> {
    if Net::is_offline() {
        return Err(NetError::Offline);
    }
    let url = format!(
        "{BASE}?client_id={}&format=json&limit={}&include=musicinfo+licenses&audioformat=mp32&imagesize=500{extra}",
        enc(client_id(keys)?),
        limit.min(200)
    );
    let v = Net::get_json(&url)?;
    let status = v["headers"]["status"].as_str().unwrap_or("");
    if status != "success" {
        return Err(NetError::Http(
            v["headers"]["error_message"]
                .as_str()
                .unwrap_or("Jamendo request failed")
                .to_string(),
        ));
    }
    Ok(v["results"]
        .as_array()
        .map(|a| a.iter().filter_map(parse).collect())
        .unwrap_or_default())
}

pub fn search(keys: &Keys, q: &str, limit: usize) -> NetResult<Vec<Track>> {
    fetch(keys, &format!("&search={}&order=relevance", enc(q)), limit)
}

pub fn trending(keys: &Keys, genre: Option<&str>, limit: usize) -> NetResult<Vec<Track>> {
    let tag = genre
        .map(|g| {
            format!(
                "&tags={}",
                enc(&g.to_ascii_lowercase().replace(['-', ' '], ""))
            )
        })
        .unwrap_or_default();
    fetch(keys, &format!("&order=popularity_week{tag}"), limit)
}

fn parse(v: &serde_json::Value) -> Option<Track> {
    let id = s(v, "id");
    let audio = s(v, "audio");
    if id.is_empty() || audio.is_empty() {
        return None;
    }
    let mut t = Track::new(format!("jamendo:{id}"), s(v, "name"), audio);
    t.artist = s(v, "artist_name");
    t.album = s(v, "album_name");
    t.duration_ms = v["duration"].as_u64().unwrap_or(0) as u32 * 1000;
    t.source = Source::Online;
    t.provider = Some(Provider::Jamendo);
    let img = s(v, "image");
    t.artwork = (!img.is_empty()).then_some(img);
    t.licence = licence_label(&s(v, "license_ccurl"));
    // The provider decides: never offer a download it does not allow.
    t.download_allowed = v["audiodownload_allowed"].as_bool().unwrap_or(false);
    let dl = s(v, "audiodownload");
    t.download_url = (t.download_allowed && !dl.is_empty()).then_some(dl);
    t.genre = v["musicinfo"]["tags"]["genres"][0].as_str().map(Into::into);
    t.year = s(v, "releasedate").get(..4).and_then(|y| y.parse().ok());
    t.art_hues = Track::hues_for(&t.album);
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_result_and_respects_download_flag() {
        let v = serde_json::json!({
            "id": "123", "name": "Song", "duration": 200, "artist_name": "A", "album_name": "B",
            "audio": "https://prod-1.storage.jamendo.com/?trackid=123&format=mp31",
            "audiodownload": "https://prod-1.storage.jamendo.com/download/track/123/mp32/",
            "audiodownload_allowed": false, "image": "https://usercontent.jamendo.com/x.jpg",
            "license_ccurl": "http://creativecommons.org/licenses/by-sa/3.0/", "releasedate": "2019-04-01"
        });
        let t = parse(&v).unwrap();
        assert_eq!(t.id, "jamendo:123");
        assert_eq!(t.duration_ms, 200_000);
        assert!(!t.download_allowed);
        assert!(t.download_url.is_none());
        assert_eq!(t.licence.as_deref(), Some("CC BY-SA 3.0"));
        assert_eq!(t.year, Some(2019));
    }

    #[test]
    fn missing_client_id_is_reported_without_a_request() {
        assert!(search(&Keys::default(), "x", 5).is_err());
    }
}
