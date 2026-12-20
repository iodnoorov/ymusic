//! A bounded HTTP range worker and a sparse temporary-file cache. Only explicitly received byte
//! ranges are readable: the unwritten holes in the sparse file are never audio data.

use crate::{
    Lock,
    mp3_index::{self, Index},
};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Socket operations are bounded, including retries of partially received bodies.
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RETRIES: u32 = 3;
const MAX_FILE: u64 = 512 * 1024 * 1024;
/// Range requests are at most 256 KiB; look ahead at most 1 MiB from the latest reader position.
const BLOCK: u64 = 256 * 1024;
const PREFETCH: u64 = 1024 * 1024;
const CHUNK: usize = 64 * 1024;

#[derive(Default)]
struct State {
    podcast: Option<String>,
    etag: Option<String>,
    cache: Option<std::path::PathBuf>,
    index: Index,
    saved: u64,
    background: u32,
    deadline: Option<std::time::Instant>,
    speculative: bool,
    file: Option<std::fs::File>,
    /// Sorted, disjoint, non-adjacent half-open ranges whose writes have completed.
    valid: Vec<Range<u64>>,
    total: Option<u64>,
    /// Latest reader position; a missing demanded byte always precedes speculative work.
    demand: u64,
    waiting: usize,
    sequential: bool,
    network_error: bool,
    error: Option<String>,
    cancelled: bool,
}

impl State {
    fn available(&self, pos: u64) -> u64 {
        self.valid
            .iter()
            .find(|r| r.start <= pos && pos < r.end)
            .map_or(0, |r| r.end - pos)
    }

    fn record(&mut self, mut range: Range<u64>) {
        if range.is_empty() {
            return;
        }
        let first = self.valid.partition_point(|r| r.end < range.start);
        let mut end = first;
        while let Some(r) = self.valid.get(end) {
            if r.start > range.end {
                break;
            }
            range.start = range.start.min(r.start);
            range.end = range.end.max(r.end);
            end += 1;
        }
        self.valid.splice(first..end, [range]);
    }

    fn size(&mut self, size: u64) -> Result<(), String> {
        if size > MAX_FILE {
            return Err("файл трека превышает 512 МиБ".into());
        }
        if self.total.is_some_and(|old| old != size)
            || self.valid.last().is_some_and(|r| r.end > size)
        {
            return Err("размер HTTP-файла изменился во время загрузки".into());
        }
        self.total = Some(size);
        Ok(())
    }

    fn index_received(&mut self) {
        if self.podcast.is_some() {
            let pos = self.index.frontier();
            let end = pos + self.available(pos);
            if let Some(file) = &self.file {
                self.index.advance(file, end)
            }
        }
    }

    fn background_range(&self) -> Option<Range<u64>> {
        let total = self.total?;
        let pos = self.available(0);
        if self.background == 0 || pos >= total || self.sequential {
            return None;
        }
        let end = self
            .valid
            .iter()
            .find(|r| r.start > pos)
            .map_or(total, |r| r.start);
        Some(pos..(pos + BLOCK).min(end))
    }

    fn request(&self) -> Option<Range<u64>> {
        let limit = self.total.unwrap_or(MAX_FILE + 1);
        let mut pos = self.demand;
        let ahead = self.demand.saturating_add(PREFETCH).min(limit);
        while pos < ahead {
            let have = self.available(pos);
            if have == 0 {
                // Do not refetch a received prefix after a short/disconnected response.
                let block_end = (pos / BLOCK + 1) * BLOCK;
                let next_cached = self
                    .valid
                    .iter()
                    .find(|r| r.start > pos)
                    .map_or(limit, |r| r.start);
                return Some(pos..block_end.min(ahead).min(next_cached));
            }
            pos += have;
        }
        None
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn update(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.locked());
        self.changed.notify_all();
    }
}

/// Exactly one network worker belongs to each download. Cancellation wakes readers immediately;
/// no decoder or control thread owns or waits for the worker's socket.
#[derive(Clone)]
pub struct Download(Arc<Shared>);

impl Download {
    pub fn start(
        file: &crate::TrackFile,
        tls: &Arc<rustls::ClientConfig>,
        interface: Option<&str>,
    ) -> Download {
        Self::start_with(
            &file.url,
            tls,
            interface,
            IO_TIMEOUT,
            file.podcast_mp3.clone(),
        )
    }

    fn start_with(
        url: &str,
        tls: &Arc<rustls::ClientConfig>,
        interface: Option<&str>,
        stall: Duration,
        podcast: Option<String>,
    ) -> Download {
        let shared = Arc::new(Shared::default());
        shared.state.locked().podcast = podcast;
        match tempfile::tempfile() {
            Ok(file) => shared.state.locked().file = Some(file),
            Err(e) => {
                shared.update(|s| {
                    s.error = Some(format!("не удалось создать временный файл трека: {e}"))
                });
                return Download(shared);
            }
        }
        let (s, url, tls) = (shared.clone(), url.to_string(), tls.clone());
        let interface = interface.map(str::to_owned);
        if let Err(e) = std::thread::Builder::new()
            .name("player-download".into())
            .spawn({
                let s = s.clone();
                move || run(&s, &url, tls, interface.as_deref(), stall)
            })
        {
            s.update(|st| st.error = Some(e.to_string()));
        }
        Download(shared)
    }

    pub fn background(&self, rate: u32) {
        self.0.update(|s| {
            if s.podcast.is_some() {
                s.background = rate;
                s.deadline = None;
            }
        });
    }
    pub fn indexed(&self) -> bool {
        self.0.state.locked().podcast.is_some()
    }
    pub fn checkpoint(&self, rate: u32, sample: u64) -> Option<(Reader, u64)> {
        let s = self.0.state.locked();
        let (base, skip) = s.index.checkpoint(rate, sample)?;
        if s.sequential && s.available(base) == 0 {
            return None;
        }
        Some((
            Reader {
                shared: self.0.clone(),
                base,
                pos: base,
            },
            skip,
        ))
    }
    pub fn cancel(&self) {
        self.0.update(|s| s.cancelled = true);
    }

