//! Taste engine: learns from what the listener plays, finishes, skips and
//! likes, and builds a personal Home feed and endless radio from it.
//!
//! Everything runs on the device. Signals are stored in the `events` table
//! and decay with a 30-day half-life, so the feed follows changing taste.

use std::collections::{HashMap, HashSet};

use crate::library::Library;
use crate::model::{Provider, Track, fnv1a};
use crate::providers::{self, Keys, normalize};

/// A taste signal and its weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// Played to (nearly) the end.
    Complete,
    /// Started and listened to for a while.
    Play,
    /// Skipped within the first seconds.
    Skip,
    Like,
    Unlike,
    /// "Not interested": never suggest this song again, and fewer like it.
    Hide,
}

impl Signal {
    pub fn kind(self) -> &'static str {
        match self {
            Signal::Complete => "complete",
            Signal::Play => "play",
            Signal::Skip => "skip",
            Signal::Like => "like",
            Signal::Unlike => "unlike",
            Signal::Hide => "hide",
        }
    }

    pub fn weight(self) -> f32 {
        match self {
            Signal::Complete => 1.0,
            Signal::Play => 0.4,
            Signal::Skip => -0.7,
            Signal::Like => 2.0,
            Signal::Unlike => -2.0,
            Signal::Hide => -3.0,
        }
    }
}

const HALF_LIFE_DAYS: f32 = 30.0;
/// Tags too vague to say anything about taste.
const NOISE_TAGS: [&str; 9] = [
    "music",
    "other",
    "unknown",
    "misc",
    "none",
    "audio",
    "song",
    "soundtrack",
    "various",
];

/// Lowercase tag key with separators removed: "Hip-Hop" and "hip hop" match.
pub fn tag_key(tag: &str) -> String {
    tag.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '&')
        .collect()
}

/// Tags of a track (genre, mood and uploader tags are stored comma separated).
pub fn tags(t: &Track) -> Vec<String> {
    t.genre
        .as_deref()
        .unwrap_or("")
        .split([',', ';', '/'])
        .map(tag_key)
        .filter(|k| k.len() > 1 && !NOISE_TAGS.contains(&k.as_str()))
        .collect()
}

/// The lead artist: "Alok & Alan Walker feat. KIDDO" -> "alok".
pub fn artist_key(artist: &str) -> String {
    let a = artist.to_lowercase();
    let cut = [
        " feat", " ft.", " ft ", " & ", ", ", " x ", " and ", " with ",
    ]
    .iter()
    .filter_map(|s| a.find(s))
    .min()
    .unwrap_or(a.len());
    normalize(&a[..cut])
}

/// What the listener likes, with decayed scores.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub artists: HashMap<String, f32>,
    pub tags: HashMap<String, f32>,
    /// Display spelling of each tag key.
    pub tag_names: HashMap<String, String>,
    /// Songs marked "not interested".
    pub hidden: HashSet<String>,
    /// Songs heard in the last few days (kept out of "new for you" picks).
    pub recent: HashSet<String>,
    /// True when built only from the library's contents (no listening yet).
    pub cold: bool,
}

impl Profile {
    pub fn build(lib: &Library) -> Profile {
        let mut p = Profile::default();
        let events = lib.events(365);
        for (id, artist, genre, kind, weight, age) in &events {
            if kind == "hide" {
                p.hidden.insert(id.clone());
            }
            if kind == "listen" {
                continue; // minutes listened, for stats only
            }
            if *age < 4.0 && kind != "skip" {
                p.recent.insert(id.clone());
            }
            let w = weight * 0.5f32.powf(age / HALF_LIFE_DAYS);
            p.add_artist(artist, w);
            p.add_tags(genre, w);
        }
        for t in lib.favourites() {
            p.add_artist(&t.artist, 1.0);
            p.add_tags(t.genre.as_deref().unwrap_or(""), 1.0);
        }
        let listened = p.artists.values().filter(|v| **v > 0.0).count();
        // Day one: what someone keeps on their phone says a lot about them.
        if listened < 3 {
            p.cold = events.is_empty();
            for t in lib.tracks(None, Default::default()) {
                p.add_artist(&t.artist, 0.15);
                p.add_tags(t.genre.as_deref().unwrap_or(""), 0.15);
            }
        }
        p.artists.remove("unknown artist");
        p.artists.remove("");
        p
    }

