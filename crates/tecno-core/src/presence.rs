//! What the listener's Discord profile shows while a song plays.
//!
//! Only decides what to show; the Android shell hands it to Discord's SDK.
//! Nothing here runs unless the listener turned the setting on.

use crate::player::{PlayState, Status};
use crate::scanner::strip_stamp;

/// Discord's limits for text fields and image links, in characters.
const TEXT_MAX: usize = 128;
const URL_MAX: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presence {
    pub title: String,
    /// Empty when unknown.
    pub artist: String,
    /// Empty when unknown.
    pub album: String,
    /// Public cover link. Empty for songs on the phone: their covers are never uploaded.
    pub image: String,
    /// When the song started, in Unix milliseconds.
    pub start: i64,
    /// When it will end, in Unix milliseconds; 0 for live radio.
    pub end: i64,
}

impl Presence {
    /// `None` when nothing is playing.
    pub fn of(st: &Status, now_ms: i64) -> Option<Presence> {
        if st.state != PlayState::Playing {
            return None;
        }
        let t = st.track.as_ref()?;
        // Slowed and sped-up songs run through their length at another pace.
        let speed = i64::from(st.effects.speed_permille().max(1));
        let real = |ms: u64| i64::try_from(ms).unwrap_or(0) * 1000 / speed;
        let live = t.is_live() || st.duration_ms == 0;
        let left = st.duration_ms.saturating_sub(st.position_ms);
        let title = strip_stamp(&t.title);
        let artist = Some(strip_stamp(&t.artist)).filter(|a| !copies(a, title));
        let album = Some(strip_stamp(&t.album))
            .filter(|a| !copies(a, title) && !same(a, title) && !same(a, &t.artist));
        Some(Presence {
            title: text(title),
            artist: known(artist.unwrap_or_default()),
            album: known(album.unwrap_or_default()),
            image: t
                .artwork
                .clone()
                .filter(|a| a.starts_with("https://") && a.chars().count() <= URL_MAX)
                .unwrap_or_default(),
            start: now_ms - real(st.position_ms),
            end: if live { 0 } else { now_ms + real(left) },
        })
    }

    /// Whether `other` would look the same, give or take the drift of the clock.
    pub fn looks_like(&self, other: &Presence) -> bool {
        let near = |a: i64, b: i64| (a - b).abs() <= 2000;
        self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.image == other.image
            && near(self.start, other.start)
            && near(self.end, other.end)
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Whether a badly tagged file repeats its long title in another field. Short
/// ones may be real: "Black Sabbath" by Black Sabbath.
fn copies(a: &str, title: &str) -> bool {
    const LONG: usize = 30;
    let start = |s: &str| {
        s.trim()
            .to_lowercase()
            .chars()
            .take(LONG)
            .collect::<String>()
    };
    start(a).chars().count() == LONG && start(a) == start(title)
}

fn known(s: &str) -> String {
    if s.trim().is_empty() || s.trim().to_lowercase().starts_with("unknown a") {
        String::new()
    } else {
        text(s)
    }
}

/// Fits a name into Discord's 2 to 128 characters.
fn text(s: &str) -> String {
    let s = s.trim();
    match s.chars().count() {
        0 => "Untitled".into(),
        1 => format!("“{s}”"),
        n if n > TEXT_MAX => s.chars().take(TEXT_MAX - 1).chain(['…']).collect(),
        _ => s.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;

    const NOW: i64 = 1_800_000_000_000;

    fn playing(change: impl FnOnce(&mut Status, &mut Track)) -> Status {
        let mut st = Status {
            state: PlayState::Playing,
            position_ms: 30_000,
            duration_ms: 180_000,
            ..Status::default()
        };
        let mut t = crate::demo::catalogue(1).remove(0);
        t.title = "Night Drive".into();
        t.artist = "Red Harbour".into();
        t.album = "Unknown album".into();
        t.artwork = None;
        change(&mut st, &mut t);
        st.track = Some(t);
        st
    }

    #[test]
    fn shows_the_song_and_its_clock() {
        let p = Presence::of(&playing(|_, _| {}), NOW).unwrap();
        assert_eq!(
            (p.title.as_str(), p.artist.as_str()),
            ("Night Drive", "Red Harbour")
        );
        assert_eq!(p.album, "", "placeholders are not shown");
        assert_eq!(p.start, NOW - 30_000);
        assert_eq!(p.end, NOW + 150_000);
    }

    #[test]
    fn nothing_when_paused() {
        let st = playing(|s, _| s.state = PlayState::Paused);
        assert_eq!(Presence::of(&st, NOW), None);
    }

    #[test]
    fn never_shares_a_path_on_the_phone() {
        let local = playing(|_, t| t.artwork = Some("/data/art/1.jpg".into()));
        assert_eq!(Presence::of(&local, NOW).unwrap().image, "");
        let web = playing(|_, t| t.artwork = Some("https://img.test/1.jpg".into()));
        assert_eq!(
            Presence::of(&web, NOW).unwrap().image,
            "https://img.test/1.jpg"
        );
    }

    #[test]
    fn text_fits_discords_limits() {
        let long = playing(|_, t| {
            t.title = "é".repeat(300);
            t.artist = "X".into();
        });
        let p = Presence::of(&long, NOW).unwrap();
        assert_eq!(p.title.chars().count(), 128);
        assert_eq!(p.artist, "“X”");
    }

    #[test]
    fn a_messy_download_shows_its_name_once() {
        let name = "Sammi Meri Waar Raatan Lambiyan Kaaliye Ni (Acoustic)";
        let st = playing(|_, t| {
            t.title = format!("{name} 1798037666914");
            t.artist = name.into();
            t.album = name.into();
        });
        let p = Presence::of(&st, NOW).unwrap();
        assert_eq!(
            (p.title.as_str(), p.artist.as_str(), p.album.as_str()),
            (name, "", "")
        );
        let st = playing(|_, t| {
            t.title = "Black Sabbath".into();
            t.artist = "Black Sabbath".into();
        });
        assert_eq!(Presence::of(&st, NOW).unwrap().artist, "Black Sabbath");
    }

    #[test]
    fn a_seek_is_a_change_but_time_passing_is_not() {
        let a = Presence::of(&playing(|_, _| {}), NOW).unwrap();
        let later = playing(|s, _| s.position_ms = 40_000);
        assert!(a.looks_like(&Presence::of(&later, NOW + 10_000).unwrap()));
        assert!(!a.looks_like(&Presence::of(&later, NOW).unwrap()));
    }

    #[test]
    fn slowed_songs_end_later() {
        let st = playing(|s, _| s.effects.speed = 0.5);
        let p = Presence::of(&st, NOW).unwrap();
        assert_eq!((p.start, p.end), (NOW - 60_000, NOW + 300_000));
    }

    #[test]
    fn live_radio_has_no_end() {
        let st = playing(|s, _| s.duration_ms = 0);
        assert_eq!(Presence::of(&st, NOW).unwrap().end, 0);
    }
}
