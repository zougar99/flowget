use crate::model::{filename_from_url, format_bytes, Category, Download};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Hard clamp for parallel segments. the default  help warns against high numbers but the
/// binary exposes no fixed ceiling string/constant; FlowGet caps here (estimated).
pub const MAX_CONNECTIONS: usize = 16;

/// Verified from the original download manager `FUN_0058fd60` @ `0x58fd60`: a connection is only
/// restarted after `FUN_00566940()` reports >= `0x1e` (30) seconds without progress
/// (checks `iVar12 < 0x1e` / `0x1d < iVar12`).
pub const NO_PROGRESS_TIMEOUT_SECS: u64 = 30;

/// Estimated connect timeout (no explicit constant recovered from the decompiled
/// snippets examined). Kept reasonable for http/https.
pub const CONNECT_TIMEOUT_SECS: u64 = 20;

/// Verified from the original download manager `FUN_0058fd60` @ `0x58fd60`: increments the reconnect
/// counter at `*(param_1[0xc82] + 0x184)` and retries only while it is `< 3`
/// (logs "Connection restarted because of timeout (1)/(2)/(3)").
pub const MAX_RECONNECT_RETRIES: u32 = 3;

/// How many connections a host answered well with, at least, per download.
///
/// It is the idea of Prism (`ARCHITECTURE.md` §4.2, "Server connection
/// limits"): a server that refuses a burst of connections (`429`, `503`, or a
/// `403` that comes with a Range request) tells the app how many it can take.
/// That number is remembered for the host — not for the download — so the next
/// file from the same site starts with the number the site accepted, instead of
/// asking again and again with sixteen.
///
/// It only ever goes down, and never below [`MIN_HOST_CONNECTIONS`]: a single
/// bad answer (a captcha page, an expired token) must not lock a host at one
/// connection for ever.
const MIN_HOST_CONNECTIONS: usize = 1;

fn host_limits() -> &'static Mutex<std::collections::HashMap<String, usize>> {
    static LIMITS: OnceLock<Mutex<std::collections::HashMap<String, usize>>> = OnceLock::new();
    LIMITS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// The number of connections this host answered well with, when it is known.
///
/// `None` means "not known": the caller keeps its own number.
pub fn host_limit(url: &str) -> Option<usize> {
    let host = crate::model::host_of(url);
    if host.is_empty() {
        return None;
    }
    let limits = host_limits().lock().ok()?;
    limits.get(&host).copied()
}

/// Records that a host refused a burst of connections.
///
/// `active` is the number of connections that were running when the refusal
/// came: the host is remembered with that number, unless it was already lower.
pub fn lower_host_limit(url: &str, active: usize) {
    let host = crate::model::host_of(url);
    if host.is_empty() {
        return;
    }
    let Ok(mut limits) = host_limits().lock() else {
        return;
    };
    let wanted = active.clamp(MIN_HOST_CONNECTIONS, MAX_CONNECTIONS);
    let entry = limits.entry(host).or_insert(wanted);
    if wanted < *entry {
        *entry = wanted;
    }
}

/// The connections a download may use: the settings of the user, cut to what
/// the host is known to accept.
pub fn connections_for(url: &str, wanted: usize) -> usize {
    let wanted = wanted.clamp(1, MAX_CONNECTIONS);
    wanted.min(host_limit(url).unwrap_or(MAX_CONNECTIONS))
}

/// The limit that the window shows in the status bar (for the tests and for a
/// future "forget the limits" button).
pub fn host_limits_snapshot() -> Vec<(String, usize)> {
    let Ok(limits) = host_limits().lock() else {
        return Vec::new();
    };
    let mut all: Vec<(String, usize)> = limits.iter().map(|(k, v)| (k.clone(), *v)).collect();
    all.sort();
    all
}

/// Drops every remembered host limit (a "reset" in the settings, and the tests
/// need a clean table).
pub fn clear_host_limits() {
    if let Ok(mut limits) = host_limits().lock() {
        limits.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveStatus {
    Running,
    Paused,
    Complete,
    Error,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct LiveProgress {
    pub downloaded: u64,
    pub total: u64,
    pub speed: f64,
    pub status: LiveStatus,
    pub error: Option<String>,
    pub connections: usize,
    /// The `Last-Modified` of the answer (seconds since 1970), when the
    /// server gave one: the app writes it on the finished file when the
    /// download asks for `remote_time` (aria2's `--remote-time`).
    pub remote_modified: Option<i64>,
    /// The SHA-256 of the finished file, taken *while* the pieces were
    /// joined (no second read). The app keeps it as the fingerprint of the
    /// download.
    pub sha256: Option<String>,
    /// The SHA-256 the *server* announced in `Digest: sha-256=…`. The app
    /// compares it with [`LiveProgress::sha256`]; a difference means a
    /// mirror, a cache or a proxy served another file.
    pub expected_sha256: Option<String>,
}

impl Default for LiveProgress {
    fn default() -> Self {
        Self {
            downloaded: 0,
            total: 0,
            speed: 0.0,
            status: LiveStatus::Running,
            error: None,
            connections: 1,
            remote_modified: None,
            sha256: None,
            expected_sha256: None,
        }
    }
}

/// What the app sends with its requests: the browser it pretends to be, the
/// cookies of the site and the proxy.
///
/// Some sites only give their files to a browser that is already connected
/// (a session, a login), so the cookies can be written by the user for each
/// download.
#[derive(Clone, Debug, Default)]
pub struct RequestProfile {
    /// The browser the app pretends to be. Empty means the usual one.
    pub user_agent: String,
    /// The cookies that are sent with the request.
    pub cookies: String,
    /// The proxy ("host:port" or "http://host:port").
    pub proxy: String,
    /// The login of the site ("user:password"), sent as a Basic header.
    pub auth: String,
}

impl RequestProfile {
    /// The browser string that is used.
    pub fn agent(&self) -> String {
        let value = self.user_agent.trim();
        if value.is_empty() {
            default_user_agent()
        } else {
            value.to_string()
        }
    }
}

/// The browser string of the app. Some servers answer 403 when the client
/// is not a browser, so the app does not present itself as an unknown program.
pub fn default_user_agent() -> String {
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/126.0.0.0 Safari/537.36"
        .to_string()
}

/// How many parallel connections to use and how fast they may run.
#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub connections: usize,
    pub speed_limit_kbps: u32,
    /// What the requests carry.
    pub profile: RequestProfile,
    /// The download stops by itself when it reaches this size.
    pub stop_at_bytes: Option<u64>,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            connections: 8,
            speed_limit_kbps: 0,
            profile: RequestProfile::default(),
            stop_at_bytes: None,
        }
    }
}

/// The bucket that keeps the speed of a download under a limit.
///
/// The limit can be changed while the download runs: it is read every time
/// a piece of data is counted, so the speed follows the setting at once.
pub struct Throttle {
    inner: Mutex<ThrottleInner>,
    /// The limit in bytes per second. Zero means "as fast as possible".
    rate: Arc<AtomicU64>,
}

struct ThrottleInner {
    /// When the counting started.
    start: Instant,
    /// The bytes that were counted since then.
    bytes: u64,
}

impl Throttle {
    fn new(limit_kbps: u32) -> Self {
        Self {
            inner: Mutex::new(ThrottleInner {
                start: Instant::now(),
                bytes: 0,
            }),
            rate: Arc::new(AtomicU64::new(limit_kbps as u64 * 1024)),
        }
    }

    /// Changes the limit while the download runs.
    fn set_rate(&self, limit_kbps: u32) {
        let new_rate = limit_kbps as u64 * 1024;
        let old = self.rate.swap(new_rate, Ordering::Relaxed);
        if old == new_rate {
            // The same limit again (the UI sets it every frame): the bucket
            // keeps its accounting, otherwise the rate limiter is reset four
            // times a second and lets a burst through.
            return;
        }
        // The counting starts again, so the bytes of the old limit do not
        // count for the new one.
        if let Ok(mut inner) = self.inner.lock() {
            inner.start = Instant::now();
            inner.bytes = 0;
        }
    }

    /// The limit of the bucket, in KB/s.
    fn limit_kbps(&self) -> u32 {
        (self.rate.load(Ordering::Relaxed) / 1024) as u32
    }

    /// Counts the bytes that were fetched and waits, when the download is
    /// faster than the limit.
    fn account(&self, count: u64, pause: &AtomicBool, cancel: &AtomicBool) {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let wait = {
            let mut inner = match self.inner.lock() {
                Ok(inner) => inner,
                Err(_) => return,
            };
            inner.bytes += count;
            // The time the whole download needs at this speed.
            let expected = inner.bytes as f64 / rate as f64;
            let elapsed = inner.start.elapsed().as_secs_f64();
            (expected - elapsed).max(0.0)
        };
        if wait <= 0.0 {
            return;
        }
        // The wait is cut into small pieces, so a pause is quick.
        let mut left = wait;
        while left > 0.0 {
            if cancel.load(Ordering::Relaxed) || pause.load(Ordering::Relaxed) {
                return;
            }
            let piece = left.min(0.05);
            thread::sleep(Duration::from_secs_f64(piece));
            left -= piece;
        }
    }
}

/// The bucket of the whole app: the limit that every download shares.
///
/// It is the limit of the "all the downloads together" of the settings.
static GLOBAL_THROTTLE: OnceLock<Throttle> = OnceLock::new();

fn global_throttle() -> &'static Throttle {
    GLOBAL_THROTTLE.get_or_init(|| Throttle::new(0))
}

/// The limit of all the downloads together, in KB/s. Zero means no limit.
pub fn set_global_limit(limit_kbps: u32) {
    global_throttle().set_rate(limit_kbps);
}

/// The limit of all the downloads together, in KB/s.
pub fn global_limit_kbps() -> u32 {
    global_throttle().limit_kbps()
}

pub struct TaskRuntime {
    pub pause: AtomicBool,
    pub cancel: AtomicBool,
    progress: Mutex<LiveProgress>,
    throttle: Throttle,
    /// The pieces of the file, when it is cut into many parts.
    segments: Mutex<Option<SegmentPlan>>,
}

/// The pieces of a file that is cut into parts.
///
/// The map of the pieces is what the window shows under the progress bar:
/// every small block is a part of the file, and it is green when that part
/// is already there (the way FlowGet draws it).
enum SegmentPlan {
    /// One file that is not cut: the map is a single block that grows with the
    /// bytes on disk (`len` is the total, or 0 while the server has not said
    /// it).
    Single { path: PathBuf, len: u64 },
    /// A download in pieces. The plan is the live one: a piece that is cut
    /// while the download runs appears as two blocks on the next redraw.
    Cut { plan: Arc<Plan>, target: PathBuf },
}

/// The state of one piece of the file.
#[derive(Clone, Copy, Debug)]
pub struct SegmentState {
    /// The first byte of the piece in the file.
    pub start: u64,
    /// The size of the piece.
    pub len: u64,
    /// The bytes that are already there.
    pub done: u64,
}

impl TaskRuntime {
    /// Changes the limit of this download while it runs.
    pub fn set_limit_kbps(&self, limit_kbps: u32) {
        self.throttle.set_rate(limit_kbps);
    }

    /// The limit of this download, in KB/s.
    pub fn limit_kbps(&self) -> u32 {
        self.throttle.limit_kbps()
    }
    fn new(options: EngineOptions) -> Self {
        Self {
            pause: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            progress: Mutex::new(LiveProgress {
                connections: options.connections.max(1),
                ..Default::default()
            }),
            throttle: Throttle::new(options.speed_limit_kbps),
            segments: Mutex::new(None),
        }
    }

    /// The pieces of the file and how much of them is already there.
    ///
    /// The list is empty when the file is not cut into parts.
    pub fn segment_states(&self) -> Vec<SegmentState> {
        let Ok(guard) = self.segments.lock() else {
            return Vec::new();
        };
        match guard.as_ref() {
            None => Vec::new(),
            Some(SegmentPlan::Single { path, len }) => {
                let done = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                vec![SegmentState {
                    start: 0,
                    len: (*len).max(done),
                    done,
                }]
            }
            Some(SegmentPlan::Cut { plan, target }) => plan
                .parts()
                .into_iter()
                .map(|(start, end, part)| {
                    let len = end.saturating_sub(start) + 1;
                    let done = part_len(target, part).min(len);
                    SegmentState { start, len, done }
                })
                .collect(),
        }
    }

    /// Keeps the pieces of the file, so the window can draw the map of them.
    fn set_segments(&self, plan: SegmentPlan) {
        if let Ok(mut guard) = self.segments.lock() {
            *guard = Some(plan);
        }
    }

    pub fn snapshot(&self) -> LiveProgress {
        self.progress.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn request_pause(&self) {
        self.pause.store(true, Ordering::SeqCst);
    }

    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.pause.store(false, Ordering::SeqCst);
    }

    fn account(&self, count: u64) {
        // The limit of the file, then the limit that all the files share.
        self.throttle.account(count, &self.pause, &self.cancel);
        global_throttle().account(count, &self.pause, &self.cancel);
    }
}

fn update_live<F: FnOnce(&mut LiveProgress)>(rt: &Arc<TaskRuntime>, f: F) {
    if let Ok(mut guard) = rt.progress.lock() {
        f(&mut guard);
    }
}

/// The referrer of a capture, when it is a real address. The browser sends the
/// page the link was on; the app keeps it in `Download.description`.
fn http_referrer(value: &str) -> Option<&str> {
    let value = value.trim();
    if value.starts_with("http://") || value.starts_with("https://") {
        Some(value)
    } else {
        None
    }
}

/// A GET request that carries the referrer of the page, when there is one.
/// Some CDNs (googlevideo and others) refuse a request without it.
fn get_with_referrer(agent: &ureq::Agent, url: &str, referrer: &str) -> ureq::Request {
    let request = agent.get(url);
    match http_referrer(referrer) {
        Some(referrer) => request.set("Referer", referrer),
        None => request,
    }
}

/// The same request, with the cookies of the site when there are any.
fn get_with_profile(
    agent: &ureq::Agent,
    url: &str,
    referrer: &str,
    profile: &RequestProfile,
) -> ureq::Request {
    let request = get_with_referrer(agent, url, referrer);
    let cookies = profile.cookies.trim();
    let request = if cookies.is_empty() {
        request
    } else {
        request.set("Cookie", cookies)
    };
    let auth = profile.auth.trim();
    if auth.is_empty() {
        request
    } else {
        request.set("Authorization", &basic_auth(auth))
    }
}

/// The `Authorization` header of a `user:password` login (Basic).
fn basic_auth(credentials: &str) -> String {
    format!("Basic {}", base64_encode(credentials.trim().as_bytes()))
}