    fn add_artist(&mut self, artist: &str, w: f32) {
        let k = artist_key(artist);
        // Radio stations are all "Live radio": not an artist.
        if !k.is_empty() && k != "live radio" {
            *self.artists.entry(k).or_default() += w;
        }
    }

    fn add_tags(&mut self, genre: &str, w: f32) {
        let parts: Vec<&str> = genre
            .split([',', ';', '/'])
            .map(str::trim)
            .filter(|g| {
                let k = tag_key(g);
                k.len() > 1 && !NOISE_TAGS.contains(&k.as_str())
            })
            .take(6)
            .collect();
        if parts.is_empty() {
            return;
        }
        // Spread the weight so tag-heavy uploads don't dominate.
        let share = w / (parts.len() as f32).sqrt();
        for g in parts {
            let k = tag_key(g);
            self.tag_names
                .entry(k.clone())
                .or_insert_with(|| title_case(g));
            *self.tags.entry(k).or_default() += share;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.artists.is_empty() && self.tags.is_empty()
    }

    /// Top positive tags, best first.
    pub fn top_tags(&self, n: usize) -> Vec<String> {
        top(&self.tags, n)
    }

    pub fn top_artists(&self, n: usize) -> Vec<String> {
        top(&self.artists, n)
    }

    pub fn tag_name(&self, key: &str) -> String {
        self.tag_names
            .get(key)
            .cloned()
            .unwrap_or_else(|| title_case(key))
    }

    /// How much the listener should like `t`.
    pub fn score(&self, t: &Track) -> f32 {
        if self.hidden.contains(&t.id) {
            return -100.0;
        }
        let a = self
            .artists
            .get(&artist_key(&t.artist))
            .copied()
            .unwrap_or(0.0);
        let tg: f32 = tags(t)
            .iter()
            .filter_map(|k| self.tags.get(k))
            .take(4)
            .sum();
        a.clamp(-6.0, 8.0) * 1.2 + tg.clamp(-6.0, 10.0)
    }
}

fn top(m: &HashMap<String, f32>, n: usize) -> Vec<String> {
    let mut v: Vec<(&String, &f32)> = m.iter().filter(|(_, s)| **s > 0.05).collect();
    v.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
    v.into_iter().take(n).map(|(k, _)| k.clone()).collect()
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A generated playlist ("Daily Mix 1").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mix {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub tracks: Vec<Track>,
    pub hues: (u16, u16),
    pub artwork: Vec<String>,
}

/// A titled row of songs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    pub title: String,
    pub tracks: Vec<Track>,
}

/// The instant (on-device) part of Home.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalFeed {
    pub quick: Vec<Track>,
    pub mixes: Vec<Mix>,
    pub shelves: Vec<Shelf>,
}

/// Today's number, so mixes reshuffle once a day and stay stable within it.
fn day() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

fn daily_order(tracks: &mut [Track], salt: &str) {
    let d = day();
    tracks.sort_by_key(|t| fnv1a(format!("{d}{salt}{}", t.id).as_bytes()));
}

fn dedupe(tracks: Vec<Track>) -> Vec<Track> {
    let mut seen = HashSet::new();
    tracks
        .into_iter()
        .filter(|t| {
            seen.insert(t.id.clone())
                && seen.insert(normalize(&format!("{} {}", t.artist, t.title)))
        })
        .collect()
}

