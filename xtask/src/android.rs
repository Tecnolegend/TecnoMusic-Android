//! `cargo xtask android [--debug] [--abi arm64-v8a,x86_64]`
//!
//! 1. Builds `libmain.so` for every ABI with `dx` (provider keys from `.env`
//!    are passed through as build-time environment, never written to disk).
//! 2. Replaces dx's Android shell with TecnoMusic's own (`apps/tecnomusic/android`):
//!    Kotlin activity + media service + island overlay, manifest, resources,
//!    Gradle module with ABI splits and release signing.
//! 3. Runs Gradle, checks 16 KB alignment and signatures, and copies per-ABI
//!    plus universal APKs to `dist/`.
//!
//! Release signing: set `TECNO_SIGNING_PROPERTIES` to a properties file outside
//! the repository (storeFile, storePassword, keyAlias, keyPassword). Without it
//! the release APKs are left unsigned and the task says so.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// 64-bit only: Dioxus 0.7 (manganis) refuses to build for 32-bit Android.
const ALL_ABIS: [&str; 2] = ["arm64-v8a", "x86_64"];

fn triple(abi: &str) -> Result<&'static str> {
    Ok(match abi {
        "arm64-v8a" => "aarch64-linux-android",
        "x86_64" => "x86_64-linux-android",
        other => bail!("unsupported ABI {other} (use {})", ALL_ABIS.join(", ")),
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()?;
    let release = !args.iter().any(|a| a == "--debug");
    let abis: Vec<String> = args
        .iter()
        .position(|a| a == "--abi")
        .and_then(|i| args.get(i + 1))
        .map_or_else(
            || ALL_ABIS.iter().map(|s| s.to_string()).collect(),
            |v| v.split(',').map(str::to_string).collect(),
        );
    let profile = if release { "release" } else { "debug" };
    let version = workspace_version(&root)?;
    let env = build_env(&root)?;

    // 1. Native libraries, one dx build per ABI, staged outside dx's project
    //    (dx regenerates the project on every run).
    let project = root
        .join("target/dx/tecnomusic")
        .join(profile)
        .join("android/app");
    let stage = root
        .join("target/tecno-android")
        .join(profile)
        .join("jniLibs");
    if stage.exists() {
        std::fs::remove_dir_all(&stage)?;
    }
    for abi in &abis {
        let target = triple(abi)?;
        println!("==> dx build {abi} ({profile})");
        // dx does not clean its generated Gradle project; a previous overlay
        // (our icons next to its own) would break its resource merge.
        let generated = project.parent().context("dx project path")?;
        if generated.exists() {
            std::fs::remove_dir_all(generated)?;
        }
        let mut dx = Command::new("dx");
        dx.args(["build", "-p", "tecnomusic", "--android", "--target", target])
            .current_dir(&root)
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        if release {
            dx.arg("--release");
        }
        run_ok(&mut dx, "dx build")?;
        let libs = project.join("app/src/main/jniLibs").join(abi);
        ensure_dir(&libs)?;
        copy_dir(&libs, &stage.join(abi))?;
    }

    // 2. TecnoMusic's shell over dx's generated project.
    let app = project.join("app");
    let main = app.join("src/main");
    let shell = root.join("apps/tecnomusic/android");
    let jni = main.join("jniLibs");
    if jni.exists() {
        std::fs::remove_dir_all(&jni)?;
    }
    copy_dir(&stage, &jni)?;

    let res = main.join("res");
    remove_matching(&res, |name| name.starts_with("ic_launcher"))?;
    copy_dir(&root.join("branding/export/android/res"), &res)?;
    copy_dir(&shell.join("res"), &res)?;
    copy_dir(&shell.join("kotlin"), &main.join("kotlin"))?;
    std::fs::copy(
        shell.join("AndroidManifest.xml"),
        main.join("AndroidManifest.xml"),
    )?;
    std::fs::copy(shell.join("tecnomusic.pro"), app.join("tecnomusic.pro"))?;
    std::fs::copy(
        shell.join("app.build.gradle.kts"),
        app.join("build.gradle.kts"),
    )?;

    // 3. Gradle.
    let (code, name) = version_code(&version)?;
    let task = if release {
        "assembleRelease"
    } else {
        "assembleDebug"
    };
    println!("==> gradle {task} (version {name}, code {code})");
    let mut gradle = Command::new(project.join("gradlew"));
    gradle
        .args([task, "--no-daemon", "-q"])
        .current_dir(&project)
        .env("TECNO_VERSION_NAME", &name)
        .env("TECNO_VERSION_CODE", code.to_string())
        .env("TECNO_ABIS", abis.join(","))
        .envs(
            env.iter()
                .filter(|(k, _)| k.starts_with("ANDROID") || k == "TECNO_SIGNING_PROPERTIES")
                .map(|(k, v)| (k.as_str(), v.as_str())),
        );
    run_ok(&mut gradle, "gradle")?;

    // 4. Checks and dist/.
    let out_dir = app.join("build/outputs/apk").join(profile);
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist)?;
    let tools = build_tools(&env)?;
    let signed = env.iter().any(|(k, _)| k == "TECNO_SIGNING_PROPERTIES") || !release;
    for abi in &abis {
        check_elf_alignment(&jni.join(abi).join("libmain.so"))?;
    }
    let mut variants: Vec<String> = abis.clone();
    variants.push("universal".into());
    for v in &variants {
        let suffix = if signed { "" } else { "-unsigned" };
        let apk = out_dir.join(format!("app-{v}-{profile}{suffix}.apk"));
        if !apk.is_file() {
            bail!("{} not produced", apk.display());
        }
        run_ok(
            Command::new(tools.join("zipalign"))
                .args(["-c", "-P", "16", "4"])
                .arg(&apk),
            "zipalign 16 KB check",
        )?;
        if signed {
            let out = Command::new(tools.join("apksigner"))
                .args(["verify", "--min-sdk-version", "30"])
                .arg(&apk)
                .output()
                .context("running apksigner")?;
            if !out.status.success() {
                bail!(
                    "apksigner verify failed for {}: {}",
                    apk.display(),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
        let tag = if release {
            String::new()
        } else {
            "-debug".into()
        };
        let dest = dist.join(format!("TecnoMusic-{version}-{v}{tag}{suffix}.apk"));
        std::fs::copy(&apk, &dest)?;
        println!(
            "{} ({:.1} MB){}",
            dest.display(),
            std::fs::metadata(&dest)?.len() as f64 / 1_048_576.0,
            if signed {
                ""
            } else {
                "  UNSIGNED: set TECNO_SIGNING_PROPERTIES"
            }
        );
    }
    Ok(())
}

/// Build environment: the process env, plus `.env` (provider keys), plus
/// Android SDK/NDK locations when they are not set already.
fn build_env(root: &Path) -> Result<Vec<(String, String)>> {
    let mut env: Vec<(String, String)> = Vec::new();
    let dotenv = root.join(".env");
    if dotenv.is_file() {
        for line in std::fs::read_to_string(&dotenv)?.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let v = v.trim().trim_matches('"').trim_matches('\'');
                env.push((k.trim().to_string(), v.to_string()));
            }
        }
    }
    let has = |env: &[(String, String)], k: &str| {
        env.iter().any(|(e, _)| e == k) || std::env::var_os(k).is_some()
    };
    if !has(&env, "ANDROID_HOME") {
        for cand in ["/opt/android-sdk", "/usr/lib/android-sdk"] {
            if Path::new(cand).is_dir() {
                env.push(("ANDROID_HOME".into(), cand.into()));
                env.push(("ANDROID_SDK_ROOT".into(), cand.into()));
                break;
            }
        }
    }
    if !has(&env, "ANDROID_NDK_HOME") {
        let sdk = lookup(&env, "ANDROID_HOME");
        if let Some(sdk) = sdk
            && let Some(ndk) = latest_dir(&Path::new(&sdk).join("ndk"))
        {
            env.push(("ANDROID_NDK_HOME".into(), ndk.display().to_string()));
            env.push(("NDK_HOME".into(), ndk.display().to_string()));
        }
    }
    // Pass through a signing config given in the process environment.
    if let Ok(p) = std::env::var("TECNO_SIGNING_PROPERTIES")
        && !env.iter().any(|(k, _)| k == "TECNO_SIGNING_PROPERTIES")
    {
        env.push(("TECNO_SIGNING_PROPERTIES".into(), p));
    }
    if let Some(p) = lookup(&env, "TECNO_SIGNING_PROPERTIES")
        && !Path::new(&p).is_file()
    {
        bail!("TECNO_SIGNING_PROPERTIES points at {p}, which does not exist");
    }
    Ok(env)
}

fn lookup(env: &[(String, String)], key: &str) -> Option<String> {
    env.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var(key).ok())
}