/// Base64, the encoding of the Basic header.
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let bits = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((bits >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((bits >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[((bits >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(bits & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// The agent that fetches the files. It carries the browser the app pretends
/// to be and, when the user gave one, the proxy.
fn build_agent_with(read_timeout: u64, profile: &RequestProfile) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout_read(Duration::from_secs(read_timeout))
        .redirects(8)
        .user_agent(&profile.agent());
    let proxy = profile.proxy.trim();
    if !proxy.is_empty() {
        let address = if proxy.starts_with("http://") || proxy.starts_with("https://") {
            proxy.to_string()
        } else {
            format!("http://{proxy}")
        };
        if let Ok(proxy) = ureq::Proxy::new(&address) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build()
}

fn build_agent(read_timeout: u64) -> ureq::Agent {
    build_agent_with(read_timeout, &RequestProfile::default())
}

/// The agent of the download requests: the redirects are followed by hand, so
/// the cookies of the session survive them.
fn build_agent_manual(read_timeout: u64, profile: &RequestProfile) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout_read(Duration::from_secs(read_timeout))
        .redirects(0)
        .user_agent(&profile.agent());
    let proxy = profile.proxy.trim();
    if !proxy.is_empty() {
        let address = if proxy.starts_with("http://") || proxy.starts_with("https://") {
            proxy.to_string()
        } else {
            format!("http://{proxy}")
        };
        if let Ok(proxy) = ureq::Proxy::new(&address) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build()
}

/// True when the address is a DASH manifest (`.mpd`). The app refuses it with a
/// sentence: saving the XML as if it were the video was a bug of the first
/// versions.
pub fn is_dash_manifest(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase()
        .ends_with(".mpd")
}

/// Why a download request failed.
///
/// `ureq` cannot be asked to build one of these (its fields are private), and
/// the caller needs the status, the `Retry-After` and the `Content-Range` of
/// the answer: a small enum of our own keeps all three.
enum FetchError {
    Status {
        code: u16,
        retry_after: Option<u64>,
        content_range_total: Option<u64>,
    },
    Transport(String),
}

/// A GET that follows the redirects itself.
///
/// `ureq` drops the `Cookie` header on every redirect (so a session is not
/// leaked to another host), but a CDN that hands the file over after a `302`
/// needs that cookie. The referrer and the byte range are re-applied on every
/// hop for the same reason.
fn fetch_following(
    agent: &ureq::Agent,
    url: &str,
    referrer: &str,
    profile: &RequestProfile,
    range: Option<&str>,
) -> Result<ureq::Response, FetchError> {
    let mut current = url.to_string();
    for _ in 0..10 {
        let mut request = get_with_profile(agent, &current, referrer, profile);
        if let Some(range) = range {
            request = request.set("Range", range);
        }
        match request.call() {
            Ok(response) => {
                if is_redirect(response.status()) {
                    if let Some(next) = redirect_target(&response, &current) {
                        current = next;
                        continue;
                    }
                }
                return Ok(response);
            }
            Err(ureq::Error::Status(code, response)) => {
                if is_redirect(code) {
                    if let Some(next) = redirect_target(&response, &current) {
                        current = next;
                        continue;
                    }
                }
                return Err(FetchError::Status {
                    code,
                    retry_after: response.header("Retry-After").and_then(retry_after_seconds),
                    content_range_total: response
                        .header("Content-Range")
                        .and_then(parse_content_range_total),
                });
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(FetchError::Transport(t.to_string()));
            }
        }
    }
    Err(FetchError::Transport("Too many redirects.".to_string()))
}

fn is_redirect(code: u16) -> bool {
    matches!(code, 301 | 302 | 303 | 307 | 308)
}

fn redirect_target(response: &ureq::Response, current: &str) -> Option<String> {
    let location = response.header("Location")?.trim();
    if location.is_empty() {
        return None;
    }
    resolve_url(&origin_of(current), current, location)
}

pub fn spawn(task: Download, options: EngineOptions) -> (Arc<TaskRuntime>, thread::JoinHandle<()>) {
    let rt = Arc::new(TaskRuntime::new(options.clone()));
    let worker_rt = rt.clone();
    let handle = thread::spawn(move || {
        run(task, worker_rt, options);
    });
    (rt, handle)
}

// ---------------------------------------------------------------------------
// Segment bookkeeping
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct SegRange {
    start: u64,
    end: u64, // inclusive
}

impl SegRange {
    fn len(self) -> u64 {
        self.end.saturating_sub(self.start) + 1
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PartMeta {
    url: String,
    total: u64,
    segments: Vec<SegRange>,
    /// The `ETag` of the response that started the parts. It is what tells a
    /// file that was regenerated on the server from the one that was cut here.
    #[serde(default)]
    etag: Option<String>,
    /// The `Last-Modified` of the same response (used when there is no ETag).
    #[serde(default)]
    last_modified: Option<String>,
}

/// What a ranged probe learned about the file.
#[derive(Clone, Debug, Default)]
struct RangeProbe {
    total: u64,
    resumable: bool,
    etag: Option<String>,
    last_modified: Option<String>,
    /// The date of the file on the server (seconds since 1970), from the
    /// `Last-Modified` of the probe. It is what `--remote-time` writes on the
    /// finished file.
    remote_modified: Option<i64>,
    /// The SHA-256 the server announced in `Digest: sha-256=…`, when it did.
    /// Most servers do not (it costs them a full read of the file), but the
    /// mirrors of a big project sometimes do — and then a download can be
    /// checked without a local read.
    digest_sha256: Option<String>,
}

/// True when the version of the file on the server is still the one the parts
/// were made from.
///
/// Only a validator that both sides have is compared: a server that drops its
/// `ETag` must not throw away the parts of a download that is still the same.
fn same_file_version(probe: &RangeProbe, meta: &PartMeta) -> bool {
    if let (Some(old), Some(new)) = (meta.etag.as_deref(), probe.etag.as_deref()) {
        if old != new {
            return false;
        }
    }
    if let (Some(old), Some(new)) = (
        meta.last_modified.as_deref(),
        probe.last_modified.as_deref(),
    ) {
        if old != new {
            return false;
        }
    }
    true
}

fn sidecar(target: &Path, suffix: &str) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "download".into());
    name.push(suffix);
    target.with_file_name(name)
}

fn meta_path(target: &Path) -> PathBuf {
    sidecar(target, ".flowget.json")
}

fn part_path(target: &Path, index: usize) -> PathBuf {
    sidecar(target, &format!(".flowget-part{index}"))
}

fn load_meta(target: &Path) -> Option<PartMeta> {
    let text = fs::read_to_string(meta_path(target)).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_meta(target: &Path, meta: &PartMeta) {
    if let Ok(text) = serde_json::to_string(meta) {
        let _ = fs::write(meta_path(target), text);
    }
}

fn part_len(target: &Path, index: usize) -> u64 {
    fs::metadata(part_path(target, index))
        .map(|m| m.len())
        .unwrap_or(0)
}

fn cleanup_parts(target: &Path, count: usize) {
    for index in 0..count {
        let _ = fs::remove_file(part_path(target, index));
    }
    // A tail of a cut is past the number of planned pieces and the sidecar does
    // not know it: every part that exists is removed, up to the ceiling of a
    // plan (`MAX_PARTS`), so no stray part is left next to a finished or
    // cancelled file.
    // (No `break` on a missing one: a tail can be numbered past a planned
    // piece that a pause left empty, so a gap proves nothing.)
    for index in count..MAX_PARTS + 1 {
        let _ = fs::remove_file(part_path(target, index));
    }
    let _ = fs::remove_file(meta_path(target));
}

/// The pieces of a download: more of them than there are connections, so a
/// slow piece never leaves a connection idle while another one finishes the
/// whole file alone (the idea of the dynamic segmentation of IDM, with a fixed
/// plan that a resume can keep).
///
/// A chunk is never smaller than 1 MiB (except for a small file), and never
/// larger than what two connections would take: the last connection of a big
/// file is then not left with a huge tail.
fn plan_ranges(total: u64, connections: usize) -> Vec<SegRange> {
    if total == 0 {
        return Vec::new();
    }
    let base = connections.clamp(1, MAX_CONNECTIONS) as u64;
    let two_mib = 2 * 1024 * 1024u64;
    let wanted = (total / two_mib).clamp(base, base * 4).min(64);
    let chunk = (total + wanted - 1) / wanted.max(1);
    let mut ranges = Vec::new();
    let mut start = 0u64;
    while start < total {
        let end = (start + chunk - 1).min(total - 1);
        ranges.push(SegRange { start, end });
        start = end + 1;
    }
    ranges
}

/// The most pieces a download can be cut into (the plan of a big file).
const MAX_PARTS: usize = 64;

/// The plan of a download that hands its pieces out while it runs.
///
/// It is the idea of Prism (`ARCHITECTURE.md` §4.2: "a connection that has
/// finished its piece takes the largest piece left and cuts it in two") and the
/// idea IDM is known for: a connection that is faster than its neighbours does
/// not sit idle while the slowest piece finishes the file alone.
///
/// How it works here:
///
/// * the planned pieces are handed out one by one to the workers that ask;
/// * when no planned piece is left, a free worker takes the **widest piece
///   that is still running** and cuts what is *left of it* in two: the second
///   half becomes a part file of its own and the worker starts it at once.
///
/// A part file is never moved or rewritten, so a resume still finds it, and a
/// part number is always one fixed range of the file. The end of a running
/// piece is an `AtomicU64` that its worker re-reads with every block of 64 KiB:
/// a worker that was cut stops at the new end. If it had already read past that
/// end, it truncates its own part file — the bytes it lost are the tail that
/// the other worker is fetching, so nothing is missing.
struct Plan {
    /// The first byte of every planned piece.
    start: Vec<u64>,
    /// The last byte of every planned piece: it moves down when the piece is
    /// cut, never up.
    end: Vec<Arc<AtomicU64>>,
    /// The part files that cuts created, in the order they were cut.
    tails: Mutex<Vec<Span>>,
    /// The pieces that are still waiting for a worker, and the ones that are
    /// running right now (a running piece can be cut, a waiting one is taken
    /// whole).
    state: Mutex<Queues>,
    /// The next part number a cut takes (the planned count, then one more per
    /// cut).
    next_part: AtomicUsize,
}

#[derive(Default)]
struct Queues {
    open: std::collections::BTreeSet<usize>,
    running: std::collections::BTreeSet<usize>,
}

/// A tail: the second half of a piece that was cut, and its part file.
#[derive(Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
    part: usize,
}

/// The work a worker does for one part file: a range that nobody else writes.
struct PieceJob {
    /// The planned piece this job belongs to (the head), for the bookkeeping.
    index: usize,
    /// The number of the part file the job writes.
    part: usize,
    /// The first byte of the job in the file.
    start: u64,
    /// Where the job stops: a shared end for a head (it can move down), a
    /// constant for a tail.
    end: End,
}

/// Where a worker reads the last byte of its part.
enum End {
    /// A head: another worker may pull this end down while it runs.
    Shared(Arc<AtomicU64>),
    /// A tail: nobody else touches it.
    Fixed(u64),
}

impl End {
    fn value(&self) -> u64 {
        match self {
            End::Shared(end) => end.load(Ordering::SeqCst),
            End::Fixed(end) => *end,
        }
    }
}

impl Plan {
    /// The plan of a fresh download: every piece is open.
    ///
    /// Only the tests use it; a real download goes through [`Plan::for_resume`]
    /// so that a run that starts again on an existing set of part files does
    /// not re-fetch the pieces that are already there.
    #[cfg(test)]
    fn new(ranges: &[SegRange]) -> Self {
        Self::new_at(ranges, None)
    }

    /// The same plan, with the piece files already on disk taken out of the
    /// open queue.
    ///
    /// A piece whose part file already has its full length has nothing to
    /// fetch: marking it open made a resumed download hand it to a worker that
    /// then wrote nothing (the worker sees `have >= length_now` and returns at
    /// once), and, worse, made "the widest running piece" a piece that was
    /// already done, which is a cut that cannot happen. The file is read to
    /// decide - a resume already trusts these part files, the merge checks
    /// their length before the file is built.
    fn for_resume(ranges: &[SegRange], target: &Path) -> Self {
        Self::new_at(ranges, Some(target))
    }

    fn new_at(ranges: &[SegRange], target: Option<&Path>) -> Self {
        let mut open = std::collections::BTreeSet::new();
        for (index, range) in ranges.iter().enumerate() {
            // Without a target every piece is open (a fresh download, and the
            // tests); with one, a piece whose part file already has its full
            // length has nothing to fetch.
            let done = target
                .map(|target| part_len(target, index) >= range.len())
                .unwrap_or(false);
            if !done {
                open.insert(index);
            }
        }
        Self {
            start: ranges.iter().map(|range| range.start).collect(),
            end: ranges
                .iter()
                .map(|range| Arc::new(AtomicU64::new(range.end)))
                .collect(),
            tails: Mutex::new(Vec::new()),
            state: Mutex::new(Queues {
                open,
                running: std::collections::BTreeSet::new(),
            }),
            next_part: AtomicUsize::new(ranges.len()),
        }
    }

    /// How many bytes of a planned piece are still to come: from its current
    /// end back to its first byte.
    fn len(&self, index: usize) -> u64 {
        let end = self.end[index].load(Ordering::SeqCst);
        end.saturating_sub(self.start[index]) + 1
    }

    /// Every part file of the download as `(start, end, part)`, sorted by the
    /// first byte. It is what the merge reads and what the map in the window
    /// draws.
    fn parts(&self) -> Vec<(u64, u64, usize)> {
        let mut all: Vec<(u64, u64, usize)> = Vec::new();
        for (index, start) in self.start.iter().enumerate() {
            let end = self.end[index].load(Ordering::SeqCst);
            if end >= *start {
                all.push((*start, end, index));
            }
        }
        if let Ok(tails) = self.tails.lock() {
            for span in tails.iter() {
                all.push((span.start, span.end, span.part));
            }
        }
        all.sort_by_key(|(start, _, _)| *start);
        all
    }

    /// A worker has finished with the planned piece `index`: it can no longer
    /// be cut.
    fn release(&self, index: usize) {
        if let Ok(mut state) = self.state.lock() {
            state.running.remove(&index);
        }
    }
}

/// The task of one worker: a piece of the file to write, or `None` when every
/// byte already has a worker.
///
/// The planned pieces go first, whole. When they are all handed out, the widest
/// piece that is still running is cut: what is left of it (the part file is
/// read to know what has already arrived) is divided in two, the second half
/// goes to this worker now, and the end of the first half moves down so its
/// worker stops there.
fn next_piece(plan: &Plan, target: &Path) -> Option<PieceJob> {
    let mut state = plan.state.lock().ok()?;
    // 1. A planned piece nobody has taken yet: handed out whole.
    if let Some(index) = state.open.iter().next().copied() {
        state.open.remove(&index);
        state.running.insert(index);
        return Some(PieceJob {
            index,
            part: index,
            start: plan.start[index],
            end: End::Shared(plan.end[index].clone()),
        });
    }
    // 2. Nothing is waiting: the widest running piece is cut. Its own worker
    //    keeps the first half, and this worker starts the second one.
    //
    //    The candidates are sorted by what is left to fetch for them right
    //    now, and the first that is worth a cut (at least two [`MIN_SPLIT`])
    //    is taken: the widest piece may be a piece whose worker is already at
    //    its end, and the worker below it can still be cut.
    let mut candidates: Vec<(u64, usize)> = state
        .running
        .iter()
        .map(|index| {
            (
                plan.len(*index).saturating_sub(part_len(target, *index)),
                *index,
            )
        })
        .collect();
    candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let (remaining, widest) = candidates
        .into_iter()
        .find(|(remaining, _)| *remaining >= 2 * MIN_SPLIT)?;
    let start = plan.start[widest];
    let end = plan.end[widest].load(Ordering::SeqCst);
    let have = part_len(target, widest);
    // A file never grows more than `MAX_PARTS` part files, however long it
    // runs: the map in the window and the sidecar of a resume both have a
    // ceiling. The check comes first: a head that was shortened with no tail
    // to fetch its second half would lose bytes.
    if plan.next_part.load(Ordering::SeqCst) >= MAX_PARTS {
        return None;
    }
    let mid = start + have + remaining / 2;
    // The first half stops before the middle; its worker sees it on its next
    // block. The tail starts at the middle: the two ranges meet with no gap
    // and no byte in two parts.
    //
    // A worker that has already written past the middle (a block in flight
    // when the cut was decided) keeps its bytes, and the cut is not made: the
    // piece is simply not cut, and the file still ends right.
    let written = part_len(target, widest);
    if written >= mid.saturating_sub(start) {
        return None;
    }
    plan.end[widest].store(mid - 1, Ordering::SeqCst);
    let part = plan.next_part.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut tails) = plan.tails.lock() {
        tails.push(Span {
            start: mid,
            end,
            part,
        });
    }
    Some(PieceJob {
        index: widest,
        part,
        start: mid,
        end: End::Fixed(end),
    })
}

/// The smallest piece that is worth cutting in two: 512 KiB, the number of
/// Prism (`ARCHITECTURE.md` §4.2, "split only if the piece is larger than
/// 512 KiB").
const MIN_SPLIT: u64 = 512 * 1024;

/// The simple plan of the old engine: one piece per connection. It is kept for
/// the tests (the downloads use [`plan_ranges`]).
#[cfg(test)]
fn split_ranges(total: u64, connections: usize) -> Vec<SegRange> {
    let count = connections.clamp(1, MAX_CONNECTIONS) as u64;
    if total == 0 {
        return Vec::new();
    }
    let chunk = total / count;
    let mut ranges = Vec::new();
    let mut start = 0u64;
    for index in 0..count {
        let end = if index + 1 == count {
            total
        } else {
            start + chunk
        };
        if end > start {
            ranges.push(SegRange {
                start,
                end: end - 1,
            });
        }
        start = end;
    }
    ranges
}

fn parse_content_range_total(value: &str) -> Option<u64> {
    let slash = value.rsplit('/').next()?.trim();
    if slash == "*" {
        return None;
    }
    slash.parse::<u64>().ok()
}

/// The date of a `Last-Modified` header, as seconds since 1970.
///
/// The header is an HTTP-date (`Wed, 21 Oct 2015 07:28:00 GMT`), which is
/// always English and always GMT, so it can be parsed without the locale of
/// the machine. The result is what `--remote-time` (aria2) writes on the
/// finished file.
pub fn parse_http_date(value: &str) -> Option<i64> {
    let value = value.trim();
    // Drop the day name ("Wed, "): it is not needed and its abbreviation is
    // not stable in every server.
    let rest = value
        .split_once(',')
        .map(|(_, r)| r.trim())
        .unwrap_or(value);
    let mut parts = rest.split_whitespace();
    let day: u32 = parts.next()?.parse().ok()?;
    let month = match parts.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i32 = parts.next()?.parse().ok()?;
    let clock = parts.next()?;
    let mut clock = clock.split(':');
    let hour: u32 = clock.next()?.parse().ok()?;
    let minute: u32 = clock.next()?.parse().ok()?;
    let second: u32 = clock.next()?.parse().ok()?;
    let date = chrono::NaiveDate::from_ymd_opt(year, month, day)?;
    let time = chrono::NaiveTime::from_hms_opt(hour, minute, second)?;
    Some(date.and_time(time).and_utc().timestamp())
}

/// The SHA-256 a `Digest` header announces, if it announces one.
///
/// The shape is `sha-256=<base64>` (RFC 3230: several digests, comma
/// separated). Only `sha-256` is read; a server that gives `md5` only is
/// ignored, because the app compares a SHA-256 and nothing else.
pub fn parse_digest_sha256(value: &str) -> Option<String> {
    for part in value.split(',') {
        // A part with no `=` is not a digest: it is skipped, not the end of
        // the loop (a server that appends a comment would otherwise hide its
        // own hash).
        let Some((name, encoded)) = part.split_once('=') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        if name != "sha-256" && name != "sha256" {
            continue;
        }
        let encoded = encoded.trim().trim_matches('"');
        // The digest of RFC 3230 is base64, but some servers already send the
        // hex of the SHA-256: both are accepted.
        if encoded.len() == 64 && encoded.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(encoded.to_ascii_lowercase());
        }
        // A value that is not 32 bytes is not the hash of this file: the next
        // part of the header is looked at instead of giving up.
        if let Some(hex) = base64_to_hex(encoded) {
            return Some(hex);
        }
    }
    None
}

/// Turns what the user typed in "Checksum" into the hex of a SHA-256.
///
/// Three shapes are accepted, because a checksum is copied from a page that
/// does not say which one it is:
///
/// * the 64 hex of the digest (`2cf24dba…`), the usual one;
/// * a `Digest` line (`sha-256=lpJNul+wow4m…`), what a server prints;
/// * the bare base64 of the digest, which is what `Digest` carries.
///
/// Anything else is kept as it was typed (trimmed): the comparison fails and
/// the app says so, which is better than silently dropping what the user
/// asked to check.
pub fn normalize_checksum(value: &str) -> String {
    let text = value.trim();
    if text.is_empty() {
        return String::new();
    }
    // `TYPE=…` of RFC 3230: only a SHA-256 is read; a full `Digest` header can
    // carry several digests, comma separated.
    if text.contains('=') {
        if let Some(hex) = parse_digest_sha256(text) {
            return hex;
        }
    }
    let lower = text.to_ascii_lowercase();
    if lower.len() == 64 && lower.chars().all(|c| c.is_ascii_hexdigit()) {
        return lower;
    }
    // The bare base64 of a 32-byte digest (44 characters with padding).
    let stripped = text.trim_matches('"');
    if stripped.len() == 44 && stripped.ends_with('=') {
        if let Some(hex) = base64_to_hex(stripped) {
            return hex;
        }
    }
    text.to_string()
}

/// Base64 → hex. Only what a digest header can carry: no line breaks, no
/// padding rules beyond the two `=` at the end.
fn base64_to_hex(encoded: &str) -> Option<String> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut count = 0u8;
    let mut bytes = Vec::with_capacity(32);
    for symbol in encoded.bytes() {
        if symbol == b'=' {
            break;
        }
        let value = TABLE.iter().position(|c| *c == symbol)? as u32;
        bits = (bits << 6) | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    if bytes.len() != 32 {
        return None;
    }
    let mut hex = String::with_capacity(64);
    for byte in bytes {
        hex.push_str(&format!("{byte:02x}"));
    }
    Some(hex)
}

/// The first byte of a `Content-Range` answer ("bytes 200-1000/67589").
fn parse_content_range_start(value: &str) -> Option<u64> {
    let rest = value.trim().strip_prefix("bytes")?.trim();
    let range = rest.split('/').next()?.trim();
    let start = range.split('-').next()?.trim();
    if start == "*" {
        return None;
    }
    start.parse::<u64>().ok()
}

fn filename_from_disposition(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    if let Some(index) = lower.find("filename*=") {
        let rest = &value[index + 10..];
        let encoded = rest.trim_matches(['"', ' ']);
        let encoded = encoded.split("''").nth(1).unwrap_or(encoded);
        let name = filename_from_url(&format!("https://host/{encoded}"));
        if !name.is_empty() && name != "download.bin" {
            return Some(name);
        }
    }
    if let Some(index) = lower.find("filename=") {
        let rest = &value[index + 9..];
        let raw = rest.split(';').next().unwrap_or(rest).trim();
        let raw = raw.trim_matches('"').trim();
        if !raw.is_empty() {
            return Some(raw.to_string());
        }
    }
    None
}

/// Ask the server what it has without downloading the whole file.
pub struct Probe {
    pub total: u64,
    pub resumable: bool,
    pub filename: Option<String>,
}

/// The sentence a failed fetch gives the user.
///
/// A refusal here does **not** teach the host limit: this is one request, and a
/// `429` to a single request is a rate limit or a captcha, not a statement
/// about how many connections the host accepts. Only a refusal that came while
/// a burst of connections was open (`download_segment`) changes the table.
fn fetch_message(error: FetchError, prefix: &str) -> String {
    match error {
        FetchError::Status { code, .. } => match code {
            404 => "The file was not found on the server (404).".to_string(),
            401 | 403 => "The server refused access to this file.".to_string(),
            416 => "The server cannot continue this partial download.".to_string(),
            _ => format!("The server answered with an error ({code})."),
        },
        FetchError::Transport(message) => {
            format!("{prefix}: {}", friendly_transport(&message))
        }
    }
}

pub fn probe(url: &str, referrer: &str, profile: &RequestProfile) -> Result<Probe, String> {
    let agent = build_agent_manual(NO_PROGRESS_TIMEOUT_SECS, profile);
    let response = fetch_following(&agent, url, referrer, profile, Some("bytes=0-0"))
        .map_err(|error| fetch_message(error, "Could not reach the server"))?;

    let status = response.status();
    let total = if status == 206 {
        response
            .header("Content-Range")
            .and_then(parse_content_range_total)
            .unwrap_or(0)
    } else {
        response
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    let filename = response
        .header("Content-Disposition")
        .and_then(filename_from_disposition);
    Ok(Probe {
        total,
        resumable: status == 206,
        filename,
    })
}

// ---------------------------------------------------------------------------
// Main worker
// ---------------------------------------------------------------------------

fn run(task: Download, rt: Arc<TaskRuntime>, options: EngineOptions) {
    let path = task.path();
    if let Some(parent) = path.parent() {
        if !parent.is_dir() {
            if let Err(err) = fs::create_dir_all(parent) {
                update_live(&rt, |p| {
                    p.status = LiveStatus::Error;
                    p.error = Some(format!("Cannot create the save folder: {err}"));
                });
                return;
            }
        }
    }

    // The mirrors are tried one after the other: when the main address does
    // not answer, the file is looked for in the next one. The file that is
    // already on the disk is never thrown away, so a download that was
    // interrupted continues where it stopped.
    let addresses = address_list(&task);
    let last = addresses.len().saturating_sub(1);
    for (index, address) in addresses.into_iter().enumerate() {
        let mut attempt = task.clone();
        attempt.url = address.clone();
        run_once(attempt, &rt, &options);
        // The file was fetched: nothing else to try.
        let live = rt.snapshot();
        if live.status != LiveStatus::Error {
            return;
        }
        if index < last {
            // The next address is tried: the error of this one is kept, so
            // the user sees why the mirror was used.
            let message = live
                .error
                .clone()
                .unwrap_or_else(|| "The address did not answer.".to_string());
            update_live(&rt, |p| {
                p.error = Some(format!("{message} — trying the next address…"));
                p.status = LiveStatus::Running;
            });
            // The parts of a segmented download belong to the old address: the
            // metadata and the parts are thrown away so the next address does
            // not continue a file that was cut from another one.
            let planned = load_meta(&path).map(|meta| meta.segments.len());
            match planned {
                Some(count) => cleanup_parts(&path, count),
                None => {
                    let _ = std::fs::remove_file(meta_path(&path));
                }
            }
        }
    }
}

/// The addresses of a download: the main one, then the mirrors.
///
/// The empty ones and the ones that are already in the list are left out, so
/// the same file is never asked twice.
pub fn address_list(task: &Download) -> Vec<String> {
    let mut addresses: Vec<String> = Vec::new();
    for candidate in std::iter::once(&task.url).chain(task.mirrors.iter()) {
        let candidate = candidate.trim();
        if candidate.is_empty() {
            continue;
        }
        if !addresses.iter().any(|a| a == candidate) {
            addresses.push(candidate.to_string());
        }
    }
    addresses
}

/// Keeps what the headers of the answer know about the file: the date of the
/// server (`Last-Modified`) and the digest it announced (`Digest`).
///
/// The app reads them when the download finishes: the date goes on the file
/// (`remote_time`) and the digest is compared with the SHA-256 the app takes
/// while it joins the pieces.
fn announce_headers(rt: &Arc<TaskRuntime>, probe: &RangeProbe) {
    let remote = probe.remote_modified;
    let digest = probe.digest_sha256.clone();
    update_live(rt, |p| {
        if remote.is_some() {
            p.remote_modified = remote;
        }
        if digest.is_some() {
            p.expected_sha256 = digest;
        }
    });
}

/// One attempt at the download, with the address that is given.
fn run_once(task: Download, rt: &Arc<TaskRuntime>, options: &EngineOptions) {
    let path = task.path();

    // A playlist (`.m3u8`) is not a file: the segments have to be fetched and
    // joined into one.
    if crate::hls::is_playlist_url(&task.url) {
        run_hls(task, rt, options.clone());
        return;
    }
    // A DASH manifest is not the video either: saving the XML as if it were the
    // file would be a broken download that looks complete.
    if is_dash_manifest(&task.url) {
        update_live(rt, |p| {
            p.status = LiveStatus::Error;
            p.error = Some(
                "A DASH manifest (.mpd) is XML, not the video: play it in the browser and capture the stream, or join its separate tracks in Preferences > Downloads > Streams."
                    .to_string(),
            );
            p.speed = 0.0;
        });
        return;
    }

    // A sidecar from an earlier attempt means the file was cut into pieces.
    if let Some(meta) = load_meta(&path) {
        let resumable = meta.url == task.url && !path.exists() && !meta.segments.is_empty();
        // The file on the server may have been regenerated at the same address:
        // the pieces of the old one must not be joined with the new bytes.
        let still_the_same = resumable
            && match probe_ranges(&task.url, task.referrer(), &options.profile) {
                Ok(probe) => {
                    // The date and the digest of this answer are the newest
                    // ones: a resume must write the date too.
                    announce_headers(rt, &probe);
                    effective_total(probe.total, options.stop_at_bytes) == meta.total
                        && same_file_version(&probe, &meta)
                }
                // The server cannot be asked right now (offline, a refused
                // token): the parts are kept and the download retries, instead
                // of throwing away a half file for nothing.
                Err(_) => true,
            };
        if still_the_same {
            let ranges_refused =
                run_segmented(task.clone(), rt, meta.total, meta.segments, options);
            // Some CDN edges stop honouring Range in the middle of a file:
            // the last bytes are fetched on one connection instead of failing.
            fall_back_to_single(task, rt, options, &path, ranges_refused);
            return;
        }
        cleanup_parts(&path, MAX_PARTS);
    }

    if options.connections > 1 && !path.exists() {
        if let Ok(probe) = probe_ranges(&task.url, task.referrer(), &options.profile) {
            // "Stop after N bytes" cuts the file: the pieces only cover the
            // part the user asked for.
            let wanted = effective_total(probe.total, options.stop_at_bytes);
            if probe.resumable && wanted > 512 * 1024 {
                let ranges = plan_ranges(wanted, options.connections);
                if ranges.len() > 1 {
                    let meta = PartMeta {
                        url: task.url.clone(),
                        total: wanted,
                        segments: ranges.clone(),
                        etag: probe.etag.clone(),
                        last_modified: probe.last_modified.clone(),
                    };
                    save_meta(&path, &meta);
                    // The probe has just read the headers of the file: its date
                    // and its digest are kept for the end of the download
                    // (`--remote-time` and the `Digest` check of aria2).
                    announce_headers(rt, &probe);
                    let ranges_refused = run_segmented(task.clone(), rt, wanted, ranges, options);
                    fall_back_to_single(task, rt, options, &path, ranges_refused);
                    return;
                }
            }
        }
    }

    run_single(task, rt, options);
}

// ---------------------------------------------------------------------------
// HLS streams (m3u8)
// ---------------------------------------------------------------------------

/// Fetches a small text file (a playlist).
fn fetch_text(
    agent: &ureq::Agent,
    url: &str,
    referrer: &str,
    profile: &RequestProfile,
) -> Result<String, String> {
    let response = fetch_following(agent, url, referrer, profile, None)
        .map_err(|error| fetch_message(error, "Could not open the playlist"))?;
    let mut text = String::new();
    response
        .into_reader()
        .take(4 * 1024 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| format!("Could not read the playlist: {e}"))?;
    Ok(text)
}

/// Downloads an HLS stream: the playlist is read, the segments are fetched and
/// joined into one file.
fn run_hls(task: Download, rt: &Arc<TaskRuntime>, options: EngineOptions) {
    let agent = build_agent_manual(NO_PROGRESS_TIMEOUT_SECS, &options.profile);

    let mut playlist = match fetch_text(&agent, &task.url, task.referrer(), &options.profile) {
        Ok(text) => crate::hls::parse(&text, &task.url),
        Err(message) => {
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.error = Some(message);
                p.speed = 0.0;
            });
            return;
        }
    };

    // A master playlist points at the playlist with the best quality.
    if let Some(media_url) = playlist.media_url.clone() {
        let variant = match fetch_text(&agent, &media_url, task.referrer(), &options.profile) {
            Ok(text) => crate::hls::parse(&text, &media_url),
            Err(message) => {
                update_live(rt, |p| {
                    p.status = LiveStatus::Error;
                    p.error = Some(message);
                    p.speed = 0.0;
                });
                return;
            }
        };
        playlist = variant;
    }

    if playlist.segments.is_empty() {
        update_live(rt, |p| {
            p.status = LiveStatus::Error;
            p.error = Some("The playlist does not contain any segment.".to_string());
            p.speed = 0.0;
        });
        return;
    }

    // A stream that cannot be joined would be saved as a file that no player
    // opens: refusing it with a sentence is better than a broken download.
    if let Some(method) = playlist.unsupported_encryption() {
        update_live(rt, |p| {
            p.status = LiveStatus::Error;
            p.error = Some(format!(
                "This HLS stream is protected with {method}: this build cannot open it."
            ));
            p.speed = 0.0;
        });
        return;
    }
    if playlist.byte_ranges {
        update_live(rt, |p| {
            p.status = LiveStatus::Error;
            p.error = Some(
                "This HLS stream is one file cut into byte ranges (EXT-X-BYTERANGE): this build cannot join it yet."
                    .to_string(),
            );
            p.speed = 0.0;
        });
        return;
    }

    // The stream is saved as `.ts`, not as a playlist.
    let mut path = task.path();
    if let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) {
        let renamed = crate::hls::media_file_name(&name);
        if renamed != name {
            path.set_file_name(renamed);
        }
    }

    // The initialization segment of an fMP4 stream is the first piece of the
    // file: it is fetched like a segment and joined before all the others.
    let mut segments = playlist.segments.clone();
    if let Some(map) = playlist.map_url.clone() {
        segments.insert(
            0,
            crate::hls::Segment {
                url: map,
                key: None,
                sequence: 0,
            },
        );
    }
    let total_segments = segments.len();
    let target = path.clone();
    let referrer = task.referrer().to_string();
    let workers = options.connections.clamp(1, 8).min(total_segments.max(1));
    let next = AtomicUsize::new(0);
    let downloaded = AtomicU64::new(0);
    let failure: Mutex<Option<String>> = Mutex::new(None);
    // The AES-128 key of a stream is read once and shared by the workers.
    let keys: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));

    // The segments are fetched by a few workers at the same time; every
    // segment lands in its own piece, so a broken segment does not destroy
    // the ones that already arrived.
    //
    // A small reporter thread turns the byte counter into a speed: a stream has
    // no total, so a percentage would be a lie and the bar stays indeterminate.
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut last = 0u64;
            let mut last_at = Instant::now();
            let mut smooth = 0.0f64;
            while !finished.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(400));
                let now = downloaded.load(Ordering::Relaxed);
                let elapsed = last_at.elapsed().as_secs_f64();
                if elapsed > 0.0 {
                    let instant = now.saturating_sub(last) as f64 / elapsed;
                    smooth = if smooth <= 0.0 {
                        instant
                    } else {
                        smooth * 0.6 + instant * 0.4
                    };
                }
                last = now;
                last_at = Instant::now();
                update_live(rt, |p| {
                    p.speed = smooth;
                    p.downloaded = now;
                    // The size of the stream is only known at the end.
                    p.total = 0;
                });
            }
        });
        for _ in 0..workers {
            let agent = agent.clone();
            let segments = &segments;
            let target = &target;
            let referrer = &referrer;
            let next = &next;
            let downloaded = &downloaded;
            let failure = &failure;
            let keys = keys.clone();
            // Every worker owns a copy: the request profile is small and the
            // closure is `move`.
            let profile = options.profile.clone();
            scope.spawn(move || loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= total_segments {
                    break;
                }
                if rt.cancel.load(Ordering::Relaxed) || rt.pause.load(Ordering::Relaxed) {
                    break;
                }
                let part = part_path(target, index);
                match download_hls_segment(
                    &agent,
                    &segments[index],
                    &part,
                    rt,
                    referrer,
                    &profile,
                    &keys,
                ) {
                    Ok(size) => {
                        downloaded.fetch_add(size, Ordering::Relaxed);
                    }
                    Err(message) => {
                        let _ = fs::remove_file(&part);
                        let mut slot = failure.lock().unwrap_or_else(|e| e.into_inner());
                        if slot.is_none() {
                            *slot = Some(message);
                        }
                        break;
                    }
                }
            });
        }
        // The workers are done: the reporter stops at its next tick.
        finished.store(true, Ordering::Relaxed);
    });

    // A pause or a cancel is not a failure: the segments were stopped on
    // purpose, and the failure slot is not looked at.
    if rt.cancel.load(Ordering::Relaxed) || rt.pause.load(Ordering::Relaxed) {
        if rt.cancel.load(Ordering::Relaxed) {
            // Nothing of a stream that was stopped is kept.
            cleanup_parts(&target, total_segments);
            update_live(rt, |p| {
                p.status = LiveStatus::Cancelled;
                p.speed = 0.0;
            });
        } else {
            update_live(rt, |p| {
                p.status = LiveStatus::Paused;
                p.speed = 0.0;
            });
        }
        return;
    }
    if let Some(message) = failure.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        update_live(rt, |p| {
            p.status = LiveStatus::Error;
            p.error = Some(message);
            p.speed = 0.0;
        });
        // A failed stream does not leave its pieces behind.
        cleanup_parts(&target, total_segments);
        return;
    }

    // Join the pieces into the final file. Every segment must be on disk: a
    // missing one would silently produce a shorter video.
    // The HLS pieces are not ranges of one file (every segment is its own
    // request), so the merge only needs their order and their part numbers.
    let parts: Vec<(u64, u64, usize)> = (0..total_segments).map(|index| (0, 0, index)).collect();
    let mut expected = 0u64;
    for index in 0..total_segments {
        match fs::metadata(part_path(&target, index)) {
            Ok(meta) => expected += meta.len(),
            Err(_) => {
                update_live(rt, |p| {
                    p.status = LiveStatus::Error;
                    p.error = Some(format!("The segment {index} is missing."));
                    p.speed = 0.0;
                });
                return;
            }
        }
    }
    match merge_parts_hashed(&target, &parts, expected) {
        Ok((_, hash)) => update_live(rt, |p| {
            // The hash was taken while the pieces were joined: a finished file
            // always carries its fingerprint (no `--checksum` flag to set).
            p.sha256 = Some(hash);
        }),
        Err(message) => {
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.error = Some(message);
                p.speed = 0.0;
            });
            return;
        }
    }
    cleanup_parts(&target, total_segments);

    let total = downloaded.load(Ordering::Relaxed);
    update_live(rt, |p| {
        p.status = LiveStatus::Complete;
        p.downloaded = total;
        p.total = total;
        p.speed = 0.0;
    });
}