/// Spreads artists out: no artist twice in a row where it can be avoided,
/// and at most `per_artist` songs from one artist (maximal marginal relevance).
pub fn diversify(scored: Vec<(f32, Track)>, per_artist: usize, limit: usize) -> Vec<Track> {
    let mut pool = scored;
    let mut out: Vec<Track> = Vec::new();
    let mut count: HashMap<String, usize> = HashMap::new();
    while out.len() < limit && !pool.is_empty() {
        let last = out.last().map(|t| artist_key(&t.artist));
        let best = pool
            .iter()
            .enumerate()
            .map(|(i, (s, t))| {
                let k = artist_key(&t.artist);
                let n = count.get(&k).copied().unwrap_or(0);
                let mut adj = *s - n as f32 * 1.5;
                if last.as_deref() == Some(k.as_str()) {
                    adj -= 3.0;
                }
                if n >= per_artist {
                    adj = f32::MIN;
                }
                (i, adj)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, adj)) = best else { break };
        if adj == f32::MIN {
            break;
        }
        let (_, t) = pool.swap_remove(i);
        *count.entry(artist_key(&t.artist)).or_default() += 1;
        out.push(t);
    }
    out
}

/// Songs the user owns or has engaged with: local files, downloads, likes, history.
fn pool(lib: &Library, p: &Profile) -> Vec<Track> {
    let mut v = lib.tracks(None, Default::default());
    v.extend(lib.favourites());
    v.extend(lib.recently_played(60));
    dedupe(v)
        .into_iter()
        .filter(|t| !t.is_live())
        // Untagged, unnamed files say nothing about taste.
        .filter(|t| {
            !p.hidden.contains(&t.id) && (t.artist != "Unknown artist" || t.genre.is_some())
        })
        .collect()
}

