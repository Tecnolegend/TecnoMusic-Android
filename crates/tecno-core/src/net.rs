//! The only door to the network. Every HTTP request in TecnoMusic goes through
//! [`Net`], which refuses everything while Offline mode is on, so "Offline
//! makes zero network requests" holds by construction.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use symphonia::core::io::MediaSource;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("offline mode is on")]
    Offline,
    #[error("network error: {0}")]
    Http(String),
    #[error("unexpected response: {0}")]
    Decode(String),
}

pub type NetResult<T> = Result<T, NetError>;

static OFFLINE: AtomicBool = AtomicBool::new(false);
static AGENT: OnceLock<ureq::Agent> = OnceLock::new();

const USER_AGENT: &str = concat!(
    "TecnoMusic/",
    env!("CARGO_PKG_VERSION"),
    " ( music player app )"
);

/// Global network gate.
pub struct Net;

impl Net {
    pub fn set_offline(offline: bool) {
        OFFLINE.store(offline, Ordering::SeqCst);
    }

    pub fn is_offline() -> bool {
        OFFLINE.load(Ordering::SeqCst)
    }

    fn agent() -> NetResult<&'static ureq::Agent> {
        if Net::is_offline() {
            return Err(NetError::Offline);
        }
        Ok(AGENT.get_or_init(|| {
            // ring provider: cross-compiles to Android without cmake/NASM. Its
            // deprecation only concerns post-quantum key exchange.
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
            let config = ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_recv_response(Some(Duration::from_secs(20)))
                .user_agent(USER_AGENT)
                .build();
            ureq::Agent::new_with_config(config)
        }))
    }

    /// GET and parse JSON.
    pub fn get_json(url: &str) -> NetResult<serde_json::Value> {
        let agent = Net::agent()?;
        let mut resp = agent
            .get(url)
            .call()
            .map_err(|e| NetError::Http(e.to_string()))?;
        resp.body_mut()
            .with_config()
            .limit(16 * 1024 * 1024)
            .read_json::<serde_json::Value>()
            .map_err(|e| NetError::Decode(e.to_string()))
    }

    /// GET returning a streaming reader and the content length if known.
    pub fn get_reader(url: &str) -> NetResult<(Box<dyn Read + Send>, Option<u64>)> {
        Self::get_reader_from(url, 0)
    }

    fn get_reader_from(url: &str, offset: u64) -> NetResult<(Box<dyn Read + Send>, Option<u64>)> {
        let agent = Net::agent()?;
        let mut req = agent.get(url);
        if offset > 0 {
            req = req.header("Range", &format!("bytes={offset}-"));
        }
        let resp = req.call().map_err(|e| NetError::Http(e.to_string()))?;
        // A server that ignores Range would start over from the first byte.
        if offset > 0 && resp.status().as_u16() != 206 {
            return Err(NetError::Http("the server can't resume".into()));
        }
        let len = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let reader = resp.into_body().into_with_config().limit(u64::MAX).reader();
        Ok((Box::new(reader), len))
    }

    /// Reads `url` from `offset` on a helper thread, so the caller can give up
    /// on a connection that has gone quiet. An empty chunk marks the end.
    #[allow(clippy::type_complexity)]
    pub(crate) fn get_chunks(
        url: &str,
        offset: u64,
    ) -> NetResult<(
        crossbeam_channel::Receiver<io::Result<Vec<u8>>>,
        Option<u64>,
    )> {
        let (mut r, len) = Self::get_reader_from(url, offset)?;
        let (tx, rx) = crossbeam_channel::bounded(4);
        std::thread::Builder::new()
            .name("tm-fetch".into())
            .spawn(move || {
                loop {
                    let mut buf = vec![0u8; 128 * 1024];
                    let got = r.read(&mut buf).map(|n| {
                        buf.truncate(n);
                        buf
                    });
                    let last = got.as_ref().map_or(true, |b| b.is_empty());
                    if tx.send(got).is_err() || last {
                        return;
                    }
                }
            })
            .map_err(|e| NetError::Http(e.to_string()))?;
        Ok((rx, len))
    }

    /// Download to bytes (artwork, small files).
    pub fn get_bytes(url: &str, limit: u64) -> NetResult<Vec<u8>> {
        let (mut r, _) = Net::get_reader(url)?;
        let mut out = Vec::new();
        r.by_ref()
            .take(limit)
            .read_to_end(&mut out)
            .map_err(|e| NetError::Http(e.to_string()))?;
        Ok(out)
    }
}

