//! Deterministic synthetic catalogue for UI spikes, benchmarks and tests.
//! Names are generated; nothing here refers to real artists or releases.

use crate::model::{Source, Track};

const WORDS_A: [&str; 16] = [
    "Neon", "Midnight", "Glass", "Pulse", "Red", "Slow", "Velvet", "Cold", "Tidal", "Static",
    "Crimson", "Electric", "Silent", "Golden", "Hollow", "Lunar",
];
const WORDS_B: [&str; 16] = [
    "Rain",
    "Circuit",
    "Horizon",
    "Theory",
    "Engine",
    "Light",
    "Lock",
    "Signal",
    "Bloom",
    "Drift",
    "Echo",
    "Motion",
    "Garden",
    "Wire",
    "Satellite",
    "Afterglow",
];
const FIRST: [&str; 12] = [
    "Kaia", "Mira", "Arlo", "Saoirse", "Delta", "Juno", "Rafe", "Noor", "Ilse", "Taro", "Vera",
    "Oren",
];
const LAST: [&str; 12] = [
    "Vos", "Okonkwo", "Reyes", "Lane", "Nine", "Hart", "Sol", "Quill", "Marlow", "Kade", "Ferro",
    "Bly",
];
const LICENCES: [&str; 3] = ["CC BY 4.0", "CC BY-SA 4.0", "CC BY-NC 3.0"];

/// SplitMix64: tiny, fast, good enough for reproducible fake data.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Builds `n` tracks; the same `n` always gives the same catalogue.
pub fn catalogue(n: usize) -> Vec<Track> {
    (0..n as u64)
        .map(|id| {
            let r = mix(id);
            let pick = |shift: u32, len: usize| ((r >> shift) as usize) % len;
            let source = match pick(40, 10) {
                0..=5 => Source::Local,
                6..=8 => Source::Downloaded,
                _ => Source::Online,
            };
            let mut t = Track::new(
                format!("demo:{id}"),
                format!("{} {}", WORDS_A[pick(0, 16)], WORDS_B[pick(4, 16)]),
                String::new(),
            );
            t.artist = format!("{} {}", FIRST[pick(8, 12)], LAST[pick(12, 12)]);
            t.album = format!("{} {}", WORDS_B[pick(16, 16)], WORDS_A[pick(20, 16)]);
            t.duration_ms = 120_000 + (pick(24, 240) as u32) * 1000;
            t.licence = (source != Source::Local).then(|| LICENCES[pick(32, 3)].to_string());
            t.source = source;
            t.art_hues = (pick(44, 360) as u16, pick(52, 360) as u16);
            t
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_deterministic_and_sized() {
        let a = catalogue(500);
        assert_eq!(a.len(), 500);
        assert_eq!(a, catalogue(500));
        assert!(
            a.iter()
                .all(|t| (120_000..360_000).contains(&t.duration_ms))
        );
    }

    #[test]
    fn local_tracks_carry_no_licence() {
        for t in catalogue(1000) {
            assert_eq!(t.source == Source::Local, t.licence.is_none());
        }
    }
}
