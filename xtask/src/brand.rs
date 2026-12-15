//! Brand kit generator. Every output is derived from `branding/src/*.svg`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use image::RgbaImage;

use crate::raster::{
    Metrics, Renderer, png_data_uri, save_bmp24, save_ico, save_png, write_text,
};

// Crimson Glass brand colours (keep in sync with crates/tecno-ui/assets/theme.css).
const RED_400: &str = "#FF3B45";
const RED_500: &str = "#E5171F";
const RED_600: &str = "#C20F18";
const BG_0: &str = "#050506";
const WHITE: &str = "#FFFFFF";

/// The production mark. The other concepts are kept in `branding/alternatives/`.
const PICK: &str = "wave";

/// Android adaptive icons: 108 dp canvas, 66 dp safe circle → radius 0.3056.
/// We keep the glyph inside 0.29 for a little breathing room.
const ADAPTIVE_SAFE_RADIUS: f32 = 0.29;
/// Glyph size inside the squircle (longest side / icon side).
const ICON_GLYPH: f32 = 0.64;
/// Small icons (≤ 32 px) get a bigger glyph so the T survives the pixel grid.
const ICON_GLYPH_SMALL: f32 = 0.74;

struct Concept {
    key: &'static str,
    title: &'static str,
    blurb: &'static str,
    src: String,
    metrics: Metrics,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Squircle,
    Circle,
    Square,
}

pub fn run() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = root.canonicalize()?;
    let r = Renderer::new(&root.join("assets/fonts"));
    let src_dir = root.join("branding/src");

    let mut concepts = Vec::new();
    for (key, title, blurb) in [
        ("wave", "T-Wave", "The crossbar is one soft|sound-wave ripple."),
        ("pulse", "T-Pulse", "A heartbeat trace fused|into the crossbar."),
        ("orbit", "T-Orbit", "A vinyl-groove ring cuts|the crossbar; dot = needle."),
    ] {
        let path = src_dir.join(format!("glyph-{key}.svg"));
        let src = std::fs::read_to_string(&path).with_context(|| format!("{}", path.display()))?;
        let metrics = Metrics::of(&r.render_square(&glyph_doc(&src, WHITE), 512)?);
        concepts.push(Concept { key, title, blurb, src, metrics });
    }

    let out = root.join("branding");
    for c in &concepts {
        let dir = if c.key == PICK { out.clone() } else { out.join("alternatives").join(c.key) };
        write_logo_svgs(&r, c, &dir)?;
    }
    let pick = concepts.iter().find(|c| c.key == PICK).context("PICK not found")?;

    write_wordmarks(&r, &src_dir, &out)?;
    write_lockup(&r, pick, &out)?;
    write_android(&r, pick, &out.join("export/android"))?;
    write_windows(&r, pick, &out.join("export/windows"))?;
    write_web(&r, pick, &out.join("export/web"))?;
    write_app_motion(pick, &out.join("export/app"))?;
    write_banner(&r, pick, &out)?;
    write_sheet(&r, &concepts, &root.join("docs/design/logo-options.png"))?;
    println!("brand kit regenerated in {}", out.display());
    Ok(())
}

/// `cargo xtask preview out.png a.svg b.svg ...`: icon strip for quick design
/// iteration (not part of the shipped kit).
pub fn preview(args: &[String]) -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize()?;
    let r = Renderer::new(&root.join("assets/fonts"));
    let (out, files) = args.split_first().context("usage: preview <out.png> <glyph.svg>...")?;
    let mut body = String::new();
    for (i, f) in files.iter().enumerate() {
        let src = std::fs::read_to_string(f)?;
        let metrics = Metrics::of(&r.render_square(&glyph_doc(&src, WHITE), 512)?);
        let c = Concept { key: "p", title: "", blurb: "", src, metrics };
        let x = i as f32 * 300.0;
        let _ = write!(body, r#"<rect x="{x}" width="300" height="420" fill="{BG_0}"/><image x="{}" y="20" width="260" height="260" href="{}"/><image x="{}" y="300" width="96" height="96" style="image-rendering:pixelated" href="{}"/><image x="{}" y="300" width="96" height="96" href="{}"/>"#,
            x + 20.0, png_data_uri(&icon_png(&r, &c, Shape::Squircle, 520)?)?,
            x + 30.0, png_data_uri(&icon_png(&r, &c, Shape::Squircle, 16)?)?,
            x + 170.0, png_data_uri(&r.render_square(&mono_svg(&c, WHITE, 0.8), 192)?)?);
    }
    let w = files.len() as f32 * 300.0;
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 420" width="{w}" height="420">{body}</svg>"#);
    save_png(&r.render(&svg, w as u32, 420)?, Path::new(out))
}

// ---------------------------------------------------------------- geometry ---

