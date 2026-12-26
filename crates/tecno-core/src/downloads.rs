//! Downloads: saves provider-permitted tracks to app storage and indexes them
//! as `Source::Downloaded`. Refuses any track whose provider does not allow it.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::library::Library;
use crate::model::{Source, Track, fnv1a};
use crate::net::{Net, NetError, STALL};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum JobState {
    Queued,
    Running { done: u64, total: Option<u64> },
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub track: Track,
    pub state: JobState,
}

impl Job {
    pub fn progress(&self) -> f32 {
        match &self.state {
            JobState::Running {
                done,
                total: Some(t),
            } if *t > 0 => *done as f32 / *t as f32,
            _ => 0.0,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("this track's provider does not allow downloads")]
    NotAllowed,
    #[error("already downloaded")]
    Exists,
    #[error("offline mode is on")]
    Offline,
}

#[derive(Clone)]
pub struct Downloads {
    jobs: Arc<Mutex<VecDeque<Job>>>,
    tx: Sender<Track>,
    /// Bumped when a download finishes (UI refresh).
    pub finished: Arc<std::sync::atomic::AtomicU64>,
}

impl Downloads {
    pub fn start(lib: Arc<Library>, dir: PathBuf, art_dir: PathBuf) -> Downloads {
        let (tx, rx) = crossbeam_channel::unbounded();
        let jobs = Arc::new(Mutex::new(VecDeque::new()));
        let finished = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (j2, f2) = (Arc::clone(&jobs), Arc::clone(&finished));
        std::thread::Builder::new()
            .name("tm-downloads".into())
            .spawn(move || worker(rx, j2, f2, lib, dir, art_dir))
            .expect("spawn download worker");
        Downloads { jobs, tx, finished }
    }

    pub fn enqueue(&self, lib: &Library, t: &Track) -> Result<(), DownloadError> {
        if !t.download_allowed || t.download_url.is_none() {
            return Err(DownloadError::NotAllowed);
        }
        if Net::is_offline() {
            return Err(DownloadError::Offline);
        }
        if lib
            .get(&t.id)
            .map(|x| x.source == Source::Downloaded)
            .unwrap_or(false)
            || self
                .jobs
                .lock()
                .iter()
                .any(|j| j.track.id == t.id && !matches!(j.state, JobState::Failed(_)))
        {
            return Err(DownloadError::Exists);
        }
        {
            let mut jobs = self.jobs.lock();
            // Trying again replaces the failed attempt.
            jobs.retain(|j| j.track.id != t.id);
            jobs.push_back(Job {
                track: t.clone(),
                state: JobState::Queued,
            });
        }
        let _ = self.tx.send(t.clone());
        Ok(())
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.jobs.lock().iter().cloned().collect()
    }