fn build_tools(env: &[(String, String)]) -> Result<PathBuf> {
    let sdk = lookup(env, "ANDROID_HOME").context("ANDROID_HOME not set")?;
    latest_dir(&Path::new(&sdk).join("build-tools")).context("no Android build-tools installed")
}

fn latest_dir(dir: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort_by_key(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .split('.')
            .map(|n| n.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    });
    dirs.pop()
}

fn workspace_version(root: &Path) -> Result<String> {
    let toml = std::fs::read_to_string(root.join("Cargo.toml"))?;
    toml.lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("version = \"")
                .and_then(|v| v.strip_suffix('"'))
        })
        .map(str::to_string)
        .context("workspace version not found in Cargo.toml")
}

/// 1.2.3 -> 10203 (ABI digit appended by Gradle).
fn version_code(version: &str) -> Result<(u32, String)> {
    let parts: Vec<u32> = version
        .split(['.', '-'])
        .take(3)
        .map(|p| p.parse().with_context(|| format!("bad version {version}")))
        .collect::<Result<_>>()?;
    let [major, minor, patch] = parts[..] else {
        bail!("bad version {version}")
    };
    Ok((major * 10_000 + minor * 100 + patch, version.to_string()))
}

/// Every PT_LOAD segment of a 64-bit library must be 16 KB aligned for
/// Android 15+ devices with 16 KB pages (32-bit ARM is exempt).
fn check_elf_alignment(lib: &Path) -> Result<()> {
    let data = std::fs::read(lib).with_context(|| format!("reading {}", lib.display()))?;
    if data.len() < 64 || &data[..4] != b"\x7fELF" {
        bail!("{} is not an ELF file", lib.display());
    }
    let is64 = data[4] == 2;
    let u16_at = |o: usize| u16::from_le_bytes([data[o], data[o + 1]]) as usize;
    let u32_at =
        |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap_or_default()) as u64;
    let u64_at = |o: usize| u64::from_le_bytes(data[o..o + 8].try_into().unwrap_or_default());
    let (phoff, phentsize, phnum) = if is64 {
        (u64_at(0x20) as usize, u16_at(0x36), u16_at(0x38))
    } else {
        (u32_at(0x1C) as usize, u16_at(0x2A), u16_at(0x2C))
    };
    let mut min_align = u64::MAX;
    for i in 0..phnum {
        let ph = phoff + i * phentsize;
        if u32_at(ph) != 1 {
            continue; // not PT_LOAD
        }
        let align = if is64 {
            u64_at(ph + 0x30)
        } else {
            u32_at(ph + 0x1C)
        };
        min_align = min_align.min(align);
    }
    if is64 && min_align < 16_384 {
        bail!(
            "{}: LOAD segments aligned to {min_align}, need 16384",
            lib.display()
        );
    }
    println!(
        "    {} LOAD align {} ({:.1} MB)",
        lib.parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("?"),
        min_align,
        data.len() as f64 / 1_048_576.0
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

fn remove_matching(dir: &Path, pred: impl Fn(&str) -> bool) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let sub = entry?.path();
        if !sub.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(&sub)? {
            let file = file?.path();
            if file.file_name().and_then(|n| n.to_str()).is_some_and(&pred) {
                std::fs::remove_file(&file)?;
            }
        }
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from).with_context(|| format!("{}", from.display()))? {
        let path = entry?.path();
        let dest = to.join(path.file_name().unwrap_or_default());
        if path.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            std::fs::copy(&path, &dest)?;
        }
    }
    Ok(())
}