/// Superellipse (|x|^n + |y|^n = 1) outline, the squircle used for every icon.
fn squircle_path(cx: f32, cy: f32, half: f32) -> String {
    const N: f32 = 5.0;
    const STEPS: usize = 192;
    let mut d = String::new();
    for i in 0..STEPS {
        let t = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        let (s, c) = t.sin_cos();
        let x = cx + half * c.signum() * c.abs().powf(2.0 / N);
        let y = cy + half * s.signum() * s.abs().powf(2.0 / N);
        let _ = write!(d, "{}{x:.2} {y:.2}", if i == 0 { "M" } else { "L" });
    }
    d.push('Z');
    d
}

fn shape_path(shape: Shape) -> String {
    match shape {
        Shape::Squircle => squircle_path(256.0, 256.0, 256.0),
        Shape::Circle => "M256 0A256 256 0 1 1 256 512A256 256 0 1 1 256 0Z".into(),
        Shape::Square => "M0 0H512V512H0Z".into(),
    }
}

// ------------------------------------------------------------ composition ---

/// Glyph source as a standalone document in `color`.
fn glyph_doc(src: &str, color: &str) -> String {
    strip_comments(src).replace("#FFFFFF", color)
}

/// Glyph nested into a parent document on the 512 grid: scaled so its longest
/// side is `fill`×512 and centred on (`cx`, `cy`). IDs are prefixed so several
/// glyphs can share one document.
fn glyph_nested(c: &Concept, color: &str, fill: f32, cx: f32, cy: f32, id: &str) -> String {
    let m = &c.metrics;
    let s = fill * 512.0 / m.width().max(m.height());
    glyph_at_scale(c, color, s, cx, cy, id)
}

fn glyph_at_scale(c: &Concept, color: &str, s: f32, cx: f32, cy: f32, id: &str) -> String {
    let m = &c.metrics;
    let size = 512.0 * s;
    let x = cx - m.cx() * s;
    let y = cy - m.cy() * s;
    let body = glyph_doc(&c.src, color)
        .replace("id=\"", &format!("id=\"{id}-"))
        .replace("url(#", &format!("url(#{id}-"));
    let open_end = body.find('>').expect("svg open tag") + 1;
    format!(
        "<svg x=\"{x:.2}\" y=\"{y:.2}\" width=\"{size:.2}\" height=\"{size:.2}\" viewBox=\"0 0 512 512\" overflow=\"visible\">{}",
        &body[open_end..]
    )
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// The brand background (gradient + glow + glass sheen) on the 512 grid,
/// clipped to `shape`. `id` keeps defs unique when embedded.
fn background_layer(shape: Shape, id: &str, sheen: bool) -> String {
    let d = shape_path(shape);
    let sheen_layer = if sheen {
        format!(
            r##"<path d="{d}" fill="url(#{id}-sheen)"/>
  <path d="{d}" fill="none" stroke="url(#{id}-rim)" stroke-width="6"/>"##
        )
    } else {
        String::new()
    };
    format!(
        r##"<defs>
  <linearGradient id="{id}-bg" x1="0.12" y1="0" x2="0.88" y2="1">
    <stop offset="0" stop-color="{RED_400}"/>
    <stop offset="0.42" stop-color="{RED_600}"/>
    <stop offset="1" stop-color="{BG_0}"/>
  </linearGradient>
  <radialGradient id="{id}-glow" cx="0.3" cy="0.12" r="0.7">
    <stop offset="0" stop-color="{RED_400}" stop-opacity="0.55"/>
    <stop offset="1" stop-color="{RED_400}" stop-opacity="0"/>
  </radialGradient>
  <linearGradient id="{id}-sheen" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.20"/>
    <stop offset="0.22" stop-color="#FFFFFF" stop-opacity="0.06"/>
    <stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0"/>
  </linearGradient>
  <linearGradient id="{id}-rim" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.45"/>
    <stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0"/>
  </linearGradient>
  <clipPath id="{id}-clip"><path d="{d}"/></clipPath>
</defs>
<g clip-path="url(#{id}-clip)">
  <path d="{d}" fill="url(#{id}-bg)"/>
  <path d="{d}" fill="url(#{id}-glow)"/>
  {sheen_layer}
</g>"##
    )
}

fn shadow_filter(id: &str) -> String {
    format!(
        r##"<defs><filter id="{id}-shadow" x="-30%" y="-30%" width="160%" height="160%">
  <feDropShadow dx="0" dy="10" stdDeviation="14" flood-color="#2A0004" flood-opacity="0.55"/>
</filter></defs>"##
    )
}

/// The full app icon on a 512 grid.
fn icon_svg(c: &Concept, shape: Shape, small: bool) -> String {
    let fill = if small { ICON_GLYPH_SMALL } else { ICON_GLYPH };
    let bg = background_layer(shape, "i", !small);
    let glyph = glyph_nested(c, WHITE, fill, 256.0, 256.0, "g");
    let shadow = if small { String::new() } else { shadow_filter("i") };
    let filter = if small { "" } else { " filter=\"url(#i-shadow)\"" };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
{bg}
{shadow}
<g{filter}>{glyph}</g>
</svg>"#
    )
}

