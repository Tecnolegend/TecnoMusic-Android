//! TecnoMusic build tooling.
//!
//! `cargo xtask brand` regenerates every logo, icon and banner in `branding/` and
//! `docs/design/logo-options.png` from the hand-written SVG sources in
//! `branding/src/`. Nothing in `branding/export/` is edited by hand.

mod android;
mod brand;
mod raster;

use anyhow::{Result, bail};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("brand") => brand::run(),
        Some("preview") => brand::preview(&args[1..]),
        Some("design") => design_sync(),
        Some("android") => android::run(&args[1..]),
        Some("help") | None => {
            println!(
                "usage: cargo xtask <command>\n\ncommands:\n  brand   regenerate all brand assets from branding/src/*.svg\n  design  copy theme.css + fonts next to docs/design/preview/index.html\n  android build the APK with dx + TecnoMusic resources into dist/ [--target T] [--debug]"
            );
            Ok(())
        }
        Some(other) => bail!("unknown command `{other}` (try `cargo xtask help`)"),
    }
}

/// Copies the shared tokens and fonts beside the HTML design preview so it
/// renders standalone (the copies are git-ignored; theme.css stays the source).
fn design_sync() -> Result<()> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let from = root.join("crates/tecno-ui/assets");
    let to = root.join("docs/design/preview/assets");
    std::fs::create_dir_all(&to)?;
    for entry in std::fs::read_dir(&from)? {
        let path = entry?.path();
        if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("css" | "woff2" | "svg")
        ) {
            std::fs::copy(&path, to.join(path.file_name().unwrap_or_default()))?;
        }
    }
    println!("design preview assets synced to {}", to.display());
    Ok(())
}