/// Builds the on-device part of Home: quick picks, daily mixes, shelves.
pub fn local_feed(lib: &Library) -> LocalFeed {
    let p = Profile::build(lib);
    let all = pool(lib, &p);
    let mut feed = LocalFeed::default();

    // Quick picks: what you came back for, then what you'd likely play now.
    let mut quick = lib.recently_played(6);
    quick.extend(lib.most_played(6));
    let mut by_score: Vec<(f32, Track)> = all.iter().map(|t| (p.score(t), t.clone())).collect();
    by_score.sort_by(|a, b| b.0.total_cmp(&a.0));
    // At most two by the same artist, so a new library still gets a mixed start.
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    quick.extend(
        by_score
            .iter()
            .filter(|(_, t)| {
                let n = per_artist.entry(artist_key(&t.artist)).or_default();
                *n += 1;
                *n <= 2
            })
            .take(8)
            .map(|(_, t)| t.clone()),
    );
    feed.quick = dedupe(quick)
        .into_iter()
        .filter(|t| !p.hidden.contains(&t.id))
        .take(8)
        .collect();

    // Daily mixes: one per strong tag, else per favourite artist.
    let mut used_seeds = HashSet::new();
    let mut seeds: Vec<(bool, String)> = p.top_tags(6).into_iter().map(|t| (true, t)).collect();
    seeds.extend(p.top_artists(6).into_iter().map(|a| (false, a)));
    for (is_tag, seed) in seeds {
        if feed.mixes.len() >= 6 || !used_seeds.insert(seed.clone()) {
            continue;
        }
        let mut scored: Vec<(f32, Track)> = all
            .iter()
            .filter(|t| {
                if is_tag {
                    tags(t).contains(&seed)
                } else {
                    artist_key(&t.artist) == seed
                }
            })
            .map(|t| {
                (
                    p.score(t)
                        + (fnv1a(format!("{}{}", day(), t.id).as_bytes()) % 100) as f32 / 40.0,
                    t.clone(),
                )
            })
            .collect();
        if scored.len() < 6 {
            continue;
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let tracks = diversify(scored, if is_tag { 4 } else { 50 }, 50);
        // Skip mixes that mostly repeat an earlier one.
        let overlap = feed.mixes.iter().any(|m| {
            let ids: HashSet<&str> = m.tracks.iter().map(|t| t.id.as_str()).collect();
            tracks
                .iter()
                .filter(|t| ids.contains(t.id.as_str()))
                .count()
                * 2
                > tracks.len()
        });
        if overlap {
            continue;
        }
        let mut names: Vec<String> = Vec::new();
        for t in &tracks {
            if names.len() == 3 {
                break;
            }
            if !names.contains(&t.artist) && t.artist != "Unknown artist" {
                names.push(t.artist.clone());
            }
        }
        let n = feed.mixes.len() + 1;
        let title = if is_tag {
            format!("{} Mix", p.tag_name(&seed))
        } else {
            format!("{} Mix", tracks[0].artist)
        };
        let subtitle = match names.len() {
            0 => format!("{} songs", tracks.len()),
            1 => names[0].clone(),
            _ => format!("{} and more", names.join(", ")),
        };
        feed.mixes.push(Mix {
            id: format!("mix:{n}:{seed}"),
            title,
            subtitle,
            hues: Track::hues_for(&seed),
            artwork: tracks
                .iter()
                .filter_map(|t| t.artwork.clone())
                .take(4)
                .collect(),
            tracks,
        });
    }
    // Small libraries: one mix of everything.
    if feed.mixes.is_empty() && all.len() >= 4 {
        let mut tracks = all.clone();
        daily_order(&mut tracks, "all");
        feed.mixes.push(Mix {
            id: "mix:all".into(),
            title: "Your Mix".into(),
            subtitle: format!("{} songs, reshuffled daily", tracks.len()),
            hues: Track::hues_for("your-mix"),
            artwork: tracks
                .iter()
                .filter_map(|t| t.artwork.clone())
                .take(4)
                .collect(),
            tracks,
        });
    }

    let on_repeat = lib.most_played(20);
    if on_repeat.len() >= 3 {
        feed.shelves.push(Shelf {
            title: "On repeat".into(),
            tracks: on_repeat,
        });
    }
    let back = lib.rediscover(20);
    if back.len() >= 3 {
        feed.shelves.push(Shelf {
            title: "Rediscover".into(),
            tracks: back,
        });
    }
    feed
}

/// Audius's own genre names, keyed by [`tag_key`].
fn audius_genre(key: &str) -> Option<&'static str> {
    const G: [&str; 44] = [
        "Electronic",
        "Rock",
        "Metal",
        "Alternative",
        "Hip-Hop/Rap",
        "Experimental",
        "Punk",
        "Folk",
        "Pop",
        "Ambient",
        "World",
        "Jazz",
        "Acoustic",
        "Funk",
        "R&B/Soul",
        "Devotional",
        "Classical",
        "Reggae",
        "Country",
        "Blues",
        "Latin",
        "Lo-Fi",
        "Hyperpop",
        "Dancehall",
        "Techno",
        "Trap",
        "House",
        "Tech House",
        "Deep House",
        "Disco",
        "Electro",
        "Jungle",
        "Progressive House",
        "Hardstyle",
        "Glitch Hop",
        "Trance",
        "Future Bass",
        "Future House",
        "Tropical House",
        "Downtempo",
        "Drum & Bass",
        "Dubstep",
        "Vaporwave",
        "Moombahton",
    ];
    let alias = match key {
        "hiphop" | "rap" | "hiphoprap" => "hiphop/rap",
        "rnb" | "r&b" | "soul" => "r&b/soul",
        "lofi" | "lofihiphop" | "chillhop" => "lofi",
        "dnb" | "drumandbass" | "drum&bass" => "drum&bass",
        "edm" | "dance" => "electronic",
        k => k,
    };
    let alias = tag_key(alias);
    G.into_iter().find(|g| tag_key(g) == alias)
}