/// Glyph alone on a transparent 512 canvas, scaled to `fill`.
fn mono_svg(c: &Concept, color: &str, fill: f32) -> String {
    let glyph = glyph_nested(c, color, fill, 256.0, 256.0, "m");
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">{glyph}</svg>"#
    )
}

/// Glyph scaled so its farthest point sits at `radius`×512 from the centre.
fn safe_zone_svg(c: &Concept, color: &str, radius: f32) -> String {
    let s = radius * 512.0 / c.metrics.radius;
    let glyph = glyph_at_scale(c, color, s, 256.0, 256.0, "a");
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">{glyph}</svg>"#
    )
}

fn background_svg() -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">{}</svg>"#,
        background_layer(Shape::Square, "b", true)
    )
}

fn icon_png(r: &Renderer, c: &Concept, shape: Shape, px: u32) -> Result<RgbaImage> {
    r.render_square(&icon_svg(c, shape, px <= 32), px)
}

// ---------------------------------------------------------------- outputs ---

fn write_logo_svgs(r: &Renderer, c: &Concept, dir: &Path) -> Result<()> {
    write_text(&dir.join("logo-symbol.svg"), &icon_svg(c, Shape::Squircle, false))?;
    write_text(&dir.join("logo-mono-white.svg"), &mono_svg(c, WHITE, 0.8))?;
    write_text(&dir.join("logo-mono-black.svg"), &mono_svg(c, BG_0, 0.8))?;
    save_png(&icon_png(r, c, Shape::Squircle, 512)?, &dir.join("logo-symbol-512.png"))?;
    Ok(())
}

fn wordmark_source(src_dir: &Path, tecno: &str, music: &str) -> Result<String> {
    let src = std::fs::read_to_string(src_dir.join("wordmark.svg"))?;
    Ok(strip_comments(&src).replace("#TECNO", tecno).replace("#MUSIC", music))
}

/// Outlined wordmark with a tight viewBox; returns (svg, width, height).
fn outlined_wordmark(r: &Renderer, src: &str) -> Result<(String, f32, f32)> {
    let tree = r.parse(src)?;
    let bbox = tree.root().abs_bounding_box().context("empty wordmark")?;
    let outlined = r.outline(src)?;
    let open_end = outlined.find('>').context("svg tag")? + 1;
    let (x, y, w, h) = (bbox.x(), bbox.y(), bbox.width(), bbox.height());
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x:.2} {y:.2} {w:.2} {h:.2}" width="{w:.0}" height="{h:.0}">{}"#,
        &outlined[open_end..]
    );
    Ok((svg, w, h))
}

fn write_wordmarks(r: &Renderer, src_dir: &Path, out: &Path) -> Result<()> {
    for (name, tecno, music) in [
        ("logo-wordmark.svg", WHITE, RED_500),
        ("logo-wordmark-light.svg", BG_0, RED_600),
        ("logo-wordmark-mono-white.svg", WHITE, WHITE),
        ("logo-wordmark-mono-black.svg", BG_0, BG_0),
    ] {
        let (svg, _, _) = outlined_wordmark(r, &wordmark_source(src_dir, tecno, music)?)?;
        write_text(&out.join(name), &svg)?;
    }
    Ok(())
}

/// Symbol + wordmark side by side (outlined, font-independent).
fn lockup_svg(r: &Renderer, c: &Concept, src_dir: &Path, tecno: &str) -> Result<String> {
    let (wm, w, h) = outlined_wordmark(r, &wordmark_source(src_dir, tecno, RED_500)?)?;
    let icon = icon_svg(c, Shape::Squircle, false);
    let icon_h = 240.0;
    let wm_h = 116.0;
    let wm_w = w * wm_h / h;
    let gap = 56.0;
    let total_w = icon_h + gap + wm_w;
    let wm_inner = wm.replacen("<svg ", &format!("<svg x=\"{:.2}\" y=\"{:.2}\" ", icon_h + gap, (icon_h - wm_h) / 2.0), 1);
    let wm_inner = wm_inner
        .replacen(&format!("width=\"{w:.0}\" height=\"{h:.0}\""), &format!("width=\"{wm_w:.2}\" height=\"{wm_h:.2}\""), 1);
    let icon_inner = icon.replacen("width=\"512\" height=\"512\"", &format!("width=\"{icon_h}\" height=\"{icon_h}\""), 1);
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total_w:.2} {icon_h}" width="{total_w:.0}" height="{icon_h:.0}">{icon_inner}{wm_inner}</svg>"#
    ))
}

fn write_lockup(r: &Renderer, c: &Concept, out: &Path) -> Result<()> {
    let src_dir = out.join("src");
    let dark = lockup_svg(r, c, &src_dir, WHITE)?;
    write_text(&out.join("logo-lockup.svg"), &dark)?;
    write_text(&out.join("logo-lockup-light.svg"), &lockup_svg(r, c, &src_dir, BG_0)?)?;
    let tree = r.parse(&dark)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let img = r.render(&dark, (w * 2.0) as u32, (h * 2.0) as u32)?;
    save_png(&img, &out.join("logo-lockup.png"))
}

