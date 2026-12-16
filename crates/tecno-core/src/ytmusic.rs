//! YouTube Music song search, for personal use.
//!
//! Uses the same unofficial endpoint as the `ytmusicapi` library, so Google can
//! change it at any time. It returns video ids only: playback happens in the
//! visible official YouTube player, and results are deliberately not [`Track`]s,
//! so they can't be downloaded, queued in the engine or saved to the library.
//!
//! [`Track`]: crate::Track

use serde_json::{Value, json};

use crate::net::{Net, NetError, NetResult};

const URL: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
/// The "Songs" filter.
const SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub video_id: String,
    pub title: String,
    /// Artists, album and length as YouTube Music words them.
    pub detail: String,
    /// Cover image URL.
    pub thumbnail: Option<String>,
}

pub fn search(query: &str, limit: usize) -> NetResult<Vec<Song>> {
    let body = json!({
        "context": { "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": format!("1.{}.01.00", today()),
            "hl": "en",
        }},
        "query": query,
        "params": SONGS,
    });
    let headers = [
        ("origin", "https://music.youtube.com"),
        (
            "user-agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0",
        ),
    ];
    let reply = Net::post_json(URL, &headers, &body)?;
    if reply.get("contents").is_none() {
        return Err(NetError::Decode("YouTube Music sent no results".into()));
    }
    let mut songs = Vec::new();
    collect(&reply, &mut songs);
    songs.truncate(limit);
    Ok(songs)
}

/// Walks the whole reply, so moved wrappers don't break parsing.
fn collect(v: &Value, out: &mut Vec<Song>) {
    match v {
        Value::Object(map) => {
            if let Some(row) = map.get("musicResponsiveListItemRenderer") {
                out.extend(song(row));
            } else {
                map.values().for_each(|c| collect(c, out));
            }
        }
        Value::Array(list) => list.iter().for_each(|c| collect(c, out)),
        _ => {}
    }
}

fn song(row: &Value) -> Option<Song> {
    let video_id = row.pointer("/playlistItemData/videoId")?.as_str()?;
    // Ids go into the player page: accept only YouTube's alphabet.
    if video_id.is_empty()
        || !video_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let column = |i: usize| -> String {
        row.pointer(&format!(
            "/flexColumns/{i}/musicResponsiveListItemFlexColumnRenderer/text/runs"
        ))
        .and_then(Value::as_array)
        .map(|runs| runs.iter().filter_map(|r| r["text"].as_str()).collect())
        .unwrap_or_default()
    };
    let title = column(0);
    (!title.is_empty()).then(|| Song {
        video_id: video_id.to_string(),
        title,
        detail: column(1),
        thumbnail: thumbnail(row),
    })
}

/// The largest cover listed, asked for at player size.
fn thumbnail(row: &Value) -> Option<String> {
    let url = row
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")?
        .as_array()?
        .last()?["url"]
        .as_str()?;
    if !url.starts_with("https://") {
        return None;
    }
    // Google's image host takes the size as a suffix: "=w120-h120-...".
    Some(match url.split_once("=w") {
        Some((base, _)) => format!("{base}=w544-h544-l90-rj"),
        None => url.to_string(),
    })
}

/// Today's UTC date as YYYYMMDD.
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    date(secs / 86_400)
}

/// Days since 1970-01-01 to YYYYMMDD (Howard Hinnant's civil_from_days).
fn date(days: u64) -> String {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, title: &str) -> Value {
        let col = |runs: Value| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": runs}}});
        json!({"musicResponsiveListItemRenderer": {
            "playlistItemData": {"videoId": id},
            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [
                {"url": "https://img.example/a=w60-h60-l90-rj"},
                {"url": "https://img.example/a=w120-h120-l90-rj"},
            ]}}},
            "flexColumns": [
                col(json!([{"text": title}])),
                col(json!([{"text": "Artist"}, {"text": " \u{2022} "}, {"text": "3:05"}])),
            ],
        }})
    }

    #[test]
    fn reads_songs_and_skips_unusable_rows() {
        let reply = json!({"contents": {"any": [{"shelf": [
            row("abc-_1", "One"),
            row("bad\"id", "Two"),
            {"musicResponsiveListItemRenderer": {"flexColumns": []}},
        ]}]}});
        let mut out = Vec::new();
        collect(&reply, &mut out);
        assert_eq!(
            out,
            vec![Song {
                video_id: "abc-_1".into(),
                title: "One".into(),
                detail: "Artist \u{2022} 3:05".into(),
                thumbnail: Some("https://img.example/a=w544-h544-l90-rj".into()),
            }]
        );
    }

    #[test]
    fn formats_dates() {
        assert_eq!(date(0), "19700101");
        assert_eq!(date(11_016), "20000229");
        assert_eq!(date(20_803), "20261216");
    }
}
