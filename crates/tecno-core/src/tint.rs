//! The colour of a cover: the app stays red and black until a song's artwork
//! has a clearly different colour, then the UI takes that hue.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::model::Track;
use crate::net::Net;

/// Dominant hue (0..360) of an image, or `None` for greyscale, very dark or
/// washed-out covers.
pub fn dominant_hue(bytes: &[u8]) -> Option<u16> {
    let img = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(24, 24)
        .to_rgb8();
    let (mut x, mut y, mut weight, mut n) = (0f32, 0f32, 0f32, 0f32);
    for p in img.pixels() {
        let (r, g, b) = (
            p[0] as f32 / 255.0,
            p[1] as f32 / 255.0,
            p[2] as f32 / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        n += 1.0;
        if max < 0.18 || d / max.max(1e-6) < 0.22 {
            continue;
        }
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        } * 60.0;
        let w = (d / max) * max;
        x += w * h.to_radians().cos();
        y += w * h.to_radians().sin();
        weight += w;
    }
    if n == 0.0 || weight / n < 0.12 {
        return None;
    }
    Some(y.atan2(x).to_degrees().rem_euclid(360.0).round() as u16 % 360)
}

/// Hue for a track's cover, cached per artwork. Blocking (reads a file or
/// fetches the image once); call off the UI thread.
pub fn track_hue(t: &Track) -> Option<u16> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<u16>>>> = OnceLock::new();
    let key = t.artwork.clone()?;
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().ok()?.get(&key) {
        return *v;
    }
    let bytes = if key.starts_with("http") {
        Net::get_bytes(&key, 4 << 20).ok()
    } else {
        std::fs::read(&key).ok()
    };
    let hue = bytes.as_deref().and_then(dominant_hue);
    // Don't remember a failed download: it may work next time.
    if hue.is_some() || !key.starts_with("http") {
        cache.lock().ok()?.insert(key, hue);
    }
    hue
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(rgb: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(32, 32, image::Rgb(rgb));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn finds_the_colour_of_a_cover() {
        let blue = dominant_hue(&png([20, 60, 220])).unwrap();
        assert!((210..235).contains(&blue), "blue was {blue}");
        let green = dominant_hue(&png([30, 200, 60])).unwrap();
        assert!((120..145).contains(&green), "green was {green}");
        let red = dominant_hue(&png([220, 20, 30])).unwrap();
        assert!(red >= 350 || red <= 5, "red was {red}");
    }

    #[test]
    fn greys_and_darks_have_no_colour() {
        assert_eq!(dominant_hue(&png([128, 128, 128])), None);
        assert_eq!(dominant_hue(&png([8, 4, 4])), None);
        assert_eq!(dominant_hue(b"not an image"), None);
    }
}