const DENSITIES: [(&str, f32); 5] =
    [("mdpi", 1.0), ("hdpi", 1.5), ("xhdpi", 2.0), ("xxhdpi", 3.0), ("xxxhdpi", 4.0)];

fn write_android(r: &Renderer, c: &Concept, dir: &Path) -> Result<()> {
    let res = dir.join("res");
    let fg = safe_zone_svg(c, WHITE, ADAPTIVE_SAFE_RADIUS);
    let mono = fg.clone();
    let bg = background_svg();
    // Shadowed foreground: the soft depth effect, kept inside the safe zone.
    let fg_shadow = fg.replacen(
        "<svg x=",
        &format!("{}<g filter=\"url(#f-shadow)\"><svg x=", shadow_filter("f")),
        1,
    )
    .replacen("</svg></svg>", "</svg></g></svg>", 1);

    // Safe-zone check: nothing visible outside the 66 dp circle.
    let check = r.render_square(&fg, 1080)?;
    let m = Metrics::of(&check);
    let limit = 1080.0 * 33.0 / 108.0;
    ensure!(
        m.radius <= limit,
        "adaptive foreground leaves the safe zone: {:.1} > {limit:.1}",
        m.radius
    );

    for (name, scale) in DENSITIES {
        let mip = res.join(format!("mipmap-{name}"));
        let px = (108.0 * scale) as u32;
        save_png(&r.render_square(&fg_shadow, px)?, &mip.join("ic_launcher_foreground.png"))?;
        save_png(&r.render_square(&bg, px)?, &mip.join("ic_launcher_background.png"))?;
        save_png(&r.render_square(&mono, px)?, &mip.join("ic_launcher_monochrome.png"))?;
        let legacy = (48.0 * scale) as u32;
        save_png(&icon_png(r, c, Shape::Squircle, legacy)?, &mip.join("ic_launcher.png"))?;
        save_png(&icon_png(r, c, Shape::Circle, legacy)?, &mip.join("ic_launcher_round.png"))?;
        // Notification small icon: flat white, 24 dp with 2 dp padding.
        let notif = (24.0 * scale) as u32;
        save_png(
            &r.render_square(&mono_svg(c, WHITE, 20.0 / 24.0), notif)?,
            &res.join(format!("drawable-{name}")).join("ic_stat_tecnomusic.png"),
        )?;
    }
    let adaptive = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by `cargo xtask brand`. Do not edit. -->
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@mipmap/ic_launcher_background" />
    <foreground android:drawable="@mipmap/ic_launcher_foreground" />
    <monochrome android:drawable="@mipmap/ic_launcher_monochrome" />
</adaptive-icon>
"#;
    write_text(&res.join("mipmap-anydpi-v26/ic_launcher.xml"), adaptive)?;
    write_text(&res.join("mipmap-anydpi-v26/ic_launcher_round.xml"), adaptive)?;
    write_text(&res.join("drawable/splash_animated.xml"), &android_splash_avd(c))?;
    write_text(&res.join("values/ic_launcher_colors.xml"), &format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Generated by `cargo xtask brand`. Do not edit. -->\n<resources>\n    <color name=\"tecno_splash_background\">{BG_0}</color>\n    <color name=\"tecno_red\">{RED_500}</color>\n</resources>\n"
    ))?;

    // Google Play: 512×512 full-bleed square; Play applies its own mask.
    let store = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">{}{}<g filter="url(#p-shadow)">{}</g></svg>"#,
        background_layer(Shape::Square, "p", true),
        shadow_filter("p"),
        glyph_nested(c, WHITE, ICON_GLYPH, 256.0, 256.0, "pg")
    );
    save_png(&r.render_square(&store, 512)?, &dir.join("playstore-512.png"))
}