/// Fetches one segment into its piece file and returns its size.
fn download_hls_segment(
    agent: &ureq::Agent,
    segment: &crate::hls::Segment,
    part: &Path,
    rt: &Arc<TaskRuntime>,
    referrer: &str,
    profile: &RequestProfile,
    keys: &Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
) -> Result<u64, String> {
    let response = fetch_following(agent, &segment.url, referrer, profile, None)
        .map_err(|error| fetch_message(error, "A segment could not be fetched"))?;

    // The segment is read in memory: an encrypted one has to be decrypted
    // before it can be stored (a segment is small, a few megabytes at most).
    let mut body = Vec::new();
    let mut reader = response.into_reader();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if rt.cancel.load(Ordering::Relaxed) {
            return Err("The download was stopped.".to_string());
        }
        if rt.pause.load(Ordering::Relaxed) {
            return Err("The download was paused.".to_string());
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) => return Err(format!("A segment could not be read: {err}")),
        };
        if body.len() + read > 64 * 1024 * 1024 {
            return Err(
                "A segment is larger than 64 MB: the playlist is not a stream.".to_string(),
            );
        }
        body.extend_from_slice(&buffer[..read]);
        // The speed limit of the app applies to the stream as well.
        rt.account(read as u64);
    }

    let body = match &segment.key {
        Some(crate::hls::SegmentKey::Aes128 { key_uri, iv }) => {
            let key = aes128_key(agent, key_uri, referrer, profile, keys)?;
            // The IV of a tag wins; without one it is the media sequence
            // number (RFC 8216), 16 bytes big-endian.
            let iv = iv.unwrap_or_else(|| {
                let mut iv = [0u8; 16];
                iv[8..].copy_from_slice(&segment.sequence.to_be_bytes());
                iv
            });
            decrypt_segment(&body, &key, &iv)?
        }
        Some(crate::hls::SegmentKey::Unsupported(method)) => {
            return Err(format!("The stream is protected with {method}."));
        }
        None => body,
    };

    let mut file = File::create(part).map_err(|e| format!("Cannot store the segment: {e}"))?;
    file.write_all(&body)
        .map_err(|e| format!("Cannot store the segment: {e}"))?;
    let _ = file.flush();
    Ok(body.len() as u64)
}