/// Fetches online songs for `tags` from every active catalogue, in parallel.
fn fetch_for_tags(keys: &Keys, provs: &[Provider], tags: &[String], per: usize) -> Vec<Track> {
    std::thread::scope(|s| {
        let mut hs = Vec::new();
        if provs.contains(&Provider::Jamendo) && keys.jamendo_client_id.is_some() {
            let t = tags.to_vec();
            hs.push(
                s.spawn(move || providers::jamendo::by_tags(keys, &t, per * 2).unwrap_or_default()),
            );
        }
        if provs.contains(&Provider::Audius) {
            for tag in tags.iter().take(3) {
                hs.push(s.spawn(move || match audius_genre(tag) {
                    Some(g) => providers::audius::trending(keys, Some(g), per).unwrap_or_default(),
                    None => providers::audius::search(keys, tag, per).unwrap_or_default(),
                }));
            }
        }
        hs.into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

fn usable(t: &Track) -> bool {
    // Full songs only: no snippets, no hour-long mixes in recommendations.
    t.duration_ms == 0 || (60_000..=12 * 60_000).contains(&t.duration_ms)
}

/// "Made for you" rows from the online catalogues, ranked by taste.
pub fn online_feed(lib: &Library, keys: &Keys, provs: &[Provider]) -> Vec<Shelf> {
    let p = Profile::build(lib);
    let mut tags = p.top_tags(4);
    if tags.is_empty() {
        tags = vec!["electronic".into(), "pop".into(), "hiphop".into()];
    }
    let mut shelves = Vec::new();
    let found = fetch_for_tags(keys, provs, &tags[..tags.len().min(3)], 20);
    let fresh = |t: &Track| !p.recent.contains(&t.id) && !p.hidden.contains(&t.id) && usable(t);
    let mut scored: Vec<(f32, Track)> = dedupe(found)
        .into_iter()
        .filter(|t| fresh(t))
        .map(|t| {
            let pop = (1.0 + t.popularity as f32).log10() * 0.6;
            (p.score(&t) + pop, t)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let picks = diversify(scored.clone(), 2, 24);
    if !picks.is_empty() {
        shelves.push(Shelf {
            title: if p.cold {
                "Popular right now".into()
            } else {
                "Recommended for you".into()
            },
            tracks: picks,
        });
    }
    // Live stations for the listener's top styles.
    let stations: Vec<Track> = std::thread::scope(|sc| {
        let hs: Vec<_> = tags
            .iter()
            .take(2)
            .map(|t| sc.spawn(move || providers::radio::by_tag(t, 8).unwrap_or_default()))
            .collect();
        hs.into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    let stations = diversify(
        dedupe(stations)
            .into_iter()
            .map(|t| (p.score(&t) + (1.0 + t.popularity as f32).log10(), t))
            .collect(),
        12,
        12,
    );
    // One "More <tag>" row per strong tag, from what was not already shown.
    let shown: HashSet<String> = shelves
        .iter()
        .flat_map(|s| s.tracks.iter().map(|t| t.id.clone()))
        .collect();
    for tag in tags.iter().take(3) {
        let row: Vec<(f32, Track)> = scored
            .iter()
            .filter(|(_, t)| !shown.contains(&t.id) && self::tags(t).contains(tag))
            .cloned()
            .collect();
        let row = diversify(row, 2, 16);
        if row.len() >= 4 {
            shelves.push(Shelf {
                title: format!("More {}", p.tag_name(tag)),
                tracks: row,
            });
        }
    }
    if stations.len() >= 3 {
        let at = shelves.len().min(1);
        shelves.insert(
            at,
            Shelf {
                title: "Live radio for you".into(),
                tracks: stations,
            },
        );
    }
    shelves
}

/// Songs to follow `seed` on its radio: same feel, mostly new, artists spread out.
pub fn radio(
    lib: &Library,
    keys: &Keys,
    provs: &[Provider],
    seed: &Track,
    exclude: &HashSet<String>,
    limit: usize,
) -> Vec<Track> {
    let p = Profile::build(lib);
    let mut seed_tags = tags(seed);
    if seed_tags.is_empty() {
        seed_tags = p.top_tags(2);
    }
    let seed_artist = artist_key(&seed.artist);
    let seed_set: HashSet<&String> = seed_tags.iter().collect();
    let close = |t: &Track| -> f32 {
        let shared = tags(t).iter().filter(|k| seed_set.contains(k)).count() as f32;
        let same = if artist_key(&t.artist) == seed_artist {
            2.5
        } else {
            0.0
        };
        shared * 2.0 + same
    };
    let mut cands: Vec<Track> = pool(lib, &p);
    if !seed_tags.is_empty() {
        cands.extend(fetch_for_tags(
            keys,
            provs,
            &seed_tags[..seed_tags.len().min(3)],
            20,
        ));
    }
    let scored: Vec<(f32, Track)> = dedupe(cands)
        .into_iter()
        .filter(|t| {
            t.id != seed.id && !exclude.contains(&t.id) && !p.hidden.contains(&t.id) && usable(t)
        })
        .map(|t| {
            let jitter = (fnv1a(format!("{}{}", seed.id, t.id).as_bytes()) % 100) as f32 / 50.0;
            (close(&t) * 1.5 + p.score(&t) * 0.6 + jitter, t)
        })
        .filter(|(s, _)| *s > 1.0)
        .collect();
    let mut scored = scored;
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    diversify(scored, 3, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn t(id: &str, artist: &str, genre: &str) -> Track {
        let mut t = Track::new(id, id, format!("/m/{id}.mp3"));
        t.artist = artist.into();
        t.genre = Some(genre.into());
        t.duration_ms = 180_000;
        t.source = Source::Local;
        t
    }

    #[test]
    fn keys_and_tags() {
        assert_eq!(artist_key("Alok & Alan Walker feat. KIDDO"), "alok");
        assert_eq!(tag_key("Hip-Hop"), tag_key("hip hop"));
        assert_eq!(
            tags(&t("a", "x", "Phonk, Music,Drift")),
            vec!["phonk", "drift"]
        );
        assert_eq!(audius_genre("hiphop"), Some("Hip-Hop/Rap"));
        assert_eq!(audius_genre("lofi"), Some("Lo-Fi"));
        assert_eq!(audius_genre("phonk"), None);
    }

    #[test]
    fn learns_from_plays_skips_and_hides() {
        let lib = Library::open_in_memory().unwrap();
        let phonk: Vec<Track> = (0..8)
            .map(|i| t(&format!("p{i}"), &format!("Drifter {}", i % 4), "phonk"))
            .collect();
        let jazz: Vec<Track> = (0..8)
            .map(|i| t(&format!("j{i}"), &format!("Cool {}", i % 4), "jazz"))
            .collect();
        for x in phonk.iter().chain(&jazz) {
            lib.upsert_file(x, 1, 1, false).unwrap();
        }
        for x in &phonk[..4] {
            lib.record_event(x, "complete", Signal::Complete.weight());
        }
        for x in &jazz[..3] {
            lib.record_event(x, "skip", Signal::Skip.weight());
        }
        lib.record_event(&phonk[5], "hide", Signal::Hide.weight());
        let p = Profile::build(&lib);
        assert_eq!(p.top_tags(1), vec!["phonk"]);
        assert!(p.score(&phonk[6]) > p.score(&jazz[6]));
        assert!(p.score(&phonk[5]) < -50.0);

        let feed = local_feed(&lib);
        assert_eq!(feed.mixes[0].title, "Phonk Mix");
        assert!(
            !feed.mixes[0].tracks.iter().any(|x| x.id == "p5"),
            "hidden songs stay out"
        );
        // No artist twice in a row.
        for w in feed.mixes[0].tracks.windows(2) {
            assert_ne!(w[0].artist, w[1].artist);
        }
        let r = radio(&lib, &Keys::default(), &[], &phonk[0], &HashSet::new(), 10);
        assert!(
            r.iter().all(|x| x.genre.as_deref() == Some("phonk")),
            "{r:?}"
        );
        assert!(!r.iter().any(|x| x.id == "p0" || x.id == "p5"));
    }

    #[test]
    fn cold_start_uses_the_library() {
        let lib = Library::open_in_memory().unwrap();
        for i in 0..6 {
            lib.upsert_file(
                &t(&format!("e{i}"), &format!("A{i}"), "Electronic"),
                1,
                1,
                false,
            )
            .unwrap();
        }
        let p = Profile::build(&lib);
        assert!(p.cold);
        assert_eq!(p.top_tags(1), vec!["electronic"]);
        assert_eq!(local_feed(&lib).mixes[0].title, "Electronic Mix");
    }
}
