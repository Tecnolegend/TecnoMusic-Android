//! `tecno-cli`: drives the engine without a UI.
//!
//! ```text
//! tecno-cli play <file|url>...       play through the default device (gapless)
//! tecno-cli scan <folder>            index a folder into a temporary library
//! tecno-cli search <provider> <q>    query jamendo | audius | archive
//! tecno-cli trending <provider>
//! tecno-cli offline-check            prove Offline mode refuses requests
//! ```

use std::time::Duration;

use anyhow::{Context, bail};
use tecno_core::providers::{self, Keys};
use tecno_core::{Command, Core, Paths, PlayState, Provider, Track};

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let keys = Keys {
        jamendo_client_id: std::env::var("TECNO_JAMENDO_CLIENT_ID").ok(),
        audius_api_key: std::env::var("TECNO_AUDIUS_API_KEY").ok(),
    };
    match args.first().map(String::as_str) {
        Some("play") => play(&args[1..]),
        Some("scan") => {
            let dir = std::env::temp_dir().join("tecno-cli");
            let core = Core::open(paths(&dir, args.get(1).context("folder?")?))?;
            let r = core.scan();
            println!(
                "{} files, {} indexed, {} unreadable",
                r.seen, r.added_or_updated, r.failed
            );
            for t in core.lib.tracks(None, Default::default()).iter().take(20) {
                println!(
                    "{:>6}  {} — {} ({})",
                    t.duration_label(),
                    t.title,
                    t.artist,
                    t.album
                );
            }
            Ok(())
        }
        Some(cmd @ ("search" | "trending")) => {
            let p = Provider::parse(args.get(1).context("provider?")?)
                .context("jamendo | audius | archive")?;
            let res = if cmd == "search" {
                providers::search(p, &keys, args.get(2).context("query?")?, 10)
            } else {
                providers::trending(p, &keys, 10)
            }?;
            for t in &res {
                println!(
                    "{:>6}  {} — {}  [{}] download={}",
                    t.duration_label(),
                    t.title,
                    t.artist,
                    t.licence.as_deref().unwrap_or("-"),
                    t.download_allowed
                );
            }
            println!("{} results", res.len());
            Ok(())
        }
        Some("offline-check") => {
            tecno_core::net::Net::set_offline(true);
            for p in Provider::ALL {
                match providers::trending(p, &keys, 1) {
                    Err(tecno_core::net::NetError::Offline) => {
                        println!("{}: refused (offline)", p.label())
                    }
                    other => bail!("{} made a request while offline: {other:?}", p.label()),
                }
            }
            Ok(())
        }
        _ => {
            eprintln!("usage: tecno-cli play|scan|search|trending|offline-check …");
            Ok(())
        }
    }
}

fn paths(dir: &std::path::Path, music: &str) -> Paths {
    Paths {
        data: dir.join("data"),
        cache: dir.join("cache"),
        downloads: dir.join("downloads"),
        music: vec![music.into()],
    }
}

fn play(items: &[String]) -> anyhow::Result<()> {
    let dir = std::env::temp_dir().join("tecno-cli-play");
    let core = Core::open(paths(&dir, "."))?;
    let tracks: Vec<Track> = items
        .iter()
        .enumerate()
        .map(|(i, loc)| {
            let path = std::path::Path::new(loc);
            if loc.starts_with("http") {
                let mut t = Track::new(format!("url:{i}"), loc.clone(), loc.clone());
                t.source = tecno_core::Source::Online;
                t
            } else {
                tecno_core::scanner::read_track(path, &dir, tecno_core::Source::Local)
                    .unwrap_or_else(|| Track::new(format!("f:{i}"), loc.clone(), loc.clone()))
            }
        })
        .collect();
    core.player.send(Command::PlayQueue {
        tracks,
        start: 0,
        position_ms: 0,
        play: true,
    });
    let mut last = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let st = core.player.status();
        let line = format!(
            "{:?} {} {}/{} [{}]",
            st.state,
            st.track.as_ref().map(|t| t.title.as_str()).unwrap_or("-"),
            tecno_core::model::fmt_ms(st.position_ms),
            tecno_core::model::fmt_ms(st.duration_ms),
            st.output
        );
        if line != last {
            println!("{line}");
            last = line;
        }
        if let Some(e) = &st.error {
            eprintln!("{e}");
        }
        if st.state == PlayState::Paused
            && st.queue_pos == Some(st.queue_len.saturating_sub(1))
            && st.position_ms == 0
        {
            return Ok(());
        }
        if st.state == PlayState::Stopped {
            return Ok(());
        }
    }
}