/// Android 12+ splash: the T draws in (trimPathEnd), then pulses once.
fn android_splash_avd(c: &Concept) -> String {
    // The splash icon is 240 dp with content kept inside a 160 dp circle.
    let s = (0.30 * 512.0) / c.metrics.radius;
    let (tx, ty) = (256.0 - c.metrics.cx(), 256.0 - c.metrics.cy());
    let paths: String = extract_paths(&c.src)
        .iter()
        .map(|p| {
            format!(
                r##"            <path android:name="{}" android:pathData="{}" android:strokeColor="#FFFFFF" android:strokeWidth="{}" android:strokeLineCap="round" android:strokeLineJoin="round" android:trimPathEnd="0" />
"##,
                p.id, p.d, p.width
            )
        })
        .collect();
    let targets: String = extract_paths(&c.src)
        .iter()
        .enumerate()
        .map(|(i, p)| {
            format!(
                r#"    <target android:name="{}">
        <aapt:attr name="android:animation">
            <objectAnimator android:propertyName="trimPathEnd" android:valueFrom="0" android:valueTo="1"
                android:startOffset="{}" android:duration="420" android:interpolator="@android:interpolator/fast_out_slow_in" />
        </aapt:attr>
    </target>
"#,
                p.id,
                i * 140
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by `cargo xtask brand` from branding/src/glyph-{key}.svg. Do not edit. -->
<animated-vector xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:aapt="http://schemas.android.com/aapt">
    <aapt:attr name="android:drawable">
        <vector android:width="240dp" android:height="240dp"
            android:viewportWidth="512" android:viewportHeight="512">
            <group android:name="pulse" android:pivotX="256" android:pivotY="256">
            <group android:pivotX="256" android:pivotY="256" android:scaleX="{s:.4}" android:scaleY="{s:.4}">
            <group android:translateX="{tx:.2}" android:translateY="{ty:.2}">
{paths}            </group>
            </group>
            </group>
        </vector>
    </aapt:attr>
{targets}    <target android:name="pulse">
        <aapt:attr name="android:animation">
            <set android:ordering="sequentially" android:startOffset="640">
                <set>
                    <objectAnimator android:propertyName="scaleX" android:valueFrom="1" android:valueTo="1.08" android:duration="160" android:interpolator="@android:interpolator/fast_out_slow_in" />
                    <objectAnimator android:propertyName="scaleY" android:valueFrom="1" android:valueTo="1.08" android:duration="160" android:interpolator="@android:interpolator/fast_out_slow_in" />
                </set>
                <set>
                    <objectAnimator android:propertyName="scaleX" android:valueFrom="1.08" android:valueTo="1" android:duration="260" android:interpolator="@android:interpolator/fast_out_slow_in" />
                    <objectAnimator android:propertyName="scaleY" android:valueFrom="1.08" android:valueTo="1" android:duration="260" android:interpolator="@android:interpolator/fast_out_slow_in" />
                </set>
            </set>
        </aapt:attr>
    </target>
</animated-vector>
"#,
        key = c.key
    )
}

struct StrokePath {
    id: String,
    d: String,
    width: String,
}

/// Pulls `<path id=.. d=.. stroke-width=..>` elements out of a stroke glyph.
fn extract_paths(src: &str) -> Vec<StrokePath> {
    fn attr(tag: &str, name: &str) -> Option<String> {
        let key = format!(" {name}=\"");
        let start = tag.find(&key)? + key.len();
        let end = tag[start..].find('"')? + start;
        Some(tag[start..end].to_string())
    }
    strip_comments(src)
        .split("<path")
        .skip(1)
        .filter_map(|rest| {
            let tag = &rest[..rest.find('>')?];
            Some(StrokePath { id: attr(tag, "id")?, d: attr(tag, "d")?, width: attr(tag, "stroke-width")? })
        })
        .collect()
}

fn write_windows(r: &Renderer, c: &Concept, dir: &Path) -> Result<()> {
    let sizes = [16, 24, 32, 48, 64, 128, 256];
    let imgs: Vec<_> = sizes.iter().map(|&s| icon_png(r, c, Shape::Squircle, s)).collect::<Result<_>>()?;
    save_ico(&imgs, &dir.join("tecnomusic.ico"))?;
    let tray: Vec<_> = [16, 20, 24, 32, 48].iter().map(|&s| icon_png(r, c, Shape::Squircle, s)).collect::<Result<_>>()?;
    save_ico(&tray, &dir.join("tray.ico"))?;
    for (name, color) in [("tray-mono-white", WHITE), ("tray-mono-black", BG_0)] {
        let imgs: Vec<_> = [16, 20, 24, 32].iter().map(|&s| r.render_square(&mono_svg(c, color, 0.94), s)).collect::<Result<_>>()?;
        save_ico(&imgs, &dir.join(format!("{name}.ico")))?;
    }
    for s in sizes {
        save_png(&imgs[sizes.iter().position(|&x| x == s).unwrap_or(0)], &dir.join(format!("png/icon-{s}.png")))?;
    }
    // Installer art (NSIS / Inno Setup): sidebar 164×314, header 150×57, + 2× PNGs.
    let sidebar = installer_svg(c, 164.0, 314.0, true);
    let header = installer_svg(c, 150.0, 57.0, false);
    save_bmp24(&r.render(&sidebar, 164, 314)?, &dir.join("installer-sidebar.bmp"))?;
    save_bmp24(&r.render(&header, 150, 57)?, &dir.join("installer-header.bmp"))?;
    save_png(&r.render(&sidebar, 328, 628)?, &dir.join("installer-sidebar@2x.png"))?;
    save_png(&r.render(&header, 300, 114)?, &dir.join("installer-header@2x.png"))?;
    // Inno Setup small wizard image (55×58).
    save_bmp24(&r.render(&installer_svg(c, 55.0, 58.0, false), 55, 58)?, &dir.join("installer-small.bmp"))?;
    Ok(())
}

fn installer_svg(c: &Concept, w: f32, h: f32, tall: bool) -> String {
    let icon_size = if tall { w * 0.62 } else { h * 0.78 };
    let (ix, iy) = if tall { ((w - icon_size) / 2.0, h * 0.18) } else { (w - icon_size - h * 0.11, (h - icon_size) / 2.0) };
    let icon = icon_svg(c, Shape::Squircle, icon_size <= 48.0)
        .replacen("width=\"512\" height=\"512\"", &format!("x=\"{ix:.2}\" y=\"{iy:.2}\" width=\"{icon_size:.2}\" height=\"{icon_size:.2}\""), 1);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">
<defs><radialGradient id="ins" cx="0.5" cy="0.15" r="0.9">
<stop offset="0" stop-color="{RED_600}" stop-opacity="0.85"/><stop offset="1" stop-color="{BG_0}" stop-opacity="1"/></radialGradient></defs>
<rect width="{w}" height="{h}" fill="{BG_0}"/><rect width="{w}" height="{h}" fill="url(#ins)"/>{icon}</svg>"##
    )
}

fn write_web(r: &Renderer, c: &Concept, dir: &Path) -> Result<()> {
    let imgs: Vec<_> = [16, 32, 48].iter().map(|&s| icon_png(r, c, Shape::Squircle, s)).collect::<Result<_>>()?;
    save_ico(&imgs, &dir.join("favicon.ico"))?;
    write_text(&dir.join("favicon.svg"), &icon_svg(c, Shape::Squircle, true))?;
    for s in [180, 192, 512] {
        let name = if s == 180 { "apple-touch-icon.png".to_string() } else { format!("icon-{s}.png") };
        save_png(&icon_png(r, c, if s == 180 { Shape::Square } else { Shape::Squircle }, s)?, &dir.join(name))?;
    }
    Ok(())
}

/// In-app splash (CSS-animated SVG) and the Dynamic Island loader.
fn write_app_motion(c: &Concept, dir: &Path) -> Result<()> {
    let s = 0.6 * 512.0 / c.metrics.width().max(c.metrics.height());
    let (tx, ty) = (256.0 - c.metrics.cx() * s, 256.0 - c.metrics.cy() * s);
    let paths = extract_paths(&c.src);
    let strokes: String = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            format!(
                "<path class=\"draw d{i}\" d=\"{}\" stroke-width=\"{}\" pathLength=\"1\"/>",
                p.d, p.width
            )
        })
        .collect();
    let splash = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512" role="img" aria-label="TecnoMusic">