    pub fn dismiss_failed(&self) {
        self.jobs
            .lock()
            .retain(|j| !matches!(j.state, JobState::Failed(_)));
    }
}

/// Deletes a downloaded track's file and index entry.
pub fn delete(lib: &Library, t: &Track) -> std::io::Result<()> {
    if t.source == Source::Downloaded {
        let _ = std::fs::remove_file(&t.location);
        let _ = lib.remove(&t.id);
    }
    Ok(())
}

fn set_state(jobs: &Mutex<VecDeque<Job>>, id: &str, state: JobState) {
    if let Some(j) = jobs.lock().iter_mut().find(|j| j.track.id == id) {
        j.state = state;
    }
}

fn worker(
    rx: Receiver<Track>,
    jobs: Arc<Mutex<VecDeque<Job>>>,
    finished: Arc<std::sync::atomic::AtomicU64>,
    lib: Arc<Library>,
    dir: PathBuf,
    art_dir: PathBuf,
) {
    while let Ok(t) = rx.recv() {
        set_state(
            &jobs,
            &t.id,
            JobState::Running {
                done: 0,
                total: None,
            },
        );
        match fetch(&t, &dir, &art_dir, |done, total| {
            set_state(&jobs, &t.id, JobState::Running { done, total })
        }) {
            Ok(saved) => {
                let size = std::fs::metadata(&saved.location)
                    .map(|m| m.len() as i64)
                    .unwrap_or(0);
                let _ = lib.upsert(&saved, 0, size);
                jobs.lock().retain(|j| j.track.id != t.id);
                finished.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Err(e) => set_state(&jobs, &t.id, JobState::Failed(e.to_string())),
        }
    }
}

fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    cleaned.trim().chars().take(80).collect()
}

/// Copies `url` to `tmp`, resuming a dropped connection. Returns the first bytes.
fn save(
    url: &str,
    tmp: &Path,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> anyhow::Result<Vec<u8>> {
    let (mut chunks, total) = Net::get_chunks(url, 0)?;
    let mut out = std::fs::File::create(tmp)?;
    let mut done = 0u64;
    let mut head = Vec::new();
    let mut tries = 0u64;
    loop {
        if Net::is_offline() {
            return Err(NetError::Offline.into());
        }
        let why = match chunks.recv_timeout(STALL) {
            Ok(Ok(b)) if b.is_empty() => match total {
                Some(t) if done < t => "the connection was lost".to_string(),
                _ => break,
            },
            Ok(Ok(b)) => {
                if head.len() < 16 {
                    head.extend_from_slice(&b[..b.len().min(16)]);
                }
                out.write_all(&b)?;
                done += b.len() as u64;
                tries = 0;
                progress(done, total);
                continue;
            }
            Ok(Err(e)) => e.to_string(),
            Err(_) => "the connection was lost".into(),
        };
        loop {
            tries += 1;
            if tries > 5 || Net::is_offline() {
                anyhow::bail!("{why}");
            }
            std::thread::sleep(std::time::Duration::from_millis(500 * tries));
            if let Ok((c, _)) = Net::get_chunks(url, done) {
                chunks = c;
                break;
            }
        }
    }
    anyhow::ensure!(done > 0, "the server sent an empty file");
    out.sync_all()?;
    Ok(head)
}

fn fetch(
    t: &Track,
    dir: &Path,
    art_dir: &Path,
    mut progress: impl FnMut(u64, Option<u64>),
) -> anyhow::Result<Track> {
    let url = t.download_url.as_deref().ok_or(DownloadError::NotAllowed)?;
    let provider = t.provider.map(|p| p.as_str()).unwrap_or("other");
    let folder = dir.join(provider);
    std::fs::create_dir_all(&folder)?;
    let tmp = folder.join(format!(".{:016x}.part", fnv1a(t.id.as_bytes())));
    let head = match save(url, &tmp, &mut progress) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    let ext = sniff_ext(&head);
    let file = folder.join(format!(
        "{} - {} [{:08x}].{ext}",
        safe_name(&t.artist),
        safe_name(&t.title),
        fnv1a(t.id.as_bytes()) as u32
    ));
    std::fs::rename(&tmp, &file)?;
    let mut saved = t.clone();
    saved.source = Source::Downloaded;
    saved.location = file.to_string_lossy().to_string();
    // Keep artwork offline too.
    if let Some(art) = t.artwork.as_deref().filter(|a| a.starts_with("http")) {
        let path = art_dir.join(format!("{:016x}.jpg", fnv1a(art.as_bytes())));
        if path.exists()
            || Net::get_bytes(art, 8 << 20)
                .map(|b| crate::scanner::save_artwork(&b, &path))
                .unwrap_or(false)
        {
            saved.artwork = Some(path.to_string_lossy().to_string());
        } else {
            saved.artwork = None;
        }
    }
    Ok(saved)
}

fn sniff_ext(head: &[u8]) -> &'static str {
    if head.starts_with(b"fLaC") {
        "flac"
    } else if head.starts_with(b"OggS") {
        "ogg"
    } else if head.starts_with(b"RIFF") {
        "wav"
    } else if head.len() > 8 && &head[4..8] == b"ftyp" {
        "m4a"
    } else {
        "mp3"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_tracks_without_permission() {
        let lib = Arc::new(Library::open_in_memory().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let d = Downloads::start(
            Arc::clone(&lib),
            dir.path().join("dl"),
            dir.path().join("art"),
        );
        let mut t = Track::new("jamendo:1", "x", "https://example.invalid/stream");
        t.download_allowed = false;
        t.download_url = Some("https://example.invalid/dl".into());
        assert!(matches!(
            d.enqueue(&lib, &t),
            Err(DownloadError::NotAllowed)
        ));
        assert!(d.jobs().is_empty());
    }

    #[test]
    fn a_dropped_download_resumes_and_leaves_no_partial_file() {
        let body: Vec<u8> = (0..400_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (url, hits) = crate::testutil::flaky_server(body.clone());
        let dir = tempfile::tempdir().unwrap();
        let mut t = Track::new("jamendo:9", "Song", url.clone());
        t.download_allowed = true;
        t.download_url = Some(url);
        let saved = fetch(&t, dir.path(), dir.path(), |_, _| {}).unwrap();
        assert!(std::fs::read(&saved.location).unwrap() == body);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
        // A server that is not there: an error, and nothing left behind.
        t.id = "jamendo:10".into();
        t.download_url = Some("http://127.0.0.1:9/x".into());
        assert!(fetch(&t, dir.path(), dir.path(), |_, _| {}).is_err());
        assert_eq!(
            std::fs::read_dir(dir.path().join("other")).unwrap().count(),
            1
        );
    }

    #[test]
    fn sniffs_formats_and_sanitises_names() {
        assert_eq!(sniff_ext(b"fLaC\0\0\0\0"), "flac");
        assert_eq!(sniff_ext(b"ID3\x04"), "mp3");
        assert_eq!(sniff_ext(b"\0\0\0\x20ftypM4A "), "m4a");
        assert_eq!(safe_name("a/b:c?"), "a_b_c_");
    }
}
