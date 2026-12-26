//! TecnoMusic build tooling.
//!
//! `cargo xtask brand` regenerates every logo, icon and banner in `branding/` and
//! `branding/alternatives/options.png` from the hand-written SVG sources in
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
        Some("android") => android::run(&args[1..]),
        Some("help") | None => {
            println!(
                "usage: cargo xtask <command>\n\ncommands:\n  brand   regenerate all brand assets from branding/src/*.svg\n  android build signed per-ABI + universal APKs into dist/ [--abi a,b] [--debug]"
            );
            Ok(())
        }
        Some(other) => bail!("unknown command `{other}` (try `cargo xtask help`)"),
    }
}
