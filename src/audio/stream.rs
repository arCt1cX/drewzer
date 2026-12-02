//! Buffer di streaming: il downloader lo riempie a blocchi (HTTP Range),
//! il decoder lo legge come un file normale (Read + Seek). Le letture oltre
//! i dati già scaricati attendono, oppure falliscono se il buffer è annullato.

use parking_lot::{Condvar, Mutex};
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Dopo quanto tempo senza nuovi dati una lettura rinuncia.
const STALL_TIMEOUT: Duration = Duration::from_secs(20);

pub struct StreamBuf {
    inner: Mutex<Inner>,
    cv: Condvar,
    total: u64,
    cancelled: AtomicBool,
}

struct Inner {
    data: Vec<u8>,
    complete: bool,
    failed: Option<String>,
}

impl StreamBuf {
    pub fn new(total: u64) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner { data: Vec::with_capacity(total.min(64 << 20) as usize), complete: false, failed: None }),
            cv: Condvar::new(),
            total,
            cancelled: AtomicBool::new(false),
        })
    }

    /// Buffer già completo (es. file in cache letto in memoria).
    pub fn from_bytes(data: Vec<u8>) -> Arc<Self> {
        let total = data.len() as u64;
        Arc::new(Self {
            inner: Mutex::new(Inner { data, complete: true, failed: None }),
            cv: Condvar::new(),
            total,
            cancelled: AtomicBool::new(false),
        })
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn push(&self, bytes: &[u8]) {
        let mut g = self.inner.lock();
        g.data.extend_from_slice(bytes);
        drop(g);
        self.cv.notify_all();
    }

    pub fn finish(&self) {
        self.inner.lock().complete = true;
        self.cv.notify_all();
    }

    pub fn fail(&self, msg: String) {
        let mut g = self.inner.lock();
        g.failed = Some(msg);
        drop(g);
        self.cv.notify_all();
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cv.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_complete(&self) -> bool {
        self.inner.lock().complete
    }

    pub fn downloaded(&self) -> u64 {
        self.inner.lock().data.len() as u64
    }

    pub fn error(&self) -> Option<String> {
        self.inner.lock().failed.clone()
    }

    /// Copia dei dati (solo quando completo): per cache su disco e forma d'onda.
    pub fn snapshot(&self) -> Option<Vec<u8>> {
        let g = self.inner.lock();
        g.complete.then(|| g.data.clone())
    }

    pub fn reader(self: &Arc<Self>) -> StreamReader {
        StreamReader { buf: self.clone(), pos: 0 }
    }
}

pub struct StreamReader {
    buf: Arc<StreamBuf>,
    pos: u64,
}

impl Read for StreamReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut g = self.buf.inner.lock();
        // download fermo da troppo: errore invece di bloccare il motore audio per sempre
        let mut last_have = g.data.len() as u64;
        let mut stalled_since = std::time::Instant::now();
        loop {
            if self.buf.cancelled.load(Ordering::SeqCst) {
                // NON `Interrupted`: std e symphonia riproverebbero all'infinito
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "annullato"));
            }
            let have = g.data.len() as u64;
            if have != last_have {
                last_have = have;
                stalled_since = std::time::Instant::now();
            } else if stalled_since.elapsed() > STALL_TIMEOUT {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "download bloccato"));
            }
            if self.pos < have {
                let n = ((have - self.pos) as usize).min(out.len());
                let start = self.pos as usize;
                out[..n].copy_from_slice(&g.data[start..start + n]);
                self.pos += n as u64;
                return Ok(n);
            }
            if g.complete || self.pos >= self.buf.total {
                return Ok(0);
            }
            if let Some(e) = &g.failed {
                return Err(io::Error::other(e.clone()));
            }
            self.buf.cv.wait_for(&mut g, Duration::from_millis(250));
        }
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let total = self.buf.total as i64;
        let np = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(o) => total + o,
            SeekFrom::Current(o) => self.pos as i64 + o,
        };
        if np < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek negativo"));
        }
        self.pos = np as u64;
        Ok(self.pos)
    }
}

impl symphonia::core::io::MediaSource for StreamReader {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.buf.total)
    }
}