/// Reads the AES-128 key of a stream once (the segments share it).
fn aes128_key(
    agent: &ureq::Agent,
    key_uri: &str,
    referrer: &str,
    profile: &RequestProfile,
    keys: &Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
) -> Result<[u8; 16], String> {
    if let Some(key) = keys
        .lock()
        .ok()
        .and_then(|cache| cache.get(key_uri).cloned())
    {
        if let Ok(bytes) = <[u8; 16]>::try_from(key.as_slice()) {
            return Ok(bytes);
        }
    }
    let response = fetch_following(agent, key_uri, referrer, profile, None)
        .map_err(|error| fetch_message(error, "The AES-128 key could not be fetched"))?;
    let mut body = Vec::new();
    response
        .into_reader()
        .take(1024)
        .read_to_end(&mut body)
        .map_err(|e| format!("The AES-128 key could not be read: {e}"))?;
    let key = <[u8; 16]>::try_from(body.as_slice())
        .map_err(|_| "The AES-128 key is not 16 bytes long.".to_string())?;
    if let Ok(mut cache) = keys.lock() {
        cache.insert(key_uri.to_string(), key.to_vec());
    }
    Ok(key)
}

/// Decrypts one AES-128-CBC segment (the padding of the last block is removed).
fn decrypt_segment(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Result<Vec<u8>, String> {
    use aes::cipher::{block_padding::Pkcs7, BlockModeDecrypt, KeyIvInit};
    if data.is_empty() || !data.len().is_multiple_of(16) {
        return Err("The encrypted segment is not a whole number of blocks.".to_string());
    }
    let key_bytes = *key;
    let iv_bytes = *iv;
    cbc::Decryptor::<aes::Aes128>::new(&key_bytes.into(), &iv_bytes.into())
        .decrypt_padded_vec::<Pkcs7>(data)
        .map_err(|_| "The segment could not be decrypted with its AES-128 key.".to_string())
}

fn probe_ranges(url: &str, referrer: &str, profile: &RequestProfile) -> Result<RangeProbe, String> {
    let agent = build_agent_manual(NO_PROGRESS_TIMEOUT_SECS, profile);
    let response = fetch_following(&agent, url, referrer, profile, Some("bytes=0-0"))
        .map_err(|error| fetch_message(error, "Could not reach the server"))?;
    let status = response.status();
    let total = if status == 206 {
        response
            .header("Content-Range")
            .and_then(parse_content_range_total)
            .unwrap_or(0)
    } else {
        response
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    let etag = response.header("ETag").map(|v| v.trim().to_string());
    let last_modified = response
        .header("Last-Modified")
        .map(|v| v.trim().to_string());
    let remote_modified = last_modified.as_deref().and_then(parse_http_date);
    let digest_sha256 = response.header("Digest").and_then(parse_digest_sha256);
    let _ = response
        .header("Content-Disposition")
        .and_then(filename_from_disposition);
    Ok(RangeProbe {
        total,
        resumable: status == 206,
        etag,
        last_modified,
        remote_modified,
        digest_sha256,
    })
}

fn run_segmented(
    task: Download,
    rt: &Arc<TaskRuntime>,
    total: u64,
    ranges: Vec<SegRange>,
    options: &EngineOptions,
) -> bool {
    let path = task.path();
    let count = ranges.len();
    // A part file past the planned count is a tail of a cut that happened in an
    // earlier run: the sidecar does not describe it (it keeps the ranges as
    // they were planned), so the head will be fetched whole again and the tail
    // is in the way. It is removed, never read.
    let mut stray = count;
    while part_path(&path, stray).exists() {
        let _ = fs::remove_file(part_path(&path, stray));
        stray += 1;
    }
    // The pieces are kept, so the window can draw the map of them (the way
    // FlowGet shows which part of the file is already there). A piece that is
    // cut while the download runs does not redraw here: the map is read once
    // per 200 ms from the files on disk, and a tail is one more of them.
    let shared = Arc::new(Plan::for_resume(&ranges, &path));
    rt.set_segments(SegmentPlan::Cut {
        plan: shared.clone(),
        target: path.clone(),
    });
    let mut initial = 0u64;
    for (index, range) in ranges.iter().enumerate() {
        initial += part_len(&path, index).min(range.len());
    }
    let done = Arc::new(AtomicU64::new(initial));
    // The plan hands its pieces out: a worker that finishes takes the widest
    // piece left and cuts it in two (see `Plan`), so a slow piece never leaves
    // a connection idle while another one finishes the file alone.
    let workers = count.min(options.connections.max(1)).max(1);
    update_live(rt, |p| {
        p.downloaded = initial;
        p.total = total;
        p.status = LiveStatus::Running;
        p.error = None;
        p.speed = 0.0;
        // The number of connections the window shows is the number that is
        // really open: a file with two pieces asks the server for two even
        // when the settings allow sixteen.
        p.connections = workers;
    });

    let mut handles = Vec::new();
    let referrer = task.referrer().to_string();
    let profile = options.profile.clone();
    for _ in 0..workers {
        let url = task.url.clone();
        let target = path.clone();
        let plan = shared.clone();
        let worker_rt = rt.clone();
        let worker_done = done.clone();
        let worker_referrer = referrer.clone();
        let worker_profile = profile.clone();
        handles.push(thread::spawn(move || {
            loop {
                // The planned pieces first, then the cuts: the plan is what
                // decides, and it is a lock and a `max`, not a network call.
                let Some(piece) = next_piece(&plan, &target) else {
                    return Ok(());
                };
                if worker_rt.cancel.load(Ordering::SeqCst) || worker_rt.pause.load(Ordering::SeqCst)
                {
                    return Ok(());
                }
                let result = download_segment(
                    SegmentJob {
                        url: &url,
                        referrer: &worker_referrer,
                        target: &target,
                        range: SegRange {
                            start: piece.start,
                            end: piece.end.value(),
                        },
                        end: &piece.end,
                        index: piece.part,
                        profile: &worker_profile,
                    },
                    &worker_rt,
                    &worker_done,
                );
                // Only the worker of a head takes it out of the running set:
                // the worker of a tail belongs to the same head, which is
                // still running.
                if piece.part == piece.index {
                    plan.release(piece.index);
                }
                result.as_ref()?;
            }
        }));
    }

    let mut last_tick = Instant::now();
    let mut last_bytes = initial;
    let mut smooth = 0.0f64;
    while handles.iter().any(|handle| !handle.is_finished()) {
        thread::sleep(Duration::from_millis(140));
        let current = done.load(Ordering::Relaxed);
        let elapsed = last_tick.elapsed().as_secs_f64();
        let instant = if elapsed > 0.0 {
            current.saturating_sub(last_bytes) as f64 / elapsed
        } else {
            0.0
        };
        smooth = if smooth <= 0.0 {
            instant
        } else {
            smooth * 0.55 + instant * 0.45
        };
        last_tick = Instant::now();
        last_bytes = current;
        update_live(rt, |p| {
            p.downloaded = current;
            p.speed = smooth;
            // A tail adds a connection while the file runs: the number in the
            // window follows the plan, not the settings.
            p.connections = workers
                .saturating_add(shared.tails.lock().map(|t| t.len()).unwrap_or(0))
                .min(MAX_CONNECTIONS.max(workers));
        });
    }

    let mut error: Option<String> = None;
    for handle in handles {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                if error.is_none() {
                    error = Some(message);
                }
            }
            Err(_) => {
                if error.is_none() {
                    error = Some("A download worker stopped unexpectedly.".to_string());
                }
            }
        }
    }

    if rt.cancel.load(Ordering::SeqCst) {
        // The plan may have made more part files than it was given (the tails
        // of the cuts): they all go, and the sidecar with them.
        cleanup_parts(&path, shared.next_part.load(Ordering::SeqCst).max(count));
        update_live(rt, |p| {
            p.status = LiveStatus::Cancelled;
            p.speed = 0.0;
        });
        return false;
    }
    if rt.pause.load(Ordering::SeqCst) {
        update_live(rt, |p| {
            p.status = LiveStatus::Paused;
            p.speed = 0.0;
            p.downloaded = done.load(Ordering::Relaxed);
        });
        return false;
    }
    if let Some(message) = error {
        // A server that stops honouring Range is not a failure: the last bytes
        // come on one connection (the caller does it). The window keeps
        // "running", so it does not flash an error and a retry that will not
        // happen.
        if message.contains("partial downloads") {
            update_live(rt, |p| {
                p.status = LiveStatus::Running;
                p.speed = 0.0;
                p.error = None;
                p.downloaded = done.load(Ordering::Relaxed);
            });
            return true;
        }
        update_live(rt, |p| {
            p.status = LiveStatus::Error;
            p.speed = 0.0;
            p.error = Some(message);
            p.downloaded = done.load(Ordering::Relaxed);
        });
        return false;
    }

    // Every part file must have the size of its range before the file is
    // built: a short piece is a corrupt file, not a finished download. The
    // ranges are read now, not as they were planned: a worker may have cut a
    // piece and another one filled the tail.
    let parts = shared.parts();
    for (start, end, part) in &parts {
        let want = end.saturating_sub(*start) + 1;
        let have = part_len(&path, *part);
        if have != want {
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.speed = 0.0;
                p.error = Some(format!(
                    "A temporary piece is incomplete ({have} of {want} bytes)."
                ));
                p.downloaded = done.load(Ordering::Relaxed);
            });
            return false;
        }
    }

    // A pause that arrives once every byte is on the disk but before the file
    // is joined is still a pause: the old code merged and published
    // `Complete` without looking at the flag, so `pause` on a download that
    // was a millisecond from the end did nothing, and the caller was told the
    // file was finished while it was still being joined. The user's click is
    // the answer here: the parts are kept and the next start merges them.
    if rt.pause.load(Ordering::SeqCst) {
        update_live(rt, |p| {
            p.status = LiveStatus::Paused;
            p.speed = 0.0;
            p.downloaded = done.load(Ordering::Relaxed);
        });
        return false;
    }

    // Every piece is here: join them into the real file.
    update_live(rt, |p| {
        p.downloaded = total;
        p.total = total;
        p.speed = 0.0;
        p.status = LiveStatus::Running;
        p.error = None;
    });
    match merge_parts_hashed(&path, &parts, total) {
        Ok((_, hash)) => update_live(rt, |p| {
            // The fingerprint of the whole file, taken during the merge.
            p.sha256 = Some(hash);
        }),
        Err(message) => {
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.error = Some(message);
            });
            return false;
        }
    }
    // The parts of a file that was cut are more than the planned ones: every
    // part file that was made is removed, the plan's next number included.
    let made = shared.next_part.load(Ordering::SeqCst).max(count);
    cleanup_parts(&path, made);
    update_live(rt, |p| {
        p.downloaded = total;
        p.total = total;
        p.speed = 0.0;
        p.status = LiveStatus::Complete;
        p.error = None;
        p.connections = 0;
    });
    false
}

/// The work of one piece of a file that is cut into parts.
struct SegmentJob<'a> {
    url: &'a str,
    referrer: &'a str,
    target: &'a Path,
    /// The first byte and the far end the piece was planned with. The end may
    /// have moved down (a cut): `end` is where the piece really stops.
    range: SegRange,
    end: &'a End,
    index: usize,
    profile: &'a RequestProfile,
}

fn download_segment(
    job: SegmentJob<'_>,
    rt: &Arc<TaskRuntime>,
    done: &Arc<AtomicU64>,
) -> Result<(), String> {
    let SegmentJob {
        url,
        referrer,
        target,
        range,
        end,
        index,
        profile,
    } = job;
    let part = part_path(target, index);
    // The planned length, only used to reset a part file that is longer than
    // the piece (a cut, or a part from a plan that changed): what a worker
    // really stops at is `end`, read on every block.
    let length = range.len();
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > length {
        let _ = File::create(&part);
        have = 0;
    }
    // FlowGet `FUN_0058fd60@0x58fd60` retries while reconnect counter < 3 (3 retries).
    // `attempts` counts the consecutive attempts that brought no byte: the
    // counter starts again as soon as something arrives.
    let mut attempts: u32 = 0;
    let mut last_problem = "The server keeps closing the connection early.".to_string();
    // The watchdog: it only moves when a meaningful amount of data arrived, so
    // a server that sends a byte and closes cannot keep a download alive for
    // ever.
    let mut progress_at = Instant::now();
    let mut progress_bytes = have;
    let mut buffer = vec![0u8; 64 * 1024];

    loop {
        // The length of the piece now: a cut may have shortened it since the
        // loop began (or since the last block arrived). A block that was in
        // flight when the cut was decided may have put bytes past that end in
        // this part file: they belong to the tail's part, and they are cut
        // back here so the merge finds every byte exactly once.
        let length_now = end.value().saturating_sub(range.start) + 1;
        if have > length_now {
            let excess = have - length_now;
            if let Ok(file) = OpenOptions::new().write(true).open(&part) {
                let _ = file.set_len(length_now);
            }
            have = length_now;
            // The counter is given back what this file no longer holds. A
            // resume counted some of these bytes before the loop: the update
            // is saturating, so the counter can never go below zero.
            // `fetch_update` is renamed `try_update` in a future standard
            // library; the deprecation is not on this toolchain yet, and the
            // name that works on both is kept.
            #[allow(deprecated)]
            let _ = done.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                Some(value.saturating_sub(excess))
            });
        }
        if have >= length_now {
            break;
        }
        if rt.cancel.load(Ordering::SeqCst) || rt.pause.load(Ordering::SeqCst) {
            return Ok(());
        }
        let start = range.start + have;
        let agent = build_agent_manual(NO_PROGRESS_TIMEOUT_SECS, profile);
        // The request asks for what is left of the piece *now*, not for the
        // planned end: a reconnection after a cut must not re-fetch the half
        // that another worker owns.
        let range_header = format!("bytes={start}-{}", end.value());
        let response = fetch_following(&agent, url, referrer, profile, Some(&range_header));

        match response {
            Ok(response) => {
                if response.status() != 206 {
                    return Err("The server stopped allowing partial downloads.".to_string());
                }
                // The answer must be the part that was asked for: a proxy that
                // shifts the range would corrupt the file without a word.
                if let Some(returned) = response
                    .header("Content-Range")
                    .and_then(parse_content_range_start)
                {
                    if returned != start {
                        return Err(format!(
                            "The server sent another part of the file ({returned} instead of {start})."
                        ));
                    }
                }
                let mut file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&part)
                    .map_err(|e| format!("Cannot open a temporary piece: {e}"))?;
                let mut reader = response.into_reader();
                let before = have;
                loop {
                    if rt.cancel.load(Ordering::SeqCst) || rt.pause.load(Ordering::SeqCst) {
                        let _ = file.flush();
                        return Ok(());
                    }
                    let read = match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(err) => {
                            let _ = file.flush();
                            // The attempt is counted once, by the code after
                            // the read loop (the same path as a closed socket).
                            last_problem = format!(
                                "The connection stopped: {}",
                                friendly_transport(&err.to_string())
                            );
                            break;
                        }
                    };
                    // The end of the piece may have been pulled down while
                    // the bytes were coming (another worker took the second
                    // half). What is written stops at that end; the rest of
                    // the response is dropped, and the tail goes to the worker
                    // that stole it. A block that overshoots it is cut back by
                    // the top of the outer loop.
                    let stop = end.value();
                    let length_now = stop.saturating_sub(range.start) + 1;
                    let remaining = length_now.saturating_sub(have) as usize;
                    if remaining == 0 {
                        let _ = file.flush();
                        break;
                    }
                    let take = read.min(remaining);
                    file.write_all(&buffer[..take])
                        .map_err(|e| format!("Could not write a temporary piece: {e}"))?;
                    have += take as u64;
                    done.fetch_add(take as u64, Ordering::Relaxed);
                    rt.account(take as u64);
                    if have >= length_now {
                        break;
                    }
                }
                let _ = file.flush();
                if have > before {
                    // Something arrived: the counter starts again, and the
                    // watchdog moves only when enough data came in.
                    attempts = 0;
                    if have >= length || have.saturating_sub(progress_bytes) >= 64 * 1024 {
                        progress_bytes = have;
                        progress_at = Instant::now();
                    }
                } else {
                    if attempts >= MAX_RECONNECT_RETRIES {
                        return Err(last_problem.clone());
                    }
                    attempts += 1;
                    thread::sleep(retry_delay(attempts));
                }
                if progress_at.elapsed() > Duration::from_secs(NO_PROGRESS_TIMEOUT_SECS * 4) {
                    return Err(format!(
                        "No real progress for {} seconds: the connection is stalled.",
                        NO_PROGRESS_TIMEOUT_SECS * 4
                    ));
                }
            }
            Err(FetchError::Status {
                code, retry_after, ..
            }) => {
                // A server that refuses the burst of connections is telling
                // us how many it wants: the number is remembered for the
                // host, so the next file starts there.
                if matches!(code, 403 | 429 | 503) {
                    lower_host_limit(url, rt.snapshot().connections);
                }
                let retryable = code == 408 || code == 429 || code >= 500;
                if !retryable || attempts >= MAX_RECONNECT_RETRIES {
                    return Err(match code {
                        401 | 403 => "The server refused access to this file.".to_string(),
                        404 => "The file was not found on the server (404).".to_string(),
                        416 => "The server cannot continue this partial download.".to_string(),
                        _ => format!("The server answered with an error ({code})."),
                    });
                }
                attempts += 1;
                // A server that says how long to wait is obeyed (capped).
                thread::sleep(
                    retry_after
                        .map(|seconds| Duration::from_secs(seconds.min(300)))
                        .unwrap_or_else(|| retry_delay(attempts)),
                );
            }
            Err(FetchError::Transport(message)) => {
                last_problem = format!("Connection lost: {}", friendly_transport(&message));
                if attempts >= MAX_RECONNECT_RETRIES {
                    return Err(last_problem.clone());
                }
                attempts += 1;
                thread::sleep(retry_delay(attempts));
            }
        }
    }
    Ok(())
}

/// The fingerprint of a file (SHA-256).
///
/// The file is read in small pieces, so a big file does not fill the
/// memory. The result is the text that is written next to the name of the
/// download.
pub fn sha256_file(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    Some(text)
}

/// Opens an archive and puts the files in a folder.
///
/// Only the zip archives are opened (the ones that are compressed with
/// deflate). The names inside the archive that try to go out of the folder
/// are ignored, so a bad archive cannot write outside.
pub fn extract_archive(archive: &Path, target: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| format!("The archive cannot be opened: {e}"))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| format!("This file is not an archive that can be opened: {e}"))?;
    fs::create_dir_all(target)
        .map_err(|e| format!("The folder of the archive cannot be created: {e}"))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|e| format!("The archive cannot be read: {e}"))?;
        // The name of the file inside the archive is checked: it must stay
        // inside the folder.
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let out_path = target.join(&name);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("The folder {} cannot be created: {e}", name.display()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("The folder {} cannot be created: {e}", parent.display()))?;
        }
        let mut out = File::create(&out_path)
            .map_err(|e| format!("The file {} cannot be created: {e}", name.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("The file {} cannot be written: {e}", name.display()))?;
    }
    Ok(())
}

