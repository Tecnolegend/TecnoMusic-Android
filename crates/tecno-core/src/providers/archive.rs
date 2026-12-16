//! Internet Archive (advancedsearch + metadata APIs). Only items carrying a
//! Creative Commons or public-domain licence are offered.

use super::{licence_label, s};
use crate::model::{Provider, Source, Track};
use crate::net::{Net, NetResult, enc};

const LICENSED: &str = "mediatype:(audio) AND licenseurl:(*creativecommons* OR *publicdomain*)";

fn items(q: &str, sort: &str, rows: usize) -> NetResult<Vec<(String, String, String, String)>> {
    let url = format!(
        "https://archive.org/advancedsearch.php?q={}&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=creator&fl%5B%5D=licenseurl&rows={rows}&page=1&output=json{sort}",
        enc(q)
    );
    let v = Net::get_json(&url)?;
    Ok(v["response"]["docs"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|d| {
                    let creator = match &d["creator"] {
                        serde_json::Value::Array(c) => {
                            c.first().and_then(|x| x.as_str()).unwrap_or("").to_string()
                        }
                        _ => s(d, "creator"),
                    };
                    (
                        s(d, "identifier"),
                        s(d, "title"),
                        creator,
                        s(d, "licenseurl"),
                    )
                })
                .filter(|(id, ..)| !id.is_empty())
                .collect()
        })
        .unwrap_or_default())
}

pub fn search(q: &str, limit: usize) -> NetResult<Vec<Track>> {
    // Curated netlabel releases only: the open community upload area is full of
    // mislabelled commercial uploads ("public domain" rips).
    let found = items(
        &format!("({q}) AND collection:(netlabels) AND {LICENSED}"),
        "",
        limit.min(15),
    )?;
    Ok(resolve(found))
}

pub fn popular(genre: Option<&str>, limit: usize) -> NetResult<Vec<Track>> {
    let q = match genre {
        Some(g) => {
            format!("subject:({g}) AND collection:(netlabels) AND {LICENSED}")
        }
        None => format!("collection:(netlabels) AND {LICENSED}"),
    };
    let found = items(&q, "&sort%5B%5D=week+desc", limit.min(15))?;
    Ok(resolve(found))
}

/// Looks up each item's first playable file, in parallel.
fn resolve(found: Vec<(String, String, String, String)>) -> Vec<Track> {
    std::thread::scope(|sc| {
        let hs: Vec<_> = found
            .iter()
            .map(|it| sc.spawn(move || first_track(it).ok().flatten()))
            .collect();
        hs.into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

fn first_track(
    (id, title, creator, lic): &(String, String, String, String),
) -> NetResult<Option<Track>> {
    let v = Net::get_json(&format!("https://archive.org/metadata/{}", enc(id)))?;
    let files = v["files"].as_array().cloned().unwrap_or_default();
    let pick = files
        .iter()
        .find(|f| s(f, "format") == "VBR MP3")
        .or_else(|| files.iter().find(|f| s(f, "format").contains("MP3")))
        .or_else(|| files.iter().find(|f| s(f, "format") == "Ogg Vorbis"));
    let Some(f) = pick else { return Ok(None) };
    let name = s(f, "name");
    let url = format!(
        "https://archive.org/download/{}/{}",
        enc(id),
        name.split('/').map(enc).collect::<Vec<_>>().join("/")
    );
    let file_title = s(f, "title");
    let mut t = Track::new(
        format!("archive:{id}/{name}"),
        if file_title.is_empty() {
            title.clone()
        } else {
            file_title
        },
        url.clone(),
    );
    t.artist = {
        let a = s(f, "artist");
        if a.is_empty() {
            if creator.is_empty() {
                "Internet Archive".into()
            } else {
                creator.clone()
            }
        } else {
            a
        }
    };
    t.album = title.clone();
    t.duration_ms = parse_length(&s(f, "length"));
    t.source = Source::Online;
    t.provider = Some(Provider::InternetArchive);
    t.artwork = Some(format!("https://archive.org/services/img/{}", enc(id)));
    t.licence = licence_label(lic);
    // Licensed CC/PD items are distributed by the Archive for download.
    t.download_allowed = t.licence.is_some();
    t.download_url = t.download_allowed.then_some(url);
    t.art_hues = Track::hues_for(id);
    Ok(Some(t))
}

/// "123.45" seconds or "mm:ss" / "hh:mm:ss".
fn parse_length(s: &str) -> u32 {
    if s.contains(':') {
        s.split(':')
            .fold(0f64, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0)) as u32
            * 1000
    } else {
        (s.parse::<f64>().unwrap_or(0.0) * 1000.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        assert_eq!(parse_length("2120.57"), 2_120_570);
        assert_eq!(parse_length("03:05"), 185_000);
        assert_eq!(parse_length("1:00:00"), 3_600_000);
        assert_eq!(parse_length(""), 0);
    }
}