    pub fn failed(&self) -> bool {
        self.0.state.locked().network_error
    }

    /// This source, rather than a future preloaded source, is waiting for uncached bytes/size.
    pub fn waiting(&self) -> bool {
        let s = self.0.state.locked();
        s.waiting != 0 && !s.cancelled && s.error.is_none()
    }

    #[cfg(test)]
    pub(crate) fn for_test(data: &[u8], done: bool) -> Download {
        let file = tempfile::tempfile().unwrap();
        file.write_all_at(data, 0).unwrap();
        let mut state = State {
            file: Some(file),
            total: done.then_some(data.len() as u64),
            ..State::default()
        };
        state.record(0..data.len() as u64);
        Download(Arc::new(Shared {
            state: Mutex::new(state),
            changed: Condvar::new(),
        }))
    }

    pub fn reader(&self) -> Reader {
        Reader {
            shared: self.0.clone(),
            base: 0,
            pos: 0,
        }
    }
}

#[derive(Debug, PartialEq)]
struct ContentRange {
    start: u64,
    end: u64,
    total: Option<u64>,
}

fn content_range(value: &str) -> Option<ContentRange> {
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let (start, inclusive) = (start.parse::<u64>().ok()?, end.parse::<u64>().ok()?);
    let end = inclusive.checked_add(1)?;
    let total = if total == "*" {
        None
    } else {
        Some(total.parse::<u64>().ok()?)
    };
    (start < end && total.is_none_or(|n| end <= n)).then_some(ContentRange { start, end, total })
}

fn content_length(resp: &reqwest::blocking::Response) -> Result<Option<u64>, String> {
    resp.headers()
        .get("Content-Length")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.parse().map_err(|_| "неверный Content-Length".into()))
        .transpose()
}

/// A newly demanded hole preempts speculative reads at the next read/deadline boundary.
/// Sequential responses pause at the lookahead limit instead of refetching their prefix.
fn preempted(s: &State, request: &Range<u64>, offset: u64, sequential: bool) -> bool {
    if s.cancelled || s.error.is_some() {
        return true;
    }
    if s.speculative && !sequential {
        return s.background == 0
            || (s.available(s.demand) < BLOCK
                && !request.contains(&(s.demand + s.available(s.demand)))
                && s.request().is_some());
    }
    if s.total.is_some_and(|n| s.demand >= n) {
        return true;
    }
    if s.available(s.demand) == 0 {
        if sequential {
            offset > s.demand
        } else {
            !request.contains(&s.demand)
        }
    } else {
        !sequential && offset >= s.demand.saturating_add(PREFETCH)
    }
}

enum Received {
    Complete,
    Interrupted,
    Retry(String),
    Fatal(String),
}

