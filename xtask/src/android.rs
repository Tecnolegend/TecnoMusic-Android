//! `cargo xtask android [--target <triple>] [--debug]`
//!
//! Builds the app with `dx`, then overlays TecnoMusic's own Android resources
//! (generated launcher icons, splash, name, dark theme) onto the Gradle project
//! dx generates, re-runs Gradle and copies the APK to `dist/`.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

pub fn run(args: &[String]) -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()?;
    let release = !args.iter().any(|a| a == "--debug");
    let target = args
        .iter()
        .position(|a| a == "--target")
        .and_then(|i| args.get(i + 1))
        .map_or("aarch64-linux-android", String::as_str);
    let abi = match target {
        "aarch64-linux-android" => "arm64-v8a",
        "armv7-linux-androideabi" => "armeabi-v7a",
        "x86_64-linux-android" => "x86_64",
        other => bail!("unsupported Android target {other}"),
    };

    let mut dx = Command::new("dx");
    dx.args(["build", "-p", "tecnomusic", "--android", "--target", target])
        .current_dir(&root);
    if release {
        dx.arg("--release");
    }
    run_ok(&mut dx, "dx build")?;

    let profile = if release { "release" } else { "debug" };
    let project = root
        .join("target/dx/tecnomusic")
        .join(profile)
        .join("android/app");
    let res = project.join("app/src/main/res");
    ensure_dir(&res)?;

    // Drop dx's placeholder launcher icons; ours use the same resource names.
    for entry in std::fs::read_dir(&res)? {
        let dir = entry?.path();
        for file in std::fs::read_dir(&dir)? {
            let file = file?.path();
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.starts_with("ic_launcher") {
                std::fs::remove_file(&file)?;
            }
        }
    }
    copy_dir(&root.join("branding/export/android/res"), &res)?;
    copy_dir(&root.join("apps/tecnomusic/android/res"), &res)?;

    // dx assembles a debug-signed APK unless a signing config exists (M6 adds one).
    let mut gradle = Command::new(project.join("gradlew"));
    gradle.arg("assembleDebug").current_dir(&project);
    run_ok(&mut gradle, "gradle assembleDebug")?;

    let apk = project.join("app/build/outputs/apk/debug/app-debug.apk");
    let out = root
        .join("dist")
        .join(format!("tecnomusic-{abi}-{profile}.apk"));
    std::fs::create_dir_all(root.join("dist"))?;
    std::fs::copy(&apk, &out).with_context(|| format!("copying {}", apk.display()))?;
    println!(
        "{} ({:.1} MB)",
        out.display(),
        std::fs::metadata(&out)?.len() as f64 / 1_048_576.0
    );
    Ok(())
}

fn run_ok(cmd: &mut Command, what: &str) -> Result<()> {
    let status = cmd.status().with_context(|| format!("starting {what}"))?;
    if !status.success() {
        bail!("{what} failed ({status})");
    }
    Ok(())
}

fn ensure_dir(p: &Path) -> Result<()> {
    if !p.is_dir() {
        bail!(
            "{} not found: did dx generate the Android project?",
            p.display()
        );
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    for entry in std::fs::read_dir(from).with_context(|| format!("{}", from.display()))? {
        let path = entry?.path();
        let dest = to.join(path.file_name().unwrap_or_default());
        if path.is_dir() {
            std::fs::create_dir_all(&dest)?;
            copy_dir(&path, &dest)?;
        } else {
            std::fs::copy(&path, &dest)?;
        }
    }
    Ok(())
}
