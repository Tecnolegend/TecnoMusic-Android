//! Core data model shared by the library, the queue, the providers and the UI.

use serde::{Deserialize, Serialize};

/// Where a track's audio comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// A file already on the device (music folder, MediaStore, Windows folder).
    Local,
    /// Saved by the app from an online provider.
    Downloaded,
    /// Streamed from an online provider (only reachable in Online mode).
    Online,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Local => "local",
            Source::Downloaded => "downloaded",
            Source::Online => "online",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "downloaded" => Source::Downloaded,
            "online" => Source::Online,
            _ => Source::Local,
        }
    }
}

/// Online catalogues TecnoMusic talks to. Only official, documented APIs of
/// services that license their catalogue for this kind of use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    Jamendo,
    Audius,
    InternetArchive,
}

impl Provider {
    pub const ALL: [Provider; 3] = [
        Provider::Jamendo,
        Provider::Audius,
        Provider::InternetArchive,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Jamendo => "jamendo",
            Provider::Audius => "audius",
            Provider::InternetArchive => "archive",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Jamendo => "Jamendo",
            Provider::Audius => "Audius",
            Provider::InternetArchive => "Internet Archive",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Provider::ALL.into_iter().find(|p| p.as_str() == s)
    }
}

/// A playable track as every layer sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Stable id: `local:<hash>`, `jamendo:<id>`, `audius:<id>`, `archive:<item>/<file>`.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    pub source: Source,
    pub provider: Option<Provider>,
    /// File path (local / downloaded) or HTTPS stream URL (online).
    pub location: String,
    /// Artwork: a local cache path or an HTTPS URL (online only).
    pub artwork: Option<String>,
    /// Licence label for online/downloaded tracks (for example "CC BY 4.0").
    pub licence: Option<String>,
    /// Whether the provider permits downloading. Never offer a download when false.
    pub download_allowed: bool,
    /// Provider-side download URL when it differs from the stream URL.
    pub download_url: Option<String>,
    pub genre: Option<String>,
    pub track_no: Option<u32>,
    pub year: Option<u32>,
    /// Two hues (0..360) used for generated artwork until real artwork exists.
    pub art_hues: (u16, u16),
    /// Provider-side popularity (plays/listens) when known; ranks search and feed.
    #[serde(default)]
    pub popularity: u32,
}

impl Track {
    /// A live radio station: endless, not seekable, no duration.
    pub fn is_live(&self) -> bool {
        self.id.starts_with("radio:")
    }

    /// `m:ss` duration, the format every list in the UI shows.
    pub fn duration_label(&self) -> String {
        fmt_ms(self.duration_ms as u64)
    }

    /// Whether the track can play with the network off.
    pub fn available_offline(&self) -> bool {
        !matches!(self.source, Source::Online)
    }

    pub fn is_remote(&self) -> bool {
        self.location.starts_with("https://") || self.location.starts_with("http://")
    }

    /// Deterministic placeholder hues from any string (id or album).
    pub fn hues_for(key: &str) -> (u16, u16) {
        let h = fnv1a(key.as_bytes());
        let a = (h % 360) as u16;
        let b = ((h >> 16) % 360) as u16;
        (a, (a + 40 + b % 120) % 360)
    }

    /// Minimal constructor used by tests, the CLI and providers.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        location: impl Into<String>,
    ) -> Self {
        let id = id.into();
        let art_hues = Track::hues_for(&id);
        Track {
            id,
            title: title.into(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            source: Source::Local,
            provider: None,
            location: location.into(),
            artwork: None,
            licence: None,
            download_allowed: false,
            download_url: None,
            genre: None,
            track_no: None,
            year: None,
            art_hues,
            popularity: 0,
        }
    }
}

/// `m:ss` or `h:mm:ss`.
pub fn fmt_ms(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// FNV-1a 64-bit; stable ids and hues without pulling in a hash crate.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// A user playlist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub count: u32,
}

/// An album or artist grouping for the Library screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub subtitle: String,
    pub count: u32,
    pub artwork: Option<String>,
    pub art_hues: (u16, u16),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(duration_ms: u32, source: Source) -> Track {
        let mut t = Track::new("local:1", "t", "/x.mp3");
        t.duration_ms = duration_ms;
        t.source = source;
        t
    }

    #[test]
    fn duration_label_pads_seconds() {
        assert_eq!(track(65_000, Source::Local).duration_label(), "1:05");
        assert_eq!(track(3_599_999, Source::Local).duration_label(), "59:59");
        assert_eq!(track(0, Source::Local).duration_label(), "0:00");
        assert_eq!(fmt_ms(3_723_000), "1:02:03");
    }

    #[test]
    fn online_tracks_are_not_available_offline() {
        assert!(track(1, Source::Local).available_offline());
        assert!(track(1, Source::Downloaded).available_offline());
        assert!(!track(1, Source::Online).available_offline());
    }

    #[test]
    fn hues_are_stable_and_in_range() {
        let a = Track::hues_for("album");
        assert_eq!(a, Track::hues_for("album"));
        assert!(a.0 < 360 && a.1 < 360);
    }

    #[test]
    fn provider_round_trips() {
        for p in Provider::ALL {
            assert_eq!(Provider::parse(p.as_str()), Some(p));
        }
        assert_eq!(
            Source::parse(Source::Downloaded.as_str()),
            Source::Downloaded
        );
    }
}
