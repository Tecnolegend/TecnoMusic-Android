//! SVG rasterisation and image helpers built on resvg.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use base64::Engine as _;
use image::{ImageFormat, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, FontdbResolver, ImageHrefResolver, Resolvers};

/// Renders SVG strings with the bundled Inter fonts available for `<text>`.
pub struct Renderer {
    fonts: FontdbResolver,
    options: usvg::Options,
}

impl Renderer {
    pub fn new(font_dir: &Path) -> Self {
        let dir: PathBuf = font_dir.to_path_buf();
        let fonts = FontdbResolver::new(move || {
            let mut db = usvg::fontdb::Database::new();
            db.load_fonts_dir(&dir);
            db
        });
        let options = usvg::Options {
            font_family: "Inter".into(),
            ..usvg::Options::default()
        };
        Self { fonts, options }
    }

    fn resolvers(&self) -> Resolvers<'_> {
        Resolvers {
            image_href: ImageHrefResolver::default(),
            font: &self.fonts,
        }
    }

    pub fn parse(&self, svg: &str) -> Result<usvg::Tree> {
        usvg::Tree::from_str(svg, &self.options, &self.resolvers()).context("parsing SVG")
    }

    /// Renders `svg` stretched to exactly `w`×`h` pixels (straight alpha).
    pub fn render(&self, svg: &str, w: u32, h: u32) -> Result<RgbaImage> {
        let tree = self.parse(svg)?;
        let mut pixmap = Pixmap::new(w, h).context("zero-sized pixmap")?;
        let size = tree.size();
        let t = Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
        resvg::render(&tree, t, &mut pixmap.as_mut());
        let mut img = RgbaImage::new(w, h);
        for (dst, src) in img.pixels_mut().zip(pixmap.pixels()) {
            let c = src.demultiply();
            *dst = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
        }
        Ok(img)
    }

    pub fn render_square(&self, svg: &str, px: u32) -> Result<RgbaImage> {
        self.render(svg, px, px)
    }

    /// Converts text to outlines, so the written SVG needs no font installed.
    pub fn outline(&self, svg: &str) -> Result<String> {
        let tree = self.parse(svg)?;
        let opt = usvg::WriteOptions {
            preserve_text: false,
            coordinates_precision: 2,
            transforms_precision: 4,
            ..usvg::WriteOptions::default()
        };
        Ok(tree.to_string(&opt))
    }
}

pub fn save_png(img: &RgbaImage, path: &Path) -> Result<()> {
    ensure_parent(path)?;
    img.save_with_format(path, ImageFormat::Png)
        .with_context(|| format!("writing {}", path.display()))
}

/// Saves a 24-bit BMP (what NSIS and Inno Setup expect), flattening alpha.
pub fn save_bmp24(img: &RgbaImage, path: &Path) -> Result<()> {
    ensure_parent(path)?;
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    rgb.save_with_format(path, ImageFormat::Bmp)
        .with_context(|| format!("writing {}", path.display()))
}

pub fn png_bytes(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)?;
    Ok(buf.into_inner())
}

pub fn png_data_uri(img: &RgbaImage) -> Result<String> {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes(img)?);
    Ok(format!("data:image/png;base64,{b64}"))
}

/// Writes a multi-resolution `.ico` (PNG-compressed entries, Vista+).
pub fn save_ico(images: &[RgbaImage], path: &Path) -> Result<()> {
    ensure_parent(path)?;
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for img in images {
        let icon = ico::IconImage::from_rgba_data(img.width(), img.height(), img.as_raw().clone());
        dir.add_entry(ico::IconDirEntry::encode(&icon)?);
    }
    let file =
        std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    dir.write(file)?;
    Ok(())
}

pub fn write_text(path: &Path, text: &str) -> Result<()> {
    ensure_parent(path)?;
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

pub fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Bounding box of visible pixels, and the farthest visible pixel's distance
/// from the box centre, measured on a 512×512 render of a glyph.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub radius: f32,
}

impl Metrics {
    pub fn of(img: &RgbaImage) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
        for (x, y, p) in img.enumerate_pixels() {
            if p[3] > 16 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
        let mut radius: f32 = 0.0;
        for (x, y, p) in img.enumerate_pixels() {
            if p[3] > 16 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                radius = radius.max((dx * dx + dy * dy).sqrt());
            }
        }
        Self {
            x0: x0 as f32,
            y0: y0 as f32,
            x1: x1 as f32,
            y1: y1 as f32,
            radius,
        }
    }

    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    pub fn cx(&self) -> f32 {
        (self.x0 + self.x1) / 2.0
    }

    pub fn cy(&self) -> f32 {
        (self.y0 + self.y1) / 2.0
    }
}