/// Percent-encodes a query value.
pub fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Without a single byte for this long, a connection counts as lost.
pub(crate) const STALL: Duration = Duration::from_secs(30);
/// Never trust a server's length with more memory than this up front.
const MAX_RESERVE: u64 = 32 << 20;
/// Bytes that must be ready before decoding, so reads don't block.
const HTTP_READY: u64 = 48 * 1024;
const LIVE_READY: usize = 16 * 1024;

/// True while a stream has too little data to decode without waiting.
pub type Starving = Box<dyn Fn() -> bool + Send>;

/// Progressive HTTP source for streaming playback: a background thread fills an
/// in-memory buffer while the decoder reads; reads past the downloaded range
/// block until the bytes arrive. Seekable once the length is known. Opening a
/// URL that is still being played (a seek) shares its buffer.
pub struct HttpSource {
    stream: Arc<Stream>,
    _owner: Arc<Owner>,
    pos: Arc<AtomicU64>,
}

struct Stream {
    fill: Mutex<Fill>,
    cv: Condvar,
}

/// Stops the download when the last reader is gone.
struct Owner(Arc<Stream>);

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.lock().cancelled = true;
        self.0.cv.notify_all();
    }
}

struct Fill {
    data: Vec<u8>,
    len: Option<u64>,
    done: bool,
    error: Option<String>,
    cancelled: bool,
    last_data: Instant,
}

impl Fill {
    fn fail(&mut self, e: impl Into<String>) {
        self.error = Some(e.into());
        self.done = true;
    }

    fn check_stall(&mut self) {
        if !self.done && self.last_data.elapsed() > STALL {
            self.fail("the connection was lost");
        }
    }
}

impl Stream {
    fn lock(&self) -> std::sync::MutexGuard<'_, Fill> {
        self.fill.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Streams with a reader, by URL.
static STREAMS: Mutex<Vec<(String, Weak<Owner>)>> = Mutex::new(Vec::new());

impl HttpSource {
    pub fn open(url: &str) -> NetResult<Self> {
        if let Some(owner) = Self::shared(url) {
            return Ok(Self::reader(owner));
        }
        let (reader, len) = Net::get_reader(url)?;
        let stream = Arc::new(Stream {
            fill: Mutex::new(Fill {
                data: Vec::with_capacity(len.unwrap_or(4 << 20).min(MAX_RESERVE) as usize),
                len,
                done: false,
                error: None,
                cancelled: false,
                last_data: Instant::now(),
            }),
            cv: Condvar::new(),
        });
        let (bg, from) = (Arc::clone(&stream), url.to_string());
        std::thread::Builder::new()
            .name("tm-stream".into())
            .spawn(move || Self::download(&bg, &from, reader))
            .map_err(|e| NetError::Http(e.to_string()))?;
        let owner = Arc::new(Owner(stream));
        STREAMS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((url.to_string(), Arc::downgrade(&owner)));
        Ok(Self::reader(owner))
    }

    fn reader(owner: Arc<Owner>) -> Self {
        HttpSource {
            stream: Arc::clone(&owner.0),
            _owner: owner,
            pos: Arc::default(),
        }
    }

    fn shared(url: &str) -> Option<Arc<Owner>> {
        let mut open = STREAMS.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|(_, o)| o.strong_count() > 0);
        let owner = open.iter().find(|(u, _)| u == url)?.1.upgrade()?;
        let healthy = owner.0.lock().error.is_none();
        healthy.then_some(owner)
    }