/// The SHA-256 that a block of bytes has, as lower-case hex.
///
/// It exists so a file can be hashed *while* it is copied: the merge below
/// already reads every byte of every piece, so the fingerprint rides on that
/// pass and the finished file costs no second read (aria2 and Prism both read
/// the file again for `--checksum`).
pub fn sha256_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// Joins the pieces into the final file and takes its SHA-256 in the same
/// pass.
///
/// The merge already copies every byte; hashing the copy costs one hash per
/// block and no second read of a file that can be tens of gigabytes. The
/// result is `(bytes, sha256)`.
fn merge_parts_hashed(
    target: &Path,
    parts: &[(u64, u64, usize)],
    expected: u64,
) -> Result<(u64, String), String> {
    use sha2::{Digest, Sha256};
    let temp = sidecar(target, ".flowget-merge");
    let _ = fs::remove_file(&temp);
    let mut output =
        File::create(&temp).map_err(|e| format!("Cannot build the final file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut built = 0u64;
    // `parts` is sorted by the first byte: the heads and the tails of the
    // cuts, in the order of the file.
    for (_, _, index) in parts {
        let part = part_path(target, *index);
        let mut input =
            File::open(&part).map_err(|e| format!("A temporary piece is missing: {e}"))?;
        loop {
            let read = input
                .read(&mut buffer)
                .map_err(|e| format!("Cannot read a temporary piece: {e}"))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            output
                .write_all(&buffer[..read])
                .map_err(|e| format!("Cannot join the temporary pieces: {e}"))?;
            built += read as u64;
        }
    }
    let _ = output.flush();
    // The bytes must be on the disk before the file is given the final name:
    // a power cut after the rename would otherwise leave a "finished" file of
    // zeroes, with nothing to re-download because the parts were removed.
    let _ = output.sync_all();
    drop(output);
    // A piece that is short (a killed worker, a full disk, a virus scanner)
    // must never be reported as a finished file.
    let on_disk = fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
    if expected > 0 && (on_disk != expected || built != expected) {
        let _ = fs::remove_file(&temp);
        return Err(format!(
            "The file was built short ({on_disk} of {expected} bytes)."
        ));
    }
    let _ = fs::remove_file(target);
    fs::rename(&temp, target).map_err(|e| format!("Cannot place the finished file: {e}"))?;
    let digest = hasher.finalize();
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    Ok((built, text))
}

// ---------------------------------------------------------------------------
// Single connection (small files, servers without range support)
// ---------------------------------------------------------------------------

/// Finish a segmented download on one connection when the server stopped
/// honouring `Range` in the middle of the file.
///
/// A CDN edge that answers `200` to a ranged request is common enough; failing
/// the whole download (and losing the pieces) because of it is not.
fn fall_back_to_single(
    task: Download,
    rt: &Arc<TaskRuntime>,
    options: &EngineOptions,
    path: &Path,
    ranges_refused: bool,
) -> bool {
    if !ranges_refused {
        return false;
    }
    cleanup_parts(path, MAX_PARTS);
    run_single(task, rt, options);
    true
}

fn run_single(task: Download, rt: &Arc<TaskRuntime>, options: &EngineOptions) {
    let path = task.path();
    let mut offset = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if let Some(total) = (task.total_bytes > 0).then_some(task.total_bytes) {
        if offset > total {
            offset = 0;
        }
    }

    let agent = build_agent_manual(NO_PROGRESS_TIMEOUT_SECS, &options.profile);
    let range = if offset > 0 {
        Some(format!("bytes={offset}-"))
    } else {
        None
    };

    let response = match fetch_following(
        &agent,
        &task.url,
        task.referrer(),
        &options.profile,
        range.as_deref(),
    ) {
        Ok(r) => r,
        Err(FetchError::Status {
            code,
            content_range_total,
            ..
        }) => {
            // 416 means the server has no byte at that position. When its
            // Content-Range says the file ends exactly there, the file is
            // already whole: the app was killed after the last byte and before
            // the state was written.
            if code == 416 {
                if let Some(total) = content_range_total {
                    if offset >= total {
                        update_live(rt, |p| {
                            p.status = LiveStatus::Complete;
                            p.speed = 0.0;
                            p.downloaded = total;
                            p.total = total;
                            p.error = None;
                        });
                        return;
                    }
                }
            }
            let message = match code {
                401 | 403 => "The server refused access to this file.".to_string(),
                404 => "The file was not found on the server (404).".to_string(),
                416 => "The server cannot continue this partial file. Remove it and start again."
                    .to_string(),
                _ => format!("The server answered with an error ({code})."),
            };
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.error = Some(message);
                p.speed = 0.0;
            });
            return;
        }
        Err(FetchError::Transport(message)) => {
            let message = format!("Could not connect: {}", friendly_transport(&message));
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.error = Some(message);
                p.speed = 0.0;
            });
            return;
        }
    };

    let status_code = response.status();
    let resumed = offset > 0 && status_code == 206;
    if offset > 0 && !resumed {
        offset = 0;
    }

    let mut total = if resumed {
        response
            .header("Content-Range")
            .and_then(parse_content_range_total)
            .unwrap_or(0)
    } else {
        response
            .header("Content-Length")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    if resumed && total == 0 {
        total = task.total_bytes;
    }
    // The headers of this answer are the only ones a single-connection
    // download sees: the date of the server and the digest it announces are
    // kept here, the way `announce_headers` does it for the probe.
    {
        let remote = response.header("Last-Modified").and_then(parse_http_date);
        let digest = response.header("Digest").and_then(parse_digest_sha256);
        update_live(rt, |p| {
            if remote.is_some() {
                p.remote_modified = remote;
            }
            if digest.is_some() {
                p.expected_sha256 = digest;
            }
        });
    }
    // The file is not cut into parts, but the map still shows the one piece
    // that grows.
    if total > 0 {
        rt.set_segments(SegmentPlan::Single {
            path: path.clone(),
            len: total,
        });
    }

    let mut file = if resumed {
        match OpenOptions::new().append(true).open(&path) {
            Ok(f) => f,
            Err(err) => {
                update_live(rt, |p| {
                    p.status = LiveStatus::Error;
                    p.error = Some(format!("Cannot open the partial file: {err}"));
                });
                return;
            }
        }
    } else {
        match File::create(&path) {
            Ok(f) => f,
            Err(err) => {
                update_live(rt, |p| {
                    p.status = LiveStatus::Error;
                    p.error = Some(format!("Cannot create the file: {err}"));
                });
                return;
            }
        }
    };

    let mut downloaded = offset;
    update_live(rt, |p| {
        p.downloaded = downloaded;
        p.total = total;
        p.status = LiveStatus::Running;
        p.error = None;
        p.connections = 1;
    });
    // The bytes of a single-connection download go through this loop, so the
    // SHA-256 rides on them: no second read of the file when it finishes, and
    // the `Digest` of the server can be checked at once. The parts of a
    // resumed file are not all here (they were written by an earlier run), so
    // the hash starts at the offset only when the file starts at zero.
    use sha2::{Digest as _, Sha256};
    let mut hasher = Sha256::new();
    let hashing = offset == 0 && !resumed;

    let mut reader = response.into_reader();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut last_tick = Instant::now();
    let mut last_bytes = downloaded;

    loop {
        if rt.cancel.load(Ordering::SeqCst) {
            let _ = file.flush();
            update_live(rt, |p| {
                p.status = LiveStatus::Cancelled;
                p.speed = 0.0;
                p.downloaded = downloaded;
            });
            return;
        }
        if rt.pause.load(Ordering::SeqCst) {
            let _ = file.flush();
            update_live(rt, |p| {
                p.status = LiveStatus::Paused;
                p.speed = 0.0;
                p.downloaded = downloaded;
            });
            return;
        }

        let read = match reader.read(&mut buffer) {
            Ok(n) => n,
            Err(err) => {
                let _ = file.flush();
                update_live(rt, |p| {
                    p.status = LiveStatus::Error;
                    p.error = Some(format!(
                        "The download stopped: {}",
                        friendly_transport(&err.to_string())
                    ));
                    p.speed = 0.0;
                    p.downloaded = downloaded;
                });
                return;
            }
        };
        if read == 0 {
            break;
        }
        // The file stops by itself when it reaches the size the user asked
        // for. It is not an error: the file is simply complete.
        if let Some(limit) = options.stop_at_bytes {
            if downloaded + read as u64 >= limit {
                let rest = limit.saturating_sub(downloaded) as usize;
                if rest > 0 {
                    let _ = file.write_all(&buffer[..rest]);
                    downloaded += rest as u64;
                    rt.account(rest as u64);
                }
                let _ = file.flush();
                update_live(rt, |p| {
                    p.status = LiveStatus::Complete;
                    p.speed = 0.0;
                    p.downloaded = downloaded;
                    p.total = limit;
                    p.error = None;
                });
                return;
            }
        }
        if let Err(err) = file.write_all(&buffer[..read]) {
            update_live(rt, |p| {
                p.status = LiveStatus::Error;
                p.error = Some(format!("Could not write the file: {err}"));
                p.speed = 0.0;
                p.downloaded = downloaded;
            });
            return;
        }
        // The hash of the file in the same pass as the write. A resumed file
        // started at an offset, so its earlier bytes are not in the hasher:
        // `hashing` is turned off there and the app hashes the file at the end
        // (as it always did) instead of trusting half a fingerprint.
        if hashing {
            hasher.update(&buffer[..read]);
        }
        downloaded += read as u64;
        rt.account(read as u64);

        let elapsed = last_tick.elapsed();
        if elapsed >= Duration::from_millis(300) {
            let speed = (downloaded.saturating_sub(last_bytes)) as f64 / elapsed.as_secs_f64();
            last_tick = Instant::now();
            last_bytes = downloaded;
            update_live(rt, |p| {
                p.downloaded = downloaded;
                p.speed = speed;
                if total == 0 {
                    p.total = downloaded;
                }
            });
        } else {
            update_live(rt, |p| {
                p.downloaded = downloaded;
                if total > 0 {
                    p.total = total;
                }
            });
        }
    }

    let _ = file.flush();
    // The bytes must be on the disk before the row says Complete: a power cut
    // after the last write would leave a file that looks finished and is not.
    let synced = file.sync_all();
    if total == 0 {
        total = downloaded;
    }
    // The server promised more than it sent: the connection was cut, and a
    // short file must never be reported as a finished one.
    if total > 0 && downloaded < total {
        update_live(rt, |p| {
            p.downloaded = downloaded;
            p.total = total;
            p.speed = 0.0;
            p.status = LiveStatus::Error;
            p.error = Some(format!(
                "the download stopped short ({} of {total} bytes)",
                downloaded
            ));
            p.connections = 1;
        });
        return;
    }
    if let Err(err) = synced {
        update_live(rt, |p| {
            p.downloaded = downloaded;
            p.total = total;
            p.speed = 0.0;
            p.status = LiveStatus::Error;
            p.error = Some(format!("the file could not be written to the disk: {err}"));
            p.connections = 1;
        });
        return;
    }
    // `finalize` empties the hasher, so it is taken once, outside the closure.
    let fingerprint = hashing.then(|| {
        let digest = hasher.finalize();
        let mut text = String::with_capacity(64);
        for byte in digest {
            text.push_str(&format!("{byte:02x}"));
        }
        text
    });
    update_live(rt, |p| {
        p.downloaded = downloaded;
        p.total = total;
        p.speed = 0.0;
        p.status = LiveStatus::Complete;
        p.connections = 1;
        if let Some(hash) = fingerprint {
            p.sha256 = Some(hash);
        }
    });
}

fn friendly_transport(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        "the server took too long to answer".to_string()
    } else if lower.contains("dns") || lower.contains("resolve") {
        "the address could not be found".to_string()
    } else if lower.contains("certificate") || lower.contains("tls") {
        "the secure connection could not be verified".to_string()
    } else if lower.contains("connection refused") {
        "the server refused the connection".to_string()
    } else if message.chars().count() > 140 {
        // Cut on a character boundary: an error message with a non-ASCII host
        // name used to panic the worker thread.
        let short: String = message.chars().take(140).collect();
        format!("{short}...")
    } else {
        message.to_string()
    }
}

/// The wait before the next attempt of a connection: 2, 4, 8, 16 seconds.
fn retry_delay(attempts: u32) -> Duration {
    let seconds = 1u64 << attempts.min(5);
    Duration::from_secs(seconds.min(20))
}

/// The size the file will really have.
///
/// A "stop after N bytes" (`stop_at_bytes`) caps the total, so the pieces of a
/// segmented download only cover the part the user asked for.
fn effective_total(total: u64, limit: Option<u64>) -> u64 {
    match limit {
        Some(limit) if limit > 0 && limit < total => limit,
        _ => total,
    }
}

/// The `Retry-After` of a server, when it is a number of seconds.
///
/// The HTTP-date form is not followed: it is rare on file servers, and a wrong
/// date must not park a download for days.
fn retry_after_seconds(value: &str) -> Option<u64> {
    value.trim().parse::<u64>().ok()
}

// ---------------------------------------------------------------------------
// Page scanning
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrabFilter {
    All,
    Video,
    Music,
    Documents,
    Programs,
    Compressed,
}

impl GrabFilter {
    pub fn label(&self) -> &'static str {
        match self {
            GrabFilter::All => "All files",
            GrabFilter::Video => "Video",
            GrabFilter::Music => "Music",
            GrabFilter::Documents => "Documents",
            GrabFilter::Programs => "Programs",
            GrabFilter::Compressed => "Compressed",
        }
    }

    fn accepts(&self, category: Category) -> bool {
        match self {
            GrabFilter::All => true,
            GrabFilter::Video => category == Category::Video,
            GrabFilter::Music => category == Category::Music,
            GrabFilter::Documents => category == Category::Documents,
            GrabFilter::Programs => category == Category::Programs,
            GrabFilter::Compressed => category == Category::Compressed,
        }
    }
}

/// Media stream info detected from pages (video/audio streams, m3u8, mpd, etc.)
#[derive(Clone, Debug)]
pub struct MediaStream {
    pub url: String,
    pub title: String,
    pub stream_type: MediaStreamType,
    pub quality: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaStreamType {
    M3u8,  // HLS stream
    Mpd,   // DASH stream
    Mp4,   // Direct MP4
    Webm,  // Direct WebM
    Mp3,   // Direct MP3
    Other, // Other stream type
}

impl MediaStreamType {
    pub fn label(&self) -> &'static str {
        match self {
            MediaStreamType::M3u8 => "HLS (m3u8)",
            MediaStreamType::Mpd => "DASH (mpd)",
            MediaStreamType::Mp4 => "MP4",
            MediaStreamType::Webm => "WebM",
            MediaStreamType::Mp3 => "MP3",
            MediaStreamType::Other => "Stream",
        }
    }

    pub fn category(&self) -> Category {
        match self {
            MediaStreamType::M3u8
            | MediaStreamType::Mpd
            | MediaStreamType::Mp4
            | MediaStreamType::Webm => Category::Video,
            MediaStreamType::Mp3 => Category::Music,
            MediaStreamType::Other => Category::Other,
        }
    }
}

/// The media type of a URL that points straight at a media file (a stream
/// playlist, a video or an audio file).
pub fn direct_media_type(url: &str) -> Option<MediaStreamType> {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    let extension = path.rsplit('.').next().unwrap_or("");
    match extension {
        "m3u8" | "m3u" => Some(MediaStreamType::M3u8),
        "mpd" => Some(MediaStreamType::Mpd),
        "mp4" | "m4v" => Some(MediaStreamType::Mp4),
        "webm" => Some(MediaStreamType::Webm),
        "mp3" | "m4a" | "aac" => Some(MediaStreamType::Mp3),
        _ => None,
    }
}

/// Scan a page for media streams (video/audio)
pub fn scan_media_streams(page_url: &str) -> Result<Vec<MediaStream>, String> {
    // A link that points straight at a media file is the stream itself.
    if let Some(stream_type) = direct_media_type(page_url) {
        return Ok(vec![MediaStream {
            url: page_url.to_string(),
            title: filename_from_url(page_url),
            stream_type,
            quality: None,
            selected: true,
        }]);
    }

    let agent = build_agent(NO_PROGRESS_TIMEOUT_SECS);
    let response = agent.get(page_url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("The page answered with an error ({code})."),
        ureq::Error::Transport(t) => {
            format!(
                "Could not open the page: {}",
                friendly_transport(&t.to_string())
            )
        }
    })?;

    let mut html = String::new();
    response
        .into_reader()
        .take(5 * 1024 * 1024)
        .read_to_string(&mut html)
        .map_err(|e| format!("Could not read the page: {e}"))?;

    let base = origin_of(page_url);
    let mut found: Vec<MediaStream> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Extract title from page
    let title = extract_title(&html).unwrap_or_else(|| "Media".to_string());

    // 1. Look for m3u8 (HLS) streams
    found.extend(find_streams(
        &html,
        &base,
        &title,
        &mut seen,
        MediaStreamType::M3u8,
        &[".m3u8"],
    ));

    // 2. Look for mpd (DASH) streams
    found.extend(find_streams(
        &html,
        &base,
        &title,
        &mut seen,
        MediaStreamType::Mpd,
        &[".mpd"],
    ));

    // 3. Look for direct video files
    found.extend(find_streams(
        &html,
        &base,
        &title,
        &mut seen,
        MediaStreamType::Mp4,
        &[".mp4", ".m4v"],
    ));
    found.extend(find_streams(
        &html,
        &base,
        &title,
        &mut seen,
        MediaStreamType::Webm,
        &[".webm"],
    ));
    found.extend(find_streams(
        &html,
        &base,
        &title,
        &mut seen,
        MediaStreamType::Mp3,
        &[".mp3", ".m4a", ".aac"],
    ));

    // 4. Look for common video embed patterns (YouTube, Vimeo, etc.)
    found.extend(detect_embedded_players(&html, &base, &title, &mut seen));

    // 5. Look for JSON-LD / meta tags with video URLs
    found.extend(extract_media_from_json_ld(&html, &base, &title, &mut seen));

    // 6. Look for common streaming patterns in scripts
    found.extend(extract_streams_from_scripts(
        &html, &base, &title, &mut seen,
    ));

    found.sort_by(|a, b| {
        // Sort by type priority: m3u8/mpd first (adaptive), then direct files
        let a_prio = match a.stream_type {
            MediaStreamType::M3u8 => 0,
            MediaStreamType::Mpd => 1,
            MediaStreamType::Mp4 => 2,
            MediaStreamType::Webm => 3,
            MediaStreamType::Mp3 => 4,
            MediaStreamType::Other => 5,
        };
        let b_prio = match b.stream_type {
            MediaStreamType::M3u8 => 0,
            MediaStreamType::Mpd => 1,
            MediaStreamType::Mp4 => 2,
            MediaStreamType::Webm => 3,
            MediaStreamType::Mp3 => 4,
            MediaStreamType::Other => 5,
        };
        a_prio.cmp(&b_prio)
    });

    Ok(found)
}

/// The nearest character boundary at or before `index`.
fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// The nearest character boundary at or after `index`.
fn ceil_char_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