<!-- Generated by `cargo xtask brand`. The T draws in, then the wave pulses once. -->
<style>
.draw{{fill:none;stroke:#FFFFFF;stroke-linecap:round;stroke-linejoin:round;stroke-dasharray:1;stroke-dashoffset:1;animation:tm-draw .42s cubic-bezier(.2,0,0,1) forwards}}
.d1{{animation-delay:.14s}}
.mark{{transform-origin:256px 256px;animation:tm-pulse .42s cubic-bezier(.3,1.6,.5,1) .64s 1 both}}
.glow{{opacity:0;animation:tm-glow .9s ease-out .6s 1 both}}
@keyframes tm-draw{{to{{stroke-dashoffset:0}}}}
@keyframes tm-pulse{{0%{{transform:scale(1)}}40%{{transform:scale(1.08)}}100%{{transform:scale(1)}}}}
@keyframes tm-glow{{0%{{opacity:0}}35%{{opacity:.9}}100%{{opacity:0}}}}
@media (prefers-reduced-motion:reduce){{.draw{{animation:none;stroke-dashoffset:0}}.mark,.glow{{animation:none}}}}
</style>
<defs><radialGradient id="sg"><stop offset="0" stop-color="{RED_400}" stop-opacity=".55"/><stop offset="1" stop-color="{RED_400}" stop-opacity="0"/></radialGradient></defs>
<circle class="glow" cx="256" cy="256" r="220" fill="url(#sg)"/>
<g class="mark"><g transform="translate({tx:.2} {ty:.2}) scale({s:.4})">{strokes}</g></g>
</svg>
"##
    );
    write_text(&dir.join("splash.svg"), &splash)?;

    // Island loader: the crossbar wave runs a light pulse along itself, looping.
    let bar = paths.iter().find(|p| p.id == "bar").unwrap_or(&paths[0]);
    let loader = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="48" height="48" role="img" aria-label="Loading">
<!-- Generated by `cargo xtask brand`. Dynamic Island loader. -->
<style>
.base{{fill:none;stroke:#FFFFFF;stroke-opacity:.22;stroke-linecap:round;stroke-linejoin:round}}
.run{{fill:none;stroke:{RED_400};stroke-linecap:round;stroke-linejoin:round;stroke-dasharray:.28 .72;animation:tm-run 1.1s linear infinite}}
@keyframes tm-run{{from{{stroke-dashoffset:1}}to{{stroke-dashoffset:0}}}}
@media (prefers-reduced-motion:reduce){{.run{{animation-duration:3s}}}}
</style>
<g transform="translate({tx:.2} {ty:.2}) scale({s:.4})">
<path class="base" d="{d}" stroke-width="{w}" pathLength="1"/>
<path class="run" d="{d}" stroke-width="{w}" pathLength="1"/>
</g>
</svg>
"##,
        d = bar.d,
        w = bar.width
    );
    write_text(&dir.join("island-loader.svg"), &loader)
}

fn write_banner(r: &Renderer, c: &Concept, out: &Path) -> Result<()> {
    let (wm, w, h) = outlined_wordmark(r, &wordmark_source(&out.join("src"), WHITE, RED_500)?)?;
    for (name, bw, bh) in [("export/readme-banner.png", 1600.0, 480.0), ("export/web/og-image.png", 1200.0, 630.0)] {
        let icon_h: f32 = bh * 0.42;
        let wm_h: f32 = icon_h * 0.46;
        let wm_w = w * wm_h / h;
        let gap = icon_h * 0.22;
        let total = icon_h + gap + wm_w;
        let x0 = (bw - total) / 2.0;
        let y0 = bh * 0.40 - icon_h / 2.0;
        let icon = icon_svg(c, Shape::Squircle, false).replacen(
            "width=\"512\" height=\"512\"",
            &format!("x=\"{x0:.2}\" y=\"{y0:.2}\" width=\"{icon_h:.2}\" height=\"{icon_h:.2}\""),
            1,
        );
        let wm_inner = wm.replacen(
            &format!("width=\"{w:.0}\" height=\"{h:.0}\""),
            &format!("x=\"{:.2}\" y=\"{:.2}\" width=\"{wm_w:.2}\" height=\"{wm_h:.2}\"", x0 + icon_h + gap, y0 + (icon_h - wm_h) / 2.0),
            1,
        );
        let tag_y = y0 + icon_h + bh * 0.16;
        let tag_size = bh * 0.052;
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {bw} {bh}" width="{bw}" height="{bh}">
<defs>
<radialGradient id="bn1" cx="0.18" cy="0.0" r="0.9"><stop offset="0" stop-color="{RED_600}" stop-opacity="0.75"/><stop offset="1" stop-color="{RED_600}" stop-opacity="0"/></radialGradient>
<radialGradient id="bn2" cx="0.95" cy="1.1" r="0.7"><stop offset="0" stop-color="{RED_400}" stop-opacity="0.35"/><stop offset="1" stop-color="{RED_400}" stop-opacity="0"/></radialGradient>
</defs>
<rect width="{bw}" height="{bh}" fill="{BG_0}"/><rect width="{bw}" height="{bh}" fill="url(#bn1)"/><rect width="{bw}" height="{bh}" fill="url(#bn2)"/>
{icon}{wm_inner}
<text x="{cx}" y="{tag_y:.1}" text-anchor="middle" font-family="Inter" font-weight="500" font-size="{tag_size:.1}" fill="#FFFFFF" fill-opacity="0.72" letter-spacing="0.5">Your music. Online or offline. Faster than anything else.</text>
</svg>"##,
            cx = bw / 2.0
        );
        save_png(&r.render(&svg, bw as u32, bh as u32)?, &out.join(name))?;
    }
    Ok(())
}

