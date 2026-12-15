//! Core data model shared by the library, the queue and the UI.

/// Where a track's audio comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A file already on the device (MediaStore, SAF folder, Windows folder).
    Local,
    /// Saved by the app from an online provider.
    Downloaded,
    /// Streamed from an online provider (only reachable in Online mode).
    Online,
}

/// A playable track as the UI sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    pub source: Source,
    /// Licence label for online/downloaded tracks (for example "CC BY 4.0").
    pub licence: Option<String>,
    /// Two hues (0..360) used for generated artwork placeholders until real
    /// artwork is decoded and cached.
    pub art_hues: (u16, u16),
}

impl Track {
    /// `m:ss` duration, the format every list in the UI shows.
    pub fn duration_label(&self) -> String {
        let secs = self.duration_ms / 1000;
        format!("{}:{:02}", secs / 60, secs % 60)
    }

    /// Whether the track can play with the network off.
    pub fn available_offline(&self) -> bool {
        !matches!(self.source, Source::Online)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(duration_ms: u32, source: Source) -> Track {
        Track {
            id: 1,
            title: "t".into(),
            artist: "a".into(),
            album: "al".into(),
            duration_ms,
            source,
            licence: None,
            art_hues: (0, 0),
        }
    }

    #[test]
    fn duration_label_pads_seconds() {
        assert_eq!(track(65_000, Source::Local).duration_label(), "1:05");
        assert_eq!(track(3_599_999, Source::Local).duration_label(), "59:59");
        assert_eq!(track(0, Source::Local).duration_label(), "0:00");
    }

    #[test]
    fn online_tracks_are_not_available_offline() {
        assert!(track(1, Source::Local).available_offline());
        assert!(track(1, Source::Downloaded).available_offline());
        assert!(!track(1, Source::Online).available_offline());
    }
}