fn find_streams(
    html: &str,
    base: &str,
    title: &str,
    seen: &mut std::collections::HashSet<String>,
    stream_type: MediaStreamType,
    extensions: &[&str],
) -> Vec<MediaStream> {
    let mut found = Vec::new();
    let lower = html.to_ascii_lowercase();

    for ext in extensions {
        let mut cursor = 0usize;
        while let Some(pos) = lower[cursor..].find(ext) {
            let abs_pos = cursor + pos;
            cursor = abs_pos + ext.len();
            if found.len() >= 50 {
                break;
            }

            // The window around the extension: the byte offsets may land inside
            // a multi-byte character on a page written in another alphabet, so
            // they are moved to the nearest boundary before the slice (that
            // used to panic the grabber on such pages).
            let start = floor_char_boundary(html, abs_pos.saturating_sub(200));
            let end = ceil_char_boundary(html, (abs_pos + ext.len() + 200).min(html.len()));
            let context = &html[start..end];

            // Find the full URL
            if let Some(url) = extract_url_around(context, ext, base) {
                let url_lower = url.to_ascii_lowercase();
                if !seen.insert(url_lower.clone()) {
                    continue;
                }

                // Extract quality from URL if present
                let quality = extract_quality(&url);

                found.push(MediaStream {
                    url,
                    title: format!(
                        "{} ({})",
                        title,
                        quality.as_deref().unwrap_or(stream_type.label())
                    ),
                    stream_type: stream_type.clone(),
                    quality,
                    selected: true,
                });
            }
        }
    }
    found
}

fn extract_url_around(context: &str, ext: &str, base: &str) -> Option<String> {
    // Look for URL patterns around the extension
    let bytes = context.as_bytes();
    let pos = context.to_ascii_lowercase().find(ext)?;

    // Find start of URL (quote, space, or beginning)
    let mut start = pos;
    while start > 0 {
        let c = bytes[start - 1];
        if c == b'"' || c == b'\'' || c == b' ' || c == b'\n' || c == b'\t' || c == b'<' {
            break;
        }
        start -= 1;
    }

    // Find end of URL
    let mut end = pos + ext.len();
    while end < bytes.len() {
        let c = bytes[end];
        if c == b'"' || c == b'\'' || c == b' ' || c == b'\n' || c == b'\t' || c == b'>' {
            break;
        }
        end += 1;
    }

    let raw = &context[start..end].trim();
    if raw.is_empty() || raw.starts_with("javascript:") || raw.starts_with("data:") {
        return None;
    }

    // Resolve relative URLs
    resolve_media_url(base, raw)
}

fn resolve_media_url(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() {
        return None;
    }
    if link.starts_with("http://") || link.starts_with("https://") {
        return Some(link.to_string());
    }
    if link.starts_with("//") {
        let scheme = base.split("://").next().unwrap_or("https");
        return Some(format!("{scheme}:{link}"));
    }
    if link.starts_with('/') {
        return Some(format!("{base}{link}"));
    }
    // Relative URL
    Some(format!("{base}/{link}"))
}

fn extract_quality(url: &str) -> Option<String> {
    // Look for quality indicators in URL
    let patterns = [
        ("1080", "1080p"),
        ("720", "720p"),
        ("480", "480p"),
        ("360", "360p"),
        ("2160", "4K"),
        ("1920", "1080p"),
        ("1280", "720p"),
        ("854", "480p"),
        ("640", "360p"),
        ("_hd", "HD"),
        ("_sd", "SD"),
        ("_fhd", "Full HD"),
        ("_uhd", "4K"),
    ];
    let lower = url.to_ascii_lowercase();
    for (pat, label) in patterns {
        if lower.contains(pat) {
            return Some(label.to_string());
        }
    }
    None
}

fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    if let Some(start) = lower.find("<title>") {
        let start = start + 7;
        if let Some(end) = lower[start..].find("</title>") {
            return Some(html[start..start + end].trim().to_string());
        }
    }
    // Try meta og:title
    if let Some(start) = lower.find("og:title") {
        if let Some(content_start) = lower[start..].find("content=") {
            let abs = start + content_start + 8;
            if abs < html.len() {
                let quote = html[abs..].chars().next().unwrap_or('"');
                if let Some(end) = html[abs + 1..].find(quote) {
                    return Some(html[abs + 1..abs + 1 + end].trim().to_string());
                }
            }
        }
    }
    None
}

fn detect_embedded_players(
    html: &str,
    base: &str,
    title: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<MediaStream> {
    let mut found = Vec::new();
    let lower = html.to_ascii_lowercase();

    // YouTube embeds
    if let Some(video_id) = extract_youtube_id(&lower) {
        let url = format!("https://www.youtube.com/watch?v={video_id}");
        if seen.insert(url.clone()) {
            found.push(MediaStream {
                url,
                title: format!("{} (YouTube)", title),
                stream_type: MediaStreamType::Other,
                quality: Some("YouTube".to_string()),
                selected: true,
            });
        }
    }

    // Vimeo embeds
    if let Some(video_id) = extract_vimeo_id(&lower) {
        let url = format!("https://vimeo.com/{video_id}");
        if seen.insert(url.clone()) {
            found.push(MediaStream {
                url,
                title: format!("{} (Vimeo)", title),
                stream_type: MediaStreamType::Other,
                quality: Some("Vimeo".to_string()),
                selected: true,
            });
        }
    }

    // Generic iframe embeds with video sources
    for iframe in extract_iframe_srcs(html) {
        let abs = resolve_media_url(base, &iframe);
        if let Some(url) = abs {
            if seen.insert(url.clone()) {
                found.push(MediaStream {
                    url: url.clone(),
                    title: format!("{} (Embed)", title),
                    stream_type: MediaStreamType::Other,
                    quality: Some("Embed".to_string()),
                    selected: true,
                });
            }
        }
    }

    found
}

fn extract_youtube_id(html: &str) -> Option<String> {
    // youtube.com/embed/VIDEO_ID
    // youtube.com/watch?v=VIDEO_ID
    // youtu.be/VIDEO_ID
    let patterns = [
        "youtube.com/embed/",
        "youtube.com/v/",
        "youtu.be/",
        "youtube.com/watch?v=",
    ];
    for pat in patterns {
        if let Some(pos) = html.find(pat) {
            let start = pos + pat.len();
            let mut end = start;
            while end < html.len() {
                let c = html[end..].chars().next()?;
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    end += c.len_utf8();
                } else {
                    break;
                }
            }
            let id = &html[start..end];
            if id.len() >= 11 {
                return Some(id[..11].to_string());
            }
        }
    }
    None
}