    /// Fills the buffer, picking up where it stopped when the connection drops.
    fn download(stream: &Stream, url: &str, reader: Box<dyn Read + Send>) {
        let mut reader = Some(reader);
        let mut chunk = vec![0u8; 64 * 1024];
        let mut tries = 0u32;
        let mut why = String::new();
        loop {
            let have = {
                let f = stream.lock();
                if f.cancelled || f.done {
                    return;
                }
                f.data.len() as u64
            };
            let Some(r) = reader.as_mut() else {
                if tries >= 6 {
                    stream.lock().fail(why);
                    stream.cv.notify_all();
                    return;
                }
                tries += 1;
                std::thread::sleep(Duration::from_millis(400 * tries as u64));
                match Net::get_reader_from(url, have) {
                    Ok((r, _)) => reader = Some(r),
                    Err(e) => why = e.to_string(),
                }
                continue;
            };
            match r.read(&mut chunk) {
                Ok(0) => {
                    let mut f = stream.lock();
                    if have > 0 && f.len.is_some_and(|l| have < l) {
                        why = "the connection was lost".into();
                        reader = None;
                        continue;
                    }
                    f.done = true;
                    f.len = Some(have);
                    stream.cv.notify_all();
                    return;
                }
                Ok(n) => {
                    tries = 0;
                    let mut f = stream.lock();
                    f.data.extend_from_slice(&chunk[..n]);
                    f.last_data = Instant::now();
                    stream.cv.notify_all();
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    why = e.to_string();
                    reader = None;
                }
            }
        }
    }

    pub fn starving(&self) -> Starving {
        let (stream, pos) = (Arc::clone(&self.stream), Arc::clone(&self.pos));
        Box::new(move || {
            let mut f = stream.lock();
            f.check_stall();
            !f.done && (f.data.len() as u64) < pos.load(Ordering::Relaxed) + HTTP_READY
        })
    }
}

/// Endless stream (radio): not seekable, read through a small bounded buffer
/// so memory stays flat however long it plays.
pub struct LiveSource {
    shared: Arc<(Mutex<Live>, Condvar)>,
}

#[derive(Default)]
struct Live {
    buf: std::collections::VecDeque<u8>,
    done: bool,
    error: Option<String>,
    cancelled: bool,
    last_data: Option<Instant>,
}

impl Live {
    fn check_stall(&mut self) {
        let last = *self.last_data.get_or_insert_with(Instant::now);
        if !self.done && last.elapsed() > STALL {
            self.error = Some("the station stopped sending".into());
            self.done = true;
        }
    }
}

const LIVE_CAP: usize = 256 * 1024;

impl LiveSource {
    pub fn open(url: &str) -> NetResult<Self> {
        let (mut reader, _) = Net::get_reader(url)?;
        let shared = Arc::new((Mutex::new(Live::default()), Condvar::new()));
        let bg = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("tm-live".into())
            .spawn(move || {
                let mut chunk = vec![0u8; 16 * 1024];
                loop {
                    let n = match reader.read(&mut chunk) {
                        Ok(0) => 0,
                        Ok(n) => n,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            let mut l = bg.0.lock().unwrap_or_else(|e| e.into_inner());
                            l.error = Some(e.to_string());
                            l.done = true;
                            bg.1.notify_all();
                            return;
                        }
                    };
                    let mut l = bg.0.lock().unwrap_or_else(|e| e.into_inner());
                    if n == 0 || l.cancelled || Net::is_offline() {
                        l.done = true;
                        bg.1.notify_all();
                        return;
                    }
                    // Backpressure: wait for the decoder to catch up.
                    while l.buf.len() > LIVE_CAP && !l.cancelled {
                        l =
                            bg.1.wait_timeout(l, Duration::from_millis(200))
                                .map(|(g, _)| g)
                                .unwrap_or_else(|e| e.into_inner().0);
                    }
                    l.buf.extend(&chunk[..n]);
                    l.last_data = Some(Instant::now());
                    bg.1.notify_all();
                }
            })
            .map_err(|e| NetError::Http(e.to_string()))?;
        Ok(LiveSource { shared })
    }

    pub fn starving(&self) -> Starving {
        let shared = Arc::clone(&self.shared);
        Box::new(move || {
            let mut l = shared.0.lock().unwrap_or_else(|e| e.into_inner());
            if l.buf.len() >= LIVE_READY {
                return false;
            }
            l.check_stall();
            !l.done
        })
    }
}