// ------------------------------------------------------- comparison sheet ---

fn write_sheet(r: &Renderer, concepts: &[Concept], path: &Path) -> Result<()> {
    const CELL: f32 = 250.0;
    const GAP: f32 = 22.0;
    const LABEL_W: f32 = 330.0;
    const MARGIN: f32 = 64.0;
    const TOP: f32 = 250.0;
    const ROW_H: f32 = CELL + 46.0;
    let cols = [
        "On dark", "On light", "Round crop", "Mono white", "Mono black", "Themed icon", "16 px (×8)",
    ];
    let width = MARGIN * 2.0 + LABEL_W + cols.len() as f32 * (CELL + GAP) - GAP;
    let height = TOP + concepts.len() as f32 * ROW_H + 120.0;
    let mut body = String::new();

    let _ = write!(
        body,
        r##"<rect width="{width}" height="{height}" fill="#0B0B0E"/>
<text x="{MARGIN}" y="104" font-family="Inter" font-weight="800" font-size="52" fill="#FFFFFF" letter-spacing="-1.5">TecnoMusic logo concepts</text>
<text x="{MARGIN}" y="150" font-family="Inter" font-weight="500" font-size="24" fill="#FFFFFF" fill-opacity="0.6">Rendered by `cargo xtask brand` from branding/src. Pick: {pick}. Checklist: 16 px, mono, silhouette, crops, themed icon.</text>"##,
        pick = concepts.iter().find(|c| c.key == PICK).map(|c| c.title).unwrap_or("?")
    );
    for (i, label) in cols.iter().enumerate() {
        let x = MARGIN + LABEL_W + i as f32 * (CELL + GAP) + CELL / 2.0;
        let _ = write!(
            body,
            r##"<text x="{x}" y="{}" text-anchor="middle" font-family="Inter" font-weight="600" font-size="22" fill="#FFFFFF" fill-opacity="0.72">{label}</text>"##,
            TOP - 22.0
        );
    }

    for (row, c) in concepts.iter().enumerate() {
        let y = TOP + row as f32 * ROW_H;
        let picked = c.key == PICK;
        let _ = write!(
            body,
            r##"<text x="{MARGIN}" y="{}" font-family="Inter" font-weight="800" font-size="40" fill="#FFFFFF" letter-spacing="-1">{}</text>
<text x="{MARGIN}" y="{}" font-family="Inter" font-weight="500" font-size="19" fill="#FFFFFF" fill-opacity="0.6">{}</text>"##,
            y + 100.0,
            c.title,
            y + 136.0,
            c.blurb
                .split('|')
                .enumerate()
                .map(|(i, l)| format!("<tspan x=\"{MARGIN}\" dy=\"{}\">{l}</tspan>", if i == 0 { 0 } else { 26 }))
                .collect::<String>()
        );
        if picked {
            let _ = write!(
                body,
                r##"<rect x="{MARGIN}" y="{}" width="118" height="40" rx="20" fill="{RED_500}"/>
<text x="{}" y="{}" text-anchor="middle" font-family="Inter" font-weight="800" font-size="20" fill="#FFFFFF" letter-spacing="1">PICK</text>"##,
                y + 184.0,
                MARGIN + 59.0,
                y + 211.0
            );
        }
        let cell_x = |i: usize| MARGIN + LABEL_W + i as f32 * (CELL + GAP);
        let tile = |body: &mut String, i: usize, fill: &str| {
            let _ = write!(
                body,
                r#"<rect x="{}" y="{y}" width="{CELL}" height="{CELL}" rx="22" fill="{fill}"/>"#,
                cell_x(i)
            );
        };
        let image = |body: &mut String, i: usize, img: &RgbaImage, size: f32, pixelated: bool| -> Result<()> {
            let style = if pixelated { " style=\"image-rendering:pixelated\"" } else { "" };
            let _ = write!(
                body,
                r#"<image x="{:.1}" y="{:.1}" width="{size}" height="{size}" href="{}"{style}/>"#,
                cell_x(i) + (CELL - size) / 2.0,
                y + (CELL - size) / 2.0,
                png_data_uri(img)?
            );
            Ok(())
        };
        let big = 180.0;
        tile(&mut body, 0, BG_0);
        image(&mut body, 0, &icon_png(r, c, Shape::Squircle, 360)?, big, false)?;
        tile(&mut body, 1, "#F4F4F6");
        image(&mut body, 1, &icon_png(r, c, Shape::Squircle, 360)?, big, false)?;
        tile(&mut body, 2, "#1A1A20");
        image(&mut body, 2, &icon_png(r, c, Shape::Circle, 360)?, big, false)?;
        tile(&mut body, 3, BG_0);
        image(&mut body, 3, &r.render_square(&mono_svg(c, WHITE, 0.8), 360)?, big, false)?;
        tile(&mut body, 4, "#FFFFFF");
        image(&mut body, 4, &r.render_square(&mono_svg(c, BG_0, 0.8), 360)?, big, false)?;
        // Android 13+ themed icon: launcher draws the monochrome layer tinted.
        tile(&mut body, 5, "#2B2930");
        let themed = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512"><circle cx="256" cy="256" r="256" fill="#5C1A1B"/>{}</svg>"##,
            glyph_at_scale(c, "#FFDAD6", ADAPTIVE_SAFE_RADIUS * 512.0 / c.metrics.radius * (108.0 / 72.0), 256.0, 256.0, "t")
        );
        image(&mut body, 5, &r.render_square(&themed, 360)?, big, false)?;
        tile(&mut body, 6, "#1A1A20");
        let tiny = icon_png(r, c, Shape::Squircle, 16)?;
        image(&mut body, 6, &tiny, 128.0, true)?;
        let _ = write!(
            body,
            r#"<image x="{:.1}" y="{:.1}" width="16" height="16" href="{}"/><image x="{:.1}" y="{:.1}" width="32" height="32" href="{}"/>"#,
            cell_x(6) + 14.0,
            y + CELL - 30.0,
            png_data_uri(&tiny)?,
            cell_x(6) + CELL - 46.0,
            y + CELL - 46.0,
            png_data_uri(&icon_png(r, c, Shape::Squircle, 32)?)?
        );
    }
    let _ = write!(
        body,
        r##"<text x="{MARGIN}" y="{}" font-family="Inter" font-weight="500" font-size="19" fill="#FFFFFF" fill-opacity="0.45">16 px column: the real 16 px render enlarged 8× (nearest-neighbour), with actual-size 16 px and 32 px renders in the corners.</text>"##,
        height - 52.0
    );
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">{body}</svg>"#
    );
    save_png(&r.render(&svg, width as u32, height as u32)?, path)
}