fn extract_vimeo_id(html: &str) -> Option<String> {
    // vimeo.com/VIDEO_ID
    // player.vimeo.com/video/VIDEO_ID
    let patterns = ["vimeo.com/", "player.vimeo.com/video/"];
    for pat in patterns {
        if let Some(pos) = html.find(pat) {
            let start = pos + pat.len();
            let mut end = start;
            while end < html.len() {
                let c = html[end..].chars().next()?;
                if c.is_ascii_digit() {
                    end += c.len_utf8();
                } else {
                    break;
                }
            }
            let id = &html[start..end];
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn extract_iframe_srcs(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(pos) = lower[cursor..].find("<iframe") {
        let abs_pos = cursor + pos;
        cursor = abs_pos + 6;
        if found.len() >= 20 {
            break;
        }
        let end_tag = lower[abs_pos..]
            .find("</iframe>")
            .unwrap_or(lower.len() - abs_pos);
        let iframe_html = &html[abs_pos..abs_pos + end_tag];

        if let Some(src_pos) = iframe_html.to_ascii_lowercase().find("src=") {
            let start = src_pos + 4;
            let quote = iframe_html[start..].chars().next().unwrap_or('"');
            if let Some(end) = iframe_html[start + 1..].find(quote) {
                let src = &iframe_html[start + 1..start + 1 + end];
                if src.contains("video") || src.contains("player") || src.contains("embed") {
                    found.push(src.to_string());
                }
            }
        }
    }
    found
}

fn extract_media_from_json_ld(
    html: &str,
    base: &str,
    title: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<MediaStream> {
    let mut found = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(pos) = lower[cursor..].find("application/ld+json") {
        let abs_pos = cursor + pos;
        cursor = abs_pos + 20;
        if let Some(script_start) = lower[abs_pos..].find("<script") {
            let script_abs = abs_pos + script_start;
            if let Some(script_end) = lower[script_abs..].find("</script>") {
                let json_text = &html[script_abs..script_abs + script_end];
                if let Some(content_start) = json_text.find('>') {
                    let content = &json_text[content_start + 1..];
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(content) {
                        found.extend(parse_json_ld_media(&json, base, title, seen));
                    }
                }
            }
        }
    }
    found
}

fn parse_json_ld_media(
    json: &serde_json::Value,
    base: &str,
    title: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<MediaStream> {
    let mut found = Vec::new();
    // Look for VideoObject or AudioObject
    if let Some(arr) = json.as_array() {
        for item in arr {
            found.extend(parse_json_ld_media(item, base, title, seen));
        }
    } else if let Some(obj) = json.as_object() {
        let type_str = obj.get("@type").and_then(|v| v.as_str()).unwrap_or("");
        if type_str.contains("VideoObject")
            || type_str.contains("AudioObject")
            || type_str.contains("MediaObject")
        {
            if let Some(content_url) = obj.get("contentUrl").and_then(|v| v.as_str()) {
                if let Some(url) = resolve_media_url(base, content_url) {
                    if seen.insert(url.clone()) {
                        found.push(MediaStream {
                            url,
                            title: title.to_string(),
                            stream_type: if type_str.contains("Audio") {
                                MediaStreamType::Mp3
                            } else {
                                MediaStreamType::Mp4
                            },
                            quality: None,
                            selected: true,
                        });
                    }
                }
            }
            if let Some(embed_url) = obj.get("embedUrl").and_then(|v| v.as_str()) {
                if let Some(url) = resolve_media_url(base, embed_url) {
                    if seen.insert(url.clone()) {
                        found.push(MediaStream {
                            url,
                            title: format!("{} (Embed)", title),
                            stream_type: MediaStreamType::Other,
                            quality: Some("Embed".to_string()),
                            selected: true,
                        });
                    }
                }
            }
        }
        // Recursively check nested objects
        for v in obj.values() {
            found.extend(parse_json_ld_media(v, base, title, seen));
        }
    }
    found
}

fn extract_streams_from_scripts(
    html: &str,
    base: &str,
    title: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<MediaStream> {
    let mut found = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(pos) = lower[cursor..].find("<script") {
        let abs_pos = cursor + pos;
        cursor = abs_pos + 7;
        if found.len() >= 30 {
            break;
        }
        if let Some(script_end) = lower[abs_pos..].find("</script>") {
            let script_content = &html[abs_pos..abs_pos + script_end];
            if let Some(content_start) = script_content.find('>') {
                let js = &script_content[content_start + 1..];
                // Look for common streaming patterns in JavaScript
                found.extend(find_streams_in_js(js, base, title, seen));
            }
        }
    }
    found
}

fn find_streams_in_js(
    js: &str,
    base: &str,
    title: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<MediaStream> {
    let mut found = Vec::new();
    let js_lower = js.to_ascii_lowercase();

    // Look for m3u8, mpd, mp4, webm, mp3 in JS
    let stream_patterns = [
        (".m3u8", MediaStreamType::M3u8),
        (".mpd", MediaStreamType::Mpd),
        (".mp4", MediaStreamType::Mp4),
        (".webm", MediaStreamType::Webm),
        (".mp3", MediaStreamType::Mp3),
        (".m4a", MediaStreamType::Mp3),
        (".m4v", MediaStreamType::Mp4),
    ];

    for (ext, stream_type) in stream_patterns {
        let mut cursor = 0usize;
        while let Some(pos) = js_lower[cursor..].find(ext) {
            let abs_pos = cursor + pos;
            cursor = abs_pos + ext.len();
            if found.len() >= 20 {
                break;
            }

            // Extract quoted string around this position
            if let Some(url) = extract_quoted_string_around(js, abs_pos, ext, base) {
                let url_lower = url.to_ascii_lowercase();
                if !seen.insert(url_lower.clone()) {
                    continue;
                }
                let quality = extract_quality(&url);
                found.push(MediaStream {
                    url,
                    title: format!(
                        "{} ({})",
                        title,
                        quality.as_deref().unwrap_or(stream_type.label())
                    ),
                    stream_type: stream_type.clone(),
                    quality,
                    selected: true,
                });
            }
        }
    }
    found
}

fn extract_quoted_string_around(text: &str, pos: usize, ext: &str, base: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let ext_len = ext.len();
    let search_end = pos + ext_len;

    // Find the opening quote before the URL
    let mut start = pos;
    while start > 0 {
        let c = bytes[start - 1];
        if c == b'"' || c == b'\'' || c == b'`' {
            start -= 1;
            break;
        }
        if c == b' ' || c == b'\n' || c == b'\t' || c == b'{' || c == b'(' {
            // Not a quoted string
            return None;
        }
        start -= 1;
    }

    // Find the closing quote
    let quote = bytes[start];
    let mut end = search_end;
    while end < bytes.len() {
        if bytes[end] == quote {
            end += 1;
            break;
        }
        end += 1;
    }

    let raw = &text[start..end].trim();
    if raw.is_empty() || raw.starts_with("javascript:") || raw.starts_with("data:") {
        return None;
    }

    resolve_media_url(base, raw)
}

#[derive(Clone, Debug)]
pub struct GrabLink {
    pub url: String,
    pub name: String,
    pub category: Category,
    pub selected: bool,
    /// `Referer` + `User-Agent` the page (or yt-dlp) needs for this URL. A
    /// googlevideo or CDN link answers 403 to a request without them, and a
    /// row that looks right in the list then fails in the engine.
    pub headers: Vec<(String, String)>,
}

pub fn scan_links(page_url: &str, filter: GrabFilter) -> Result<Vec<GrabLink>, String> {
    let agent = build_agent(NO_PROGRESS_TIMEOUT_SECS);
    let response = agent.get(page_url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("The page answered with an error ({code})."),
        ureq::Error::Transport(t) => {
            format!(
                "Could not open the page: {}",
                friendly_transport(&t.to_string())
            )
        }
    })?;

    let mut html = String::new();
    response
        .into_reader()
        .take(3 * 1024 * 1024)
        .read_to_string(&mut html)
        .map_err(|e| format!("Could not read the page: {e}"))?;

    let base = origin_of(page_url);
    let lower = html.to_ascii_lowercase();
    let mut found: Vec<GrabLink> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for attribute in ["href=", "src=", "data-src="] {
        let mut cursor = 0usize;
        while let Some(rel) = lower[cursor..].find(attribute) {
            let pos = cursor + rel + attribute.len();
            cursor = pos;
            if found.len() >= 300 {
                break;
            }
            let bytes = html.as_bytes();
            let mut i = pos;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\n') {
                i += 1;
            }
            let quote = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                Some(q)
            } else {
                None
            };
            let start = i;
            while i < bytes.len() {
                if let Some(q) = quote {
                    if bytes[i] == q {
                        break;
                    }
                } else if bytes[i] == b' ' || bytes[i] == b'>' || bytes[i] == b'\t' {
                    break;
                }
                i += 1;
            }
            let raw = html[start..i].trim();
            if raw.is_empty() || raw.starts_with('#') || raw.starts_with("javascript:") {
                continue;
            }
            let raw = decode_entities(raw);
            let Some(absolute) = resolve_url(&base, page_url, &raw) else {
                continue;
            };
            let name = filename_from_url(&absolute);
            let category = Category::from_filename(&name);
            if !filter.accepts(category) {
                continue;
            }
            if !seen.insert(absolute.clone()) {
                continue;
            }
            // A DASH manifest is listed (the page links it) but it is not
            // selected: the engine refuses it, and a selected row that cannot
            // be added would be a trap.
            let dashed = is_dash_manifest(&absolute);
            found.push(GrabLink {
                url: absolute,
                name,
                category,
                selected: !dashed,
                headers: Vec::new(),
            });
        }
    }

    found.sort_by_key(|a| a.name.to_ascii_lowercase());
    Ok(found)
}

fn decode_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

pub(crate) fn origin_of(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let after = &url[scheme_end + 3..];
    let host_end = after.find('/').unwrap_or(after.len());
    format!("{}{}", &url[..scheme_end + 3], &after[..host_end])
}

pub(crate) fn resolve_url(base_origin: &str, page_url: &str, link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() {
        return None;
    }
    if link.starts_with("http://") || link.starts_with("https://") {
        return Some(link.to_string());
    }
    if let Some(rest) = link.strip_prefix("//") {
        let scheme = page_url.split("://").next().unwrap_or("https");
        return Some(format!("{scheme}://{rest}"));
    }
    if link.starts_with('/') {
        return Some(format!("{base_origin}{link}"));
    }
    if link.starts_with("mailto:") || link.starts_with("data:") || link.starts_with("tel:") {
        return None;
    }
    let clean_page = page_url.split('#').next().unwrap_or(page_url);
    let clean_page = clean_page.split('?').next().unwrap_or(clean_page);
    let directory = match clean_page.rfind('/') {
        Some(index) if index > clean_page.find("://").map(|p| p + 2).unwrap_or(0) => {
            &clean_page[..=index]
        }
        _ => return Some(format!("{base_origin}/{link}")),
    };
    Some(format!("{directory}{link}"))
}

pub fn open_in_explorer(path: &Path, select: bool) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("explorer.exe");
        if select {
            let arg = format!("/select,{}", path.to_string_lossy());
            command.arg(arg);
        } else {
            command.arg(path);
        }
        let _ = command.creation_flags(0x0800_0000).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = select;
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

pub fn open_file(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("The file is no longer at its saved location.".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

pub fn describe_size(downloaded: u64, total: u64) -> String {
    if total == 0 {
        format_bytes(downloaded)
    } else if downloaded >= total {
        format_bytes(total)
    } else {
        format!("{} of {}", format_bytes(downloaded), format_bytes(total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_cover_the_whole_file() {
        for total in [1u64, 100, 1024 * 1024, 10_000_001] {
            for count in 1..=8usize {
                let ranges = split_ranges(total, count);
                assert_eq!(ranges.first().unwrap().start, 0);
                assert_eq!(ranges.last().unwrap().end, total - 1);
                let covered: u64 = ranges.iter().map(|r| r.len()).sum();
                assert_eq!(covered, total);
                for pair in ranges.windows(2) {
                    assert_eq!(pair[0].end + 1, pair[1].start);
                }
            }
        }
    }

    #[test]
    fn the_mirrors_are_tried_after_the_main_address() {
        // The file is looked for in the main address first, then in the
        // mirrors.
        let mut task = Download {
            url: "https://a.test/file.zip".to_string(),
            mirrors: vec![
                "https://b.test/file.zip".to_string(),
                "https://c.test/file.zip".to_string(),
            ],
            ..Default::default()
        };
        assert_eq!(
            address_list(&task),
            vec![
                "https://a.test/file.zip".to_string(),
                "https://b.test/file.zip".to_string(),
                "https://c.test/file.zip".to_string(),
            ]
        );

        // The same address is never asked twice.
        task.mirrors = vec![
            "https://b.test/file.zip".to_string(),
            "https://a.test/file.zip".to_string(),
            "  ".to_string(),
        ];
        assert_eq!(
            address_list(&task),
            vec![
                "https://a.test/file.zip".to_string(),
                "https://b.test/file.zip".to_string(),
            ]
        );

        // A download without mirrors has only one address.
        task.mirrors.clear();
        assert_eq!(address_list(&task).len(), 1);
    }

    #[test]
    fn content_range_parsing() {
        assert_eq!(parse_content_range_total("bytes 0-0/12345"), Some(12345));
        assert_eq!(parse_content_range_total("bytes */999"), Some(999));
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
        assert_eq!(parse_content_range_start("bytes 200-1000/67589"), Some(200));
        assert_eq!(parse_content_range_start("bytes 0-0/1234"), Some(0));
        assert_eq!(parse_content_range_start("bytes */999"), None);
    }

    #[test]
    fn a_stop_after_n_bytes_caps_the_total() {
        assert_eq!(effective_total(1000, None), 1000);
        assert_eq!(effective_total(1000, Some(0)), 1000);
        assert_eq!(effective_total(1000, Some(400)), 400);
        assert_eq!(effective_total(1000, Some(5000)), 1000);
    }

    #[test]
    fn the_retry_after_is_read_only_when_it_is_a_number() {
        assert_eq!(retry_after_seconds("120"), Some(120));
        assert_eq!(retry_after_seconds(" 30 "), Some(30));
        assert_eq!(retry_after_seconds("Wed, 21 Oct 2015 07:28:00 GMT"), None);
        assert_eq!(retry_after_seconds(""), None);
    }

    #[test]
    fn a_long_error_message_with_another_alphabet_does_not_panic() {
        // A host name or a Windows message can contain multi-byte characters;
        // cutting at byte 140 used to panic the worker thread.
        let message = "é".repeat(300);
        let short = friendly_transport(&message);
        assert!(short.ends_with("..."));
        assert!(short.chars().count() <= 144);
    }

    #[test]
    fn the_stream_scanner_survives_another_alphabet() {
        // The window around the extension used to be sliced at a byte offset
        // that can fall inside a character of an Arabic or French page.
        let page = format!(
            "<p>{}</p><a href=\"https://cdn.test/video.mp4\">فيديو</a><p>{}</p>",
            "é".repeat(140),
            "ع".repeat(140)
        );
        let mut seen = std::collections::HashSet::new();
        let found = find_streams(
            &page,
            "https://site.test",
            "titre",
            &mut seen,
            MediaStreamType::Mp4,
            &[".mp4"],
        );
        assert!(
            found.iter().any(|stream| stream.url.contains("video.mp4")),
            "the link is still found"
        );
        // The same page around an extension that sits right after a character.
        assert!(floor_char_boundary("é", 1) == 0);
        assert!(ceil_char_boundary("é", 1) == 2);
    }

    #[test]
    fn the_login_is_a_basic_header() {
        // The RFC test vectors of base64.
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        // A login of the user, the way a server reads it.
        assert_eq!(basic_auth("user:pass"), "Basic dXNlcjpwYXNz");
        assert_eq!(basic_auth("  user:pass  "), "Basic dXNlcjpwYXNz");
    }

    /// A server that only answers with the right Basic login.
    #[test]
    fn a_site_that_needs_a_login_is_fetched_with_it() {
        let body = sample_bytes(120 * 1024);
        let served = body.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            let authorised = headers.iter().any(|header| {
                header
                    .split_once(':')
                    .map(|(name, value)| {
                        name.eq_ignore_ascii_case("authorization")
                            && value.trim() == "Basic dXNlcjpwYXNz"
                    })
                    .unwrap_or(false)
            });
            if !authorised {
                respond(stream, "401 Unauthorized", &[], b"");
                return;
            }
            match range_of(headers, served.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                ),
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        // Without the login the download fails with the sentence of a refusal.
        let refused_dir = test_dir("auth-refused");
        let refused = task_in(&refused_dir, server.url("/file.bin"));
        let (rt, handle) = spawn(
            refused.clone(),
            EngineOptions {
                connections: 1,
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Error);
        assert!(
            live.error.unwrap_or_default().contains("refused"),
            "the message says the server refused"
        );
        let _ = fs::remove_dir_all(&refused_dir);

        // With it, the file arrives.
        let dir = test_dir("auth-ok");
        let task = task_in(&dir, server.url("/file.bin"));
        let (rt, handle) = spawn(
            task.clone(),
            EngineOptions {
                connections: 2,
                profile: RequestProfile {
                    auth: "user:pass".to_string(),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_burst_lowers_the_limit_for_the_next_download() {
        // The table is global: a test that writes to it leaves it clean.
        clear_host_limits();
        assert_eq!(connections_for("https://slow.test/big.iso", 16), 16);
        // Sixteen connections were running when the server said 429: the host
        // is remembered with that number, and the next file starts there.
        lower_host_limit("https://slow.test/big.iso", 16);
        assert_eq!(host_limit("https://slow.test/big.iso"), Some(16));
        lower_host_limit("https://slow.test/other.iso", 4);
        assert_eq!(
            host_limit("https://slow.test/big.iso"),
            Some(4),
            "the limit only goes down"
        );
        assert_eq!(connections_for("https://slow.test/third.iso", 16), 4);
        assert_eq!(
            connections_for("https://fast.test/third.iso", 16),
            16,
            "another host keeps its own number"
        );
        // A host is known by its name only: the path and the query do not
        // make another host.
        lower_host_limit("https://slow.test/a?b=1", 2);
        assert_eq!(host_limit("https://slow.test/elsewhere/file"), Some(2));
        // The floor: a host never drops to zero connections.
        lower_host_limit("https://slow.test/big.iso", 0);
        assert_eq!(connections_for("https://slow.test/big.iso", 8), 1);
        clear_host_limits();
        assert!(host_limits_snapshot().is_empty());
    }

    #[test]
    fn a_free_worker_cuts_the_piece_that_is_still_running() {
        // 8 MiB in two pieces of 4 MiB. Two workers take them; the third call
        // has no planned piece left, so it cuts the widest running piece and
        // the head of that piece stops at the middle.
        let dir = std::env::temp_dir().join(format!("flowget-cut-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let target = dir.join("cut.bin");
        // Two pieces of 4 MiB each: no planned piece is left after the two
        // workers have theirs, so the third call can only be a cut.
        let ranges = vec![
            SegRange {
                start: 0,
                end: 4 * 1024 * 1024 - 1,
            },
            SegRange {
                start: 4 * 1024 * 1024,
                end: 8 * 1024 * 1024 - 1,
            },
        ];
        let plan = Plan::new(&ranges);

        let first = next_piece(&plan, &target).expect("the first piece");
        assert_eq!(first.start, ranges[0].start);
        let second = next_piece(&plan, &target).expect("the second piece");
        assert_eq!(second.start, ranges[1].start);

        let tail = next_piece(&plan, &target).expect("a cut");
        // A part that has not started has nothing on disk: the cut is the
        // second half of the widest piece, and that piece is now shorter.
        let len = tail.end.value() - tail.start + 1;
        assert!(len >= MIN_SPLIT, "a tail is at least MIN_SPLIT: {len}");
        assert_eq!(
            tail.part,
            ranges.len(),
            "the first cut takes the first free part"
        );
        // The head of the cut piece is the part that ends right where the tail
        // starts; it is shorter than the piece as it was planned.
        let parts_before = plan.parts();
        let cut_head = parts_before
            .iter()
            .find(|(start, end, part)| {
                *start < tail.start && *end + 1 == tail.start && *part < ranges.len()
            })
            .copied()
            .expect("the head of the cut");
        assert!(
            cut_head.1 < ranges[cut_head.2].end,
            "the head was shortened to the middle"
        );
        let parts = plan.parts();
        assert_eq!(parts.len(), 3, "two planned pieces and one tail");
        // Every byte is in exactly one part.
        assert_eq!(parts.first().unwrap().0, 0);
        assert_eq!(
            parts.last().unwrap().1,
            ranges.last().unwrap().end,
            "the last byte of the tail is the last byte of the file"
        );
        for pair in parts.windows(2) {
            assert_eq!(pair[0].1 + 1, pair[1].0, "the parts meet");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plan_hands_out_every_piece_once_and_then_stops_cutting_small_ones() {
        // 4 MiB on three connections: every piece is around 1 MiB, so after
        // the planned ones only pieces of at least 2 x MIN_SPLIT are cut, and
        // the plan always ends: `next_piece` returns `None` at some point
        // (nothing left to cut), and the parts still cover the file.
        let dir = std::env::temp_dir().join(format!("flowget-plan-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let target = dir.join("plan.bin");
        let total = 4 * 1024 * 1024u64;
        let plan = Plan::new(&plan_ranges(total, 3));
        let mut handed = 0;
        while next_piece(&plan, &target).is_some() {
            handed += 1;
            assert!(handed < 1000, "the plan must run out");
        }
        assert!(handed >= 3, "at least the planned pieces were handed out");
        let parts = plan.parts();
        let mut covered = 0u64;
        for (start, end, _) in &parts {
            covered += end.saturating_sub(*start) + 1;
        }
        assert_eq!(covered, total, "every byte is in one part");
        for pair in parts.windows(2) {
            assert_eq!(pair[0].1 + 1, pair[1].0, "the parts meet");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_smaller_than_two_min_splits_is_not_cut() {
        // 600 KiB on 4 connections: no piece is 1 MiB, so no cut can happen.
        let dir = std::env::temp_dir().join(format!("flowget-small-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let target = dir.join("small.bin");
        let plan = Plan::new(&plan_ranges(600 * 1024, 4));
        let mut taken = 0;
        while let Some(piece) = next_piece(&plan, &target) {
            assert_eq!(piece.part, piece.index);
            taken += 1;
        }
        assert!(taken >= 1);
        assert!(plan.tails.lock().unwrap().is_empty());
        assert_eq!(plan.parts().len(), taken, "no part was added");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_big_file_is_cut_into_more_pieces_than_there_are_connections() {
        // 100 MiB on four connections: 32 pieces of ~3 MiB, so a slow piece does
        // not leave a connection idle.
        let total = 100 * 1024 * 1024u64;
        let ranges = plan_ranges(total, 4);
        assert!(ranges.len() > 4, "the plan has {} pieces", ranges.len());
        assert!(ranges.len() <= MAX_PARTS);
        // Every piece of the file is covered exactly once, in order.
        assert_eq!(ranges.first().unwrap().start, 0);
        assert_eq!(ranges.last().unwrap().end, total - 1);
        assert_eq!(ranges.iter().map(|range| range.len()).sum::<u64>(), total);
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].end + 1, pair[1].start);
        }
        // A small file keeps the shape of the old plan.
        assert_eq!(plan_ranges(700 * 1024, 4).len(), 4);
        assert!(plan_ranges(0, 4).is_empty());
    }

    #[test]
    fn the_queue_of_pieces_feeds_every_connection() {
        // 8 MiB on two connections: the plan has four pieces, so each worker
        // takes a second piece after the first (the queue, not one thread per
        // piece).
        let body = sample_bytes(8 * 1024 * 1024);
        let served = body.clone();
        let planned = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let planned_for_server = planned.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            let requested = range_start(headers);
            if requested.is_some() && requested != Some(0) {
                planned_for_server.fetch_add(1, Ordering::SeqCst);
            }
            match range_of(headers, served.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                ),
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("queue-pieces");
        let task = task_in(&dir, server.url("/big.bin"));
        let (rt, handle) = spawn(
            task.clone(),
            EngineOptions {
                connections: 2,
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 40);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        // At least the probe and one piece per worker beyond the first two.
        assert!(
            planned.load(Ordering::SeqCst) >= 2,
            "the workers shared the pieces"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Encrypts one segment the way an AES-128 HLS packager does (PKCS7).
    fn encrypt_segment(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
        use aes::cipher::{block_padding::Pkcs7, BlockModeEncrypt, KeyIvInit};
        let key_bytes = *key;
        let iv_bytes = *iv;
        cbc::Encryptor::<aes::Aes128>::new(&key_bytes.into(), &iv_bytes.into())
            .encrypt_padded_vec::<Pkcs7>(data)
    }

    fn hex_of(bytes: &[u8; 16]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn an_aes128_stream_is_decrypted_and_joined() {
        let key = [0x42u8; 16];
        let iv = [0x24u8; 16];
        // Three segments of different lengths, so the padding of each one
        // matters (a segment is decrypted on its own).
        let plain: Vec<Vec<u8>> = (0..3usize)
            .map(|index| {
                let mut data = format!("segment {index} of the encrypted stream").into_bytes();
                data.extend(std::iter::repeat_n(b'.', index * 11));
                data
            })
            .collect();
        let encrypted: Vec<Vec<u8>> = plain
            .iter()
            .map(|segment| encrypt_segment(segment, &key, &iv))
            .collect();
        let playlist = format!(
            "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\",IV=0x{}\n{}\n#EXT-X-ENDLIST\n",
            hex_of(&iv),
            (0..3usize)
                .map(|index| format!("#EXTINF:4,\nseg{index}.ts"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let served_playlist = playlist.clone();
        let served_key = key;
        let served_segments = encrypted.clone();
        let server = TestServer::start(move |path, _headers, stream| match path {
            "/playlist.m3u8" => respond(stream, "200 OK", &[], served_playlist.as_bytes()),
            "/key.bin" => respond(stream, "200 OK", &[], &served_key),
            other => {
                let index = other
                    .trim_start_matches("/seg")
                    .trim_end_matches(".ts")
                    .parse::<usize>()
                    .unwrap_or(usize::MAX);
                match served_segments.get(index) {
                    Some(body) => respond(stream, "200 OK", &[], body),
                    None => respond(stream, "404 Not Found", &[], b""),
                }
            }
        });
        let dir = test_dir("aes128");
        let mut task = task_in(&dir, server.url("/playlist.m3u8"));
        // The output keeps this name (only a `.m3u8` name becomes `.ts`).
        task.filename = "stream.ts".to_string();
        let (rt, handle) = spawn(
            task.clone(),
            EngineOptions {
                connections: 2,
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 30);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        let joined: Vec<u8> = plain.concat();
        assert_eq!(
            fs::read(task.path()).expect("the joined file"),
            joined,
            "the decrypted segments are joined in order"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_resume_does_not_reopen_the_pieces_that_are_already_on_the_disk() {
        // The bug: `Plan::new` put every piece in the open queue, so a start
        // after a pause handed the finished pieces out again. A worker that
        // got one wrote nothing (it sees the full part file and returns), but
        // the piece was "running", and "the widest running piece" is what the
        // plan cuts: a resume could pick a piece with nothing left to fetch.
        let dir = test_dir("plan-resume");
        let target = dir.join("file.bin");
        let ranges = vec![
            SegRange { start: 0, end: 999 },
            SegRange {
                start: 1000,
                end: 1999,
            },
            SegRange {
                start: 2000,
                end: 2999,
            },
        ];
        // The first piece is complete, the second is half there, the third
        // was never started.
        fs::write(part_path(&target, 0), vec![0u8; 1000]).expect("the finished piece");
        fs::write(part_path(&target, 1), vec![0u8; 500]).expect("the half piece");
        let plan = Plan::for_resume(&ranges, &target);
        assert_eq!(
            plan.parts().len(),
            3,
            "every piece is still part of the file"
        );
        let mut opened = 0;
        while next_piece(&plan, &target).is_some() {
            opened += 1;
            if opened > 10 {
                break;
            }
        }
        assert_eq!(
            opened, 2,
            "only the half piece and the empty one are handed to a worker"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pause_is_read_before_the_parts_are_merged() {
        // The other half of the same flake: every byte of the file was on the
        // disk, a pause came in, and the old code joined the parts and
        // published `Complete` without ever looking at the flag - so a click
        // on Pause a millisecond before the end did nothing, and the caller
        // was told the file was finished while it was still being joined.
        //
        // The race itself cannot be written without a hook inside the
        // function, so the order is what the test pins: the pause is read
        // before the merge is called.
        let source = include_str!("engine.rs");
        let pause = source
            .find("// A pause that arrives once every byte is on the disk but before the file")
            .expect("the pause check before the merge is gone");
        let merge = source
            .find("merge_parts_hashed(&path, &parts, total)")
            .expect("the merge call is gone");
        assert!(
            pause < merge,
            "the pause must be read before the parts are merged"
        );
    }

    #[test]
    fn a_paused_segmented_download_resumes_and_matches_the_file() {
        let body = sample_bytes(12 * 1024 * 1024);
        let served = body.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            // A little delay per answer, so the download can be paused in the
            // middle (a local server is otherwise faster than the test).
            thread::sleep(Duration::from_millis(40));
            match range_of(headers, served.len()) {
                Some((start, end)) => {
                    // No open-ended answer: the whole file on one connection
                    // can arrive before the pause does, and then the test is
                    // measuring the scheduler, not the pause. Every answer is
                    // a slice, so the file is always several answers away from
                    // the end when the pause is asked for.
                    let end = end.min(start + 512 * 1024 - 1).min(served.len() - 1);
                    respond(
                        stream,
                        "206 Partial Content",
                        &[
                            (
                                "Content-Range",
                                format!("bytes {start}-{end}/{}", served.len()),
                            ),
                            ("ETag", "\"v1\"".to_string()),
                        ],
                        &served[start..=end],
                    )
                }
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("pause-resume");
        let task = task_in(&dir, server.url("/big.bin"));
        let options = || EngineOptions {
            connections: 2,
            ..Default::default()
        };

        let (rt, handle) = spawn(task.clone(), options());
        let started = Instant::now();
        loop {
            let live = rt.snapshot();
            if live.downloaded > 1024 * 1024 || started.elapsed() > Duration::from_secs(10) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        rt.request_pause();
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(
            live.status,
            LiveStatus::Paused,
            "after pause: downloaded={} error={:?}",
            live.downloaded,
            live.error
        );

        // The app starts the download again from the window (a new worker).
        let (rt, handle) = spawn(task.clone(), options());
        let live = wait_done(&rt, 60);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cap_on_the_size_cuts_a_segmented_download() {
        let body = sample_bytes(3 * 1024 * 1024);
        let served = body.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            match range_of(headers, served.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                ),
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("stop-at");
        let task = task_in(&dir, server.url("/big.bin"));
        let cap = 1024 * 1024u64;
        let (rt, handle) = spawn(
            task.clone(),
            EngineOptions {
                connections: 4,
                stop_at_bytes: Some(cap),
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 30);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        let written = fs::read(task.path()).expect("the file");
        assert_eq!(written.len() as u64, cap, "the file stops at the cap");
        assert_eq!(written, &body[..cap as usize]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_replaced_on_the_server_is_not_joined_with_the_old_pieces() {
        // The server keeps its body and its validator in a shared cell: the
        // test changes both while the download is paused.
        let state = std::sync::Arc::new(Mutex::new((
            sample_bytes(8 * 1024 * 1024),
            "\"v1\"".to_string(),
        )));
        let state_for_server = state.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            // Slow enough to be paused in the middle of the file: the window
            // of the progress is updated a few times a second.
            thread::sleep(Duration::from_millis(200));
            let (body, etag) = {
                let guard = state_for_server.lock().unwrap_or_else(|e| e.into_inner());
                (guard.0.clone(), guard.1.clone())
            };
            match range_of(headers, body.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[
                        (
                            "Content-Range",
                            format!("bytes {start}-{end}/{}", body.len()),
                        ),
                        ("ETag", etag),
                    ],
                    &body[start..=end],
                ),
                None => respond(stream, "200 OK", &[("ETag", etag)], &body),
            }
        });
        let dir = test_dir("etag-change");
        let task = task_in(&dir, server.url("/big.bin"));
        let options = || EngineOptions {
            connections: 2,
            ..Default::default()
        };
        let (rt, handle) = spawn(task.clone(), options());
        let started = Instant::now();
        loop {
            let live = rt.snapshot();
            if live.downloaded > 512 * 1024 || started.elapsed() > Duration::from_secs(10) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        rt.request_pause();
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(
            live.status,
            LiveStatus::Paused,
            "after pause: downloaded={} error={:?}",
            live.downloaded,
            live.error
        );

        // The file is replaced on the server (another build, another release).
        let new_body = sample_bytes(6 * 1024 * 1024);
        {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            guard.0 = new_body.clone();
            guard.1 = "\"v2\"".to_string();
        }

        let (rt, handle) = spawn(task.clone(), options());
        let live = wait_done(&rt, 60);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(
            fs::read(task.path()).expect("the file"),
            new_body,
            "the old pieces are not joined with the new file"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_download_can_go_through_its_own_proxy() {
        // The proxy answers every request itself: the host of the address does
        // not exist, so the bytes can only arrive through it.
        let body = sample_bytes(300 * 1024);
        let served = body.clone();
        let seen = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_for_server = seen.clone();
        let server = TestServer::start(move |path, headers, stream| {
            seen_for_server
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(path.to_string());
            match range_of(headers, served.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                ),
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("proxy");
        let task = task_in(&dir, "http://flowget.invalid/file.bin".to_string());
        let (rt, handle) = spawn(
            task.clone(),
            EngineOptions {
                connections: 1,
                profile: RequestProfile {
                    proxy: server.address(),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        // A proxy for a plain address receives the whole address in the
        // request line, which proves the request went to it.
        let requests = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
        assert!(
            requests
                .iter()
                .any(|line| line.starts_with("http://flowget.invalid/")),
            "the request reached the proxy: {requests:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dash_manifest_is_recognised() {
        assert!(is_dash_manifest(
            "https://cdn.test/movie/manifest.mpd?token=1"
        ));
        assert!(is_dash_manifest("https://cdn.test/MOVIE.MPD"));
        assert!(!is_dash_manifest("https://cdn.test/movie/index.m3u8"));
        assert!(!is_dash_manifest("https://cdn.test/movie/video.mp4"));
        assert!(!is_dash_manifest("https://cdn.test/page?file=manifest.mpd"));
    }

    #[test]
    fn a_regenerated_file_is_not_resumed() {
        let meta = PartMeta {
            url: "https://a.test/f.bin".to_string(),
            total: 10,
            segments: Vec::new(),
            etag: Some("\"v1\"".to_string()),
            last_modified: None,
        };
        let same = RangeProbe {
            total: 10,
            resumable: true,
            etag: Some("\"v1\"".to_string()),
            last_modified: None,
            remote_modified: None,
            digest_sha256: None,
        };
        assert!(same_file_version(&same, &meta));

        let changed = RangeProbe {
            total: 10,
            resumable: true,
            etag: Some("\"v2\"".to_string()),
            last_modified: None,
            remote_modified: None,
            digest_sha256: None,
        };
        assert!(!same_file_version(&changed, &meta));

        // A server that drops its validator must not throw the parts away.
        let unknown = RangeProbe {
            total: 10,
            resumable: true,
            etag: None,
            last_modified: None,
            remote_modified: None,
            digest_sha256: None,
        };
        assert!(same_file_version(&unknown, &meta));
    }

    #[test]
    fn a_short_piece_is_not_a_finished_file() {
        let dir = std::env::temp_dir().join(format!("flowget-merge-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let target = dir.join("movie.bin");
        std::fs::write(part_path(&target, 0), [1u8, 2, 3, 4]).unwrap();
        std::fs::write(part_path(&target, 1), [5u8, 6]).unwrap();
        let parts = vec![(0u64, 3u64, 0usize), (4, 7, 1)];
        let error = merge_parts_hashed(&target, &parts, 8).expect_err("a short piece must fail");
        assert!(error.contains("short"), "{error}");
        assert!(!target.exists(), "no file may be reported as finished");

        // The same two pieces, complete, make the file.
        std::fs::write(part_path(&target, 1), [5u8, 6, 7, 8]).unwrap();
        merge_parts_hashed(&target, &parts, 8).expect("a complete file must merge");
        assert_eq!(fs::metadata(&target).unwrap().len(), 8);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disposition_names() {
        assert_eq!(
            filename_from_disposition("attachment; filename=\"report final.pdf\""),
            Some("report final.pdf".to_string())
        );
        assert_eq!(
            filename_from_disposition("attachment; filename*=UTF-8''movie%20night.mp4"),
            Some("movie night.mp4".to_string())
        );
    }

    #[test]
    fn the_speed_limit_holds_the_download_back() {
        // The bucket must wait, so the speed stays under the limit.
        let throttle = Throttle::new(1024); // 1024 KB/s
        let pause = AtomicBool::new(false);
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        // 512 KB at 1024 KB/s needs half a second.
        throttle.account(512 * 1024, &pause, &cancel);
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_millis(350),
            "the bucket waited only {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "the bucket waited too long: {elapsed:?}"
        );
    }

    #[test]
    fn a_download_without_a_limit_is_never_waited_for() {
        // No limit: the counting does not stop the download.
        let throttle = Throttle::new(0);
        let pause = AtomicBool::new(false);
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        throttle.account(8 * 1024 * 1024, &pause, &cancel);
        assert!(start.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn the_limit_can_be_changed_while_the_download_runs() {
        // The setting of the user is followed at once, without starting the
        // download again.
        let throttle = Throttle::new(0);
        let pause = AtomicBool::new(false);
        let cancel = AtomicBool::new(false);
        assert_eq!(throttle.limit_kbps(), 0);
        throttle.set_rate(512);
        assert_eq!(throttle.limit_kbps(), 512);
        let start = Instant::now();
        throttle.account(256 * 1024, &pause, &cancel);
        assert!(start.elapsed() >= Duration::from_millis(300));
    }

    // --- The engine against a real socket -----------------------------------
    //
    // These tests start a small HTTP server on the loopback interface: the
    // segmented download, the redirect with the cookies of the session, a
    // server that stops honouring Range and a file that is already whole are
    // exercised end to end, not just by unit functions.

    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;

    /// A one-page HTTP server: each connection is served on its own thread, so
    /// the parallel segments are answered at the same time.
    struct TestServer {
        port: u16,
        stop: std::sync::Arc<AtomicBool>,
    }

    impl TestServer {
        fn start(
            handler: impl Fn(&str, &[String], &mut TcpStream) + Send + Sync + 'static,
        ) -> TestServer {
            let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
            let port = listener.local_addr().expect("the address").port();
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let stop_for_thread = stop.clone();
            let handler = std::sync::Arc::new(handler);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop_for_thread.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(mut stream) = stream else { continue };
                    let Ok(peek) = stream.try_clone() else {
                        continue;
                    };
                    let handler = handler.clone();
                    std::thread::spawn(move || {
                        let mut reader = BufReader::new(peek);
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                        let mut headers = Vec::new();
                        loop {
                            let mut header = String::new();
                            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                                break;
                            }
                            let header = header.trim().to_string();
                            if header.is_empty() {
                                break;
                            }
                            headers.push(header);
                        }
                        handler(&path, &headers, &mut stream);
                    });
                }
            });
            TestServer { port, stop }
        }

        fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}{}", self.port, path)
        }

        /// The `host:port` of the server, the way a proxy is written.
        fn address(&self) -> String {
            format!("127.0.0.1:{}", self.port)
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            // Wake the accept loop so the listener and its thread go away.
            let _ = TcpStream::connect(("127.0.0.1", self.port));
        }
    }

    fn respond(stream: &mut TcpStream, status: &str, headers: &[(&str, String)], body: &[u8]) {
        let mut head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
        let _ = stream.flush();
    }

    /// The first byte of the `Range: bytes=start-end` of a request.
    fn range_start(headers: &[String]) -> Option<usize> {
        for header in headers {
            let lower = header.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("range: bytes=") {
                let start = rest.split('-').next()?.trim();
                return start.parse::<usize>().ok();
            }
        }
        None
    }

    fn range_of(headers: &[String], len: usize) -> Option<(usize, usize)> {
        let start = range_start(headers)?;
        if start >= len {
            return None;
        }
        let lower = headers
            .iter()
            .find(|header| header.to_ascii_lowercase().starts_with("range: bytes="))?;
        let rest = lower.split("bytes=").nth(1)?.trim().to_string();
        let end = rest
            .split('-')
            .nth(1)
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(len.saturating_sub(1));
        Some((start, end.min(len - 1)))
    }

    fn cookie_of(headers: &[String]) -> Option<String> {
        headers.iter().find_map(|header| {
            header
                .split_once(':')
                .filter(|(name, _)| name.eq_ignore_ascii_case("cookie"))
                .map(|(_, value)| value.trim().to_string())
        })
    }

    fn sample_bytes(len: usize) -> Vec<u8> {
        (0..len).map(|index| (index * 31 % 251) as u8).collect()
    }

    fn test_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("flowget-{name}-{}-{nanos}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn task_in(dir: &Path, url: String) -> Download {
        Download {
            url,
            filename: "file.bin".to_string(),
            folder: dir.to_string_lossy().to_string(),
            ..Default::default()
        }
    }

    /// Waits until the download leaves the Running state.
    fn wait_done(rt: &Arc<TaskRuntime>, seconds: u64) -> LiveProgress {
        let started = Instant::now();
        loop {
            let live = rt.snapshot();
            if live.status != LiveStatus::Running
                || started.elapsed() > Duration::from_secs(seconds)
            {
                return live;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_segmented_download_is_exactly_the_file_of_the_server() {
        let body = sample_bytes(700 * 1024);
        let served = body.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            match range_of(headers, served.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[
                        (
                            "Content-Range",
                            format!("bytes {start}-{end}/{}", served.len()),
                        ),
                        ("ETag", "\"v1\"".to_string()),
                    ],
                    &served[start..=end],
                ),
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("segmented");
        let task = task_in(&dir, server.url("/file.bin"));
        let options = EngineOptions {
            connections: 4,
            ..Default::default()
        };
        let (rt, handle) = spawn(task.clone(), options);
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        let written = fs::read(task.path()).expect("the file must exist");
        assert_eq!(written.len(), body.len());
        assert_eq!(written, body, "the bytes of the file are the ones served");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_redirect_keeps_the_cookies_of_the_session() {
        let body = sample_bytes(300 * 1024);
        let served = body.clone();
        let server = TestServer::start(move |path, headers, stream| {
            if path == "/go" {
                respond(
                    stream,
                    "302 Found",
                    &[("Location", "/file.bin".to_string())],
                    b"",
                );
                return;
            }
            // The file is only served to the session that was captured.
            if !cookie_of(headers)
                .map(|cookies| cookies.contains("sid=1"))
                .unwrap_or(false)
            {
                respond(stream, "403 Forbidden", &[], b"");
                return;
            }
            match range_of(headers, served.len()) {
                Some((start, end)) => respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                ),
                None => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("redirect");
        let task = task_in(&dir, server.url("/go"));
        let options = EngineOptions {
            connections: 2,
            profile: RequestProfile {
                cookies: "sid=1".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let (rt, handle) = spawn(task.clone(), options);
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_that_stops_honouring_range_is_finished_on_one_connection() {
        let body = sample_bytes(700 * 1024);
        let served = body.clone();
        let ranged = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ranged_for_server = ranged.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            let with_range = range_of(headers, served.len());
            // The first answers honour the range (the probe and the first
            // segments), then the edge behaves like a cache miss.
            let honoured =
                with_range.is_some() && ranged_for_server.fetch_add(1, Ordering::SeqCst) < 3;
            match (with_range, honoured) {
                (Some((start, end)), true) => respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                ),
                _ => respond(stream, "200 OK", &[], &served),
            }
        });
        let dir = test_dir("range-lost");
        let task = task_in(&dir, server.url("/file.bin"));
        let options = EngineOptions {
            connections: 4,
            ..Default::default()
        };
        let (rt, handle) = spawn(task.clone(), options);
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_already_whole_is_not_downloaded_again() {
        let body = sample_bytes(64 * 1024);
        let served = body.clone();
        let server = TestServer::start(move |_path, headers, stream| {
            let start = range_start(headers);
            if let Some(start) = start {
                if start >= served.len() {
                    // The file already ends here: the answer a real server
                    // gives for `bytes=N-`.
                    respond(
                        stream,
                        "416 Range Not Satisfiable",
                        &[("Content-Range", format!("bytes */{}", served.len()))],
                        b"",
                    );
                    return;
                }
                let end = served.len() - 1;
                respond(
                    stream,
                    "206 Partial Content",
                    &[(
                        "Content-Range",
                        format!("bytes {start}-{end}/{}", served.len()),
                    )],
                    &served[start..=end],
                );
                return;
            }
            respond(stream, "200 OK", &[], &served);
        });
        let dir = test_dir("whole");
        let task = task_in(&dir, server.url("/file.bin"));
        // The file is already on the disk, whole.
        fs::write(task.path(), &body).expect("the file must be written");
        let mut task = task;
        task.total_bytes = body.len() as u64;
        let options = EngineOptions {
            connections: 1,
            ..Default::default()
        };
        let (rt, handle) = spawn(task.clone(), options);
        let live = wait_done(&rt, 20);
        let _ = handle.join();
        assert_eq!(live.status, LiveStatus::Complete, "{:?}", live.error);
        assert_eq!(fs::read(task.path()).expect("the file"), body);
        let _ = fs::remove_dir_all(&dir);
    }

    // -----------------------------------------------------------------
    // The checksum and the date: the two answers of aria2 that FlowGet
    // takes with no flag (`--checksum`, `--remote-time`).
    // -----------------------------------------------------------------

    #[test]
    fn a_sha256_taken_while_the_pieces_are_joined_is_the_hash_of_the_file() {
        let dir = test_dir("hashed_merge");
        fs::create_dir_all(&dir).expect("the folder");
        let target = dir.join("joined.bin");
        let body: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        // Two pieces, the way the engine writes them.
        fs::write(part_path(&target, 0), &body[..170_000]).expect("piece 0");
        fs::write(part_path(&target, 1), &body[170_000..]).expect("piece 1");
        let parts = [(0u64, 169_999u64, 0usize), (170_000, 299_999, 1)];
        let (built, hash) =
            merge_parts_hashed(&target, &parts, body.len() as u64).expect("the pieces are joined");
        assert_eq!(built, body.len() as u64);
        assert_eq!(fs::read(&target).expect("the file"), body);
        assert_eq!(
            hash,
            sha256_of(&body),
            "the hash of the merge is the hash of the file"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_digest_header_is_read_in_its_three_shapes() {
        // `sha256("hello")`, as base64 (what RFC 3230 carries).
        let base64 = "LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=";
        let hex = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert_eq!(
            parse_digest_sha256(&format!("sha-256={base64}")).as_deref(),
            Some(hex)
        );
        assert_eq!(
            parse_digest_sha256(&format!("SHA-256={hex}")).as_deref(),
            Some(hex)
        );
        assert_eq!(
            parse_digest_sha256(&format!("md5=abc, sha-256=\"{base64}\"")).as_deref(),
            Some(hex)
        );
        // A server that only signs with md5 is ignored: the app compares a
        // SHA-256 and nothing else.
        assert_eq!(parse_digest_sha256("md5=abc"), None);
        assert_eq!(parse_digest_sha256(""), None);
    }

    #[test]
    fn a_checksum_typed_by_the_user_is_normalized() {
        let hex = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert_eq!(normalize_checksum(hex), hex);
        assert_eq!(
            normalize_checksum(&format!("  {}  ", hex.to_uppercase())),
            hex
        );
        assert_eq!(
            normalize_checksum("sha-256=LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ="),
            hex
        );
        assert_eq!(
            normalize_checksum("LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ="),
            hex
        );
        // What cannot be read is kept: the comparison fails and the user sees
        // why, instead of the check being dropped without a word.
        assert_eq!(
            normalize_checksum("md5=abc, sha-256=LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ="),
            hex
        );
        assert_eq!(normalize_checksum("not a hash"), "not a hash");
        assert_eq!(normalize_checksum("   "), "");
    }

    #[test]
    fn the_date_of_the_server_is_read_from_last_modified() {
        assert_eq!(
            parse_http_date("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(1_445_412_480)
        );
        assert_eq!(
            parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(784_111_777)
        );
        assert_eq!(parse_http_date("not a date"), None);
        assert_eq!(parse_http_date(""), None);
    }

    /// A server that promises a whole file and sends only half of it (a cut
    /// connection, a flaky CDN edge) must never give a "Complete" file: the
    /// single-connection path compares what arrived with what was promised.
    #[test]
    fn a_cut_single_connection_is_an_error_not_a_finished_file() {
        let body = sample_bytes(256 * 1024);
        let sent = body[..body.len() / 2].to_vec();
        let promised = body.len();
        let server = TestServer::start(move |_path, _headers, stream| {
            // `Content-Length` promises the whole file; only half of it
            // follows before the connection is closed.
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {promised}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&sent);
            let _ = stream.flush();
        });
        let dir = test_dir("cut-single");
        let task = task_in(&dir, server.url("/cut.bin"));
        let (rt, handle) = spawn(
            task.clone(),
            EngineOptions {
                connections: 1,
                ..Default::default()
            },
        );
        let live = wait_done(&rt, 30);
        let _ = handle.join();
        assert_eq!(
            live.status,
            LiveStatus::Error,
            "a short file is an error, got {:?} ({} of {:?})",
            live.status,
            live.downloaded,
            live.total
        );
        // The server closes the socket: ureq reports the cut body, or the read
        // loop reports it, or (a server that ends cleanly at EOF) the count
        // says the file is short. All three are an error -- what must never
        // happen is Complete.
        let error = live.error.unwrap_or_default();
        assert!(
            error.contains("stopped short")
                || error.contains("Could not connect")
                || error.contains("The download stopped"),
            "the error says what happened: {error:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