impl Drop for LiveSource {
    fn drop(&mut self) {
        if let Ok(mut l) = self.shared.0.lock() {
            l.cancelled = true;
        }
        self.shared.1.notify_all();
    }
}

impl Read for LiveSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.shared;
        let mut l = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if !l.buf.is_empty() {
                let n = out.len().min(l.buf.len());
                for (o, b) in out.iter_mut().zip(l.buf.drain(..n)) {
                    *o = b;
                }
                cv.notify_all();
                return Ok(n);
            }
            if l.done {
                return match l.error.take() {
                    Some(e) => Err(io::Error::other(e)),
                    None => Ok(0),
                };
            }
            l.check_stall();
            l = cv
                .wait_timeout(l, Duration::from_secs(1))
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}

impl Seek for LiveSource {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "live stream"))
    }
}

impl MediaSource for LiveSource {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

impl Read for HttpSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut f = self.stream.lock();
        loop {
            let pos = self.pos.load(Ordering::Relaxed);
            if pos < f.data.len() as u64 {
                let start = pos as usize;
                let n = buf.len().min(f.data.len() - start);
                buf[..n].copy_from_slice(&f.data[start..start + n]);
                self.pos.store(pos + n as u64, Ordering::Relaxed);
                return Ok(n);
            }
            if f.done {
                return match &f.error {
                    Some(e) => Err(io::Error::other(e.clone())),
                    None => Ok(0),
                };
            }
            f.check_stall();
            f = self
                .stream
                .cv
                .wait_timeout(f, Duration::from_secs(1))
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}

impl Seek for HttpSource {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::Current(d) => self.pos.load(Ordering::Relaxed).checked_add_signed(d),
            SeekFrom::End(d) => match self.byte_len() {
                Some(l) => l.checked_add_signed(d),
                None => return Err(io::Error::other("length unknown")),
            },
        };
        let at =
            at.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?;
        self.pos.store(at, Ordering::Relaxed);
        Ok(at)
    }
}

impl MediaSource for HttpSource {
    fn is_seekable(&self) -> bool {
        self.byte_len().is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.stream.lock().len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_refuses_every_request() {
        Net::set_offline(true);
        assert!(matches!(
            Net::get_json("https://example.invalid/"),
            Err(NetError::Offline)
        ));
        assert!(matches!(
            HttpSource::open("https://example.invalid/"),
            Err(NetError::Offline)
        ));
        Net::set_offline(false);
    }

    #[test]
    fn a_dropped_stream_resumes_and_a_second_reader_shares_it() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (url, hits) = crate::testutil::flaky_server(body.clone());
        let mut a = HttpSource::open(&url).unwrap();
        let mut got = Vec::new();
        a.read_to_end(&mut got).unwrap();
        assert!(got == body, "same bytes after the reconnect");
        assert_eq!(hits.load(Ordering::SeqCst), 2, "one retry");
        // Seeking reopens the source: that must not download it again.
        let mut b = HttpSource::open(&url).unwrap();
        b.seek(SeekFrom::Start(250_000)).unwrap();
        let mut tail = Vec::new();
        b.read_to_end(&mut tail).unwrap();
        assert!(tail == body[250_000..]);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert!(!b.starving()());
    }

    #[test]
    fn encodes_query_values() {
        assert_eq!(enc("lo fi & chill"), "lo%20fi%20%26%20chill");
        assert_eq!(enc("abc-_.~"), "abc-_.~");
    }
}