fn receive(
    shared: &Shared,
    mut body: impl Read,
    request: &Range<u64>,
    mut offset: u64,
    expected_end: Option<u64>,
    sequential: bool,
    progress: &mut bool,
) -> Received {
    let mut buf = [0u8; CHUNK];
    loop {
        let amount = {
            let mut s = shared.state.locked();
            loop {
                if preempted(&s, request, offset, sequential) {
                    return Received::Interrupted;
                }
                if expected_end == Some(offset) {
                    return Received::Complete;
                }
                let ahead = s.demand.saturating_add(PREFETCH);
                let extra = s.speculative || sequential && offset >= ahead && s.background != 0;
                if extra
                    && (s.available(s.demand) >= BLOCK || s.request().is_none())
                    && let Some(wait) = s
                        .deadline
                        .and_then(|t| t.checked_duration_since(std::time::Instant::now()))
                {
                    s = shared
                        .changed
                        .wait_timeout(s, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                    continue;
                }
                if !sequential || offset < ahead || extra {
                    let amount =
                        expected_end.map_or(CHUNK as u64, |end| (end - offset).min(CHUNK as u64));
                    break if sequential && !extra {
                        amount.min(ahead - offset) as usize
                    } else {
                        amount as usize
                    };
                }
                // Keep this healthy HTTP 200 body alive while paused. Reader progress, seeks,
                // cancellation and terminal errors all notify this same condition variable.
                s = shared
                    .changed
                    .wait(s)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let read = body.read(&mut buf[..amount]);
        let mut s = shared.state.locked();
        if s.cancelled {
            return Received::Interrupted;
        }
        let n = match read {
            Ok(n) => n,
            Err(e) => {
                return if preempted(&s, request, offset, sequential) {
                    Received::Interrupted
                } else {
                    Received::Retry(e.to_string())
                };
            }
        };
        if n == 0 {
            if expected_end.is_some_and(|end| offset < end) {
                return Received::Retry("соединение оборвалось до конца HTTP-диапазона".into());
            }
            // Only an unbounded, sequential response's EOF establishes an unknown size.
            if sequential && let Err(e) = s.size(offset) {
                return Received::Fatal(e);
            }
            drop(s);
            shared.changed.notify_all();
            return Received::Complete;
        }
        let end = offset + n as u64;
        if end > MAX_FILE {
            return Received::Fatal("файл трека превышает 512 МиБ".into());
        }
        let fresh = s.available(offset) < n as u64;
        if let Err(e) = s
            .file
            .as_ref()
            .expect("download file")
            .write_all_at(&buf[..n], offset)
        {
            return Received::Fatal(format!("не удалось сохранить загружаемый трек: {e}"));
        }
        if (s.speculative || sequential && offset >= s.demand.saturating_add(PREFETCH))
            && (1..u32::MAX).contains(&s.background)
        {
            s.deadline = Some(
                std::time::Instant::now()
                    + Duration::from_secs_f64(n as f64 / f64::from(s.background)),
            );
        }
        s.record(offset..end);
        s.index_received();
        // One HTTP 200 response may stay open for the entire episode.
        let checkpoint = sequential && s.cache.is_some() && s.index.frontier() >= s.saved + BLOCK;
        *progress |= fresh;
        offset = end;
        drop(s);
        shared.changed.notify_all();
        if checkpoint {
            persist(shared, false);
        }
    }
}

fn fetch(
    shared: &Shared,
    agent: &reqwest::blocking::Client,
    url: &str,
    request: &Range<u64>,
    progress: &mut bool,
) -> Received {
    let sequential = shared.state.locked().sequential;
    let mut req = agent.get(url).header("Accept-Encoding", "identity");
    if !sequential {
        if let Some(tag) = &shared.state.locked().etag {
            req = req.header("If-Range", tag);
        }
        req = req.header(
            "Range",
            &format!("bytes={}-{}", request.start, request.end - 1),
        );
    }
    let resp = match req.send() {
        Ok(resp) if resp.status() == 416 => {
            let total = resp
                .headers()
                .get("Content-Range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("bytes */"))
                .and_then(|v| v.parse::<u64>().ok());
            return match total {
                Some(n) if request.start >= n => {
                    let result = shared.state.locked().size(n);
                    shared.changed.notify_all();
                    match result {
                        Ok(()) => Received::Complete,
                        Err(e) => Received::Fatal(e),
                    }
                }
                _ => Received::Fatal("неверный ответ HTTP 416 / Content-Range".into()),
            };
        }
        Ok(resp) if resp.status().is_success() => resp,
        Ok(resp) => return Received::Retry(format!("HTTP {}", resp.status().as_u16())),
        Err(e) => return Received::Retry(e.without_url().to_string()),
    };
    if resp
        .headers()
        .get("Content-Encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
    {
        return Received::Fatal(
            "сервер сжал HTTP-диапазон вопреки Accept-Encoding: identity".into(),
        );
    }
    let length = match content_length(&resp) {
        Ok(n) => n,
        Err(e) => return Received::Fatal(e),
    };
    let (offset, end, sequential) = match resp.status().as_u16() {
        206 => {
            let Some(range) = resp
                .headers()
                .get("Content-Range")
                .and_then(|v| v.to_str().ok())
                .and_then(content_range)
            else {
                return Received::Fatal("нет корректного Content-Range для HTTP 206".into());
            };
            if sequential
                || range.start != request.start
                || range.end > request.end
                || length.is_some_and(|n| n != range.end - range.start)
            {
                return Received::Fatal("HTTP 206 не соответствует запрошенному диапазону".into());
            }
            if let Some(total) = range.total {
                let result = shared.state.locked().size(total);
                shared.changed.notify_all();
                if let Err(e) = result {
                    return Received::Fatal(e);
                }
            }
            (range.start, Some(range.end), false)
        }
        200 => {
            let result = {
                let mut s = shared.state.locked();
                s.sequential = true;
                length.map_or(Ok(()), |n| s.size(n))
            };
            shared.changed.notify_all();
            if let Err(e) = result {
                return Received::Fatal(e);
            }
            // A server ignoring Range always starts at zero, not at the requested offset.
            (0, length, true)
        }
        status => return Received::Fatal(format!("неожиданный HTTP-статус {status}")),
    };
    let tag = resp
        .headers()
        .get("ETag")
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.starts_with('"') && v.ends_with('"'))
        .map(str::to_owned);
    {
        let mut s = shared.state.locked();
        if let Some(id) = &s.podcast {
            if s.etag.is_some() && s.etag != tag {
                return Received::Fatal("версия файла подкаста изменилась".into());
            }
            if s.valid.is_empty() {
                let cache = tag
                    .as_ref()
                    .zip(s.total)
                    .and_then(|(tag, n)| mp3_index::path(id, tag, n));
                s.index = cache
                    .as_deref()
                    .and_then(|p| mp3_index::load(p, s.total?))
                    .unwrap_or_else(Index::fresh);
                s.saved = s.index.frontier();
                s.cache = cache;
                s.etag = tag;
            }
        }
    }
    receive(shared, resp, request, offset, end, sequential, progress)
}

// Snapshot under the mutex, persist on the download worker without blocking the reader.
fn persist(shared: &Shared, force: bool) {
    let (path, index) = {
        let mut s = shared.state.locked();
        let Some(path) = s.cache.clone() else { return };
        let pos = s.index.frontier();
        // Ordinary lookahead can advance by only a few KiB per request.
        // Batch these writes instead of rewriting the full index each time.
        if pos == s.saved || (!force && pos < s.saved + BLOCK && s.total != Some(s.available(0))) {
            return;
        }
        s.saved = pos;
        (path, s.index.clone())
    };
    let _ = mp3_index::save(&path, &index);
}
struct Flush<'a>(&'a Shared);
impl Drop for Flush<'_> {
    fn drop(&mut self) {
        persist(self.0, true)
    }
}

fn run(
    shared: &Shared,
    url: &str,
    tls: Arc<rustls::ClientConfig>,
    interface: Option<&str>,
    io_timeout: Duration,
) {
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(io_timeout)
        .timeout(io_timeout)
        .redirect(reqwest::redirect::Policy::limited(5))
        .no_proxy()
        .tls_backend_preconfigured((*tls).clone());
    if let Some(interface) = interface {
        builder = builder.interface(interface);
    }
    let agent = match builder.build() {
        Ok(agent) => agent,
        Err(e) => {
            shared.update(|s| s.error = Some(e.to_string()));
            return;
        }
    };
    let _flush = Flush(shared);
    let mut retries = 0;
    loop {
        let request = {
            let mut s = shared.state.locked();
            loop {
                if s.cancelled || s.error.is_some() {
                    return;
                }
                if let Some(range) = s.request() {
                    s.speculative = false;
                    break range;
                }
                if let Some(range) = s.background_range() {
                    s.speculative = true;
                    break range;
                }
                s = shared
                    .changed
                    .wait(s)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let mut progress = false;
        let result = fetch(shared, &agent, url, &request, &mut progress);
        persist(shared, false);
        if matches!(result, Received::Retry(_)) {
            let mut s = shared.state.locked();
            if s.speculative {
                s.background = 0;
                continue;
            }
        }
        if progress {
            retries = 0;
        }
        match result {
            Received::Complete | Received::Interrupted => {}
            Received::Fatal(e) => {
                shared.update(|s| s.error = Some(e));
                return;
            }
            Received::Retry(e) => {
                let mut s = shared.state.locked();
                if s.cancelled {
                    return;
                }
                // Do not charge failure/retry delay to a different, newly demanded range.
                if s.available(s.demand) == 0 && !request.contains(&s.demand) {
                    continue;
                }
                retries += 1;
                if retries > MAX_RETRIES {
                    s.error = Some(e);
                    s.network_error = true;
                    drop(s);
                    shared.changed.notify_all();
                    return;
                }
                drop(
                    shared
                        .changed
                        .wait_timeout(s, Duration::from_millis(250 * u64::from(retries)))
                        .unwrap_or_else(PoisonError::into_inner),
                );
            }
        }
    }
}

/// Reads only valid cached ranges and asks the worker for every missing offset.
pub struct Reader {
    base: u64,
    shared: Arc<Shared>,
    pos: u64,
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut s = self.shared.state.locked();
        loop {
            if s.cancelled {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "загрузка отменена",
                ));
            }
            if s.total.is_some_and(|n| self.pos >= n) {
                return Ok(0);
            }
            if self.pos > MAX_FILE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "позиция за пределами 512 МиБ",
                ));
            }
            let available = s.available(self.pos);
            if available != 0 {
                let n = available.min(buf.len() as u64) as usize;
                s.file
                    .as_ref()
                    .ok_or_else(|| io::Error::other("нет временного файла трека"))?
                    .read_exact_at(&mut buf[..n], self.pos)?;
                self.pos += n as u64;
                s.demand = self.pos;
                drop(s);
                self.shared.changed.notify_all();
                return Ok(n);
            }
            if let Some(e) = &s.error {
                return Err(io::Error::other(e.clone()));
            }
            s.demand = self.pos;
            s.waiting += 1;
            self.shared.changed.notify_all();
            s = self
                .shared
                .changed
                .wait(s)
                .unwrap_or_else(PoisonError::into_inner);
            s.waiting -= 1;
        }
    }
}

impl Seek for Reader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target = match pos {
            SeekFrom::Start(p) => self.base.checked_add(p),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => {
                let mut s = self.shared.state.locked();
                let len = loop {
                    if s.cancelled {
                        return Err(io::Error::new(
                            io::ErrorKind::ConnectionAborted,
                            "загрузка отменена",
                        ));
                    }
                    if let Some(t) = s.total {
                        break t;
                    }
                    if let Some(e) = &s.error {
                        return Err(io::Error::other(e.clone()));
                    }
                    // With unknown length, discover EOF sequentially instead of waiting forever
                    // at the end of the ordinary prefetch window.
                    let pos = s.demand.min(MAX_FILE);
                    s.demand = pos + s.available(pos);
                    s.waiting += 1;
                    self.shared.changed.notify_all();
                    s = self
                        .shared
                        .changed
                        .wait(s)
                        .unwrap_or_else(PoisonError::into_inner);
                    s.waiting -= 1;
                };
                len.checked_add_signed(d)
            }
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "позиция за границами файла"))?;
        if target < self.base {
            return Err(io::Error::other("до начала потока"));
        }
        self.pos = target;
        self.shared.update(|s| s.demand = target);
        Ok(target - self.base)
    }
}

impl symphonia::core::io::MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        // A suffix has no Xing duration. Estimating its length can trim the last frame.
        self.base == 0
    }

    fn byte_len(&self) -> Option<u64> {
        self.shared
            .state
            .locked()
            .total
            .map(|len| len.saturating_sub(self.base))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::Instant;
    use symphonia::core::io::MediaSource;

    pub fn tls() -> Arc<rustls::ClientConfig> {
        Arc::new(
            rustls::ClientConfig::builder()
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth(),
        )
    }

    #[derive(Clone, Copy)]
    enum Mode {
        Ranges,
        Ignore,
        Truncate,
        Short,
        Unknown,
        UnknownRanges,
        Oversize,
        Invalid,
        Stall,
    }

    struct Server {
        url: String,
        requests: Arc<Mutex<Vec<Range<u64>>>>,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Server {
        fn new(data: Vec<u8>, mode: Mode) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = format!("http://{}/track", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let (seen, stopped, data) = (requests.clone(), stop.clone(), Arc::new(data));
            let thread = std::thread::spawn(move || {
                let mut connections = Vec::new();
                while !stopped.load(Ordering::Relaxed) {
                    let (mut stream, _) = match listener.accept() {
                        Ok(pair) => pair,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(1));
                            continue;
                        }
                        Err(_) => break,
                    };
                    let (data, seen, stopped) = (data.clone(), seen.clone(), stopped.clone());
                    connections.push(std::thread::spawn(move || {
                        // BSD/macOS inherit the listener's nonblocking mode; Linux does not.
                        stream.set_nonblocking(false).unwrap();
                        stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                        stream.set_write_timeout(Some(Duration::from_secs(1))).unwrap();
                        let mut request = 0..data.len() as u64;
                        let mut ranged = false;
                        for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                            let Ok(line) = line else { return; };
                            if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                                let (start, end) = value.split_once('-').unwrap();
                                request = start.parse().unwrap()..end.parse::<u64>().unwrap() + 1;
                                ranged = true;
                            }
                            if line.is_empty() { break; }
                        }
                        let first = {
                            let mut requests = seen.locked();
                            let first = requests.is_empty();
                            requests.push(request.clone());
                            first
                        };
                        let sequential = matches!(mode, Mode::Ignore | Mode::Unknown) || !ranged;
                        if !sequential && request.start >= data.len() as u64 {
                            let _ = write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", data.len());
                            return;
                        }
                        let from = if sequential { 0 } else { request.start as usize };
                        let mut to = if sequential { data.len() } else { (request.end as usize).min(data.len()) };
                        if matches!(mode, Mode::Short) { to = from + (to - from).div_ceil(2); }
                        let status = if sequential { "200 OK" } else { "206 Partial Content" };
                        let length = if matches!(mode, Mode::Unknown) { String::new() }
                            else { format!("Content-Length: {}\r\n", to - from) };
                        let range = if sequential { String::new() } else {
                            let start = if matches!(mode, Mode::Invalid) { from + 1 } else { from };
                            let total = match mode {
                                Mode::UnknownRanges => "*".into(),
                                Mode::Oversize => (MAX_FILE + 1).to_string(),
                                _ => data.len().to_string(),
                            };
                            format!("Content-Range: bytes {start}-{}/{total}\r\n", to - 1)
                        };
                        if write!(stream, "HTTP/1.1 {status}\r\n{length}{range}ETag: \"fixture-v1\"\r\nConnection: close\r\n\r\n").is_err() { return; }
                        if first && matches!(mode, Mode::Stall) {
                            let _ = stream.write_all(&data[from..(from + 16).min(to)]);
                            while !stopped.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(5)); }
                        } else {
                            if first && matches!(mode, Mode::Truncate) { to = (from + CHUNK + 7).min(to); }
                            let _ = stream.write_all(&data[from..to]);
                        }
                    }));
                }
                for connection in connections {
                    let _ = connection.join();
                }
            });
            Self {
                url,
                requests,
                stop,
                thread: Some(thread),
            }
        }

        fn download(&self) -> Download {
            Download::start_with(&self.url, &tls(), None, Duration::from_millis(200), None)
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                thread.join().unwrap();
            }
        }
    }

    #[test]
    fn podcast_background_limits_pauses_and_yields_to_demand() {
        let server = Server::new(bytes(4 * PREFETCH as usize), Mode::Ranges);
        let d = Download::start_with(
            &server.url,
            &tls(),
            None,
            Duration::from_secs(3),
            Some("test".into()),
        );
        let wait = |amount| {
            let from = Instant::now();
            while d.0.state.locked().available(0) < amount {
                assert!(from.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait(PREFETCH);
        assert_eq!(d.0.state.locked().available(0), PREFETCH);
        let start = Instant::now();
        d.background(256 * 1024);
        wait(PREFETCH + CHUNK as u64 + 1);
        assert!(start.elapsed() >= Duration::from_millis(220));
        d.background(0);
        let mut r = d.reader();
        r.seek(SeekFrom::Start(3 * PREFETCH)).unwrap();
        r.read_exact(&mut [0; 16]).unwrap();
        assert!(d.0.state.locked().available(0) < 2 * PREFETCH);
        d.background(u32::MAX);
        wait(4 * PREFETCH);
        d.cancel();
    }

    fn compare_indexed(data: &[u8], secs: f64) {
        use crate::decode::Decoder;
        let d = Download::for_test(data, true);
        d.0.update(|s| {
            s.podcast = Some("test".into());
            s.index = Index::fresh();
            s.index_received();
        });
        let mut dec = Decoder::open(Box::new(d.reader())).unwrap();
        let rate = dec.sample_rate();
        assert!(
            d.checkpoint(rate, (secs * f64::from(rate)) as u64)
                .is_some()
        );
        let at = dec.seek_indexed(&d, secs).unwrap();
        let take = |decoder: &mut Decoder, mut skip: usize| {
            let mut out = Vec::new();
            while out.len() < rate as usize * 2 {
                let Some(chunk) = decoder.next_chunk().unwrap() else {
                    break;
                };
                let n = skip.min(chunk.len());
                skip -= n;
                out.extend_from_slice(&chunk[n..]);
            }
            out.truncate(rate as usize * 2);
            out
        };
        let got = take(&mut dec, 0);
        let mut reference = Decoder::open(Box::new(d.reader())).unwrap();
        let want = take(&mut reference, (at * f64::from(rate)).round() as usize * 2);
        assert!(!got.is_empty());
        assert_eq!(got.len(), want.len());
        assert_eq!(
            got.iter()
                .zip(want)
                .position(|(a, b)| a.to_bits() != b.to_bits()),
            None
        );
        assert_eq!(dec.seek_indexed(&d, 0.).unwrap(), 0.);
    }

    #[test]
    fn podcast_index_matches_sequential_gapless_pcm() {
        compare_indexed(include_bytes!("../tests/data/mp3.mp3"), 1.42);
    }

    #[test]
    #[ignore = "requires local MPEG-1 MP3 and seek position"]
    fn podcast_local_mp3() {
        let data = std::fs::read(std::env::var("YM_TEST_MP3").unwrap()).unwrap();
        let secs = std::env::var("YM_TEST_SECS").unwrap().parse().unwrap();
        compare_indexed(&data, secs);
    }
    #[test]
    #[ignore = "requires local MPEG-1 MP3, seek position and isolated XDG_CACHE_HOME"]
    fn podcast_reopen_range() {
        use crate::decode::Decoder;
        let data = std::fs::read(std::env::var("YM_TEST_MP3").unwrap()).unwrap();
        let size = data.len() as u64;
        let secs: f64 = std::env::var("YM_TEST_SECS").unwrap().parse().unwrap();
        let id = format!("local-test-{}", std::process::id());
        let path = mp3_index::path(&id, "\"fixture-v1\"", size).unwrap();
        assert!(path.starts_with(std::env::var("XDG_CACHE_HOME").unwrap()));
        let server = Server::new(data, Mode::Ranges);
        let open = || {
            Download::start_with(
                &server.url,
                &tls(),
                None,
                Duration::from_secs(5),
                Some(id.clone()),
            )
        };
        let first = open();
        first.background(u32::MAX);
        let start = Instant::now();
        while !mp3_index::load(&path, size).is_some_and(|idx| idx.frontier() == size) {
            assert!(start.elapsed() < Duration::from_secs(45));
            std::thread::sleep(Duration::from_millis(25));
        }
        let mut decoder = Decoder::open(Box::new(first.reader())).unwrap();
        decoder.seek_indexed(&first, secs).unwrap();
        let expected = decoder.next_chunk().unwrap().unwrap().to_vec();
        first.cancel();
        server.requests.locked().clear();
        let second = open();
        let mut decoder = Decoder::open(Box::new(second.reader())).unwrap();
        let start = Instant::now();
        decoder.seek_indexed(&second, secs).unwrap();
        assert_eq!(expected, decoder.next_chunk().unwrap().unwrap());
        second.cancel();
        let requested: u64 = server
            .requests
            .locked()
            .iter()
            .map(|r| r.end - r.start)
            .sum();
        println!(
            "time to PCM {:?}, requested {requested} of {size}",
            start.elapsed()
        );
        assert!(requested < 3 * PREFETCH && requested < size / 2);
    }

    #[test]
    #[ignore = "requires local long MP3, isolated XDG_CACHE_HOME and audio output"]
    fn podcast_audio_pause_resume() {
        use crate::{PlayerCmd as Cmd, PlayerEvent as Event};
        let data = std::fs::read(std::env::var("YM_TEST_MP3").unwrap()).unwrap();
        let size = data.len() as u64;
        let server = Server::new(data, Mode::Ranges);
        let id = format!("play-{}", std::process::id());
        let path = mp3_index::path(&id, "\"fixture-v1\"", size).unwrap();
        assert!(path.starts_with(std::env::var("XDG_CACHE_HOME").unwrap()));
        let (tx, rx) = mpsc::channel::<Event>();
        let mut player = crate::Player::spawn(
            tx,
            10,
            crate::Options {
                tls: tls(),
                interface: None,
                output: None,
                alsa_device: None,
            },
        )
        .unwrap();
        let wait = |predicate: fn(Event) -> bool| {
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                let evt = rx
                    .recv_timeout(until.saturating_duration_since(Instant::now()))
                    .unwrap();
                assert!(
                    !matches!(evt, Event::Error { .. } | Event::Died(_)),
                    "{evt:?}"
                );
                if predicate(evt) {
                    return;
                }
            }
        };
        let load = |start| {
            Cmd::Load(crate::TrackFile {
                url: server.url.clone(),
                podcast_mp3: Some(id.clone()),
                start,
                length: None,
                crossfade: false,
            })
        };
        player.apply(Cmd::Background(256 * 1024));
        player.apply(load(0.));
        wait(|e| matches!(e,Event::TimePos(t) if t>0.3));
        player.apply(Cmd::TogglePause);
        wait(|e| matches!(e, Event::Pause(true)));
        player.apply(Cmd::Background(u32::MAX));
        let start = Instant::now();
        while !mp3_index::load(&path, size).is_some_and(|idx| idx.frontier() == size) {
            assert!(start.elapsed() < Duration::from_secs(45));
            std::thread::sleep(Duration::from_millis(50));
        }
        player.apply(Cmd::Stop);
        wait(|e| matches!(e, Event::Cleared));
        player.apply(Cmd::Background(0));
        player.apply(load(180.));
        wait(|e| matches!(e,Event::TimePos(t) if t>180.3));
        player.apply(Cmd::Seek(-60.));
        wait(|e| matches!(e, Event::Seeking(false)));
        wait(|e| matches!(e,Event::TimePos(t) if (120.3..130.).contains(&t)));
        player.apply(Cmd::Stop);
        wait(|e| matches!(e, Event::Cleared));
    }

    fn bytes(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251 + 1) as u8).collect()
    }

    #[test]
    fn far_read_backward_read_and_unfilled_holes() {
        let body = bytes(4 * PREFETCH as usize);
        let server = Server::new(body.clone(), Mode::Ranges);
        let d = server.download();
        let mut reader = d.reader();
        let mut got = [0; 37];
        reader.read_exact(&mut got).unwrap();
        assert_eq!(got, body[..37]);
        assert_eq!(reader.byte_len(), Some(body.len() as u64));
        let tail = reader.seek(SeekFrom::End(-37)).unwrap();
        reader.read_exact(&mut got).unwrap();
        assert_eq!(got, body[tail as usize..]);
        let hole = 2 * PREFETCH + 19;
        assert_eq!(
            d.0.state.locked().available(hole),
            0,
            "prefix prefetch filled a remote hole"
        );
        reader.seek(SeekFrom::Start(hole)).unwrap();
        reader.read_exact(&mut got).unwrap();
        assert_eq!(got, body[hole as usize..hole as usize + 37]);
        reader.seek(SeekFrom::Start(3)).unwrap();
        reader.read_exact(&mut got).unwrap();
        assert_eq!(got, body[3..40]);
        assert!(server.requests.locked().iter().any(|r| r.start == tail));
        d.cancel();
    }

    #[test]
    fn mp4_with_moov_beyond_the_prefetch_window_opens_and_seeks() {
        let mut body = include_bytes!("../tests/data/aac-lc.m4a").to_vec();
        let mut pos = 0;
        let movie = loop {
            assert!(pos + 8 <= body.len(), "fixture has no moov atom");
            let short = u32::from_be_bytes(body[pos..pos + 4].try_into().unwrap());
            let len = match short {
                0 => body.len() - pos,
                1 => u64::from_be_bytes(body[pos + 8..pos + 16].try_into().unwrap()) as usize,
                len => len as usize,
            };
            assert!(len >= 8 && pos + len <= body.len());
            if &body[pos + 4..pos + 8] == b"moov" {
                break pos..pos + len;
            }
            pos += len;
        };
        let moov = body[movie.clone()].to_vec();
        // Preserve every original media offset: replace the old moov with an equal-size free
        // atom, then put its unchanged contents after a remote padding atom.
        body[movie.start + 4..movie.start + 8].copy_from_slice(b"free");
        let padding_start = body.len();
        let padding_len = (2 * PREFETCH + 8) as u32;
        body.extend_from_slice(&padding_len.to_be_bytes());
        body.extend_from_slice(b"free");
        body.resize(padding_start + padding_len as usize, 0);
        let tail = body.len() as u64;
        body.extend_from_slice(&moov);
        let server = Server::new(body, Mode::Ranges);
        let d = server.download();
        let mut decoder = crate::decode::Decoder::open(Box::new(d.reader())).unwrap();
        assert!(decoder.next_chunk().unwrap().is_some());
        assert!((decoder.seek(1.).unwrap() - 1.).abs() < 0.01);
        assert!(decoder.next_chunk().unwrap().is_some());
        assert!(
            server
                .requests
                .locked()
                .iter()
                .any(|r| r.end > tail && r.start > tail - PREFETCH)
        );
        assert_eq!(d.0.state.locked().available(tail - PREFETCH / 2), 0);
        d.cancel();
    }

    #[test]
    fn range_ignoring_server_is_read_from_zero() {
        let body = bytes(2 * PREFETCH as usize + 113);
        let server = Server::new(body.clone(), Mode::Ignore);
        let d = server.download();
        let mut reader = d.reader();
        reader.seek(SeekFrom::End(-57)).unwrap();
        let mut got = Vec::new();
        reader.read_to_end(&mut got).unwrap();
        assert_eq!(got, body[body.len() - 57..]);
        reader.seek(SeekFrom::Start(PREFETCH + 3)).unwrap();
        let mut middle = [0; 99];
        reader.read_exact(&mut middle).unwrap();
        assert_eq!(middle, body[PREFETCH as usize + 3..PREFETCH as usize + 102]);
        d.cancel();
    }

    #[test]
    fn transport_regression_sequential_playback_keeps_one_healthy_response() {
        let body = bytes(4 * PREFETCH as usize + 113);
        let server = Server::new(body.clone(), Mode::Ignore);
        let d = server.download();
        let mut reader = d.reader();
        let mut offset = 0;
        let mut buffer = vec![0; PREFETCH as usize / 2];
        for _ in 0..4 {
            reader.read_exact(&mut buffer).unwrap();
            assert_eq!(buffer, body[offset..offset + buffer.len()]);
            offset += buffer.len();
            let until = Instant::now() + Duration::from_secs(2);
            let mut state = d.0.state.locked();
            while state.available(offset as u64) < PREFETCH {
                let remaining = until.saturating_duration_since(Instant::now());
                assert!(
                    !remaining.is_zero(),
                    "prefetch did not reach the next window"
                );
                state = d.0.changed.wait_timeout(state, remaining).unwrap().0;
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            server.requests.locked().len(),
            1,
            "healthy sequential body was restarted"
        );
        d.cancel();
    }

    #[test]
    fn cancellation_wakes_a_sequential_response_paused_at_prefetch_limit() {
        let d = Download::for_test(b"", false);
        let shared = d.0.clone();
        let (done, completed) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let body = bytes(3 * PREFETCH as usize);
            let result = receive(
                &shared,
                &body[..],
                &(0..BLOCK),
                0,
                Some(body.len() as u64),
                true,
                &mut false,
            );
            done.send(matches!(result, Received::Interrupted)).unwrap();
        });
        let until = Instant::now() + Duration::from_secs(2);
        let mut state = d.0.state.locked();
        while state.available(0) < PREFETCH {
            let remaining = until.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "sequential response did not fill its lookahead"
            );
            state = d.0.changed.wait_timeout(state, remaining).unwrap().0;
        }
        assert_eq!(
            state.valid,
            vec![0..PREFETCH],
            "paused download exceeded its lookahead"
        );
        drop(state);
        // A full lookahead is neither EOF nor an interruption. The body stays owned until
        // reader progress or cancellation, rather than being discarded for the next window.
        assert!(matches!(
            completed.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        d.cancel();
        assert!(
            completed.recv_timeout(Duration::from_millis(200)).unwrap(),
            "paused receive did not cancel"
        );
        worker.join().unwrap();
        assert_eq!(
            d.reader().read(&mut [0; 1]).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
    }

    #[test]
    fn disconnected_response_retries_after_the_received_prefix() {
        let body = bytes(BLOCK as usize + 71);
        let server = Server::new(body.clone(), Mode::Truncate);
        let d = server.download();
        let mut got = Vec::new();
        d.reader().read_to_end(&mut got).unwrap();
        assert_eq!(got, body);
        assert!(
            server
                .requests
                .locked()
                .iter()
                .any(|r| r.start == CHUNK as u64 + 7)
        );
        d.cancel();
    }

    #[test]
    fn valid_short_ranges_are_continued_not_treated_as_eof() {
        let body = bytes(BLOCK as usize + 71);
        let server = Server::new(body.clone(), Mode::Short);
        let d = server.download();
        let mut got = Vec::new();
        d.reader().read_to_end(&mut got).unwrap();
        assert_eq!(got, body);
        d.cancel();
    }

    #[test]
    fn unknown_size_is_discovered_at_sequential_eof() {
        let body = bytes(PREFETCH as usize + 113);
        let server = Server::new(body.clone(), Mode::Unknown);
        let d = server.download();
        let mut reader = d.reader();
        assert_eq!(
            reader.seek(SeekFrom::End(-19)).unwrap(),
            body.len() as u64 - 19
        );
        assert_eq!(reader.byte_len(), Some(body.len() as u64));
        let mut got = Vec::new();
        reader.read_to_end(&mut got).unwrap();
        assert_eq!(got, body[body.len() - 19..]);
        d.cancel();
    }

    #[test]
    fn unknown_range_size_is_discovered_by_validated_416() {
        let body = bytes(2 * PREFETCH as usize + 113);
        let server = Server::new(body.clone(), Mode::UnknownRanges);
        let d = server.download();
        let mut reader = d.reader();
        assert_eq!(
            reader.seek(SeekFrom::End(-19)).unwrap(),
            body.len() as u64 - 19
        );
        let mut got = Vec::new();
        reader.read_to_end(&mut got).unwrap();
        assert_eq!(got, body[body.len() - 19..]);
        assert_eq!(reader.byte_len(), Some(body.len() as u64));
        assert!(
            server
                .requests
                .locked()
                .iter()
                .any(|r| r.start == body.len() as u64)
        );
        d.cancel();
    }

    #[test]
    fn oversized_http_metadata_fails_before_creating_cached_ranges() {
        let server = Server::new(bytes(4096), Mode::Oversize);
        let d = server.download();
        assert!(d.reader().read(&mut [0; 1]).is_err());
        assert!(d.0.state.locked().valid.is_empty());
    }

    #[test]
    fn malformed_content_range_never_populates_the_cache() {
        let server = Server::new(bytes(4096), Mode::Invalid);
        let d = server.download();
        assert!(d.reader().read(&mut [0; 1]).is_err());
        assert!(d.0.state.locked().valid.is_empty());
        assert!(!d.failed());
    }

    #[test]
    fn demanded_tail_preempts_a_stalled_prefix() {
        let body = bytes(3 * PREFETCH as usize);
        let server = Server::new(body.clone(), Mode::Stall);
        let d = server.download();
        let mut reader = d.reader();
        let mut prefix = [0; 16];
        reader.read_exact(&mut prefix).unwrap();
        let tail = reader.seek(SeekFrom::End(-16)).unwrap();
        let began = Instant::now();
        let mut got = [0; 16];
        reader.read_exact(&mut got).unwrap();
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(got, body[tail as usize..]);
        d.cancel();
    }

    #[test]
    fn cancellation_wakes_readers_without_waiting_for_the_socket() {
        let server = Server::new(bytes(4096), Mode::Stall);
        let d = Download::start_with(&server.url, &tls(), None, Duration::from_secs(3), None);
        let mut reader = d.reader();
        reader.read_exact(&mut [0; 16]).unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            tx.send(reader.read(&mut [0; 1]).unwrap_err().kind())
                .unwrap()
        });
        let began = Instant::now();
        while !d.waiting() {
            assert!(began.elapsed() < Duration::from_secs(1));
            std::thread::yield_now();
        }
        d.cancel();
        assert_eq!(
            rx.recv_timeout(Duration::from_millis(200)).unwrap(),
            io::ErrorKind::ConnectionAborted
        );
    }

    #[test]
    fn empty_reads_backward_cache_and_storage_failure() {
        let d = Download::for_test(b"abcdef", false);
        let mut reader = d.reader();
        assert_eq!(reader.read(&mut []).unwrap(), 0);
        let mut got = [0; 3];
        reader.read_exact(&mut got).unwrap();
        reader.seek(SeekFrom::Start(1)).unwrap();
        reader.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"bcd");
        d.cancel();
        assert_eq!(
            reader.read(&mut got).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
        let d = Download::for_test(b"", false);
        d.0.state.locked().file = Some(std::fs::File::open("Cargo.toml").unwrap());
        let result = receive(&d.0, &b"data"[..], &(0..4), 0, Some(4), false, &mut false);
        let Received::Fatal(error) = result else {
            panic!("storage failure was not fatal");
        };
        d.0.update(|s| s.error = Some(error));
        assert!(d.reader().read(&mut [0; 4]).is_err());
        assert!(!d.failed());
    }

    #[test]
    fn content_ranges_and_size_cap_are_strict() {
        assert_eq!(
            content_range("bytes 17-20/100"),
            Some(ContentRange {
                start: 17,
                end: 21,
                total: Some(100)
            })
        );
        for invalid in [
            "bytes 9-8/100",
            "bytes 0-100/100",
            "bytes 0-18446744073709551615/*",
            "bytes */12",
        ] {
            assert!(content_range(invalid).is_none(), "{invalid}");
        }
        let mut s = State::default();
        assert!(s.size(MAX_FILE + 1).is_err());
        s.size(100).unwrap();
        assert!(s.size(99).is_err());
    }
}
