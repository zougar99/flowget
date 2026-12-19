mod theme;

use theme::{
    accent, accent_soft_color, accent_text_color, amber, category_color, dark_mode, describe_ago,
    domain_of, green, muted_color, paint_accent_gradient, red, save_png, short_bytes, text_color,
    BG, BORDER, DARK_MODE, GRID, MENU_BG, MUTED, SIDEBAR, TEXT, WHITE,
};

use crate::design;
use crate::engine::{self, GrabFilter, GrabLink, LiveStatus, TaskRuntime};
use crate::i18n::Locale;
use crate::media_merge::{self, DashPair};
use crate::model::*;
use crate::torrent;
use chrono::Timelike;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, Vec2,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};

/// Background thread that wakes the event loop so orchestration runs even
/// when no input/redraw is delivered (e.g. minimized or hidden).
struct Ticker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Ticker {
    fn start(ctx: egui::Context, frames: Arc<AtomicU64>) -> Ticker {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let handle = std::thread::Builder::new()
            .name("flowget-ticker".to_string())
            .spawn(move || {
                let mut last_frames = 0u64;
                let mut since_report = std::time::Instant::now();
                while !stop_thread.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    // The window must be repainted so the download orchestrator
                    // runs; the ticker wakes the event loop when no input arrives.
                    ctx.request_repaint();
                    if since_report.elapsed() >= std::time::Duration::from_secs(5) {
                        let now_frames = frames.load(Ordering::Relaxed);
                        #[cfg(debug_assertions)]
                        eprintln!(
                            "flowget: {} frames in the last 5s",
                            now_frames - last_frames
                        );
                        last_frames = now_frames;
                        since_report = std::time::Instant::now();
                    }
                }
            })
            .ok();
        Ticker { stop, handle }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.handle.take();
    }
}

struct ClipboardMonitor {
    last_content: String,
    enabled: bool,
    check_interval: Duration,
    last_check: Instant,
}

impl Default for ClipboardMonitor {
    fn default() -> Self {
        Self {
            last_content: String::new(),
            enabled: true,
            check_interval: Duration::from_millis(500),
            last_check: Instant::now(),
        }
    }
}

impl ClipboardMonitor {
    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Default::default()
        }
    }

    /// Reads the text of the Windows clipboard.
    ///
    /// The clipboard is asked directly (instead of waiting for a paste inside
    /// the window), so a link that is copied in another program is noticed —
    /// the way FlowGet offers to download it.
    fn system_clipboard_text() -> Option<String> {
        #[cfg(target_os = "windows")]
        {
            use std::ffi::c_void;
            extern "system" {
                fn OpenClipboard(hwnd: *mut c_void) -> i32;
                fn CloseClipboard() -> i32;
                fn GetClipboardData(format: u32) -> *mut c_void;
                fn GlobalLock(handle: *mut c_void) -> *mut u16;
                fn GlobalUnlock(handle: *mut c_void) -> i32;
                fn IsClipboardFormatAvailable(format: u32) -> i32;
            }
            const CF_UNICODETEXT: u32 = 13;

            unsafe {
                // Another program may hold the clipboard for a moment.
                let mut opened = false;
                for _ in 0..6 {
                    if OpenClipboard(std::ptr::null_mut()) != 0 {
                        opened = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                if !opened {
                    return None;
                }
                let mut result = None;
                if IsClipboardFormatAvailable(CF_UNICODETEXT) != 0 {
                    let handle = GetClipboardData(CF_UNICODETEXT);
                    if !handle.is_null() {
                        let text = GlobalLock(handle);
                        if !text.is_null() {
                            let mut length = 0usize;
                            while *text.add(length) != 0 {
                                length += 1;
                            }
                            let slice = std::slice::from_raw_parts(text, length);
                            result = Some(String::from_utf16_lossy(slice));
                            GlobalUnlock(handle);
                        }
                    }
                }
                CloseClipboard();
                result
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }

    fn check(&mut self, _ctx: &egui::Context) -> Option<String> {
        if !self.enabled || self.last_check.elapsed() < self.check_interval {
            return None;
        }
        self.last_check = Instant::now();

        let text = Self::system_clipboard_text()?;
        let trimmed = text.trim().to_string();
        if !trimmed.is_empty() && trimmed != self.last_content && is_web_url(&trimmed) {
            self.last_content = trimmed.clone();
            return Some(trimmed);
        }
        None
    }

    /// A link that the app copied itself is not offered again.
    fn ignore(&mut self, text: &str) {
        self.last_content = text.trim().to_string();
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
}

/// True when a capture can never be added.
///
/// A bad address and a folder the app may not write to are refused for good:
/// retrying them in the inbox (or in the companion) only adds noise.
fn capture_refused_for_good(message: &str) -> bool {
    message.contains("Enter a full web address")
        || message.contains("The save folder is not allowed")
}

/// Checks a folder that came with a command (CLI / local API).
///
/// The API accepts a `folder`, and a page that finds the port must not be able
/// to aim a download at a network share, at a system folder or walk upwards
/// with `..`. A relative path is made absolute, so the engine always sees one
/// form.
fn safe_download_folder(folder: &str) -> Option<String> {
    let folder = folder.trim();
    if folder.is_empty() {
        return None;
    }
    // \\server\share and \\.\device are refused outright.
    if folder.starts_with("\\\\") || folder.starts_with("//") {
        return None;
    }
    let path = Path::new(folder);
    if path
        .components()
        .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return None;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    // A folder of the system is not a download folder.
    let text = absolute.to_string_lossy().to_ascii_lowercase();
    for denied in ["\\windows\\system32", "\\start menu\\programs\\startup"] {
        if text.contains(denied) {
            return None;
        }
    }
    Some(absolute.to_string_lossy().to_string())
}

fn is_web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// True when the file is an archive that the app can open.
fn is_archive(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("zip")
    )
}

/// The folder where an archive is opened: a folder of its own, next to it.
fn extract_folder(path: &Path) -> PathBuf {
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".to_string());
    let parent = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    parent.join(format!("{name}_extracted"))
}

// ---------------------------------------------------------------------------
// The palette: Prism's "Obsidian" (dark) and "Porcelain" (light), from
// `app/src/design/tokens.css`. The names below are the semantic tokens of that
// file, not hex values picked here: a painter asks for a *role* (a sheet, a
// raised card, a quiet line), so the two themes can move together and a third
// one would only be a new block.
// ---------------------------------------------------------------------------

fn panel_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => BG,
        Theme::Dark => Color32::from_rgb(0x0D, 0x0E, 0x13), // --surface-base
    }
}

fn card_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => WHITE,                              // --surface-raised
        Theme::Dark => Color32::from_rgb(0x14, 0x15, 0x1C), // --surface-raised
    }
}

fn card_text(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => TEXT,
        Theme::Dark => Color32::from_rgb(0xEC, 0xEE, 0xF4), // --text-primary
    }
}

fn card_muted(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => MUTED,
        Theme::Dark => Color32::from_rgb(0xA3, 0xA7, 0xB5), // --text-secondary
    }
}

fn card_border(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => BORDER,
        // --border-default is white at 10 %: a translucent line over whatever
        // the card sits on, which egui paints as a solid here.
        Theme::Dark => Color32::from_rgb(0x26, 0x28, 0x32),
    }
}

/// The edge of a checkbox that is not ticked: a little darker than the card,
/// so it is seen on a white row as well as on a dark one.
fn card_border_stroke(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => Color32::from_rgb(0xB8, 0xC4, 0xD6),
        Theme::Dark => Color32::from_rgb(0x3A, 0x42, 0x50),
    }
}

fn menu_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => MENU_BG,
        Theme::Dark => Color32::from_rgb(0x1A, 0x1B, 0x23), // --surface-overlay
    }
}

/// The sidebar is the one surface that is a *material* rather than a solid: in
/// Prism it is the glass panel over the ambient canvas. egui cannot blur what
/// is behind a panel, so the glass is approximated by the tint of that panel
/// (light: the white of the sheet, a little cooler; dark: a shade above the
/// canvas) plus the glass rim that `design::paint_glass_rim` draws on its edge.
fn sidebar_fill(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x14, 0x15, 0x1C) // --glass-tint over --bg-canvas
    } else {
        SIDEBAR
    }
}

fn toolbar_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => Color32::from_rgb(0xFB, 0xFB, 0xFD), // --surface-base
        Theme::Dark => Color32::from_rgb(0x14, 0x15, 0x1C),  // --glass-tint
    }
}

fn status_bar_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => Color32::from_rgb(0xF0, 0xF1, 0xF5), // --surface-sunken
        Theme::Dark => Color32::from_rgb(0x09, 0x0A, 0x0E),  // --surface-sunken
    }
}

fn table_header_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => Color32::from_rgb(0xFF, 0xFF, 0xFF), // --surface-raised
        Theme::Dark => Color32::from_rgb(0x14, 0x15, 0x1C),  // --surface-raised
    }
}

fn grid_fill(theme: Theme) -> Color32 {
    match theme {
        Theme::Light => GRID,
        Theme::Dark => Color32::from_rgb(0x1A, 0x1B, 0x23), // --surface-overlay
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    /// Captures that wait for a yes/no: the screen the user asked for.
    PendingApproval,
    Unfinished,
    Finished,
    Queued,
    Category(Category),
    /// The downloads that failed.
    Failed,
    /// The big files (more than 100 MB).
    Big,
    /// The downloads of today.
    Today,
    /// The downloads of a given order (high, normal, low).
    Priority(Priority),
    /// Finished downloads moved to history (archived).
    Archived,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Manual,
    Name,
    Status,
    Size,
    Progress,
    Speed,
    Eta,
    Priority,
}

impl SortKey {
    fn label(self) -> &'static str {
        match self {
            SortKey::Manual => "manual order",
            SortKey::Name => "name",
            SortKey::Status => "status",
            SortKey::Size => "size",
            SortKey::Progress => "progress",
            SortKey::Speed => "speed",
            SortKey::Eta => "time left",
            SortKey::Priority => "priority",
        }
    }
}

impl Filter {
    fn title(self) -> &'static str {
        match self {
            Filter::All => "All Downloads",
            Filter::PendingApproval => "Waiting for approval",
            Filter::Unfinished => "Unfinished",
            Filter::Finished => "Finished",
            Filter::Queued => "Queued",
            Filter::Category(c) => c.label(),
            Filter::Failed => "Failed",
            Filter::Big => "Big files",
            Filter::Today => "Today",
            Filter::Priority(_) => "Priority",
            Filter::Archived => "History",
        }
    }

    fn matches(self, d: &Download) -> bool {
        match self {
            Filter::All => true,
            Filter::PendingApproval => d.status == Status::PendingApproval,
            Filter::Unfinished => d.status.is_unfinished(),
            Filter::Finished => d.status == Status::Complete,
            Filter::Queued => d.status == Status::Queued,
            Filter::Category(c) => d.category == c,
            Filter::Failed => d.status == Status::Error,
            Filter::Big => d.total_bytes >= 100 * 1024 * 1024,
            Filter::Today => {
                let day = chrono::Local::now().date_naive();
                let added = chrono::DateTime::from_timestamp(d.added_at, 0)
                    .map(|at| at.date_naive())
                    .unwrap_or(day);
                added == day
            }
            Filter::Priority(p) => d.priority == p,
            Filter::Archived => d.archived,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    AddUrl,
    StartSelected,
    PauseSelected,
    RemoveSelected,
    StartAll,
    PauseAll,
    RemoveFinished,
    Options,
    Browser,
    Scheduler,
    Grabber,
    MediaSniffer,
    FileInfo,
    Stats,
    About,
    Quit,
    SetFilter(Filter),
    // A single row is approved from the row itself (`approve`/`reject` at the
    // list call `approve_row`/`reject_row`); only the two "all" actions travel
    // through this enum, because the toolbar sends them.
    ApproveAll,
    RejectAll,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowAction {
    OpenFile,
    OpenFolder,
    CopyLink,
    ToggleRun,
    Remove,
}

#[derive(Clone, PartialEq, Eq)]
enum RowMenu {
    OpenFile,
    OpenFolder,
    CopyLink,
    FileInfo,
    ToggleRun,
    SetPriority(Priority),
    SetLimit(u32),
    ScheduleLater,
    MoveUp,
    MoveDown,
    MoveTop,
    Remove,
    /// Re-probe the address and re-queue a failed/paused download.
    RefreshAddress,
    /// The transfer window of that download (its own progress dialog).
    TransferWindow,
}

/// The pages of the preferences window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrefTab {
    General,
    Appearance,
    Downloads,
    Categories,
    Columns,
    Lists,
    Network,
}

impl PrefTab {
    fn label(self) -> &'static str {
        match self {
            PrefTab::General => "General",
            PrefTab::Appearance => "Appearance",
            PrefTab::Downloads => "Downloads",
            PrefTab::Categories => "Categories",
            PrefTab::Columns => "Columns",
            PrefTab::Lists => "Lists",
            PrefTab::Network => "Network",
        }
    }

    fn all() -> [PrefTab; 7] {
        [
            PrefTab::General,
            PrefTab::Appearance,
            PrefTab::Downloads,
            PrefTab::Categories,
            PrefTab::Columns,
            PrefTab::Lists,
            PrefTab::Network,
        ]
    }
}

/// What to do with a file that is already in the folder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DuplicateOutcome {
    Continue,
    Rename,
    Skip,
    Ask,
}

/// The file info window that shows the details of a file before it is fetched.
///
/// It is the same window as the one of FlowGet: the address, the category with
/// a button to make a new one, the place the file is saved to, a note about
/// it, and the three buttons at the bottom.
#[derive(Clone)]
struct FileInfoForm {
    id: u64,
    url: String,
    /// The whole path of the file, the way FlowGet shows it in "Save As".
    path: String,
    filename: String,
    folder: String,
    /// The note of the user. It is empty when the description of the file is
    /// only the address of the page it came from (FlowGet leaves the box empty
    /// in that case).
    note: String,
    /// The kind of the file: one of the built-in ones.
    category: Category,
    /// The name of the category that is shown. It is the name of a user
    /// category when there is one.
    category_label: String,
    /// The user category the file belongs to, if any.
    custom_category: Option<String>,
    /// Remember the folder for this category, so the next file of the same
    /// kind goes there without asking again.
    remember_path: bool,
    /// The size of the file when the server told it.
    size: u64,
    /// The order of the download.
    priority: Priority,
    /// The list (queue) the download belongs to.
    queue: String,
    /// The speed limit of this file alone, in KB/s.
    speed_limit_kbps: u32,
    /// The download stops by itself at this size.
    stop_at_bytes: Option<u64>,
    /// The download starts at this moment (seconds since 1970).
    scheduled_at: Option<i64>,
    /// The cookies that are sent with the request.
    cookies: String,
    /// The login of the site ("user:password"), sent as a Basic header.
    auth: String,
    /// The proxy of this download ("host:port"). Empty means the one of the
    /// settings.
    proxy: String,
    /// The name of the file is built from this template.
    name_template: String,
    /// The other addresses of the same file (the mirrors).
    mirrors: String,
    /// The bytes of this file are checked against this SHA-256 when the
    /// download finishes (the `--checksum=sha-256=…` of aria2, and the
    /// `Digest: sha-256=…` header of the server, filled by the engine when
    /// the server announces it).
    checksum: String,
    /// Write the date of the server on the finished file (`--remote-time`).
    remote_time: bool,
    /// The page of the window that is open.
    tab: FileInfoTab,
}

/// The pages of the "Download file info" window.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum FileInfoTab {
    #[default]
    File,
    Options,
}

impl Default for FileInfoForm {
    fn default() -> Self {
        Self {
            id: 0,
            url: String::new(),
            path: String::new(),
            filename: String::new(),
            folder: String::new(),
            note: String::new(),
            category: Category::Other,
            category_label: Category::Other.label().to_string(),
            custom_category: None,
            remember_path: false,
            size: 0,
            priority: Priority::Normal,
            queue: String::new(),
            speed_limit_kbps: 0,
            stop_at_bytes: None,
            scheduled_at: None,
            cookies: String::new(),
            auth: String::new(),
            proxy: String::new(),
            name_template: String::new(),
            mirrors: String::new(),
            checksum: String::new(),
            remote_time: false,
            tab: FileInfoTab::File,
        }
    }
}

impl FileInfoForm {
    fn from_download(d: &Download, remember: bool, size: u64) -> Self {
        let category_label = d
            .custom_category
            .clone()
            .unwrap_or_else(|| d.category.label().to_string());
        let path = Path::new(&d.folder)
            .join(&d.filename)
            .to_string_lossy()
            .to_string();
        // The address of the page the file came from is kept in the
        // description. The box of the note stays empty in that case, the way
        // FlowGet leaves it.
        let note = if d.description.trim().starts_with("http") {
            String::new()
        } else {
            d.description.clone()
        };
        Self {
            id: d.id,
            url: d.url.clone(),
            path,
            filename: d.filename.clone(),
            folder: d.folder.clone(),
            note,
            category: d.category,
            category_label,
            custom_category: d.custom_category.clone(),
            remember_path: remember,
            size,
            priority: d.priority,
            queue: d.queue.clone(),
            speed_limit_kbps: d.speed_limit_kbps,
            stop_at_bytes: d.stop_at_bytes,
            scheduled_at: d.scheduled_at,
            cookies: d.cookies.clone(),
            auth: d.auth.clone(),
            proxy: d.proxy.clone(),
            name_template: d.name_template.clone(),
            mirrors: d.mirrors.join("\n"),
            checksum: d.expected_checksum.clone().unwrap_or_default(),
            remote_time: d.remote_time,
            tab: FileInfoTab::File,
        }
    }

    /// The mirrors as a list, one address per line.
    fn mirror_list(&self) -> Vec<String> {
        self.mirrors
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect()
    }

    /// Takes the path of the "Save As" box apart: the folder and the name of
    /// the file. The box of FlowGet holds both.
    fn sync_from_path(&mut self) {
        let text = self.path.trim();
        if text.is_empty() {
            return;
        }
        if let Some(index) = text.rfind(['\\', '/']) {
            let (dir, file) = text.split_at(index);
            let file = &file[1..];
            if !file.is_empty() {
                self.filename = file.to_string();
            }
            if !dir.is_empty() {
                self.folder = dir.to_string();
            }
        } else {
            // Only a name: the folder stays the way it was.
            self.filename = text.to_string();
        }
    }
}

struct Row {
    d: Download,
    rt: Option<Arc<TaskRuntime>>,
    handle: Option<JoinHandle<()>>,
    /// The pieces of the file and how much of them is there. It is the map
    /// that is drawn under the progress bar.
    segments: Vec<engine::SegmentState>,
    /// The user asked to pause; keep it Paused until the worker confirms.
    pause_requested: bool,
}

#[derive(Default, Clone)]
struct AddForm {
    url: String,
    filename: String,
    folder: String,
    description: String,
    category: Category,
    start_now: bool,
    filename_touched: bool,
    error: Option<String>,
    batch: bool,
    batch_text: String,
}

#[derive(Default)]
struct ProbeState {
    running: bool,
    rx: Option<Receiver<Result<engine::Probe, String>>>,
    message: Option<String>,
    good: bool,
}

#[derive(Clone, Copy)]
enum AddIntent {
    Single(bool),
    Batch,
    /// Cancel closes the window without adding anything.
    Cancel,
}

#[derive(Default)]
struct GrabberState {
    url: String,
    filter: Option<GrabFilter>,
    items: Vec<GrabLink>,
    error: Option<String>,
    scanning: bool,
    /// The scan is a yt-dlp job, not the page scanner: the dialog shows what
    /// the tool says, and its lines become the files.
    ytdlp: bool,
    rx: Option<Receiver<Result<Vec<GrabLink>, String>>>,
}

impl GrabberState {
    fn filter(&self) -> GrabFilter {
        self.filter.clone().unwrap_or(GrabFilter::All)
    }
}

#[derive(Default)]
struct MediaSnifferState {
    url: String,
    streams: Vec<engine::MediaStream>,
    error: Option<String>,
    scanning: bool,
    rx: Option<Receiver<Result<Vec<engine::MediaStream>, String>>>,
}

/// A media stream that the browser found in a page.
///
/// The extension watches the answers of the browser and the media elements of
/// the page (the method of the browser integration module). Everything it finds is
/// offered here, so the user can add it with one click.
#[derive(Clone)]
struct FoundStream {
    url: String,
    kind: String,
    /// Where the stream was seen (the page of the browser).
    referrer: String,
}

impl FoundStream {
    /// The name that is shown in the list.
    fn title(&self) -> String {
        let path = self
            .url
            .split(['?', '#'])
            .next()
            .unwrap_or(&self.url)
            .rsplit('/')
            .next()
            .unwrap_or("");
        if path.is_empty() {
            "Media stream".to_string()
        } else {
            path.to_string()
        }
    }

    /// The kind of the stream (HLS, MP4, ...).
    fn stream_type(&self) -> engine::MediaStreamType {
        engine::direct_media_type(&self.url).unwrap_or(engine::MediaStreamType::Other)
    }
}

struct Screenshot {
    path: PathBuf,
    frames: u32,
    requested: bool,
}

/// A link that was copied to the clipboard.
#[derive(Clone)]
struct LinkPrompt {
    url: String,
    at: Instant,
}

/// Which page the main area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Downloads,
    Dashboard,
}

/// What a line of the activity centre is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Done,
    Warn,
    Error,
}

impl NoticeKind {
    fn color(self) -> Color32 {
        match self {
            NoticeKind::Info => accent(),
            NoticeKind::Done => green(),
            NoticeKind::Warn => amber(),
            NoticeKind::Error => red(),
        }
    }
}

/// One line of the activity centre.
struct Notice {
    kind: NoticeKind,
    text: String,
    at: Instant,
}

/// What the mini window shows: a copy of the few numbers the other viewport
/// needs. It is sent every frame (cheap: six rows and a speed) so the mini
/// window never touches the list itself.
#[derive(Clone, Default)]
struct MiniSnapshot {
    rows: Vec<(String, f32, Status)>,
    speed: f64,
    running: usize,
    theme: Theme,
    reduce_motion: bool,
}

/// An install of an external tool that runs in the background: the window
/// keeps drawing while a build of ffmpeg comes down.
struct ToolJob {
    tool: crate::tools::Tool,
    progress: std::sync::Arc<std::sync::Mutex<(u64, u64)>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    rx: std::sync::mpsc::Receiver<Result<std::path::PathBuf, String>>,
}

/// The button a toast offers: the one thing the user is likely to want next.
///
/// `OpenFolder`, `CopyText` and `RemoveRow` are the shape of the API (Prism's
/// `ToastHost` offers them); a toast that uses them is a two-line change, so
/// they stay here instead of being re-invented at each call.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
enum ToastAction {
    OpenFile(String),
    OpenFolder(String),
    CopyText(String),
    RemoveRow(u64),
}

impl ToastAction {
    fn label(&self) -> &'static str {
        match self {
            ToastAction::OpenFile(_) => "Open",
            ToastAction::OpenFolder(_) => "Open folder",
            ToastAction::CopyText(_) => "Copy",
            ToastAction::RemoveRow(_) => "Remove",
        }
    }
}

/// A small card of the corner: what just happened, and one button.
///
/// Prism's `ToastHost.tsx` draws the same stack (finished, failed, captured,
/// copied). It is the notification that does not steal the focus, unlike the
/// dialog of a finished file.
#[derive(Clone, Debug)]
struct Toast {
    kind: NoticeKind,
    title: String,
    body: String,
    action: Option<ToastAction>,
    /// When it appeared, so it can fade after `life` seconds.
    at: Instant,
    life: f32,
}

impl Toast {
    fn new(kind: NoticeKind, title: impl Into<String>, body: impl Into<String>) -> Self {
        Toast {
            kind,
            title: title.into(),
            body: body.into(),
            action: None,
            at: Instant::now(),
            life: 4.5,
        }
    }

    fn with_action(mut self, action: ToastAction) -> Self {
        self.action = Some(action);
        self
    }

    /// The toast of a finished file: the two things one does next.
    fn finished(d: &Download) -> Self {
        let mut toast = Toast::new(
            NoticeKind::Done,
            format!("{} finished", ellipsize(&d.filename, 30)),
            short_bytes(d.total_bytes.max(d.downloaded_bytes)),
        );
        toast.life = 6.0;
        toast.with_action(ToastAction::OpenFile(
            d.path().to_string_lossy().to_string(),
        ))
    }
}

/// Everything the dashboard shows, computed once per frame.
struct DashData {
    active: usize,
    queued: usize,
    finished: usize,
    unfinished: usize,
    speed: f64,
    /// Size and count per category, biggest first.
    categories: Vec<(Category, u64, usize)>,
    /// The bytes and files of today, and over the life of the list.
    today_bytes: u64,
    today_files: u64,
    all_bytes: u64,
    all_files: u64,
    /// The last events: kind, text, "3 minutes ago".
    recent: Vec<(NoticeKind, String, String)>,
    /// The biggest files of the list.
    largest: Vec<(String, u64)>,
}

pub struct FlowGetApp {
    rows: Vec<Row>,
    prefs: Prefs,
    /// The rows the user picked (Ctrl / Shift / drag); the last one is the
    /// "current" row of the details panel and of the windows.
    selection: Vec<u64>,
    filter: Filter,
    /// The list (queue) that is open. Empty means every download.
    active_queue: String,
    search: String,
    /// The search box takes the focus (Ctrl+F).
    focus_search: bool,
    sort: SortKey,
    sort_asc: bool,
    next_id: u64,
    show_add: bool,
    add: AddForm,
    probe: ProbeState,
    show_options: bool,
    /// The page of the preferences window that is open.
    pref_tab: PrefTab,
    show_browser: bool,
    show_scheduler: bool,
    show_grabber: bool,
    show_media_sniffer: bool,
    show_about: bool,
    /// The sheet of the changes of this version (Prism's whats-new).
    show_whats_new: bool,
    confirm_remove: Option<u64>,
    /// The question "remove these N files?" — one entry per selected row.
    confirm_remove_many: Vec<u64>,
    /// The window that asks what to do with a file that is already in the
    /// folder.
    duplicate_dialog: Option<u64>,
    /// The window with the numbers of the downloads.
    show_stats: bool,
    complete_dialog: Option<u64>,
    /// The ids whose background jobs (the fingerprint, the archive) have
    /// already been started once: a finished row is swept only one time.
    post_jobs_started: std::collections::HashSet<u64>,

    /// The file info window that shows the details of a file before it is
    /// fetched. It holds the id of the download it belongs to.
    file_info: Option<u64>,
    /// The state of that window. It is kept while the window is open, so the
    /// text the user types is not lost between two frames.
    file_info_form: Option<FileInfoForm>,
    /// The file name the user is typing in the "new category" box.
    new_category_name: String,
    /// The box of Windows that asks for a folder. It is shown in a thread of
    /// its own, so the window of the app keeps answering the browser.
    folder_pick: Option<std::sync::mpsc::Receiver<Option<String>>>,
    /// The size of the file of the "Download file info" window. The server
    /// is asked for it in the background, the way FlowGet does, so the size shows
    /// up in the window before the file is fetched.
    file_info_probe: Option<(u64, std::sync::mpsc::Receiver<Result<u64, String>>)>,
    /// Background re-probe for "refresh download address".
    refresh_probe: Option<(
        u64,
        std::sync::mpsc::Receiver<Result<engine::Probe, String>>,
    )>,
    /// Last message from a refresh-address probe, shown in the File Info dialog.
    refresh_message: Option<String>,
    /// Bring the window to the front on the next frame (the browser asked for
    /// the "Download file info" window, and it must be seen).
    bring_front: bool,
    /// The last time the watched folders were looked at.
    last_watch: Instant,
    /// How many downloads were finished since the app was opened (the number
    /// next to the icon of the tray).
    finished_count: u32,
    /// The window is already on top of the others (the state of the window).
    always_on_top_applied: bool,
    grabber: GrabberState,
    sniffer: MediaSnifferState,
    /// The media streams the browser found in the pages (the extension
    /// watches the answers and the media elements of the page).
    found_streams: Vec<FoundStream>,
    status_note: String,
    /// The paths of the "join DASH video + audio" tool in Preferences.
    merge_video: String,
    merge_audio: String,
    merge_status: String,
    /// What the tools page says about yt-dlp and ffmpeg (found, version, or
    /// the error of an install), and the install that is running.
    tool_note: [String; 2],
    tool_job: Option<ToolJob>,
    /// The result of the update check, received from the background thread.
    update_rx: Option<std::sync::mpsc::Receiver<Result<crate::update::Release, String>>>,
    update_note: String,
    update_url: String,
    note_until: Option<Instant>,
    dirty: bool,
    last_save: Instant,
    last_inbox_check: Instant,
    last_cleanup: Instant,
    last_history_pass: Instant,
    speed_history: VecDeque<f32>,
    last_sample: Instant,
    /// The bytes and files finished today and over the life of the list.
    stats: DayStats,
    /// Which page the main area shows (the list or the dashboard).
    view: View,
    /// The activity centre: the last things that happened, newest first.
    notices: VecDeque<Notice>,
    /// How many notices were already seen (the badge shows the rest).
    notices_seen: usize,
    /// The activity window is open.
    show_notices: bool,
    /// The countdown of the post-action (sleep, shutdown, lock) is running;
    /// the value is the moment it fires. `None` means nothing is waiting.
    post_waiting: Option<Instant>,
    /// The mini window (always on top, 360 x 220) is open.
    mini: Option<egui::ViewportId>,
    /// The numbers the mini window draws, written by the main loop.
    mini_state: Option<Arc<std::sync::Mutex<MiniSnapshot>>>,
    /// The four steps of the welcome, when it is being shown.
    onboarding_step: Option<u8>,
    /// The row a Shift-click counts from.
    select_anchor: Option<u64>,
    /// The toasts of the corner, oldest first.
    toasts: Vec<Toast>,
    /// A text to put in the system clipboard on the next frame (the clipboard
    /// belongs to the context, not to this struct).
    pending_clipboard: Option<String>,
    /// The presets of the speed limit are open (from the status bar).
    show_limit_menu: bool,
    /// Ctrl+A was pressed: the list selects everything it shows.
    select_all_visible: bool,
    /// Ctrl+C was pressed: the addresses of the selected rows are copied.
    copy_selected: bool,
    /// The zoom of the window in steps of 10 % (`Ctrl + / - / 0`).
    zoom_step: i32,
    /// The zoom that is applied now, so it is only changed when it moves.
    zoom_applied: f32,
    /// The download whose transfer window (its own progress dialog) is open.
    transfer_id: Option<u64>,
    demo: bool,
    screenshot: Option<Screenshot>,
    clipboard: ClipboardMonitor,
    clipboard_url: Option<String>,
    /// A link that was copied and waits for a decision.
    link_prompt: Option<LinkPrompt>,
    /// When the browser talked to the app the last time.
    last_browser_contact: Option<Instant>,
    tray_icon: Option<TrayIcon>,
    /// The menu items of the tray that are wired up ("Show" and "Quit").
    tray_show_id: Option<tray_icon::menu::MenuId>,
    tray_show: Option<MenuItem>,
    tray_quit: Option<MenuItem>,
    tray_add_id: Option<tray_icon::menu::MenuId>,
    tray_pause_id: Option<tray_icon::menu::MenuId>,
    tray_resume_id: Option<tray_icon::menu::MenuId>,
    tray_limiter_id: Option<tray_icon::menu::MenuId>,
    tray_mini_id: Option<tray_icon::menu::MenuId>,
    tray_limiter: Option<CheckMenuItem>,
    tray_mini: Option<CheckMenuItem>,
    tray_quit_id: Option<tray_icon::menu::MenuId>,
    /// The clicks of the tray, read on a thread of its own (see `new`).
    tray_rx: Option<Receiver<tray_icon::menu::MenuId>>,
    /// Set to true when the app is really quitting, so the close of the window
    /// is not turned into "hide in the tray".
    quitting: bool,
    _minimized_to_tray: bool,
    /// Hide to the tray on window close instead of quitting.
    close_to_tray: bool,
    /// The window is currently hidden in the tray (not persisted).
    hidden_to_tray: bool,
    /// Commands coming from the browser extension over the local IPC
    /// channel.
    ipc_rx: Receiver<crate::ipc::IpcRequest>,
    /// The requests of the local API (the command line and the scripts).
    api_rx: Receiver<crate::api::ApiRequest>,
    /// The mark of the app, drawn once and used in the window.
    logo: egui::TextureHandle,
    /// The small pictures of the image files.
    thumbs: crate::thumbs::Thumbnails,
    /// The jobs that run in the background and give their result back to the
    /// window (the fingerprint of a file, the opening of an archive).
    jobs_tx: std::sync::mpsc::Sender<Job>,
    jobs_rx: Receiver<Job>,
    /// When the map of the pieces of the files was read the last time.
    last_segments: Instant,
    /// Join handles of finished workers, reaped off the UI thread once per frame.
    reap: Vec<JoinHandle<()>>,
    /// Number of update() frames, for measuring the event loop.
    frames: Arc<AtomicU64>,
    /// Background ticker that keeps the event loop awake.
    _ticker: Option<Ticker>,
    /// A row to start once its previous worker has fully stopped (PROMPT 3).
    pending_start: Option<u64>,
    /// When the text of the icon of the tray was written the last time.
    last_tray: Instant,
    /// The tray icon shows the busy mark (it is swapped when this changes).
    tray_busy: bool,
    /// The state of the window that imports and exports the list.
    transfer: TransferState,
}

/// The state of the window that imports and exports the list.
#[derive(Default)]
struct TransferState {
    /// The window is open.
    open: bool,
    /// The file that is read or written.
    path: String,
    /// The last message for the user.
    note: String,
    /// The downloads the browser gave, waiting for the user to keep them.
    browser_entries: Vec<crate::transfer::BrowserEntry>,
    /// The entries the user checked.
    chosen: Vec<bool>,
}

/// A job that runs in the background.
///
/// The heavy work (the fingerprint of a big file, the opening of an
/// archive) is done in a thread of its own, so the window keeps answering
/// the browser.
enum Job {
    /// The fingerprint of a finished file.
    Checksum { id: u64, hash: String },
    /// The archive was opened in this folder.
    Extracted { id: u64, folder: String },
    /// The archive could not be opened.
    ExtractFailed { message: String },
    /// The two tracks of a DASH pair were joined.
    Merged { id: u64, path: String },
    /// The two tracks of a DASH pair could not be joined.
    MergeFailed { id: u64, message: String },
}

/// A download that is about to be added to the list.
struct NewDownload {
    url: String,
    folder: String,
    filename: String,
    description: String,
    category: Category,
    start_now: bool,
    /// The row is created in `PendingApproval`: it exists, it is visible, and
    /// no byte is fetched until the user says yes (`approve_row`).
    pending_approval: bool,
    /// A download that arrives from the browser must not move the view of the
    /// user.
    quiet: bool,
}

/// Changes applied to a new download before it is created and (maybe) started.
///
/// Everything here is applied before the folder is created and the name is
/// made unique, so an override cannot be undone by a post-hoc patch after the
/// engine already started.
#[derive(Clone, Default)]
struct AddOverrides {
    folder: Option<String>,
    mirrors: Vec<String>,
    category: Option<Category>,
    custom_category: Option<String>,
    queue: Option<String>,
    /// The cookies of the browser session that captured the link. A site that
    /// only serves the file to a logged-in browser needs them.
    cookies: Option<String>,
    /// The page the link was captured on (the `Referer` header). It is applied
    /// before the download is built, so the running engine has it.
    referrer: Option<String>,
    /// The size the browser already knew (the capture), shown until the probe
    /// answers.
    total_bytes: Option<u64>,
    /// The user agent of the browser that captured the link.
    user_agent: Option<String>,
    /// The login of the site ("user:password"), when the address was given one.
    auth: Option<String>,
    /// The proxy of the download ("host:port"), when a command gave one.
    proxy: Option<String>,
    /// The SHA-256 the file must have (`--checksum` of aria2). A capture may
    /// carry it from the page it came from; a mirror list is what makes it
    /// useful (the wrong mirror is caught at once).
    checksum: Option<String>,
    /// Put the date of the server on the finished file (`--remote-time`).
    remote_time: bool,
    /// One half of a DASH pair: which track this download is, the URL of the
    /// other one and the name of the joined file. The two downloads of a pair
    /// each carry it, so the merge survives a restart.
    dash_half: Option<crate::model::DashHalf>,
}

impl FlowGetApp {
    // The constructor takes the creation context and the switches of the
    // command line (`--screenshot`, `--demo`, `--dialog`, `--theme`,
    // `--locale`, ...): a struct for them would only move the arguments.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        screenshot_path: Option<PathBuf>,
        demo: bool,
        // The window that is opened right away (used to take the pictures of
        // the windows): "file-info", "preferences", "browser", ...
        dialog: Option<String>,
        sniff_media_url: Option<String>,
        ipc_rx: Receiver<crate::ipc::IpcRequest>,
        api_rx: Receiver<crate::api::ApiRequest>,
        // A theme asked for on the command line (`--theme dark`), used by the
        // screenshots. It wins over the stored preference for this run.
        theme_override: Option<Theme>,
        // A language asked for on the command line (`--locale ar`).
        locale_override: Option<crate::i18n::Locale>,
    ) -> Self {
        let (rows, prefs, next_id, stats) = if demo {
            // The screenshots show a day of work.
            let mut stats = DayStats {
                day: DayStats::today(),
                bytes: 3_986_000_000,
                files: 9,
                total_bytes: 48_600_000_000,
                total_files: 132,
            };
            stats.roll_over();
            (demo_rows(), Prefs::default(), 20, stats)
        } else {
            let state = load_state();
            (
                state
                    .downloads
                    .into_iter()
                    .map(|d| Row {
                        d,
                        rt: None,
                        handle: None,
                        segments: Vec::new(),
                        pause_requested: false,
                    })
                    .collect(),
                state.prefs,
                state.next_id,
                state.stats,
            )
        };
        // A theme asked for on the command line wins over the preference, but
        // only for this run (nothing is written back).
        let mut prefs = prefs;
        if let Some(theme) = theme_override {
            prefs.theme = theme;
        }
        if let Some(locale) = locale_override {
            prefs.locale = locale;
        }
        let clipboard_monitor = prefs.clipboard_monitor;
        let close_to_tray = prefs.close_to_tray;
        let theme = prefs.theme;
        // The native messaging host reads the settings of the browser from
        // beside the program.
        save_browser_settings(&prefs.browser);
        install_system_font(&cc.egui_ctx);
        apply_style(&cc.egui_ctx, theme);
        // The clicks on the menu of the tray icon are read on their own
        // thread. When the window is hidden in the tray, the system may stop
        // waking the update loop, so the thread wakes it back with a repaint.
        let (tray_tx, tray_rx) = std::sync::mpsc::channel::<tray_icon::menu::MenuId>();
        {
            let ctx = cc.egui_ctx.clone();
            std::thread::Builder::new()
                .name("flowget-tray".to_string())
                .spawn(move || {
                    let receiver = MenuEvent::receiver();
                    while let Ok(event) = receiver.recv() {
                        if tray_tx.send(event.id.clone()).is_err() {
                            break;
                        }
                        // Wake the app even when its window is hidden.
                        ctx.request_repaint();
                    }
                })
                .ok();
        }
        let selected = rows.first().map(|r| r.d.id);
        let onboarding_done = prefs.onboarding_done;
        let mut speed_history = VecDeque::new();
        if demo {
            for i in 0..52 {
                let t = i as f32;
                let wave = 3.4 + (t * 0.42).sin() * 1.7 + (t * 0.13).cos() * 0.7;
                speed_history.push_back(wave.max(0.35) * 1_000_000.0);
            }
        }
        let mut sniffer = MediaSnifferState::default();
        let show_media_sniffer = if let Some(url) = sniff_media_url {
            let url = url.trim().to_string();
            if !url.is_empty() {
                sniffer.url = url;
                true
            } else {
                false
            }
        } else {
            false
        };
        // The file info window can be opened right away, so a picture of it can
        // be taken.
        let wanted = dialog.as_deref().unwrap_or("");
        let file_info = if wanted == "file-info" {
            rows.first().map(|r| r.d.id)
        } else {
            None
        };
        let show_options = wanted == "preferences";
        let show_browser = wanted == "browser";
        // Open on the overview by default; named dialogs still open over the
        // downloads list, as do transfer/detail screenshot modes.
        let start_view = if wanted.is_empty() || wanted == "dashboard" {
            View::Dashboard
        } else {
            View::Downloads
        };
        // The transfer window can be opened right away (screenshots).
        let wanted_transfer = wanted == "transfer";
        // The jobs of the background (the fingerprint, the archives) give
        // their result back through this channel.
        // Read before `prefs` is moved into the app: the sheet of the changes
        // asks whether this version was already seen.
        let show_whats_new =
            crate::whats_new::notes_for(env!("CARGO_PKG_VERSION"), &prefs.whats_new_seen).is_some();
        let (jobs_tx, jobs_rx) = std::sync::mpsc::channel::<Job>();
        let frames = Arc::new(AtomicU64::new(0));
        let mut app = Self {
            rows,
            prefs,
            transfer: TransferState::default(),
            filter: Filter::All,
            active_queue: String::new(),
            search: String::new(),
            focus_search: false,
            sort: SortKey::Manual,
            sort_asc: true,
            next_id,
            show_add: false,
            add: AddForm {
                start_now: true,
                ..Default::default()
            },
            probe: ProbeState::default(),
            show_options,
            pref_tab: PrefTab::General,
            show_browser,
            show_scheduler: false,
            show_grabber: false,
            show_media_sniffer,
            show_about: false,
            show_whats_new,
            confirm_remove: None,
            confirm_remove_many: Vec::new(),
            duplicate_dialog: None,
            show_stats: false,
            complete_dialog: None,
            post_jobs_started: std::collections::HashSet::new(),
            file_info,
            file_info_form: None,
            new_category_name: String::new(),
            folder_pick: None,
            file_info_probe: None,
            refresh_probe: None,
            refresh_message: None,
            bring_front: false,
            last_watch: Instant::now() - Duration::from_secs(10),
            finished_count: 0,
            always_on_top_applied: false,
            grabber: GrabberState::default(),
            sniffer,
            found_streams: Vec::new(),
            status_note: String::new(),
            merge_video: String::new(),
            merge_audio: String::new(),
            merge_status: String::new(),
            tool_note: [String::new(), String::new()],
            tool_job: None,
            update_rx: None,
            update_note: String::new(),
            update_url: String::new(),
            note_until: None,
            dirty: false,
            last_save: Instant::now(),
            last_inbox_check: Instant::now(),
            last_cleanup: Instant::now(),
            last_history_pass: Instant::now() - Duration::from_secs(3600),
            speed_history,
            last_sample: Instant::now(),
            stats,
            view: start_view,
            notices: VecDeque::new(),
            notices_seen: 0,
            show_notices: false,
            post_waiting: None,
            mini: None,
            mini_state: Some(Arc::new(std::sync::Mutex::new(MiniSnapshot::default()))),
            onboarding_step: if onboarding_done { None } else { Some(0) },
            selection: selected.into_iter().collect(),
            select_anchor: selected,
            toasts: Vec::new(),
            pending_clipboard: None,
            show_limit_menu: false,
            select_all_visible: false,
            copy_selected: false,
            zoom_step: 0,
            zoom_applied: 1.0,
            transfer_id: None,
            demo,
            screenshot: screenshot_path.map(|path| Screenshot {
                path,
                frames: 0,
                requested: false,
            }),
            clipboard: ClipboardMonitor::new(clipboard_monitor),
            clipboard_url: None,
            link_prompt: None,
            last_browser_contact: None,
            tray_icon: None,
            tray_show_id: None,
            tray_show: None,
            tray_quit: None,
            tray_add_id: None,
            tray_pause_id: None,
            tray_resume_id: None,
            tray_limiter_id: None,
            tray_mini_id: None,
            tray_limiter: None,
            tray_mini: None,
            tray_quit_id: None,
            tray_rx: Some(tray_rx),
            quitting: false,
            _minimized_to_tray: false,
            close_to_tray,
            hidden_to_tray: false,
            ipc_rx,
            api_rx,
            logo: cc.egui_ctx.load_texture(
                "flowget-logo",
                logo_image(64),
                egui::TextureOptions::LINEAR,
            ),
            thumbs: crate::thumbs::Thumbnails::new(cc.egui_ctx.clone()),
            jobs_tx,
            jobs_rx,
            last_segments: Instant::now() - Duration::from_secs(1),
            reap: Vec::new(),
            frames: frames.clone(),
            _ticker: Some(Ticker::start(cc.egui_ctx.clone(), frames.clone())),
            pending_start: None,
            last_tray: Instant::now() - Duration::from_secs(3),
            tray_busy: false,
        };
        // The screenshots of the dashboard show a busy activity centre.
        if demo {
            let samples = [
                (NoticeKind::Done, "product-showcase.mp4 finished"),
                (NoticeKind::Info, "Captured archive-2024.zip"),
                (NoticeKind::Warn, "nightly-build.iso retried once"),
                (
                    NoticeKind::Error,
                    "wallpaper-pack.7z: the server refused access",
                ),
                (NoticeKind::Info, "Captured brand-kit.pdf"),
            ];
            for (index, (kind, text)) in samples.into_iter().enumerate() {
                app.notices.push_back(Notice {
                    kind,
                    text: text.to_string(),
                    at: Instant::now() - Duration::from_secs(40 + index as u64 * 55),
                });
            }
            // A download that is running, with its pieces, so the transfer
            // window can be photographed.
            if let Some(row) = app.rows.first_mut() {
                let total = row.d.total_bytes.max(1);
                let part = total / 8;
                row.segments = (0..8u64)
                    .map(|index| engine::SegmentState {
                        start: index * part,
                        len: part,
                        done: part * 3 / 4,
                    })
                    .collect();
            }
        }
        // Check for a new version when the window opens. A screenshot / demo
        // run must not touch the network.
        if wanted_transfer {
            app.transfer_id = app.rows.first().map(|row| row.d.id);
        }
        if !demo && app.prefs.updates.check_on_start {
            app.start_update_check();
        }
        app
    }

    /// Starts the update check in a background thread (it must never block
    /// the window while the network answers).
    fn start_update_check(&mut self) {
        let url = self.prefs.updates.check_url.clone();
        let token = self.prefs.updates.token.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.update_rx = Some(rx);
        std::thread::Builder::new()
            .name("flowget-update".to_string())
            .spawn(move || {
                let result = crate::update::check(&url, &token);
                let _ = tx.send(result);
            })
            .ok();
    }

    fn init_tray(&mut self) {
        if self.tray_icon.is_some() {
            return;
        }

        // The tray is optional: skip it entirely when no icon can be built.
        let Some(icon) = self.create_tray_icon() else {
            return;
        };
        // The menu of Prism's tray (`tray.rs`), with the entries that make
        // sense without the window: show, add, pause all, resume all, the
        // speed limiter, the mini window, and quit.
        let menu = Menu::new();
        let show_item = MenuItem::with_id("flowget-show", "Show FlowGet", true, None);
        let add_item = MenuItem::with_id("flowget-add", "Add URL…", true, None);
        let pause_item = MenuItem::with_id("flowget-pause-all", "Pause all", true, None);
        let resume_item = MenuItem::with_id("flowget-resume-all", "Resume all", true, None);
        let limiter_item = CheckMenuItem::with_id(
            "flowget-limiter",
            "Speed limiter",
            true,
            self.prefs.speed_limit_total_kbps > 0,
            None,
        );
        let mini_item = CheckMenuItem::with_id(
            "flowget-mini",
            "Mini window",
            true,
            self.prefs.mini_window,
            None,
        );
        let quit_item = MenuItem::with_id("flowget-quit", "Quit", true, None);
        menu.append(&show_item).ok();
        menu.append(&add_item).ok();
        menu.append(&PredefinedMenuItem::separator()).ok();
        menu.append(&pause_item).ok();
        menu.append(&resume_item).ok();
        menu.append(&limiter_item).ok();
        menu.append(&mini_item).ok();
        menu.append(&PredefinedMenuItem::separator()).ok();
        menu.append(&quit_item).ok();

        if let Ok(tray) = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("FlowGet Download Manager")
            .with_icon(icon)
            .build()
        {
            self.tray_icon = Some(tray);
            self.tray_show_id = Some(show_item.id().clone());
            self.tray_quit_id = Some(quit_item.id().clone());
            self.tray_add_id = Some(add_item.id().clone());
            self.tray_pause_id = Some(pause_item.id().clone());
            self.tray_resume_id = Some(resume_item.id().clone());
            self.tray_limiter_id = Some(limiter_item.id().clone());
            self.tray_mini_id = Some(mini_item.id().clone());
            self.tray_show = Some(show_item);
            self.tray_quit = Some(quit_item);
            self.tray_limiter = Some(limiter_item);
            self.tray_mini = Some(mini_item);
        }
    }

    fn create_tray_icon(&self) -> Option<Icon> {
        // The mark of the app, the same one the extension uses.
        let rgba = crate::logo::logo_rgba(32);
        // The tray is optional: a broken icon must not crash the app.
        Icon::from_rgba(rgba, 32, 32).ok()
    }

    /// Reads the clicks on the menu of the tray icon and acts on them.
    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        // The clicks arrive on the channel filled by the tray thread, so they
        // are seen even when the window was hidden and the update loop was
        // asleep.
        let mut clicks = Vec::new();
        if let Some(rx) = &self.tray_rx {
            while let Ok(id) = rx.try_recv() {
                clicks.push(id);
            }
        }
        for id in clicks {
            if self.tray_show_id.as_ref() == Some(&id) {
                self.bring_to_front(ctx);
            } else if self.tray_add_id.as_ref() == Some(&id) {
                self.bring_to_front(ctx);
                self.show_add = true;
            } else if self.tray_pause_id.as_ref() == Some(&id) {
                self.pause_all();
            } else if self.tray_resume_id.as_ref() == Some(&id) {
                self.start_all();
            } else if self.tray_limiter_id.as_ref() == Some(&id) {
                // The checkmark is the setting: on = 1 MiB/s, off = nothing.
                self.prefs.speed_limit_total_kbps = if self.prefs.speed_limit_total_kbps == 0 {
                    1024
                } else {
                    0
                };
                if let Some(item) = &self.tray_limiter {
                    item.set_checked(self.prefs.speed_limit_total_kbps > 0);
                }
                self.apply_speed_limits();
                self.dirty = true;
                self.set_note(if self.prefs.speed_limit_total_kbps > 0 {
                    "The speed limiter is on (1 MB/s)."
                } else {
                    "The speed limiter is off."
                });
            } else if self.tray_mini_id.as_ref() == Some(&id) {
                self.prefs.mini_window = !self.prefs.mini_window;
                if let Some(item) = &self.tray_mini {
                    item.set_checked(self.prefs.mini_window);
                }
                self.dirty = true;
            } else if self.tray_quit_id.as_ref() == Some(&id) {
                self.quit(ctx);
            }
        }
    }

    /// Puts a text in the clipboard of the system (a checksum, a list of
    /// links). The window borrows the clipboard for a moment, which is what
    /// egui's own `copy_text` does under the hood.
    fn clipboard_set(&mut self, text: String) {
        self.pending_clipboard = Some(text);
    }

    /// One tool of the Preferences page: what was found, and the two buttons
    /// (download the official build, or forget the path of the settings).
    ///
    /// The install runs in a thread of its own (`ToolJob`), so the window keeps
    /// drawing while a 100 MB ffmpeg comes down: the card shows the same bar as
    /// a download row.
    fn tool_row(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut crate::model::Prefs,
        tool: crate::tools::Tool,
        slot: usize,
    ) {
        use crate::tools;
        ui.add_space(6.0);
        let configured = match tool {
            tools::Tool::YtDlp => &mut prefs.ytdlp_path,
            tools::Tool::Ffmpeg => &mut prefs.ffmpeg_path,
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tool.label())
                    .size(11.5)
                    .strong()
                    .color(text_color()),
            );
            // What the search found: a path and a version, or "not found".
            let found = tools::locate(tool, configured);
            let (text, colour) = match &found {
                Some(path) => (
                    format!(
                        "{}  ·  {}",
                        path.display(),
                        tools::version(tool, configured)
                            .unwrap_or_else(|| "version unknown".to_string())
                    ),
                    design::status_tone(design::StatusTone::Done, dark_mode()),
                ),
                None => (
                    "not found".to_string(),
                    design::status_tone(design::StatusTone::Idle, dark_mode()),
                ),
            };
            ui.label(RichText::new(text).size(10.0).color(colour));
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(configured)
                    .desired_width(250.0)
                    .hint_text(if tool.is_single_file() {
                        "yt-dlp (from PATH)"
                    } else {
                        "ffmpeg (from PATH)"
                    }),
            );
            let busy = self
                .tool_job
                .as_ref()
                .map(|job| job.tool == tool)
                .unwrap_or(false);
            if ui
                .add_enabled(!busy, egui::Button::new("Download the official build"))
                .clicked()
            {
                let (tx, rx) = std::sync::mpsc::channel();
                let progress = std::sync::Arc::new(std::sync::Mutex::new((0u64, 0u64)));
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let worker_progress = progress.clone();
                let worker_cancel = cancel.clone();
                let options = crate::engine::EngineOptions::default();
                std::thread::spawn(move || {
                    let result = tools::install(
                        tool,
                        &|done, total| {
                            if let Ok(mut slot) = worker_progress.lock() {
                                *slot = (done, total);
                            }
                        },
                        &worker_cancel,
                        &options,
                    );
                    let _ = tx.send(result);
                });
                self.tool_job = Some(ToolJob {
                    tool,
                    progress,
                    cancel,
                    rx,
                });
            }
            if busy {
                if ui.button("Stop").clicked() {
                    if let Some(job) = self.tool_job.as_ref() {
                        job.cancel.store(true, Ordering::SeqCst);
                    }
                }
                // The bar of the install, on the same rules as a download.
                if let Some(job) = self.tool_job.as_ref() {
                    if let Ok(state) = job.progress.lock() {
                        let (done, total) = *state;
                        let fraction = if total > 0 {
                            (done as f32 / total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let (bar, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width().min(180.0), 6.0),
                            Sense::hover(),
                        );
                        paint_progress(
                            ui.painter(),
                            bar,
                            fraction,
                            Status::Downloading,
                            6.0,
                            self.prefs.theme,
                            ui.input(|input| input.time) as f32,
                        );
                    }
                }
            }
            if !self.tool_note[slot].is_empty() {
                ui.label(
                    RichText::new(&self.tool_note[slot])
                        .size(10.0)
                        .color(muted_color()),
                );
            }
        });
    }

    /// Takes the answer of a finished tool install (once per frame, before the
    /// window is drawn).
    fn poll_tool_job(&mut self) {
        // The answer is taken first, so the borrow of `self.tool_job` ends
        // before anything else on `self` changes.
        let Some(job) = self.tool_job.as_ref() else {
            return;
        };
        let tool = job.tool;
        let answer = job.rx.try_recv();
        if matches!(&answer, Err(std::sync::mpsc::TryRecvError::Empty)) {
            return;
        }
        let slot = match tool {
            crate::tools::Tool::YtDlp => 0,
            crate::tools::Tool::Ffmpeg => 1,
        };
        match answer {
            Ok(Ok(path)) => {
                self.tool_note[slot] = format!("Installed: {}", path.display());
                self.set_note(format!("{} installed", tool.label()));
                self.tool_job = None;
                // The path of the settings follows the program that was just
                // installed, so the next merge uses it without a search.
                match tool {
                    crate::tools::Tool::YtDlp => {
                        self.prefs.ytdlp_path = path.to_string_lossy().to_string()
                    }
                    crate::tools::Tool::Ffmpeg => {
                        self.prefs.ffmpeg_path = path.to_string_lossy().to_string()
                    }
                }
                self.dirty = true;
            }
            Ok(Err(message)) => {
                self.tool_note[slot] = message.clone();
                self.set_note(format!("{}: {message}", tool.label()));
                self.tool_job = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.tool_note[slot] = "The install stopped.".to_string();
                self.tool_job = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    fn set_note(&mut self, text: impl Into<String>) {
        self.status_note = text.into();
        self.note_until = Some(Instant::now() + Duration::from_secs(7));
    }

    /// A piece of the window in the language of the user.
    fn tr(&self, key: &'static str) -> &'static str {
        self.prefs.locale.tr(key)
    }

    /// Adds a line to the activity centre (the newest first).
    ///
    /// The list is kept in memory for the session and is capped, so a long
    /// night of downloads cannot grow it without a bound.
    fn notice(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notices.push_front(Notice {
            kind,
            text: text.into(),
            at: Instant::now(),
        });
        while self.notices.len() > 60 {
            self.notices.pop_back();
        }
        if self.notices_seen > self.notices.len() {
            self.notices_seen = self.notices.len();
        }
    }

    /// The notices the user has not opened the activity centre for.
    fn unread_notices(&self) -> usize {
        self.notices.len().saturating_sub(self.notices_seen)
    }

    fn visible_indices(&self) -> Vec<usize> {
        let query = self.search.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                if !self.filter.matches(&row.d) {
                    return false;
                }
                // Archived history rows are hidden unless the History filter is selected.
                if row.d.archived && self.filter != Filter::Archived {
                    return false;
                }
                // The list that is open shows only its own downloads.
                if !self.active_queue.trim().is_empty() && row.d.queue != self.active_queue {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                row.d.filename.to_ascii_lowercase().contains(&query)
                    || row.d.url.to_ascii_lowercase().contains(&query)
                    || row.d.description.to_ascii_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        let sort = self.sort;
        let ascending = self.sort_asc;
        indices.sort_by(|&a, &b| {
            let left = &self.rows[a].d;
            let right = &self.rows[b].d;
            let order = match sort {
                SortKey::Manual => std::cmp::Ordering::Equal,
                SortKey::Name => left
                    .filename
                    .to_ascii_lowercase()
                    .cmp(&right.filename.to_ascii_lowercase()),
                SortKey::Status => left.status.rank().cmp(&right.status.rank()),
                SortKey::Size => left.total_bytes.cmp(&right.total_bytes),
                SortKey::Progress => left
                    .fraction()
                    .partial_cmp(&right.fraction())
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Speed => left
                    .speed
                    .partial_cmp(&right.speed)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Eta => {
                    let l = left.eta_seconds().unwrap_or(u64::MAX);
                    let r = right.eta_seconds().unwrap_or(u64::MAX);
                    l.cmp(&r)
                }
                SortKey::Priority => left.priority.rank().cmp(&right.priority.rank()),
            };
            let order = if ascending { order } else { order.reverse() };
            order.then_with(|| a.cmp(&b))
        });
        indices
    }

    fn sample_speed(&mut self) {
        if self.last_sample.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_sample = Instant::now();
        let sample = if self.demo {
            let t = self.speed_history.len() as f32;
            let wave = 4.2 + (t * 0.5).sin() * 1.6 + (t * 0.17).cos() * 0.6;
            wave.max(0.4) * 1_000_000.0
        } else {
            self.total_speed() as f32
        };
        self.speed_history.push_back(sample);
        while self.speed_history.len() > 90 {
            self.speed_history.pop_front();
        }
        self.update_tray_tooltip();
    }

    /// The text that is written on the icon of the tray.
    ///
    /// It shows the speed of the moment and the number of the files that are
    /// downloading, the way FlowGet does it.
    fn update_tray_tooltip(&mut self) {
        if self.last_tray.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_tray = Instant::now();
        // The mark itself changes: a part-filled ring when something runs
        // (Prism swaps its tray icon the same way, `tray.rs:73`), the plain
        // logo when nothing does.
        let busy = self.active_count() > 0;
        if busy != self.tray_busy {
            self.tray_busy = busy;
            let rgba = if busy {
                crate::logo::logo_rgba_busy(32)
            } else {
                crate::logo::logo_rgba(32)
            };
            if let (Ok(icon), Some(tray)) = (Icon::from_rgba(rgba, 32, 32), &self.tray_icon) {
                let _ = tray.set_icon(Some(icon));
            }
        }
        let Some(tray) = &self.tray_icon else {
            return;
        };
        let active = self.active_count();
        let text = if active > 0 {
            format!(
                "FlowGet - {} - {} downloading",
                format_speed(self.total_speed()),
                active
            )
        } else if self.finished_count > 0 {
            format!("FlowGet - {} finished", self.finished_count)
        } else {
            "FlowGet Download Manager".to_string()
        };
        // The events that were not looked at yet are worth a word.
        let unread = self.unread_notices();
        let text = if unread > 0 {
            format!("{text} - {unread} new event(s)")
        } else {
            text
        };
        let _ = tray.set_tooltip(Some(text));
    }

    fn total_speed(&self) -> f64 {
        self.rows.iter().map(|r| r.d.speed).sum()
    }

    fn total_saved(&self) -> u64 {
        self.rows.iter().map(|r| r.d.downloaded_bytes).sum::<u64>()
    }

    /// Moves the selection by `delta` rows in the list that is on screen
    /// (the up/down keys), and keeps it visible.
    fn select_neighbour(&mut self, delta: isize) {
        let visible = self.visible_indices();
        if visible.is_empty() {
            return;
        }
        let current = self.selected().and_then(|id| {
            visible
                .iter()
                .position(|index| self.rows[*index].d.id == id)
        });
        let next = match current {
            Some(position) => {
                (position as isize + delta).clamp(0, visible.len() as isize - 1) as usize
            }
            None if delta > 0 => 0,
            None => visible.len() - 1,
        };
        let id = self.rows[visible[next]].d.id;
        self.select_only(id);
    }

    fn count_for(&self, filter: Filter) -> usize {
        self.rows.iter().filter(|r| filter.matches(&r.d)).count()
    }

    /// Like count_for, but only counts downloads in the open list (queue).
    fn count_for_queue(&self, filter: Filter) -> usize {
        self.rows
            .iter()
            .filter(|r| filter.matches(&r.d))
            // With no list open, count everything; otherwise only this list.
            .filter(|r| self.active_queue.trim().is_empty() || r.d.queue == self.active_queue)
            .count()
    }

    fn active_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.d.status == Status::Downloading)
            .count()
    }

    /// The row the details panel and the windows work on: the last one that
    /// was clicked (`selected()`).
    fn selected_download(&self) -> Option<Download> {
        let id = self.selected()?;
        self.rows.iter().find(|r| r.d.id == id).map(|r| r.d.clone())
    }

    /// The row that was clicked last — the "current" row of a file list.
    ///
    /// The selection is a list since Prism (Ctrl / Shift / drag), so the one
    /// row the dialogs talk about is kept apart: the anchor of the selection
    /// follows it when the user clicks.
    fn selected(&self) -> Option<u64> {
        self.selection.last().copied().or(self.select_anchor)
    }

    /// Replaces the whole selection with one row (a plain click).
    fn select_only(&mut self, id: u64) {
        self.selection.clear();
        self.selection.push(id);
        self.select_anchor = Some(id);
    }

    /// Every download that is selected, in the order of the list.
    fn selected_downloads(&self) -> Vec<Download> {
        self.rows
            .iter()
            .filter(|r| self.selection.contains(&r.d.id))
            .map(|r| r.d.clone())
            .collect()
    }

    /// The new selection after a click, the way a file list behaves: a plain
    /// click takes one row, Ctrl toggles a row, Shift takes the range from the
    /// anchor. A pure function, so it is tested without a window.
    fn select_click(
        visible: &[usize],
        rows: &[Row],
        current: &[u64],
        anchor: Option<u64>,
        id: u64,
        ctrl: bool,
        shift: bool,
    ) -> (Vec<u64>, Option<u64>) {
        let position = |target: u64| visible.iter().position(|index| rows[*index].d.id == target);
        if shift {
            if let (Some(start), Some(end)) = (anchor.and_then(position), position(id)) {
                let (low, high) = if start <= end {
                    (start, end)
                } else {
                    (end, start)
                };
                let range: Vec<u64> = visible[low..=high].iter().map(|i| rows[*i].d.id).collect();
                return (range, anchor);
            }
        }
        if ctrl {
            let mut next = current.to_vec();
            if let Some(at) = next.iter().position(|x| *x == id) {
                next.remove(at);
            } else {
                next.push(id);
            }
            let anchor = Some(id);
            return (next, anchor);
        }
        (vec![id], Some(id))
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|r| r.d.id == id)
    }

    fn launch_row(&mut self, index: usize) {
        // A row that waits for the user is not a queued row: no scheduler, no
        // free slot and no "start all" may fetch a byte of it. This is the
        // single gate every start path goes through.
        if self
            .rows
            .get(index)
            .map(|r| r.d.status.waits_for_the_user())
            .unwrap_or(false)
        {
            return;
        }
        // The scheduler window gates every start path; refusing changes nothing.
        let now = chrono::Local::now();
        let minutes = now.hour() * 60 + now.minute();
        if !self.prefs.scheduler.allows_now(minutes) {
            // Row stays Queued; note why it cannot start right now.
            self.set_note("outside the schedule");
            return;
        }
        // One place checks the app-wide concurrent limit; a refused row stays Queued.
        if self.active_count() >= self.prefs.max_concurrent.max(1) {
            return;
        }
        let Some(task) = self.rows.get(index).map(|r| r.d.clone()) else {
            return;
        };
        // The limit of the file alone has the priority over the limit of the
        // whole app.
        let limit = if task.speed_limit_kbps > 0 {
            task.speed_limit_kbps
        } else {
            self.prefs.speed_limit_kbps
        };
        let options = engine::EngineOptions {
            // What the host accepted the last time wins over the setting: a
            // site that answered 429 to sixteen connections is asked with the
            // number it did answer.
            connections: engine::connections_for(&task.url, self.prefs.connections),
            speed_limit_kbps: limit,
            profile: engine::RequestProfile {
                // The browser of the capture wins over the one of the settings.
                user_agent: if task.user_agent.trim().is_empty() {
                    self.prefs.user_agent.clone()
                } else {
                    task.user_agent.clone()
                },
                cookies: task.cookies.clone(),
                // The proxy of the download wins over the one of the settings.
                proxy: if task.proxy.trim().is_empty() {
                    self.prefs.proxy.clone()
                } else {
                    task.proxy.clone()
                },
                auth: task.auth.clone(),
            },
            stop_at_bytes: task.stop_at_bytes,
        };
        let Some(row) = self.rows.get_mut(index) else {
            return;
        };
        if row.d.status == Status::Downloading {
            return;
        }
        row.rt = None;
        // Never join a worker on the UI thread; reap it off-thread later.
        if let Some(handle) = row.handle.take() {
            self.reap.push(handle);
        }
        let task = row.d.clone();
        let (rt, handle) = engine::spawn(task, options);
        row.rt = Some(rt);
        row.handle = Some(handle);
        // A fresh start clears any pending pause request.
        row.pause_requested = false;
        let row_id = row.d.id;
        row.d.status = Status::Downloading;
        row.d.speed = 0.0;
        row.d.error = None;
        self.dirty = true;
        // The progress window of the download, the way IDM shows it.
        if self.prefs.show_transfer_window {
            self.transfer_id = Some(row_id);
        }
    }

    fn pump(&mut self) {
        // auto_start only decides whether a NEW download starts at once; it
        // does not gate draining the queue of downloads the user started.
        let max = self.prefs.max_concurrent.max(1);
        let now = now_seconds();
        loop {
            if self.active_count() >= max {
                break;
            }
            match next_queued_q(&self.rows, now, &self.prefs.queues.clone()) {
                Some(index) => {
                    let before = self.active_count();
                    self.launch_row(index);
                    // launch_row may refuse (scheduler/limit); don't spin.
                    if self.active_count() <= before {
                        break;
                    }
                }
                None => break,
            }
        }
    }

    /// Starts the downloads whose time has come and tries again the ones that
    /// failed.
    /// Once per hour: archive or drop old finished downloads per the history prefs.
    fn apply_history_pass(&mut self) {
        if self.last_history_pass.elapsed() < Duration::from_secs(3600) {
            return;
        }
        self.last_history_pass = Instant::now();
        let cutoff = now_seconds() - (self.prefs.history_days as i64) * 86400;
        let keep = self.prefs.keep_history;
        let mut changed = false;
        self.rows.retain(|row| {
            let old_finished =
                row.d.status == Status::Complete && !row.d.archived && row.d.added_at <= cutoff;
            if !old_finished {
                return true;
            }
            changed = true;
            if keep {
                // Moved to history; the file on disk is untouched.
                // (archived flag is set in a second pass to keep this closure simple)
                true
            } else {
                false
            }
        });
        if keep {
            for row in self.rows.iter_mut() {
                if row.d.status == Status::Complete && !row.d.archived && row.d.added_at <= cutoff {
                    row.d.archived = true;
                }
            }
        }
        if changed {
            self.dirty = true;
        }
    }

    fn check_schedule(&mut self) {
        let now = now_seconds();
        let mut start: Vec<u64> = Vec::new();
        let mut retry: Vec<u64> = Vec::new();
        // The daily window gates everything: outside it, ask running downloads
        // to pause (poll_tasks updates the status; we do not set it by hand).
        let clock = chrono::Local::now();
        let minutes = clock.hour() * 60 + clock.minute();
        let inside_window = self.prefs.scheduler.allows_now(minutes);
        if !inside_window {
            for row in &self.rows {
                if row.d.status == Status::Downloading {
                    if let Some(rt) = &row.rt {
                        rt.request_pause();
                    }
                }
            }
        }
        for row in &self.rows {
            if row.d.status == Status::Paused {
                if let Some(at) = row.d.scheduled_at {
                    if at <= now {
                        start.push(row.d.id);
                    }
                }
            }
            if row.d.status == Status::Error
                && self.prefs.auto_retry
                && row.d.retries < self.prefs.auto_retry_times
            {
                if let Some(at) = row.d.retry_at {
                    if at <= now {
                        retry.push(row.d.id);
                    }
                }
            }
        }
        for id in start.iter().copied() {
            if let Some(index) = self.index_of(id) {
                self.rows[index].d.scheduled_at = None;
                self.rows[index].d.status = Status::Queued;
            }
        }
        for id in retry.iter().copied() {
            if let Some(index) = self.index_of(id) {
                self.rows[index].d.retry_at = None;
                self.rows[index].d.error = None;
                self.rows[index].d.status = Status::Queued;
            }
        }
        if !start.is_empty() || !retry.is_empty() {
            self.dirty = true;
        }
    }

    /// The user said yes to a capture that was waiting for approval.
    ///
    /// It is the only transition out of `PendingApproval`: the row becomes a
    /// normal queued download, and the usual gates (schedule, the concurrent
    /// limit, a duplicate file) apply from there.
    fn approve_row(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.rows[index].d.status != Status::PendingApproval {
            return;
        }
        self.rows[index].d.status = Status::Paused;
        self.dirty = true;
        self.start_specific(id, false);
    }

    /// The user said no: the row is removed and nothing was fetched.
    ///
    /// A rejected capture is not "deleted file": no byte was ever written,
    /// because a pending row never reaches the engine.
    fn reject_row(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.rows[index].d.status != Status::PendingApproval {
            return;
        }
        // The note is built before the row goes: `remove_row` takes `&mut self`,
        // and a `self.tr(..)` that is still borrowed cannot survive it.
        let note = format!("{}: {}", self.tr("reject"), self.tr("pending_help"));
        self.remove_row(id);
        self.set_note(note);
    }

    /// The captures that wait for a yes/no, oldest first.
    fn pending_approvals(&self) -> Vec<u64> {
        self.rows
            .iter()
            .filter(|r| r.d.status == Status::PendingApproval)
            .map(|r| r.d.id)
            .collect()
    }

    fn start_specific(&mut self, id: u64, force_overwrite: bool) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.rows[index].d.status == Status::Downloading {
            return;
        }
        // A capture that waits for a yes/no is not started by "play", by the
        // tray, by `resume` or by a queue pump: the one door is `approve_row`,
        // so that a download nobody said yes to cannot begin by accident.
        if self.rows[index].d.status == Status::PendingApproval {
            let note = self.tr("pending_help").to_string();
            self.set_note(note);
            return;
        }
        // The file may already be in the folder: the user is asked before
        // the old one is replaced.
        match self.duplicate_outcome(id, force_overwrite) {
            DuplicateOutcome::Ask => {
                self.duplicate_dialog = Some(id);
                return;
            }
            DuplicateOutcome::Rename => {
                self.rename_duplicate(id);
            }
            DuplicateOutcome::Skip => {
                self.set_note("The file is already there - nothing was downloaded.");
                return;
            }
            DuplicateOutcome::Continue => {}
        }
        // Leave the row Queued; launch_row decides (scheduler, max concurrent)
        // and leaves it Queued when it cannot start now.
        self.rows[index].d.status = Status::Queued;
        self.launch_row(index);
        self.dirty = true;
    }

    /// What to do with a file that is already in the folder.
    fn duplicate_outcome(&mut self, id: u64, force_overwrite: bool) -> DuplicateOutcome {
        // Overwrite was already chosen by the user: never ask again, the
        // download must start instead of re-opening the dialog.
        if force_overwrite {
            return DuplicateOutcome::Continue;
        }
        let Some(index) = self.index_of(id) else {
            return DuplicateOutcome::Continue;
        };
        let d = &self.rows[index].d;
        if !d.path().exists() {
            return DuplicateOutcome::Continue;
        }
        match self.prefs.duplicate_action {
            DuplicateAction::Overwrite => DuplicateOutcome::Continue,
            DuplicateAction::Rename => DuplicateOutcome::Rename,
            DuplicateAction::Skip => DuplicateOutcome::Skip,
            DuplicateAction::Ask => DuplicateOutcome::Ask,
        }
    }

    /// Gives the file a new name ("movie (2).mp4") so the old one is kept.
    fn rename_duplicate(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let folder = self.rows[index].d.folder.clone();
        let name = self.rows[index].d.filename.clone();
        let mut taken: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.d.folder.eq_ignore_ascii_case(&folder) && r.d.id != id)
            .map(|r| r.d.filename.clone())
            .collect();
        if Path::new(&folder).join(&name).exists() {
            taken.push(name.clone());
        }
        self.rows[index].d.filename = unique_filename(&folder, &name, &taken);
        self.dirty = true;
    }

    /// Opens the folder of a download in the file manager.
    fn open_row_folder(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let path = self.rows[index].d.path();
        engine::open_in_explorer(&path, true);
    }

    fn pause_specific(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let row = &mut self.rows[index];
        match row.d.status {
            Status::Downloading => {
                if let Some(rt) = &row.rt {
                    rt.request_pause();
                }
                // Show Paused at once at 0 B/s; the worker confirms later.
                row.pause_requested = true;
                row.d.status = Status::Paused;
                row.d.speed = 0.0;
            }
            Status::Queued => {
                row.d.status = Status::Paused;
                row.d.speed = 0.0;
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn toggle_row(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        match self.rows[index].d.status {
            Status::Downloading => self.pause_specific(id),
            // The two buttons of a waiting row are yes and no: a double click
            // (play) is a yes, exactly like the button of the banner.
            Status::PendingApproval => self.approve_row(id),
            Status::Complete => {
                let path = self.rows[index].d.path();
                if let Err(message) = engine::open_file(&path) {
                    self.set_note(message);
                }
            }
            _ => self.start_specific(id, false),
        }
    }

    /// Opens the "Download file info" window for a download.
    fn open_file_info(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.file_info = Some(id);
        self.file_info_form = None;

        // The size of the file is asked for in the background, the way FlowGet
        // does: it shows up in the window before the file is fetched.
        let d = self.rows[index].d.clone();
        if d.total_bytes == 0 && !d.url.trim().is_empty() {
            let (tx, rx) = std::sync::mpsc::channel();
            self.file_info_probe = Some((id, rx));
            let profile = self.request_profile(&d);
            std::thread::spawn(move || {
                let answer = match engine::probe(&d.url, d.referrer(), &profile) {
                    Ok(probe) => Ok(probe.total),
                    Err(message) => Err(message),
                };
                let _ = tx.send(answer);
            });
        } else {
            self.file_info_probe = None;
        }
    }

    /// Re-probes a download's address in a background thread; on success the
    /// row is re-queued with its error cleared. Never blocks the UI thread.
    fn refresh_address(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let d = self.rows[index].d.clone();
        if d.url.trim().is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.refresh_probe = Some((id, rx));
        let profile = self.request_profile(&d);
        let url = d.url.clone();
        let referrer = d.referrer().to_string();
        std::thread::spawn(move || {
            let _ = tx.send(engine::probe(&url, &referrer, &profile));
        });
        self.dirty = true;
    }

    /// Applies the background refresh-address result, if it arrived.
    fn poll_refresh_probe(&mut self) {
        let Some((id, receiver)) = self.refresh_probe.as_ref() else {
            return;
        };
        let id = *id;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(_) => return,
        };
        self.refresh_probe = None;
        let Some(index) = self.index_of(id) else {
            return;
        };
        match result {
            Ok(probe) => {
                // A redirect to a different name must not silently overwrite:
                // re-run unique_filename only if the filename changes.
                if let Some(new_name) = probe
                    .filename
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                {
                    let new_name = sanitize_filename(new_name);
                    let current = self.rows[index].d.filename.clone();
                    if new_name != current {
                        let folder = self.rows[index].d.folder.clone();
                        let taken: Vec<String> = self
                            .rows
                            .iter()
                            .filter(|r| r.d.folder.eq_ignore_ascii_case(&folder) && r.d.id != id)
                            .map(|r| r.d.filename.clone())
                            .collect();
                        self.rows[index].d.filename = unique_filename(&folder, &new_name, &taken);
                    }
                }
                let row = &mut self.rows[index];
                // The URL was probed successfully again; clear error and re-queue.
                row.d.error = None;
                row.d.retries = 0;
                row.d.retry_at = None;
                row.d.status = Status::Queued;
                row.d.speed = 0.0;
                if probe.total > 0 {
                    row.d.total_bytes = probe.total;
                }
                self.refresh_message =
                    Some("The address answers; the download is queued.".to_string());
                self.dirty = true;
            }
            Err(message) => {
                // Keep the row exactly as it was; show why.
                self.refresh_message = Some(message);
            }
        }
    }

    /// What the requests of a download carry: the browser, the cookies and
    /// the proxy.
    fn request_profile(&self, d: &Download) -> engine::RequestProfile {
        engine::RequestProfile {
            user_agent: if d.user_agent.trim().is_empty() {
                self.prefs.user_agent.clone()
            } else {
                d.user_agent.clone()
            },
            cookies: d.cookies.clone(),
            proxy: if d.proxy.trim().is_empty() {
                self.prefs.proxy.clone()
            } else {
                d.proxy.clone()
            },
            auth: d.auth.clone(),
        }
    }

    fn remove_row(&mut self, id: u64) {
        if let Some(index) = self.index_of(id) {
            let row = self.rows.remove(index);
            if let Some(rt) = &row.rt {
                rt.request_cancel();
            }
            // The cancel is a request, not a fact: the worker may still be
            // writing its `.part` when the row is gone. Dropping the handle
            // would detach it, and a new row with the same name could then
            // write over the same piece. Reap it off the UI thread instead
            // (P0-3 of REVIEW.md).
            if let Some(handle) = row.handle {
                self.reap.push(handle);
            }
            self.selection.retain(|chosen| *chosen != id);
            if self.select_anchor == Some(id) {
                let next = self
                    .rows
                    .get(index)
                    .or_else(|| self.rows.last())
                    .map(|r| r.d.id);
                self.select_anchor = next;
                if let Some(next) = next {
                    if self.selection.is_empty() {
                        self.selection.push(next);
                    }
                }
            }
            self.dirty = true;
            self.set_note("Removed from the list. The file on disk was left alone.");
        }
    }

    fn move_row(&mut self, id: u64, delta: isize) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let target = (index as isize + delta).clamp(0, self.rows.len() as isize - 1) as usize;
        if target != index {
            let row = self.rows.remove(index);
            self.rows.insert(target, row);
            self.dirty = true;
        }
    }

    fn move_to_top(&mut self, id: u64) {
        if let Some(index) = self.index_of(id) {
            if index > 0 {
                let row = self.rows.remove(index);
                self.rows.insert(0, row);
                self.dirty = true;
            }
        }
    }

    fn poll_probe(&mut self) {
        let outcome = match &self.probe.rx {
            Some(rx) => rx.try_recv(),
            None => return,
        };
        match outcome {
            Ok(Ok(probe)) => {
                self.probe.running = false;
                self.probe.rx = None;
                if !self.add.filename_touched {
                    if let Some(name) = probe.filename {
                        self.add.category = Category::from_filename(&name);
                        self.add.filename = name;
                    }
                }
                let size = if probe.total > 0 {
                    format!("Server reports {} · ", format_bytes(probe.total))
                } else {
                    "The server is reachable · ".to_string()
                };
                let resumable = if probe.resumable {
                    "resume and parallel pieces work."
                } else {
                    "resume is not offered."
                };
                self.probe.message = Some(format!("{size}{resumable}"));
                self.probe.good = true;
            }
            Ok(Err(message)) => {
                self.probe.running = false;
                self.probe.rx = None;
                self.probe.message = Some(message);
                self.probe.good = false;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.probe.running = false;
                self.probe.rx = None;
                self.probe.message = Some("The link check stopped unexpectedly.".to_string());
                self.probe.good = false;
            }
        }
    }

    fn start_all(&mut self) {
        // "Start all" is not an approval: a capture that waits for a yes/no is
        // left waiting, so the queue of a user can never answer for them.
        for row in &mut self.rows {
            if matches!(
                row.d.status,
                Status::Paused | Status::Queued | Status::Error
            ) {
                row.d.status = Status::Queued;
            }
        }
        self.pump();
        self.dirty = true;
        self.set_note("Queued every unfinished download.");
    }

    fn pause_all(&mut self) {
        for row in &mut self.rows {
            match row.d.status {
                Status::Downloading => {
                    if let Some(rt) = &row.rt {
                        rt.request_pause();
                    }
                }
                Status::Queued => {
                    row.d.status = Status::Paused;
                    row.d.speed = 0.0;
                }
                _ => {}
            }
        }
        self.dirty = true;
        self.set_note("Paused all active and queued downloads.");
    }

    fn remove_finished(&mut self) {
        let before = self.rows.len();
        self.rows.retain(|r| r.d.status != Status::Complete);
        let first = self.rows.first().map(|r| r.d.id);
        // The survivors are computed before anything is written: `retain` gives
        // a `&self` borrow that a `&mut self` call inside it would break.
        let alive: Vec<bool> = self
            .selection
            .iter()
            .map(|id| self.rows.iter().any(|r| r.d.id == *id))
            .collect();
        let mut kept = Vec::with_capacity(self.selection.len());
        for (id, survives) in self.selection.iter().zip(alive) {
            if survives {
                kept.push(*id);
            }
        }
        self.selection = kept;
        let anchor_alive = self
            .select_anchor
            .map(|id| self.rows.iter().any(|r| r.d.id == id))
            .unwrap_or(false);
        if !anchor_alive {
            self.select_anchor = first;
            self.selection = first.into_iter().collect();
        }
        self.dirty = true;
        self.set_note(format!(
            "Removed {} finished items from the list.",
            before - self.rows.len()
        ));
    }

    fn insert_download(
        &mut self,
        request: NewDownload,
        overrides: AddOverrides,
    ) -> Result<u64, String> {
        let NewDownload {
            url,
            folder,
            filename,
            description,
            category,
            start_now,
            pending_approval,
            quiet,
        } = request;
        let url = url.trim().to_string();
        if !is_web_url(&url) {
            return Err("Enter a full web address starting with http:// or https://".to_string());
        }
        let folder = if folder.trim().is_empty() {
            default_download_folder()
        } else {
            folder.trim().to_string()
        };
        // The name can come from the browser, so it must never carry a path.
        let mut name = sanitize_filename(filename.trim());
        if name.is_empty() {
            name = filename_from_url(&url);
        }
        // An explicit category (CLI/API) wins over the guess from the name.
        let category = overrides.category.unwrap_or(category);
        // A user category is checked first: it is more specific than the
        // built-in groups (and FlowGet does the same with its own category list).
        let custom = self
            .prefs
            .custom_categories
            .iter()
            .find(|c| c.is_usable() && c.matches(&name))
            .cloned();
        let folder = if self.prefs.auto_organize {
            let own_folder = custom.as_ref().map(|c| {
                let own = c.folder.trim();
                if own.is_empty() {
                    c.name.trim().to_string()
                } else {
                    own.to_string()
                }
            });
            match own_folder {
                Some(own) => {
                    let own_path = Path::new(&own);
                    if own_path.is_absolute() {
                        own_path.to_string_lossy().to_string()
                    } else {
                        Path::new(&folder)
                            .join(own_path)
                            .to_string_lossy()
                            .to_string()
                    }
                }
                None => Path::new(&folder)
                    .join(category.folder_name())
                    .to_string_lossy()
                    .to_string(),
            }
        } else {
            folder
        };
        // A folder asked for explicitly (CLI/API) wins, applied before the
        // folder is created and before the name is made unique in it. The path
        // is checked first: a request that arrives over the local API must not
        // be able to aim at a network share, a system folder or walk upwards.
        let folder = match overrides.folder {
            Some(wanted) if !wanted.trim().is_empty() => match safe_download_folder(&wanted) {
                Some(folder) => folder,
                None => return Err(format!("The save folder is not allowed: {}", wanted.trim())),
            },
            _ => folder,
        };
        if !Path::new(&folder).is_dir() {
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("The save folder could not be created: {e}"))?;
        }
        let taken: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.d.folder.eq_ignore_ascii_case(&folder))
            .map(|r| r.d.filename.clone())
            .collect();
        // The global name template builds the name before uniqueness.
        let name = apply_name_template(&self.prefs.name_template, &name, &category, &url, 0);
        let name = sanitize_filename(&name);
        // Only fall back to the address name if the template left nothing.
        let name = if name.is_empty() {
            filename_from_url(&url)
        } else {
            name
        };
        let name = unique_filename(&folder, &name, &taken);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let download = Download {
            id,
            url,
            filename: name,
            folder,
            description,
            category,
            status: if pending_approval {
                Status::PendingApproval
            } else if start_now {
                Status::Queued
            } else {
                Status::Paused
            },
            total_bytes: overrides.total_bytes.unwrap_or(0),
            downloaded_bytes: 0,
            speed: 0.0,
            error: None,
            source_id: None,
            // An explicit custom category (CLI/API) wins over auto-detection.
            custom_category: overrides
                .custom_category
                .clone()
                .or_else(|| custom.as_ref().map(|c| c.name.trim().to_string())),
            added_at: now_seconds(),
            // An explicit list (queue) wins over the default first list.
            queue: overrides
                .queue
                .clone()
                .filter(|q| !q.trim().is_empty())
                .or_else(|| self.prefs.queues.first().map(|q| q.name.clone()))
                .unwrap_or_default(),
            // Mirrors are applied before the download is built so the engine
            // receives them (no post-spawn patch can help).
            mirrors: overrides.mirrors.clone(),
            // The cookies of the capture: the browser extension sends them, so
            // a protected file is fetched with the session of the browser.
            cookies: overrides.cookies.clone().unwrap_or_default(),
            // The capture knows the page; it becomes the `Referer` header.
            referrer: overrides.referrer.clone().unwrap_or_default(),
            // And the browser it came from, so the fetch looks like the one
            // that captured the link.
            user_agent: overrides.user_agent.clone().unwrap_or_default(),
            // The login of a site, when a command gave one.
            auth: overrides.auth.clone().unwrap_or_default(),
            // And its proxy, when the command asked for one.
            proxy: overrides.proxy.clone().unwrap_or_default(),
            // Remember which name template was used for this download.
            name_template: self.prefs.name_template.clone(),
            // The checksum the capture (or a command) knows: normalized once,
            // so the comparison at the end is a plain string compare.
            expected_checksum: overrides
                .checksum
                .as_deref()
                .map(engine::normalize_checksum)
                .filter(|hash| !hash.is_empty()),
            // The date of the site on the file, when the capture asked for it
            // or when the preference of the app turns it on for everything.
            remote_time: overrides.remote_time || self.prefs.remote_time,
            dash_pair: overrides.dash_half.clone(),
            ..Default::default()
        };
        self.rows.insert(
            0,
            Row {
                d: download,
                rt: None,
                handle: None,
                segments: Vec::new(),
                pause_requested: false,
            },
        );
        if !quiet {
            // A download that arrives from the browser must not move the
            // view of the user.
            self.select_only(id);
            self.filter = Filter::All;
            self.search.clear();
        }
        self.dirty = true;
        // `start_now` and `pending_approval` are contradictory by construction;
        // if both arrive, the user wins: the row waits.
        if start_now && !pending_approval {
            self.start_specific(id, false);
        }
        Ok(id)
    }

    /// The limit of the app is given to the engine: every download shares
    /// it.
    fn apply_speed_limits(&mut self) {
        engine::set_global_limit(self.prefs.speed_limit_total_kbps);
        // The limit of the app can follow the clock: slow in the day, fast
        // at night (the way FlowGet does it).
        let schedule_limit = self.schedule_limit_kbps();
        // The limit of every download is changed while they run: the speed
        // follows at once.
        for row in &self.rows {
            let limit = if row.d.speed_limit_kbps > 0 {
                row.d.speed_limit_kbps
            } else {
                schedule_limit
            };
            if let Some(rt) = &row.rt {
                rt.set_limit_kbps(limit);
            }
        }
    }

    /// The limit of the app at this moment, in KB/s.
    ///
    /// When the schedule is on, it is the schedule that gives the limit; when
    /// it is off, it is the limit of the settings.
    fn schedule_limit_kbps(&self) -> u32 {
        if !self.prefs.speed_schedule.enabled {
            return self.prefs.speed_limit_kbps;
        }
        let now = chrono::Local::now();
        let minutes = now.hour() * 60 + now.minute();
        self.prefs.speed_schedule.limit_at(minutes)
    }

    /// True when the schedule of the speed is on and the clock is inside its
    /// window.
    fn schedule_is_busy(&self) -> bool {
        if !self.prefs.speed_schedule.enabled {
            return false;
        }
        let now = chrono::Local::now();
        let minutes = now.hour() * 60 + now.minute();
        self.prefs.speed_schedule.is_busy_at(minutes)
    }

    /// Reaps worker threads that already finished; never blocks the UI thread.
    fn reap_threads(&mut self) {
        const MAX_REAP: usize = 32;
        // Join only what is already done; never wait on a running worker.
        let mut index = 0;
        while index < self.reap.len() {
            if self.reap[index].is_finished() {
                let handle = self.reap.swap_remove(index);
                let _ = handle.join();
            } else {
                index += 1;
            }
        }
        // Cap the list so it can never grow unbounded: drop the oldest.
        while self.reap.len() > MAX_REAP {
            eprintln!("reap list over {MAX_REAP}; dropping a worker handle without joining it");
            let dropped = self.reap.remove(0);
            drop(dropped);
        }
    }

    fn poll_tasks(&mut self) {
        let mut terminal = Vec::new();
        let mut finished: Option<String> = None;
        // The map of the pieces is read every now and then (reading the
        // size of the files is quick, but it is not free).
        let read_segments = self.last_segments.elapsed() >= Duration::from_millis(200);
        let mut just_finished: Vec<u64> = Vec::new();
        // The lines of the activity centre are collected here and added after
        // the loop, so the rows are not borrowed twice.
        let mut new_notices: Vec<(NoticeKind, String)> = Vec::new();
        // The size of every file that finished on this frame.
        let mut completed_sizes: Vec<u64> = Vec::new();
        for (index, row) in self.rows.iter_mut().enumerate() {
            let Some(rt) = row.rt.clone() else {
                continue;
            };
            let live = rt.snapshot();
            let was_complete = row.d.status == Status::Complete;
            let was_error = row.d.status == Status::Error;
            if read_segments {
                row.segments = rt.segment_states();
            }
            if live.downloaded > 0 {
                row.d.downloaded_bytes = live.downloaded;
            }
            if live.total > 0 {
                row.d.total_bytes = live.total;
            }
            row.d.speed = live.speed;
            match live.status {
                LiveStatus::Running => {
                    // A pause request or a "download later" is not overwritten
                    // by the still-running worker; keep it Paused.
                    if row.pause_requested || row.d.scheduled_at.is_some() {
                        row.d.status = Status::Paused;
                        row.d.speed = 0.0;
                    } else {
                        row.d.status = Status::Downloading;
                    }
                }
                LiveStatus::Paused => {
                    row.d.status = Status::Paused;
                    row.d.speed = 0.0;
                    row.pause_requested = false;
                    terminal.push(index);
                }
                LiveStatus::Complete => {
                    row.d.status = Status::Complete;
                    row.d.speed = 0.0;
                    row.d.error = None;
                    row.pause_requested = false;
                    if row.d.total_bytes > 0 {
                        row.d.downloaded_bytes = row.d.total_bytes;
                    } else {
                        row.d.total_bytes = row.d.downloaded_bytes;
                    }
                    // The checks and the date are done once, on the frame the
                    // download is seen complete: the branch runs every frame
                    // and a notice per frame would fill the activity centre.
                    if !was_complete {
                        // The fingerprint the engine took while it joined the
                        // pieces: kept on the download, so a file always
                        // carries its SHA-256 (aria2 needs `--checksum`).
                        if row.d.checksum.is_none() {
                            row.d.checksum = live.sha256.clone();
                        }
                        // `Digest: sha-256=…` of the server, or the hash the
                        // user asked for: compared with the one that was
                        // computed. A mismatch means the bytes came from
                        // another file (a mirror, a cache, a proxy) — the app
                        // says so instead of pretending it is fine.
                        if row.d.expected_checksum.is_none() {
                            row.d.expected_checksum = live.expected_sha256.clone();
                        }
                        // Owned copies: the message is written after the
                        // borrow of the two fields is done (`row.d.error` is
                        // written on the same row).
                        let expected = row
                            .d
                            .expected_checksum
                            .as_deref()
                            .map(|text| text.trim().to_ascii_lowercase())
                            .filter(|text| !text.is_empty());
                        let actual = live.sha256.clone();
                        if let (Some(expected), Some(actual)) = (expected, actual) {
                            if expected != actual {
                                row.d.error = Some(format!(
                                    "The checksum of the file does not match (expected {expected}, the file is {actual})."
                                ));
                                new_notices.push((
                                    NoticeKind::Error,
                                    format!("{}: checksum mismatch", row.d.filename),
                                ));
                            }
                        }
                        // `--remote-time`: the date of the site goes on the
                        // file, so the folder reads "the date of the server"
                        // and a backup tool can skip what it already has.
                        if row.d.remote_time {
                            if let Some(seconds) = live.remote_modified {
                                set_file_modified(&row.d.path(), seconds);
                            }
                        }
                    }
                    // The file is new: the fingerprint and the opening of the
                    // archive start now.
                    if !was_complete {
                        just_finished.push(row.d.id);
                        completed_sizes.push(row.d.total_bytes);
                        new_notices
                            .push((NoticeKind::Done, format!("{} finished", row.d.filename)));
                        // Count + tray once per download, independent of the
                        // notification preference.
                        self.finished_count += 1;
                        if let Some(tray) = &self.tray_icon {
                            tray.set_title(Some(self.finished_count.to_string()));
                            let _ = tray.set_tooltip(Some(format!(
                                "FlowGet - {} finished",
                                self.finished_count
                            )));
                        }
                    }
                    if !self.prefs.dont_show_complete {
                        self.complete_dialog = Some(row.d.id);
                    }
                    // The sound and the note of the tray: the user knows the
                    // file is there, even when the window is closed. The
                    // chime is the one chosen in Preferences (Prism's eleven).
                    if self.prefs.sound_on_complete && !was_complete {
                        crate::sound::complete(self.prefs.complete_sound);
                    }
                    // The notification note stays inside its own preference.
                    if self.prefs.notify_on_complete {
                        finished = Some(row.d.filename.clone());
                    }
                    // The toast of Windows: the user sees the name of the
                    // file even when the window is hidden.
                    if self.prefs.windows_toast && !was_complete {
                        let path = row.d.path();
                        let name = row.d.filename.clone();
                        crate::toast::show(
                            crate::toast::APP_TITLE,
                            &format!("Downloaded: {name}"),
                            Some(&path),
                        );
                    }
                    terminal.push(index);
                }
                LiveStatus::Error => {
                    row.d.status = Status::Error;
                    row.d.speed = 0.0;
                    row.d.error = live.error.clone();
                    row.pause_requested = false;
                    // One line per failure, not one per poll.
                    if !was_error {
                        let reason = live
                            .error
                            .clone()
                            .unwrap_or_else(|| "the download failed".to_string());
                        new_notices
                            .push((NoticeKind::Error, format!("{}: {reason}", row.d.filename)));
                    }
                    // The download is tried again a little later, when the
                    // user asked for it. Only the last failure reaches the
                    // notification of Windows.
                    let will_retry =
                        self.prefs.auto_retry && row.d.retries < self.prefs.auto_retry_times;
                    if will_retry {
                        row.d.retries += 1;
                        let wait = 30u64 * 2u64.pow(row.d.retries.min(5) - 1);
                        row.d.retry_at = Some(now_seconds() + wait as i64);
                        new_notices.push((
                            NoticeKind::Warn,
                            format!("{} retries in {wait}s", row.d.filename),
                        ));
                    } else {
                        // The last failure: this one has a sound, and the
                        // toast of Windows when it is asked for.
                        if self.prefs.sound_on_failed {
                            crate::sound::failed();
                        }
                        if self.prefs.windows_toast {
                            let name = row.d.filename.clone();
                            crate::toast::show(
                                crate::toast::APP_TITLE,
                                &format!("Download failed: {name}"),
                                None,
                            );
                        }
                    }
                    terminal.push(index);
                }
                LiveStatus::Cancelled => {
                    row.d.status = Status::Paused;
                    row.d.speed = 0.0;
                    row.pause_requested = false;
                    terminal.push(index);
                }
            }
        }
        for index in terminal {
            if let Some(row) = self.rows.get_mut(index) {
                row.rt = None;
                // Never join a worker on the UI thread; reap it off-thread later.
                if let Some(handle) = row.handle.take() {
                    self.reap.push(handle);
                }
            }
        }
        for (kind, text) in new_notices {
            self.notice(kind, text);
        }
        for size in completed_sizes {
            self.stats.record(size);
            self.dirty = true;
        }
        // A restart that was waiting for the previous worker to stop runs now.
        if let Some(id) = self.pending_start.take() {
            let ready = self
                .index_of(id)
                .map(|i| self.rows[i].rt.is_none() && self.rows[i].d.status != Status::Downloading)
                .unwrap_or(false);
            if ready {
                self.start_specific(id, false);
            } else {
                // The worker has not stopped yet; try again next frame.
                self.pending_start = Some(id);
            }
        }
        // A finished file pops a toast in the corner: the name, the size and
        // the two buttons that are actually used ("Open", "Open folder").
        // Prism keeps the same stack (`ToastHost.tsx`). The Windows toast
        // stays for a hidden window; this one is for the window in front.
        if !self.prefs.dont_show_complete {
            let finished: Vec<Toast> = just_finished
                .iter()
                .filter_map(|id| self.index_of(*id))
                .map(|index| Toast::finished(&self.rows[index].d))
                .collect();
            for toast in finished {
                self.toast(toast);
            }
        }
        if read_segments {
            self.last_segments = Instant::now();
        }
        // The jobs of the background (the fingerprint, the archive) start
        // when a file is finished. A file that arrived already finished
        // (imported, a capture of a file the browser had) never goes through
        // the loop above with `rt`, so it gets its jobs here too.
        // A cleared history leaves ids behind: they are dropped after the
        // sweep (below), so the set never grows with the sessions.
        let mut with_jobs = just_finished.clone();
        for row in &self.rows {
            if row.d.status == Status::Complete && row.rt.is_none() {
                if self.post_jobs_started.contains(&row.d.id) {
                    continue;
                }
                let checksum_missing = row.d.checksum.is_none()
                    && (self.prefs.verify_checksum || row.d.expected_checksum.is_some());
                let archive_waiting = self.prefs.auto_extract
                    && row.d.extracted_to.is_none()
                    && is_archive(&row.d.path());
                if (checksum_missing || archive_waiting) && !with_jobs.contains(&row.d.id) {
                    with_jobs.push(row.d.id);
                }
            }
        }
        for id in with_jobs {
            self.post_jobs_started.insert(id);
            self.start_post_jobs(id);
        }
        self.start_dash_merges();
        if self.post_jobs_started.len() > self.rows.len() {
            let ids: std::collections::HashSet<u64> = self.rows.iter().map(|r| r.d.id).collect();
            self.post_jobs_started.retain(|id| ids.contains(id));
        }
        // The note of the tray is written when the loop of the downloads is
        // finished, so the list is not borrowed twice.
        if let Some(name) = finished {
            self.set_note(format!("{name} is finished."));
        }
    }

    /// Joins the two halves of a DASH pair when both are finished.
    ///
    /// The pair lives on the two downloads (`Download::dash_pair`), so the
    /// merge survives a restart, a pause and a queue. The work is the one the
    /// transfer window already does with ffmpeg (`media_merge::DashPair`), in
    /// a thread of its own: an hour of video takes a moment to join, and the
    /// window keeps answering. A pair whose rows are not both `Complete` yet,
    /// or whose ffmpeg is not there, waits for the next frame — nothing is
    /// lost and nothing spins.
    fn start_dash_merges(&mut self) {
        // The switch is in Preferences ("Join the tracks of a stream
        // automatically"); with it off the pair of rows stays as it is, and
        // "Join into MP4" is still there for a single pair, by hand.
        if !self.prefs.merge_dash {
            return;
        }
        let halves: Vec<(u64, crate::model::DashHalf)> = self
            .rows
            .iter()
            .filter(|r| r.d.status == Status::Complete)
            .filter_map(|r| r.d.dash_pair.clone().map(|half| (r.d.id, half)))
            .collect();
        if halves.is_empty() {
            return;
        }
        let ffmpeg = self.prefs.ffmpeg_path.clone();
        // ffmpeg can be installed from Preferences; the pair waits for it.
        if !media_merge::ffmpeg_available(&ffmpeg) {
            return;
        }
        for (id, half) in halves {
            // The other track: the same output name, the other track, and
            // finished. Its own half says which is which, so the two rows are
            // never taken for each other.
            let other = self
                .rows
                .iter()
                .find(|r| {
                    r.d.id != id
                        && r.d.status == Status::Complete
                        && r.d.dash_pair.as_ref().map(|h| h.output.as_str())
                            == Some(half.output.as_str())
                        && r.d.dash_pair.as_ref().map(|h| h.track.as_str())
                            != Some(half.track.as_str())
                })
                .map(|r| r.d.path());
            let Some(other) = other else {
                // Is the other half still in the list, but not finished? Then
                // the pair simply waits. If it is gone (removed, or it failed
                // for good), the pair is over and the row says why once.
                let waiting = self.rows.iter().any(|r| {
                    r.d.id != id
                        && r.d.dash_pair.as_ref().map(|h| h.output.as_str())
                            == Some(half.output.as_str())
                });
                if !waiting {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.d.id == id) {
                        row.d.dash_pair = None;
                    }
                    self.set_note(format!(
                        "{} is a single track: its other half is not in the list.",
                        half.output
                    ));
                }
                return;
            };

            // The video row owns the merge (one job per pair, whoever asks).
            if half.track != "video" {
                continue;
            }
            let folder = self.prefs.default_folder.clone();
            let video = self
                .rows
                .iter()
                .find(|r| r.d.id == id)
                .map(|r| r.d.path())
                .unwrap_or_default();
            let job =
                media_merge::DashPair::new(video, other, Path::new(&folder).join(&half.output));
            let tx = self.jobs_tx.clone();
            let ffmpeg = ffmpeg.clone();
            // The flag is cleared before the thread starts, so the next frame
            // does not start a second ffmpeg on the same pair.
            for row in self.rows.iter_mut() {
                if row.d.dash_pair.as_ref().map(|h| h.output.as_str()) == Some(half.output.as_str())
                {
                    row.d.dash_pair = None;
                }
            }
            std::thread::spawn(move || match job.merge(&ffmpeg) {
                Ok(path) => {
                    let _ = tx.send(Job::Merged {
                        id,
                        path: path.to_string_lossy().to_string(),
                    });
                }
                Err(message) => {
                    let _ = tx.send(Job::MergeFailed { id, message });
                }
            });
            return;
        }
    }

    /// The work that is done when a file is finished: the fingerprint
    /// (SHA-256) and the opening of the archive.
    ///
    /// The work runs in a thread of its own, so the window keeps answering
    /// the browser while a big file is read.
    fn start_post_jobs(&mut self, id: u64) {
        let Some(row) = self.rows.iter().find(|r| r.d.id == id) else {
            return;
        };
        let path = row.d.path();
        if !path.is_file() {
            return;
        }
        // The engine hashes the file while it writes it, so a file that came
        // from the engine already carries its SHA-256: reading it again here
        // would be the second pass that aria2 and Prism pay for. Only a file
        // with no fingerprint yet (an old state, a download made by hand) is
        // read again.
        // A file the server (or the user) gave a checksum for is always
        // hashed: the comparison is the whole point of the answer.
        let want_checksum = row.d.checksum.is_none()
            && (self.prefs.verify_checksum || row.d.expected_checksum.is_some());
        let want_extract = self.prefs.auto_extract && is_archive(&path);
        let delete_archive = self.prefs.delete_archive_after_extract;

        if want_checksum {
            let job_path = path.clone();
            let tx = self.jobs_tx.clone();
            std::thread::spawn(move || {
                if let Some(hash) = engine::sha256_file(&job_path) {
                    let _ = tx.send(Job::Checksum { id, hash });
                }
            });
        }
        if want_extract {
            // The archive is opened in a folder of its own, next to it.
            let folder = extract_folder(&path);
            let job_path = path.clone();
            let tx = self.jobs_tx.clone();
            std::thread::spawn(move || match engine::extract_archive(&job_path, &folder) {
                Ok(()) => {
                    let _ = tx.send(Job::Extracted {
                        id,
                        folder: folder.to_string_lossy().to_string(),
                    });
                    if delete_archive {
                        let _ = std::fs::remove_file(&job_path);
                    }
                }
                Err(message) => {
                    let _ = tx.send(Job::ExtractFailed { message });
                }
            });
        }
    }

    /// The results of the background jobs (the fingerprint, the archives).
    fn poll_jobs(&mut self) {
        let mut note: Option<String> = None;
        while let Ok(job) = self.jobs_rx.try_recv() {
            match job {
                Job::Checksum { id, hash } => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.d.id == id) {
                        row.d.checksum = Some(hash.clone());
                        // The same answer as the one the engine gives when it
                        // hashes while it joins: the `Digest` of the server, or
                        // the hash the user typed, is compared here too.
                        let expected = row
                            .d
                            .expected_checksum
                            .as_deref()
                            .map(|text| text.trim().to_ascii_lowercase())
                            .filter(|text| !text.is_empty());
                        if let Some(expected) = expected {
                            if expected != hash {
                                row.d.error = Some(format!(
                                    "The checksum of the file does not match (expected {expected}, the file is {hash})."
                                ));
                                note = Some(format!("{}: checksum mismatch", row.d.filename));
                            }
                        }
                        self.dirty = true;
                    }
                }
                Job::Extracted { id, folder } => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.d.id == id) {
                        row.d.extracted_to = Some(folder.clone());
                        self.dirty = true;
                    }
                    note = Some(format!("The archive is open in {folder}."));
                }
                Job::ExtractFailed { message, .. } => {
                    note = Some(message);
                }
                Job::Merged { id, path } => {
                    // The joined file is a row of its own, finished from the
                    // first frame — no worker, no probe. The two tracks stay:
                    // a second run needs them to join again, and they are what
                    // the item is made of.
                    let file = PathBuf::from(&path);
                    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
                    let mut done = None;
                    if let Some(track) = self.rows.iter().find(|r| r.d.id == id) {
                        let mut download = track.d.clone();
                        download.id = self.next_id;
                        download.url = format!("file://{}", path.replace('\\', "/"));
                        download.filename = file
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.clone());
                        download.description =
                            "The video and the audio of a stream, joined".to_string();
                        download.status = Status::Complete;
                        download.total_bytes = size;
                        download.downloaded_bytes = size;
                        download.speed = 0.0;
                        download.error = None;
                        done = Some(download);
                    }
                    if let Some(download) = done {
                        self.next_id = self.next_id.saturating_add(1);
                        self.rows.push(Row {
                            d: download.clone(),
                            rt: None,
                            handle: None,
                            segments: Vec::new(),
                            pause_requested: false,
                        });
                        note = Some(format!("{} is joined.", download.filename));
                    }
                }
                Job::MergeFailed { id, message } => {
                    let name = self
                        .rows
                        .iter()
                        .find(|r| r.d.id == id)
                        .map(|r| r.d.filename.clone())
                        .unwrap_or_default();
                    note = Some(format!(
                        "The two tracks of {name} were not joined: {message}"
                    ));
                }
            }
        }
        if let Some(text) = note {
            self.set_note(text);
        }
    }

    /// The keys of the window. They are the same as the ones of FlowGet.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.prefs.shortcuts {
            return;
        }
        // A text field being typed in takes the keys for itself.
        if ctx.wants_keyboard_input() {
            return;
        }
        // A window that is open takes the keys for itself.
        if self.show_add
            || self.show_options
            || self.show_browser
            || self.show_scheduler
            || self.show_grabber
            || self.show_media_sniffer
            || self.show_about
            || self.show_whats_new
            || self.file_info.is_some()
            || self.duplicate_dialog.is_some()
            || self.confirm_remove.is_some()
            || !self.confirm_remove_many.is_empty()
        {
            return;
        }
        let mut action: Option<Action> = None;
        ctx.input_mut(|input| {
            if input.consume_key(egui::Modifiers::CTRL, egui::Key::N) {
                action = Some(Action::AddUrl);
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::F)
                || input.consume_key(egui::Modifiers::CTRL, egui::Key::K)
            {
                self.focus_search = true;
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::T) {
                action = Some(Action::StartAll);
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::P) {
                action = Some(Action::PauseAll);
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::D) {
                self.duplicate_selected();
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::O) {
                action = Some(Action::Options);
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::B) {
                action = Some(Action::Browser);
            } else if input.key_pressed(egui::Key::Space) {
                if let Some(d) = self.selected_download() {
                    self.toggle_row(d.id);
                }
            } else if input.key_pressed(egui::Key::ArrowDown) {
                self.select_neighbour(1);
            } else if input.key_pressed(egui::Key::ArrowUp) {
                self.select_neighbour(-1);
            } else if input.key_pressed(egui::Key::Enter) {
                if let Some(d) = self.selected_download() {
                    self.open_file_info(d.id);
                }
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::A) {
                self.select_all_visible = true;
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::C) {
                self.copy_selected = true;
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::Equals)
                || input.consume_key(egui::Modifiers::CTRL, egui::Key::Plus)
            {
                self.zoom_step += 1;
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::Minus) {
                self.zoom_step -= 1;
            } else if input.consume_key(egui::Modifiers::CTRL, egui::Key::Num0) {
                self.zoom_step = 0;
            } else if input.key_pressed(egui::Key::Escape) {
                self.selection.clear();
            } else if input.key_pressed(egui::Key::Delete) {
                action = Some(Action::RemoveSelected);
            }
        });
        if let Some(action) = action {
            self.apply_action(ctx, action);
        }
    }

    /// Makes a copy of the selected download, so it is fetched again.
    fn duplicate_selected(&mut self) {
        let Some(d) = self.selected_download() else {
            return;
        };
        let mut copy = d.clone();
        copy.id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        copy.status = Status::Paused;
        copy.downloaded_bytes = 0;
        copy.speed = 0.0;
        copy.error = None;
        copy.source_id = None;
        copy.retries = 0;
        copy.retry_at = None;
        copy.scheduled_at = None;
        copy.added_at = now_seconds();
        // The copy must not collide with the original file: give it a unique name.
        let taken: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.d.folder.eq_ignore_ascii_case(&copy.folder))
            .map(|r| r.d.filename.clone())
            .collect();
        copy.filename = unique_filename(&copy.folder, &copy.filename, &taken);
        self.rows.insert(
            0,
            Row {
                d: copy,
                rt: None,
                handle: None,
                segments: Vec::new(),
                pause_requested: false,
            },
        );
        self.dirty = true;
        self.set_note("The download was copied.");
    }

    fn poll_grabber(&mut self) {
        let Some(rx) = &self.grabber.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.grabber.scanning = false;
                self.grabber.rx = None;
                // The dialog is back to the page scanner (the next scan is a
                // normal one unless the tool button is pressed again).
                self.grabber.ytdlp = false;
                match result {
                    Ok(links) => {
                        if links.is_empty() {
                            self.grabber.error =
                                Some("No downloadable files were found on that page.".to_string());
                        } else {
                            self.grabber.error = None;
                            self.grabber.items = links;
                        }
                    }
                    Err(message) => self.grabber.error = Some(message),
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.grabber.scanning = false;
                self.grabber.rx = None;
                self.grabber.error = Some("The page scan stopped unexpectedly.".to_string());
            }
        }
    }

    fn poll_sniffer(&mut self) {
        let Some(rx) = &self.sniffer.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.sniffer.scanning = false;
                self.sniffer.rx = None;
                match result {
                    Ok(streams) => {
                        if streams.is_empty() {
                            self.sniffer.error =
                                Some("No media streams were found on that page.".to_string());
                        } else {
                            self.sniffer.error = None;
                            self.sniffer.streams = streams;
                        }
                    }
                    Err(message) => self.sniffer.error = Some(message),
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.sniffer.scanning = false;
                self.sniffer.rx = None;
                self.sniffer.error = Some("The media scan stopped unexpectedly.".to_string());
            }
        }
    }

    /// Reads the answer of the update thread and tells the user.
    fn poll_update(&mut self) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.update_rx = None;
                match result {
                    Ok(release) => {
                        let current = env!("CARGO_PKG_VERSION");
                        if crate::update::is_newer(current, &release.version) {
                            self.update_note =
                                format!("A new version is available: {}", release.version);
                            self.update_url = release.url.clone();
                            self.prefs.updates.found_version = release.version.clone();
                            self.prefs.updates.found_url = release.url;
                            self.set_note(format!(
                                "FlowGet {} is available to download.",
                                release.version
                            ));
                            self.dirty = true;
                        } else {
                            self.prefs.updates.note = "FlowGet is up to date.".to_string();
                        }
                    }
                    Err(message) => {
                        self.prefs.updates.note = format!("Update check: {message}");
                    }
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.update_rx = None;
            }
        }
    }

    fn autosave(&mut self) {
        if self.demo {
            return;
        }
        // Downloads the browser left behind while the app was closed.
        if self.last_inbox_check.elapsed() >= Duration::from_millis(500) {
            self.last_inbox_check = Instant::now();
            self.drain_inbox();
        }
        // The leftovers of a host that died are cleaned up now and then.
        if self.last_cleanup.elapsed() >= Duration::from_secs(600) {
            self.last_cleanup = Instant::now();
            crate::inbox::clean_stale(Duration::from_secs(7 * 24 * 3600));
            // The small pictures of the files that are gone are let go too.
            self.thumbs.forget_missing();
        }
        if self.last_save.elapsed() >= Duration::from_secs(2) {
            // Only rewrite when something changed; a failed save stays dirty.
            if self.dirty {
                self.persist();
            }
            self.last_save = Instant::now();
        }
    }

    /// Writes the state; returns true on success. A failure keeps dirty=true.
    fn persist(&mut self) -> bool {
        if self.demo {
            return true;
        }
        let state = PersistedState {
            downloads: self.rows.iter().map(|r| r.d.clone()).collect(),
            prefs: self.prefs.clone(),
            next_id: self.next_id,
            stats: self.stats.clone(),
        };
        match save_state(&state) {
            Ok(()) => {
                self.dirty = false;
                true
            }
            Err(err) => {
                // Nothing is silently lost; keep dirty so it retries.
                self.set_note(format!("The list could not be saved: {err}"));
                self.dirty = true;
                false
            }
        }
    }

    /// Takes over the downloads that the browser left in the inbox (the app
    /// was closed when the link was captured).
    fn drain_inbox(&mut self) {
        let entries = crate::inbox::pending_entries();
        if entries.is_empty() {
            return;
        }
        let mut added = 0usize;
        let mut handled: Vec<String> = Vec::new();
        for (id, value) in entries {
            let url = value
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if url.is_empty() {
                crate::inbox::remove_entry(&id);
                continue;
            }
            // Already added (the app was closed right after adding it).
            if self
                .rows
                .iter()
                .any(|r| r.d.source_id.as_deref() == Some(id.as_str()))
            {
                crate::inbox::remove_entry(&id);
                continue;
            }
            let filename = value
                .get("filename")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let referrer = value
                .get("referrer")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            // The rest of the capture travels with the entry: the cookies, the
            // browser and the size are applied exactly like a capture that
            // arrived while the app was running.
            let cookies = value
                .get("cookies")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|cookies| !cookies.is_empty())
                .map(str::to_string);
            let user_agent = value
                .get("user_agent")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|agent| !agent.is_empty())
                .map(str::to_string);
            let total_bytes = value
                .get("content_length")
                .and_then(|v| v.as_u64())
                .filter(|size| *size > 0);
            let category = Category::from_filename(&filename);
            let folder = self.prefs.default_folder.clone();
            let start_now = self.prefs.auto_start;
            let overrides = AddOverrides {
                // The referrer is a header, never the note of the user.
                referrer: Some(referrer),
                cookies,
                user_agent,
                total_bytes,
                ..Default::default()
            };
            match self.insert_download(
                NewDownload {
                    url,
                    folder,
                    filename,
                    description: String::new(),
                    category,
                    start_now,
                    pending_approval: false,
                    quiet: true,
                },
                overrides,
            ) {
                Ok(download_id) => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.d.id == download_id) {
                        row.d.source_id = Some(id.clone());
                    }
                    added += 1;
                    handled.push(id);
                }
                Err(message) => {
                    if capture_refused_for_good(&message) {
                        // It can never be added: the inbox is not a place where
                        // a bad link is retried for a week.
                        crate::inbox::remove_entry(&id);
                    }
                    // A transient failure (a full disk, a folder that is being
                    // created) keeps its entry for the next round.
                    self.set_note(message);
                }
            }
        }
        if added > 0 {
            // The new rows are written to the state file before the inbox
            // entries are removed, so a crash cannot lose a capture.
            self.persist();
            for id in handled {
                crate::inbox::remove_entry(&id);
            }
            self.set_note(format!("Received {added} download(s) from the browser."));
        }
    }

    /// Handles the commands the browser extension sends over the local IPC
    /// channel, and answers them so the extension gets a real reply.
    fn handle_ipc(&mut self, ctx: &egui::Context) {
        loop {
            let request = match self.ipc_rx.try_recv() {
                Ok(request) => request,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            };
            // The browser is talking to the app.
            self.last_browser_contact = Some(Instant::now());
            let action = request.action().to_string();
            let started = Instant::now();
            let response = self.handle_command(&action, &request, ctx);
            // Stable, greppable diagnostic; does not change the JSON answer.
            let status = response
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            eprintln!(
                "flowget ipc: action={action} in={}ms status={status}",
                started.elapsed().as_millis()
            );
            if request.reply.send(response).is_err() {
                eprintln!("flowget ipc: {action} answered after the caller gave up");
            }
        }
    }

    /// The requests of the local API.
    ///
    /// The API is a door to the same commands as the browser: a script that
    /// adds a download and the extension end up in the same list.
    fn handle_api(&mut self, ctx: &egui::Context) {
        loop {
            let request = match self.api_rx.try_recv() {
                Ok(request) => request,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            };
            let path = request.path.trim().to_string();
            let method = request.method.to_uppercase();
            // The path may carry the name of the command ("/add") or the name
            // of the command in a field ("action=add").
            let action = path
                .trim_start_matches('/')
                .split(['?', '/'])
                .next()
                .unwrap_or("")
                .to_string();
            let action = if action.is_empty() {
                request
                    .field("action")
                    .unwrap_or_else(String::new)
                    .trim()
                    .to_string()
            } else {
                action
            };
            // The commands that change something need a POST.
            let changes = matches!(
                action.as_str(),
                "add" | "download" | "pause" | "resume" | "remove" | "open"
            );
            if changes && method != "POST" && method != "PUT" {
                let _ = request.reply.send(serde_json::json!({
                    "ok": false,
                    "error": "this command needs a POST"
                }));
                continue;
            }

            let answer = match action.as_str() {
                "" | "help" | "api" => crate::api::help(),
                "status" => {
                    let active = self
                        .rows
                        .iter()
                        .filter(|r| r.d.status == Status::Downloading)
                        .count();
                    let queued = self
                        .rows
                        .iter()
                        .filter(|r| r.d.status == Status::Queued)
                        .count();
                    serde_json::json!({
                        "ok": true,
                        "action": "status",
                        "version": env!("CARGO_PKG_VERSION"),
                        "downloads_total": self.rows.len(),
                        "downloads_active": active,
                        "downloads_queued": queued,
                        "speed": self.total_speed(),
                    })
                }
                "list" => {
                    let downloads: Vec<serde_json::Value> = self
                        .rows
                        .iter()
                        .map(|row| {
                            serde_json::json!({
                                "id": row.d.id,
                                "filename": row.d.filename,
                                "folder": row.d.folder,
                                "url": row.d.url,
                                "status": row.d.status.label(),
                                "size": row.d.total_bytes,
                                "downloaded": row.d.downloaded_bytes,
                                "speed": row.d.speed,
                                "category": row.d.category.label(),
                                "mirrors": row.d.mirrors,
                                "error": row.d.error,
                                // The capture the extension sent: it uses this
                                // to find the row of the download its browser
                                // copy was held for.
                                "source_id": row.d.source_id,
                                "pending": row.d.status == Status::PendingApproval,
                            })
                        })
                        .collect();
                    serde_json::json!({
                        "ok": true,
                        "action": "list",
                        "downloads": downloads,
                    })
                }
                "add" | "download" => {
                    let url = request.field("url").unwrap_or_default();
                    let filename = request.field("name").unwrap_or_default();
                    let folder = request.field("folder").unwrap_or_default();
                    let mirrors = request
                        .body_field("mirrors")
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default();
                    // The checksum and the date of the site travel with the
                    // request when a script gives them: `curl -d
                    // "url=…&checksum=…&remote_time=true"`.
                    let checksum = request.field("checksum").unwrap_or_default();
                    let remote_time = request
                        .body_field("remote_time")
                        .map(|value| match value {
                            serde_json::Value::Bool(flag) => flag,
                            serde_json::Value::String(text) => {
                                matches!(text.as_str(), "true" | "1" | "yes")
                            }
                            serde_json::Value::Number(number) => {
                                number.as_i64().map(|n| n != 0).unwrap_or(false)
                            }
                            _ => false,
                        })
                        .unwrap_or(false);
                    let mut payload = serde_json::json!({
                        "action": "download",
                        "url": url,
                        "filename": filename,
                        "folder": folder,
                        "mirrors": mirrors,
                        "checksum": checksum,
                        "remote_time": remote_time,
                        // The API is a script: the file starts right away.
                        "ask": false,
                    });
                    if payload["url"].as_str().unwrap_or("").trim().is_empty() {
                        serde_json::json!({ "ok": false, "error": "the url is missing" })
                    } else {
                        // The command line asks for the file info window; the
                        // API does not.
                        if let Some(ask) = request.body_field("ask").and_then(|v| v.as_bool()) {
                            payload["ask"] = serde_json::Value::Bool(ask);
                        }
                        let (reply_tx, _reply_rx) = std::sync::mpsc::channel();
                        let ipc_request = crate::ipc::IpcRequest {
                            payload,
                            reply: reply_tx,
                        };
                        let answer = self.ipc_download(&ipc_request);
                        if answer.get("status").and_then(|v| v.as_str()) == Some("ok") {
                            serde_json::json!({ "ok": true, "action": "add", "id": answer.get("id"), "filename": answer.get("filename") })
                        } else {
                            serde_json::json!({ "ok": false, "error": answer.get("message").and_then(|v| v.as_str()).unwrap_or("the download was not added") })
                        }
                    }
                }
                "pause" | "resume" | "remove" | "open" => {
                    let id = request
                        .body_field("id")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let mut payload = serde_json::json!({ "action": action, "id": id });
                    if action == "open" {
                        payload["action"] = serde_json::Value::String("open".to_string());
                    }
                    let (reply_tx, _reply_rx) = std::sync::mpsc::channel();
                    let ipc_request = crate::ipc::IpcRequest {
                        payload,
                        reply: reply_tx,
                    };
                    let answer = self.handle_command(&action, &ipc_request, ctx);
                    if answer.get("status").and_then(|v| v.as_str()) == Some("ok") {
                        serde_json::json!({ "ok": true, "action": action, "id": id })
                    } else {
                        serde_json::json!({
                            "ok": false,
                            "error": answer.get("message").and_then(|v| v.as_str()).unwrap_or("the command did not work")
                        })
                    }
                }
                _ => serde_json::json!({
                    "ok": false,
                    "error": format!("unknown command: {action}"),
                }),
            };
            // Stable, greppable diagnostic; does not change the JSON answer.
            let status = answer
                .get("ok")
                .and_then(|v| v.as_bool())
                .map(|b| {
                    if b {
                        "ok".to_string()
                    } else {
                        "error".to_string()
                    }
                })
                .unwrap_or_else(|| {
                    answer
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string()
                });
            eprintln!("flowget api: action={action} status={status}");
            if request.reply.send(answer).is_err() {
                eprintln!("flowget api: {action} answered after the caller gave up");
            }
        }
    }

    /// The commands of the browser, of the command line and of the API.
    ///
    /// They all come through the same door, so a download that is added by
    /// the extension and one that is added by `flowget add` end up in the
    /// same list, with the same rules.
    fn handle_command(
        &mut self,
        action: &str,
        request: &crate::ipc::IpcRequest,
        ctx: &egui::Context,
    ) -> serde_json::Value {
        {
            match action {
                "download" => self.ipc_download(request),
                "show" => {
                    self.bring_to_front(ctx);
                    serde_json::json!({ "status": "ok", "action": "show", "running": true })
                }
                "sniff_media" => {
                    let url = request.str_field("url").unwrap_or("").trim().to_string();
                    if url.is_empty() {
                        serde_json::json!({ "status": "error", "message": "missing url" })
                    } else {
                        self.sniffer.url = url;
                        self.sniffer.error = None;
                        self.show_media_sniffer = true;
                        self.bring_to_front(ctx);
                        serde_json::json!({ "status": "ok", "action": "sniff_media", "running": true })
                    }
                }
                "grab_page" => {
                    // The extension asks the app to scan the page the user is
                    // on: one tool, the page grabber of the app, driven from
                    // the browser. The url is filled in and the scan starts.
                    let url = request.str_field("url").unwrap_or("").trim().to_string();
                    if !is_web_url(&url) {
                        serde_json::json!({ "status": "error", "message": "missing web address" })
                    } else {
                        self.grabber.url = url.clone();
                        self.grabber.items.clear();
                        self.grabber.error = None;
                        self.grabber.scanning = true;
                        let (tx, rx) = mpsc::channel();
                        self.grabber.rx = Some(rx);
                        let filter = self.grabber.filter();
                        std::thread::spawn(move || {
                            let _ = tx.send(engine::scan_links(&url, filter));
                        });
                        self.show_grabber = true;
                        self.bring_to_front(ctx);
                        serde_json::json!({ "status": "ok", "action": "grab_page", "running": true })
                    }
                }
                "open_browser_settings" => {
                    // The "Settings" button of the extension opens the one
                    // place where the settings live: the app's Browser page.
                    self.show_browser = true;
                    self.bring_to_front(ctx);
                    serde_json::json!({ "status": "ok", "action": "open_browser_settings", "running": true })
                }
                "get_categories" => {
                    // The categories of the app, so the extension can file a
                    // link in the same place the app would.
                    let mut names: Vec<String> = Category::ALL
                        .iter()
                        .map(|c| c.label().to_string())
                        .collect();
                    for category in &self.prefs.custom_categories {
                        let name = category.name.trim();
                        if !name.is_empty() && !names.iter().any(|n| n == name) {
                            names.push(name.to_string());
                        }
                    }
                    serde_json::json!({
                        "status": "ok",
                        "action": "get_categories",
                        "categories": names,
                        "running": true
                    })
                }
                "media_found" => {
                    // The browser found a media stream in a page (the answers
                    // of the browser and the media elements of the page).
                    let url = request.str_field("url").unwrap_or("").trim().to_string();
                    if url.is_empty() {
                        serde_json::json!({ "status": "error", "message": "missing url" })
                    } else {
                        let kind = request
                            .str_field("kind")
                            .or_else(|| request.str_field("content_type"))
                            .unwrap_or("")
                            .to_string();
                        let referrer = request.str_field("referrer").unwrap_or("").to_string();
                        let known = self.found_streams.iter().any(|stream| stream.url == url);
                        if !known {
                            self.found_streams.push(FoundStream {
                                url: url.clone(),
                                kind: kind.clone(),
                                referrer: referrer.clone(),
                            });
                            // Only the last ones are kept: the list must not
                            // grow without end.
                            let overflow = self.found_streams.len().saturating_sub(200);
                            if overflow > 0 {
                                self.found_streams.drain(0..overflow);
                            }
                        }
                        serde_json::json!({
                            "status": "ok",
                            "action": "media_found",
                            "running": true,
                            "found": self.found_streams.len()
                        })
                    }
                }
                "ping" => serde_json::json!({
                    "status": "ok",
                    "action": "pong",
                    "version": env!("CARGO_PKG_VERSION"),
                    "running": true
                }),
                "get_settings" => serde_json::json!({
                    "status": "ok",
                    "action": "get_settings",
                    "settings": self.prefs.browser,
                    "host_name": crate::native_host::HOST_NAME,
                    "running": true
                }),
                "set_settings" => {
                    // The extension sends the settings the user changed.
                    let mut settings = self.prefs.browser.clone();
                    if let Some(value) = request.payload.get("settings").and_then(|v| v.as_object())
                    {
                        if let Some(v) = value.get("autoCapture").and_then(|v| v.as_bool()) {
                            settings.auto_capture = v;
                        }
                        if let Some(v) = value.get("notifications").and_then(|v| v.as_bool()) {
                            settings.notifications = v;
                        }
                        if let Some(v) = value.get("media").and_then(|v| v.as_bool()) {
                            settings.media = v;
                        }
                        if let Some(v) = value.get("fileTypes").and_then(|v| v.as_str()) {
                            settings.file_types = v.to_string();
                        }
                        if let Some(v) = value.get("excludedSites").and_then(|v| v.as_str()) {
                            settings.excluded_sites = v.to_string();
                        }
                        if let Some(v) = value.get("menuDownload").and_then(|v| v.as_bool()) {
                            settings.menu_download = v;
                        }
                        if let Some(v) = value.get("menuSniff").and_then(|v| v.as_bool()) {
                            settings.menu_sniff = v;
                        }
                        if let Some(v) = value.get("menuOpen").and_then(|v| v.as_bool()) {
                            settings.menu_open = v;
                        }
                        if let Some(v) = value.get("videoButton").and_then(|v| v.as_bool()) {
                            settings.video_button = v;
                        }
                        if let Some(v) = value.get("askBeforeDownload").and_then(|v| v.as_bool()) {
                            settings.ask_before_download = v;
                        }
                        if let Some(v) = value.get("altClick").and_then(|v| v.as_bool()) {
                            settings.alt_click = v;
                        }
                        if let Some(v) = value.get("panel").and_then(|v| v.as_bool()) {
                            settings.panel = v;
                        }
                        if let Some(v) = value.get("notifyComplete").and_then(|v| v.as_bool()) {
                            settings.notify_complete = v;
                        }
                        if let Some(v) = value.get("panelMaxLinks").and_then(|v| v.as_u64()) {
                            settings.panel_max_links = v.min(u32::MAX as u64) as u32;
                        }
                        if let Some(v) = value.get("minImageKb").and_then(|v| v.as_u64()) {
                            settings.min_image_kb = v.min(u32::MAX as u64) as u32;
                        }
                        if let Some(v) = value.get("imageExts").and_then(|v| v.as_str()) {
                            settings.image_exts = v.to_string();
                        }
                        if let Some(v) = value.get("captureDelayMs").and_then(|v| v.as_u64()) {
                            settings.capture_delay_ms = v.min(u32::MAX as u64) as u32;
                        }
                        if let Some(v) = value.get("sendReferrer").and_then(|v| v.as_bool()) {
                            settings.send_referrer = v;
                        }
                        if let Some(v) = value.get("captureLocal").and_then(|v| v.as_bool()) {
                            settings.capture_local = v;
                        }
                    }
                    self.prefs.browser = settings;
                    self.dirty = true;
                    self.persist();
                    // Keep browser-settings.json in sync for the native host.
                    save_browser_settings(&self.prefs.browser);
                    serde_json::json!({
                        "status": "ok",
                        "action": "set_settings",
                        "settings": self.prefs.browser,
                        "running": true
                    })
                }
                "status" => {
                    let active = self
                        .rows
                        .iter()
                        .filter(|r| r.d.status == Status::Downloading)
                        .count();
                    let queued = self
                        .rows
                        .iter()
                        .filter(|r| r.d.status == Status::Queued)
                        .count();
                    serde_json::json!({
                        "status": "ok",
                        "action": "status",
                        "downloads_total": self.rows.len(),
                        "downloads_active": active,
                        "downloads_queued": queued,
                        "running": true
                    })
                }
                "list" => {
                    // The list of the downloads, for the command line and the
                    // API.
                    let downloads: Vec<serde_json::Value> = self
                        .rows
                        .iter()
                        .map(|row| {
                            serde_json::json!({
                                "id": row.d.id,
                                "filename": row.d.filename,
                                "folder": row.d.folder,
                                "url": row.d.url,
                                "status": row.d.status.label(),
                                "size": row.d.total_bytes,
                                "downloaded": row.d.downloaded_bytes,
                                "speed": row.d.speed,
                                "category": row.d.category.label(),
                                "mirrors": row.d.mirrors,
                                "error": row.d.error,
                            })
                        })
                        .collect();
                    serde_json::json!({
                        "status": "ok",
                        "action": "list",
                        "downloads": downloads,
                        "running": true
                    })
                }
                "approve" | "reject" => {
                    // The two answers to a capture that waits for approval, so
                    // the extension, the CLI and a script can give them without
                    // guessing with "resume".
                    let id = request
                        .payload
                        .get("id")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    if id == 0 {
                        // The CLI says `flowget approve all` with a zero.
                        let ids: Vec<u64> = self.pending_approvals();
                        for id in &ids {
                            if action == "approve" {
                                self.approve_row(*id);
                            } else {
                                self.reject_row(*id);
                            }
                        }
                        return serde_json::json!({
                            "status": "ok",
                            "action": action,
                            "id": 0,
                            "count": ids.len(),
                            "pending_left": self.pending_approvals().len(),
                            "running": true
                        });
                    }
                    // A bool, not the row: the answer below takes `&mut self`,
                    // and a row borrowed from `self.rows` cannot survive it.
                    if self.index_of(id).is_none() {
                        return serde_json::json!({
                            "status": "error",
                            "message": format!("there is no download with the number {id}"),
                            "running": true
                        });
                    }
                    let is_pending = self
                        .rows
                        .iter()
                        .find(|r| r.d.id == id)
                        .map(|row| row.d.status == Status::PendingApproval)
                        .unwrap_or(false);
                    if !is_pending {
                        return serde_json::json!({
                            "status": "error",
                            "message": "this download is not waiting for approval",
                            "running": true
                        });
                    }
                    if action == "approve" {
                        self.approve_row(id);
                    } else {
                        self.reject_row(id);
                    }
                    serde_json::json!({
                        "status": "ok",
                        "action": action,
                        "id": id,
                        "pending_left": self.pending_approvals().len(),
                        "running": true
                    })
                }
                "pause" | "resume" | "remove" | "open" => {
                    // The commands of the command line and of the API.
                    let id = request
                        .payload
                        .get("id")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    if self.index_of(id).is_none() {
                        return serde_json::json!({
                            "status": "error",
                            "message": format!("there is no download with the number {id}"),
                            "running": true
                        });
                    }
                    match action {
                        "pause" => {
                            self.pause_specific(id);
                            serde_json::json!({ "status": "ok", "action": "pause", "id": id, "running": true })
                        }
                        "resume" => {
                            // A resume of a capture that waits for approval is
                            // the approval: the extension and the CLI mean "the
                            // user said yes" when they ask for a pending row.
                            let pending = self
                                .rows
                                .iter()
                                .find(|r| r.d.id == id)
                                .map(|r| r.d.status == Status::PendingApproval)
                                .unwrap_or(false);
                            if pending {
                                self.approve_row(id);
                            } else {
                                self.start_specific(id, false);
                            }
                            serde_json::json!({ "status": "ok", "action": "resume", "id": id, "running": true })
                        }
                        "remove" => {
                            self.remove_row(id);
                            serde_json::json!({ "status": "ok", "action": "remove", "id": id, "running": true })
                        }
                        _ => {
                            self.open_row_folder(id);
                            serde_json::json!({ "status": "ok", "action": "open", "id": id, "running": true })
                        }
                    }
                }
                "browser_history" => {
                    // The browser gives the files it downloaded before.
                    let entries: Vec<crate::transfer::BrowserEntry> = request
                        .payload
                        .get("entries")
                        .and_then(|v| v.as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| {
                                    serde_json::from_value::<crate::transfer::BrowserEntry>(
                                        item.clone(),
                                    )
                                    .ok()
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    self.transfer.browser_entries = entries.clone();
                    self.transfer.chosen = vec![true; entries.len()];
                    self.transfer.open = true;
                    self.bring_to_front(ctx);
                    serde_json::json!({
                        "status": "ok",
                        "action": "browser_history",
                        "entries": entries.len(),
                        "running": true
                    })
                }
                _ => {
                    eprintln!("flowget ipc: unknown action {action}");
                    serde_json::json!({ "status": "error", "message": format!("unknown action: {action}") })
                }
            }
        }
    }

    /// Adds a download that came from the browser extension.
    fn ipc_download(&mut self, request: &crate::ipc::IpcRequest) -> serde_json::Value {
        let url = request.str_field("url").unwrap_or("").trim().to_string();
        // Torrent links cannot be fetched by the HTTP engine. Hand them to a
        // real torrent client instead of failing in the middle of the list.
        if let Some(kind) = torrent::recognise(&url) {
            self.set_note(torrent::message(kind).to_string());
            if let Err(err) = torrent::open_externally(&url, &self.prefs.torrent_handler) {
                self.set_note(format!("{} ({err})", torrent::message(kind)));
            }
            return serde_json::json!({
                "status": "ok",
                "action": "download",
                "torrent": true,
                "message": torrent::message(kind)
            });
        }
        let filename = request
            .str_field("filename")
            .unwrap_or("")
            .trim()
            .to_string();
        let referrer = request.str_field("referrer").unwrap_or("").to_string();
        let capture_id = request
            .str_field("capture_id")
            .map(|s| s.to_string())
            .unwrap_or_else(crate::inbox::new_capture_id);
        // The browser can report the same link twice (once as a request and
        // once as a download): such a capture is only added once.
        if let Some(existing) = self
            .rows
            .iter()
            .find(|r| r.d.source_id.as_deref() == Some(capture_id.as_str()))
        {
            return serde_json::json!({
                "status": "ok",
                "action": "download",
                "id": existing.d.id,
                "filename": existing.d.filename,
                "capture_id": capture_id,
                "duplicate": true,
                "running": true
            });
        }
        // The same link that is already downloading is not added twice: the
        // download that is running is shown instead.
        let already_there = self
            .rows
            .iter()
            .find(|r| {
                r.d.url == url
                    && !r.d.archived
                    && matches!(
                        r.d.status,
                        Status::Downloading | Status::Queued | Status::Paused
                    )
            })
            .map(|r| (r.d.id, r.d.filename.clone()));
        if let Some((id, filename)) = already_there {
            self.select_only(id);
            self.set_note(format!("{filename} is already in the list."));
            return serde_json::json!({
                "status": "ok",
                "action": "download",
                "id": id,
                "filename": filename,
                "capture_id": capture_id,
                "duplicate": true,
                "running": true
            });
        }
        // The user can ask for the "Download file info" window: the name and
        // the folder are chosen before the file is fetched. An explicit field
        // wins; a request without one follows the preference (the extension
        // sends no field and keeps following it, the API sends false).
        let ask = request
            .bool_field("ask")
            .unwrap_or(self.prefs.browser.ask_before_download);
        // The other addresses of the same file (the mirrors).
        let mirrors: Vec<String> = request
            .payload
            .get("mirrors")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty() && v != &url)
                    .collect()
            })
            .unwrap_or_default();
        // The folder the user asked for (the command line): applied before the
        // folder is created and before the name is made unique in it.
        let folder = request
            .str_field("folder")
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_string);
        // The category the extension chose for this link. The same
        // categories the app has, so the two sides file files alike.
        let mut category = None;
        let mut custom_category = None;
        if let Some(wanted) = request.str_field("category") {
            let wanted = wanted.trim();
            let custom = self
                .prefs
                .custom_categories
                .iter()
                .find(|c| c.name == wanted)
                .map(|c| c.name.clone());
            let builtin = Category::ALL.iter().find(|c| c.label() == wanted).copied();
            if let Some(name) = custom {
                custom_category = Some(name);
            } else if let Some(builtin) = builtin {
                category = Some(builtin);
            }
        }
        let queue = request
            .str_field("queue")
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_string);
        // The cookies of the browser session (the extension of v2 sends them):
        // a file behind a login is fetched with the session that captured it.
        let cookies = request
            .str_field("cookies")
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_string);
        // The size the browser already knew, shown until the probe answers.
        let total_bytes = request
            .payload
            .get("content_length")
            .and_then(|v| v.as_u64())
            .filter(|size| *size > 0);
        // The browser that captured the link: its user agent, its login and its
        // proxy travel with the request, so a site that only answers to that
        // browser (or only from another network) still answers.
        let overrides = AddOverrides {
            folder,
            mirrors,
            category,
            custom_category,
            queue,
            cookies,
            referrer: None,
            total_bytes,
            dash_half: None,
            user_agent: request
                .str_field("user_agent")
                .map(str::trim)
                .filter(|agent| !agent.is_empty())
                .map(str::to_string),
            auth: request
                .str_field("auth")
                .map(str::trim)
                .filter(|login| !login.is_empty())
                .map(str::to_string),
            proxy: request
                .str_field("proxy")
                .map(str::trim)
                .filter(|proxy| !proxy.is_empty())
                .map(str::to_string),
            // The checksum of the file, when the page the link came from gave
            // one (a release page, a mirror index): the file is checked
            // against it as soon as it finishes.
            checksum: request
                .str_field("checksum")
                .map(str::trim)
                .filter(|hash| !hash.is_empty())
                .map(str::to_string),
            // The date of the server on the finished file (`--remote-time`).
            remote_time: request.bool_field("remote_time").unwrap_or(false),
        };
        // The two tracks of a DASH stream: the capture gave a video URL and an
        // audio URL, and the two files are joined when both are finished. Each
        // track is a download of its own — the pieces, the resume and the
        // retries of the engine apply to it — and the pair only remembers that
        // the two rows are the halves of one item.
        //
        // The rows of a pair carry `{capture_id}:video` and `{capture_id}:audio`
        // as their source ids, so the duplicate check above (an exact match on
        // `capture_id`) does not see them; the pair checks its own two halves
        // and the second capture finds them.
        let pair = request.payload.get("pair").and_then(|value| {
            let video = value
                .get("video_url")
                .and_then(|v| v.as_str())
                .map(str::trim);
            let audio = value
                .get("audio_url")
                .and_then(|v| v.as_str())
                .map(str::trim);
            let video = video.filter(|v| !v.is_empty());
            let audio = audio.filter(|v| !v.is_empty());
            match (video, audio) {
                (Some(video), Some(audio)) if video != audio => {
                    Some((video.to_string(), audio.to_string()))
                }
                _ => None,
            }
        });
        if let Some((video_url, audio_url)) = pair {
            return self.add_dash_pair(
                &capture_id,
                &video_url,
                &audio_url,
                &filename,
                &referrer,
                overrides,
            );
        }
        match self.add_link(&url, &filename, &referrer, &capture_id, ask, overrides) {
            Ok(id) => {
                let name = self
                    .rows
                    .iter()
                    .find(|r| r.d.id == id)
                    .map(|r| r.d.filename.clone())
                    .unwrap_or_default();
                // The extension has to know whether the app took the download
                // over or is still asking: `pending` means the browser's own
                // copy must be left alone (or restored), `started` means it can
                // be cancelled. Before this field existed, "ok" meant "stolen".
                let pending = self
                    .rows
                    .iter()
                    .find(|r| r.d.id == id)
                    .map(|r| r.d.status == Status::PendingApproval)
                    .unwrap_or(false);
                self.notice(
                    NoticeKind::Info,
                    if pending {
                        format!("Captured {name} - waiting for your approval")
                    } else {
                        format!("Captured {name}")
                    },
                );
                serde_json::json!({
                    "status": "ok",
                    "action": "download",
                    "id": id,
                    "filename": name,
                    "capture_id": capture_id,
                    "pending": pending,
                    "running": true
                })
            }
            Err(message) => serde_json::json!({
                "status": "error",
                "message": message,
                // A link that can never be added says so, so the companion and
                // the inbox stop retrying it.
                "rejected": capture_refused_for_good(&message),
                "running": true
            }),
        }
    }

    /// Adds a download that came from a link (the browser, a watched folder).
    ///
    /// It returns the id of the download, or the message of the error.
    fn add_link(
        &mut self,
        url: &str,
        filename: &str,
        referrer: &str,
        capture_id: &str,
        ask: bool,
        overrides: AddOverrides,
    ) -> Result<u64, String> {
        let url = url.trim().to_string();
        let filename = filename.trim().to_string();
        let category = Category::from_filename(&filename);
        let mut folder = self.prefs.default_folder.clone();
        if ask {
            // The folder that was remembered for this kind of file is used.
            if let Some(remembered) = self.prefs.category_folders.get(category.label()) {
                folder = remembered.clone();
            }
        }
        // The referrer is a request header, not the note of the user: it is
        // applied before the download is built, so the engine already sends it
        // when the row starts.
        let mut overrides = overrides;
        if overrides.referrer.is_none() && !referrer.trim().is_empty() {
            overrides.referrer = Some(referrer.to_string());
        }
        // A capture from the browser waits for the user. The old formula,
        // `auto_start && (!ask || start_while_asking)`, started the bytes while
        // the File Info window was still asking -- which is exactly the
        // "downloads start by themselves" the user complained about. The
        // explicit switch `auto_start_captures` is the only way to skip the
        // hand-off, and it is off by default.
        let trust_capture = self.prefs.auto_start && self.prefs.auto_start_captures;
        let id = self.insert_download(
            NewDownload {
                url,
                folder,
                filename,
                description: String::new(),
                category,
                start_now: trust_capture,
                pending_approval: !trust_capture,
                quiet: true,
            },
            overrides,
        )?;
        // The id of the capture is kept, so a capture that arrives twice is
        // only added once.
        if let Some(row) = self.rows.iter_mut().find(|r| r.d.id == id) {
            row.d.source_id = Some(capture_id.to_string());
        }
        if ask && !trust_capture {
            // The File Info window opens on the file the browser sent -- but
            // only when the download is actually going to run. A pending row
            // has its own line in the approval strip, and a dialog on top of it
            // would be a second, contradictory question.
            self.open_file_info(id);
            self.bring_front = true;
        }
        Ok(id)
    }

    /// Adds the two tracks of a DASH pair the browser captured.
    ///
    /// The two tracks are two downloads of the engine — the pieces, the resume,
    /// the host cap and the retries are the ones of any other file — and each
    /// row carries its half of the pair (`Download::dash_pair`), so the two
    /// finished files are joined with ffmpeg even if the app is closed in
    /// between (see `start_dash_merges`). The rows are named `….video.…` and
    /// `….audio.…`, so the list tells why there are two files for one item; the
    /// joined file takes the name the capture chose.
    ///
    /// The answer to the companion is the same shape as a single capture: the
    /// id of the video row, its name, and the capture id it already knows.
    fn add_dash_pair(
        &mut self,
        capture_id: &str,
        video_url: &str,
        audio_url: &str,
        filename: &str,
        referrer: &str,
        overrides: AddOverrides,
    ) -> serde_json::Value {
        // The name of the item, without a track's extension: the joined file
        // is the mp4 of this name.
        let wanted = sanitize_filename(filename.trim());
        let wanted = if wanted.is_empty() {
            filename_from_url(video_url)
        } else {
            wanted
        };
        let stem = Path::new(&wanted)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "video".to_string());
        let output = format!("{stem}.mp4");
        let tracks = [
            (video_url, format!("{stem}.video.mp4"), "video", audio_url),
            (audio_url, format!("{stem}.audio.m4a"), "audio", video_url),
        ];
        let folder = self.prefs.default_folder.clone();
        let start_now = self.prefs.auto_start;
        let mut ids: Vec<u64> = Vec::with_capacity(2);
        let mut video_name = String::new();
        for (index, (url, name, track, other_url)) in tracks.into_iter().enumerate() {
            if index == 0 {
                video_name = name.clone();
            }
            // The same capture, twice: the pair is not added again and the
            // companion is told the rows are already there.
            if let Some(row) = self.rows.iter().find(|r| {
                r.d.source_id.as_deref() == Some(format!("{capture_id}:{track}").as_str())
            }) {
                ids.push(row.d.id);
                continue;
            }
            let mut track_overrides = overrides.clone();
            if track_overrides.referrer.is_none() && !referrer.trim().is_empty() {
                track_overrides.referrer = Some(referrer.to_string());
            }
            track_overrides.dash_half = Some(crate::model::DashHalf {
                track: track.to_string(),
                other_url: other_url.to_string(),
                output: output.clone(),
            });
            let description = if track == "video" {
                "Video track of a DASH stream"
            } else {
                "Audio track of a DASH stream"
            };
            match self.insert_download(
                NewDownload {
                    url: url.trim().to_string(),
                    folder: folder.clone(),
                    filename: name.clone(),
                    description: description.to_string(),
                    category: Category::Video,
                    start_now,
                    pending_approval: false,
                    quiet: true,
                },
                track_overrides,
            ) {
                Ok(id) => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.d.id == id) {
                        row.d.source_id = Some(format!("{capture_id}:{track}"));
                    }
                    ids.push(id);
                }
                Err(message) => {
                    return serde_json::json!({
                        "status": "error",
                        "message": format!("{name}: {message}"),
                        "rejected": capture_refused_for_good(&message),
                        "running": true
                    });
                }
            }
        }
        let Some(video) = ids.first().copied() else {
            return serde_json::json!({
                "status": "error",
                "message": "The pair added no track.".to_string(),
                "rejected": true,
                "running": true
            });
        };
        self.notice(
            NoticeKind::Info,
            format!("Captured the two tracks of {stem}"),
        );
        serde_json::json!({
            "status": "ok",
            "action": "download",
            "id": video,
            "filename": video_name,
            "capture_id": capture_id,
            "pair": true,
            "running": true
        })
    }

    /// Looks at the folders that are watched: every new link file in them
    /// starts a download.
    fn check_watch_folders(&mut self) {
        if self.prefs.watch_folders.is_empty() {
            return;
        }
        if self.last_watch.elapsed() < Duration::from_secs(5) {
            return;
        }
        self.last_watch = Instant::now();
        for folder in self.prefs.watch_folders.clone() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let extension = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !matches!(extension.as_str(), "url" | "magnet" | "txt") {
                    continue;
                }
                // A file that was already taken carries the mark of the app.
                let taken = path.with_extension(format!("{extension}.flowget"));
                if taken.exists() {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let mut links: Vec<String> = Vec::new();
                if extension == "url" {
                    for line in text.lines() {
                        if let Some(url) = line.trim().strip_prefix("URL=") {
                            let url = url.trim();
                            if !url.is_empty() {
                                links.push(url.to_string());
                            }
                        }
                    }
                } else {
                    for line in text.lines() {
                        let line = line.trim();
                        if line.starts_with("http://")
                            || line.starts_with("https://")
                            || line.starts_with("magnet:")
                        {
                            links.push(line.to_string());
                        }
                    }
                }
                if links.is_empty() {
                    continue;
                }
                for link in links {
                    let name = filename_from_url(&link);
                    let capture_id = crate::inbox::new_capture_id();
                    if let Err(message) = self.add_link(
                        &link,
                        &name,
                        "",
                        &capture_id,
                        false,
                        AddOverrides::default(),
                    ) {
                        self.set_note(message);
                    }
                }
                // The file is marked, so it is not taken twice.
                let _ = std::fs::rename(&path, &taken);
                self.set_note(format!("A link of {} was found.", folder));
            }
        }
    }

    /// Really quit: set quitting, persist, close (close-to-tray must not block).
    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        if !self.persist() {
            eprintln!("flowget: could not save state on quit");
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Puts the window back in front of the user.
    fn bring_to_front(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn apply_action(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::AddUrl => self.open_add(),
            Action::StartSelected => {
                // Every selected row starts, not only the one that was clicked:
                // ten paused files are resumed by one click.
                let chosen = self.selected_downloads();
                if chosen.is_empty() {
                    self.set_note("Select a download first.");
                } else {
                    for d in chosen {
                        // A row that waits for approval is approved by the
                        // button of the row, not by "start": Start must not be
                        // a way to skip the question.
                        if d.status == Status::PendingApproval {
                            continue;
                        }
                        self.start_specific(d.id, false);
                    }
                }
            }
            Action::ApproveAll => {
                for id in self.pending_approvals() {
                    self.approve_row(id);
                }
            }
            Action::RejectAll => {
                for id in self.pending_approvals() {
                    self.reject_row(id);
                }
            }
            Action::PauseSelected => {
                let chosen = self.selected_downloads();
                if chosen.is_empty() {
                    self.set_note("Select a download first.");
                } else {
                    for d in chosen {
                        self.pause_specific(d.id);
                    }
                }
            }
            Action::RemoveSelected => {
                let chosen: Vec<u64> = self.selected_downloads().iter().map(|d| d.id).collect();
                match chosen.len() {
                    0 => self.set_note("Select a download first."),
                    // One row keeps the question of one row.
                    1 => self.confirm_remove = Some(chosen[0]),
                    _ => self.confirm_remove_many = chosen,
                }
            }
            Action::StartAll => self.start_all(),
            Action::PauseAll => self.pause_all(),
            Action::RemoveFinished => self.remove_finished(),
            Action::Options => self.show_options = true,
            Action::Browser => self.show_browser = true,
            Action::Scheduler => self.show_scheduler = true,
            Action::Grabber => self.show_grabber = true,
            Action::MediaSniffer => self.show_media_sniffer = true,
            Action::Stats => self.show_stats = true,
            Action::FileInfo => {
                let Some(d) = self.selected_download() else {
                    self.set_note("Select a download first.");
                    return;
                };
                self.open_file_info(d.id);
            }
            Action::About => self.show_about = true,
            Action::Quit => self.quit(ctx),
            Action::SetFilter(filter) => {
                self.filter = filter;
                let remaining: Vec<u64> = self
                    .selection
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.rows
                            .iter()
                            .find(|r| r.d.id == *id)
                            .map(|r| filter.matches(&r.d))
                            .unwrap_or(false)
                    })
                    .collect();
                self.selection = remaining;
            }
        }
    }

    fn open_add(&mut self) {
        self.add = AddForm {
            folder: self.prefs.default_folder.clone(),
            start_now: true,
            category: Category::Other,
            ..Default::default()
        };
        self.probe = ProbeState::default();
        self.show_add = true;
    }

    fn handle_paste(&mut self, ctx: &egui::Context) {
        if self.show_add
            || self.show_options
            || self.show_scheduler
            || self.show_grabber
            || self.show_about
            || self.show_whats_new
            || self.confirm_remove.is_some()
            || !self.confirm_remove_many.is_empty()
            || self.complete_dialog.is_some()
            || self.file_info.is_some()
        {
            return;
        }
        let pasted = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        let Some(text) = pasted else {
            return;
        };
        let links: Vec<String> = text
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| is_web_url(line))
            .collect();
        if links.is_empty() {
            return;
        }
        self.open_add();
        if links.len() == 1 {
            self.add.url = links[0].clone();
            self.add.filename = filename_from_url(&links[0]);
            self.add.category = Category::from_filename(&self.add.filename);
        } else {
            self.add.batch = true;
            self.add.batch_text = links.join("\n");
        }
        self.set_note(if links.len() == 1 {
            "Address pasted. Review it, then start the download."
        } else {
            "Several addresses pasted. Review the batch before adding."
        });
    }

    fn draw_menu(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        let locale = self.prefs.locale;
        egui::TopBottomPanel::top("menu_bar")
            .frame(
                egui::Frame::NONE
                    .fill(menu_fill(self.prefs.theme))
                    .inner_margin(Margin::symmetric(8, 1)),
            )
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button(locale.tr("menu_file"), |ui| {
                        if ui.button(locale.tr("add_download")).clicked() {
                            action = Some(Action::AddUrl);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(locale.tr("exit")).clicked() {
                            action = Some(Action::Quit);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(locale.tr("downloads"), |ui| {
                        if ui.button(locale.tr("start_resume")).clicked() {
                            action = Some(Action::StartSelected);
                            ui.close_menu();
                        }
                        if ui.button(locale.tr("pause")).clicked() {
                            action = Some(Action::PauseSelected);
                            ui.close_menu();
                        }
                        if ui.button(locale.tr("file_info")).clicked() {
                            action = Some(Action::FileInfo);
                            ui.close_menu();
                        }
                        if ui.button(locale.tr("remove")).clicked() {
                            action = Some(Action::RemoveSelected);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(locale.tr("start_all")).clicked() {
                            action = Some(Action::StartAll);
                            ui.close_menu();
                        }
                        if ui.button(locale.tr("pause_all")).clicked() {
                            action = Some(Action::PauseAll);
                            ui.close_menu();
                        }
                        if ui.button(locale.tr("clear_finished")).clicked() {
                            action = Some(Action::RemoveFinished);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(locale.tr("menu_view"), |ui| {
                        if ui
                            .selectable_label(
                                self.filter == Filter::All,
                                locale.tr("all_downloads"),
                            )
                            .clicked()
                        {
                            action = Some(Action::SetFilter(Filter::All));
                            ui.close_menu();
                        }
                        let waiting = self.pending_approvals().len();
                        let waiting_label = if waiting > 0 {
                            format!("{} ({waiting})", locale.tr("pending_approval"))
                        } else {
                            locale.tr("pending_approval").to_string()
                        };
                        if ui
                            .selectable_label(self.filter == Filter::PendingApproval, waiting_label)
                            .clicked()
                        {
                            action = Some(Action::SetFilter(Filter::PendingApproval));
                            ui.close_menu();
                        }
                        if ui
                            .selectable_label(
                                self.filter == Filter::Unfinished,
                                locale.tr("unfinished"),
                            )
                            .clicked()
                        {
                            action = Some(Action::SetFilter(Filter::Unfinished));
                            ui.close_menu();
                        }
                        if ui
                            .selectable_label(
                                self.filter == Filter::Finished,
                                locale.tr("finished"),
                            )
                            .clicked()
                        {
                            action = Some(Action::SetFilter(Filter::Finished));
                            ui.close_menu();
                        }
                        if ui
                            .selectable_label(self.filter == Filter::Queued, locale.tr("queued"))
                            .clicked()
                        {
                            action = Some(Action::SetFilter(Filter::Queued));
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.checkbox(&mut self.prefs.mini_window, locale.tr("mini_window"));
                        ui.menu_button(locale.tr("density"), |ui| {
                            for density in Density::ALL {
                                if ui
                                    .selectable_label(
                                        self.prefs.density == density,
                                        density.label(),
                                    )
                                    .clicked()
                                {
                                    self.prefs.density = density;
                                    self.dirty = true;
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button(locale.tr("motion"), |ui| {
                            for motion in MotionPref::ALL {
                                if ui
                                    .selectable_label(self.prefs.motion == motion, motion.label())
                                    .clicked()
                                {
                                    self.prefs.motion = motion;
                                    self.dirty = true;
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.checkbox(&mut self.prefs.show_details, "Show details panel");
                        ui.checkbox(&mut self.prefs.show_dashboard, locale.tr("show_dashboard"));
                    });
                    ui.menu_button("Options", |ui| {
                        if ui.button("Preferences...").clicked() {
                            action = Some(Action::Options);
                            ui.close_menu();
                        }
                        if ui.button("Browser integration...").clicked() {
                            action = Some(Action::Browser);
                            ui.close_menu();
                        }
                        if ui.button("Scheduler...").clicked() {
                            action = Some(Action::Scheduler);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Tools", |ui| {
                        if ui.button("Page Grabber...").clicked() {
                            action = Some(Action::Grabber);
                            ui.close_menu();
                        }
                        if ui.button("Media Sniffer...").clicked() {
                            action = Some(Action::MediaSniffer);
                            ui.close_menu();
                        }
                        if ui.button("Statistics...").clicked() {
                            action = Some(Action::Stats);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("Welcome tour...").clicked() {
                            self.onboarding_step = Some(0);
                            ui.close_menu();
                        }
                        if ui.button("About FlowGet").clicked() {
                            action = Some(Action::About);
                            ui.close_menu();
                        }
                    });
                });
            });
        action
    }

    fn draw_toolbar(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        // The buttons work on the whole selection: a start resumes every
        // chosen file, a pause stops them, a remove asks about all of them.
        let selected = self.selected_download();
        let chosen = self.selected_downloads();
        let can_start = !chosen.is_empty()
            && chosen
                .iter()
                .any(|d| d.status != Status::Downloading && d.status != Status::Complete);
        let can_pause = !chosen.is_empty()
            && chosen
                .iter()
                .any(|d| matches!(d.status, Status::Downloading | Status::Queued));
        let _ = selected;
        let can_remove = !chosen.is_empty();
        // The pill that says how many rows are chosen, right of the buttons.
        let selection_count = self.selection.len();

        egui::TopBottomPanel::top("toolbar")
            .exact_height(52.0) // --toolbar-h
            .frame(
                egui::Frame::NONE
                    .fill(toolbar_fill(self.prefs.theme))
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    // The mark of the app.
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    paint_logo(ui.painter(), rect, &self.logo);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        // The wordmark of Prism: 16 px semibold, and the line
                        // under it in the quiet colour, 10 px with the caps
                        // tracking of `tokens.css` §typography.
                        ui.label(
                            RichText::new(APP_NAME)
                                .size(16.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new("DOWNLOAD MANAGER")
                                .size(9.5)
                                .color(muted_color()),
                        );
                    });
                    ui.add_space(12.0);
                    vertical_separator(ui);
                    ui.add_space(10.0);

                    // The primary button of the shell: --control-h-lg (36) and
                    // --radius-md (8), filled with the accent and a soft glow,
                    // the way Prism draws the one action that matters.
                    let add = egui::Button::new(
                        RichText::new(format!("＋  {}", self.tr("add_url")))
                            .size(12.5)
                            .strong()
                            .color(design::on_accent()),
                    )
                    .min_size(Vec2::new(116.0, 36.0))
                    .corner_radius(8.0)
                    .fill(accent());
                    let add_hit = ui.add(add).on_hover_text("Add a web address to download");
                    if add_hit.hovered() {
                        // --accent-glow: a ring of the accent, 35 %.
                        ui.painter().rect_stroke(
                            add_hit.rect,
                            8.0,
                            Stroke::new(2.0_f32, design::fade(accent(), 0.35)),
                            egui::StrokeKind::Outside,
                        );
                    }
                    if add_hit.clicked() {
                        action = Some(Action::AddUrl);
                    }

                    ui.add_space(4.0);
                    // The actions of a download: only icons, with a tooltip, the
                    // way the toolbar of IDM is built (it leaves room for the
                    // rest of the window).
                    if icon_tool_button_keyed(
                        ui,
                        ToolIcon::Play,
                        self.tr("start_resume"),
                        Some("Ctrl T"),
                        can_start,
                    ) {
                        action = Some(Action::StartSelected);
                    }
                    if icon_tool_button_keyed(
                        ui,
                        ToolIcon::Pause,
                        self.tr("pause"),
                        Some("Ctrl P"),
                        can_pause,
                    ) {
                        action = Some(Action::PauseSelected);
                    }
                    if icon_tool_button(ui, ToolIcon::Remove, self.tr("remove"), can_remove) {
                        action = Some(Action::RemoveSelected);
                    }
                    ui.add_space(4.0);
                    vertical_separator(ui);
                    ui.add_space(4.0);
                    if icon_tool_button_keyed(
                        ui,
                        ToolIcon::Gear,
                        self.tr("preferences"),
                        Some("Ctrl O"),
                        true,
                    ) {
                        action = Some(Action::Options);
                    }
                    if icon_tool_button_keyed(
                        ui,
                        ToolIcon::Globe,
                        self.tr("browser_integration"),
                        Some("Ctrl B"),
                        true,
                    ) {
                        action = Some(Action::Browser);
                    }
                    if icon_tool_button(ui, ToolIcon::Clock, self.tr("scheduler"), true) {
                        action = Some(Action::Scheduler);
                    }
                    if icon_tool_button(ui, ToolIcon::Grabber, self.tr("grabber"), true) {
                        action = Some(Action::Grabber);
                    }
                    if icon_tool_button(ui, ToolIcon::Media, self.tr("media_sniffer"), true) {
                        action = Some(Action::MediaSniffer);
                    }
                    ui.add_space(4.0);
                    vertical_separator(ui);
                    ui.add_space(4.0);
                    // The queue, the way IDM puts it on its toolbar.
                    if icon_tool_button(
                        ui,
                        ToolIcon::QueueStart,
                        self.tr("start_queue"),
                        self.count_for(Filter::Queued) > 0,
                    ) {
                        action = Some(Action::StartAll);
                    }
                    if icon_tool_button(
                        ui,
                        ToolIcon::QueueStop,
                        self.tr("stop_queue"),
                        self.active_count() > 0,
                    ) {
                        action = Some(Action::PauseAll);
                    }
                    // The number of chosen rows, when there are several: the
                    // buttons above answer for all of them.
                    if selection_count > 1 {
                        ui.add_space(6.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(96.0, 22.0), Sense::hover());
                        ui.painter()
                            .rect_filled(rect, 11.0, accent().gamma_multiply(0.14));
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("{selection_count} selected"),
                            FontId::proportional(10.5),
                            accent(),
                        );
                    }

                    // The limit of the speed, at hand: it changes at once, even
                    // when the downloads are running.
                    let schedule_on = self.prefs.speed_schedule.enabled;
                    let limit_text = if self.prefs.speed_limit_total_kbps > 0 {
                        format_speed(self.prefs.speed_limit_total_kbps as f64 * 1024.0)
                    } else {
                        let per_file = self.schedule_limit_kbps();
                        if per_file > 0 {
                            format_speed(per_file as f64 * 1024.0)
                        } else {
                            "no limit".to_string()
                        }
                    };
                    let limit_text = if schedule_on {
                        format!("{limit_text} *")
                    } else {
                        limit_text
                    };
                    let _speed_button = ui.menu_button(
                        RichText::new(format!("Speed: {limit_text}")).size(11.5),
                        |ui| {
                            ui.label(
                                RichText::new("Limit every download alone")
                                    .size(10.5)
                                    .strong()
                                    .color(muted_color()),
                            );
                            let mut pick = |ui: &mut egui::Ui, kbps: u32| {
                                self.prefs.speed_limit_kbps = kbps;
                                self.dirty = true;
                                ui.close_menu();
                            };
                            for (label, kbps) in [
                                ("No limit", 0u32),
                                ("64 KB/s", 64),
                                ("256 KB/s", 256),
                                ("512 KB/s", 512),
                                ("1 MB/s", 1024),
                                ("2 MB/s", 2048),
                                ("5 MB/s", 5120),
                                ("10 MB/s", 10240),
                            ] {
                                if ui.button(label).clicked() {
                                    pick(ui, kbps);
                                }
                            }
                            ui.separator();
                            ui.label(
                                RichText::new("Limit all the downloads together")
                                    .size(10.5)
                                    .strong()
                                    .color(muted_color()),
                            );
                            for (label, kbps) in [
                                ("No limit", 0u32),
                                ("256 KB/s", 256),
                                ("512 KB/s", 512),
                                ("1 MB/s", 1024),
                                ("2 MB/s", 2048),
                                ("5 MB/s", 5120),
                                ("10 MB/s", 10240),
                            ] {
                                if ui.button(label).clicked() {
                                    self.prefs.speed_limit_total_kbps = kbps;
                                    self.dirty = true;
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            // The limit can follow the clock: slow in the
                            // day, fast at night.
                            if ui
                                .selectable_label(
                                    schedule_on,
                                    RichText::new("Follow the clock (busy hours)").size(11.0),
                                )
                                .clicked()
                            {
                                self.prefs.speed_schedule.enabled = !schedule_on;
                                self.dirty = true;
                                ui.close_menu();
                            }
                            if schedule_on {
                                ui.label(
                                    RichText::new(format!(
                                        "{}  |  busy: {}  |  free: {}",
                                        self.prefs.speed_schedule.window_text(),
                                        format_speed(
                                            self.prefs.speed_schedule.limit_kbps as f64 * 1024.0
                                        ),
                                        format_speed(
                                            self.prefs.speed_schedule.free_kbps as f64 * 1024.0
                                        ),
                                    ))
                                    .size(10.0)
                                    .color(muted_color()),
                                );
                            }
                        },
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let active = self.active_count();
                        // The state of the app is a pill.
                        let (text, color) = if active > 0 {
                            (format!("{active} downloading"), accent())
                        } else {
                            ("Ready".to_string(), green())
                        };
                        let pill_width = text.chars().count() as f32 * 6.6 + 26.0;
                        let (pill, _) =
                            ui.allocate_exact_size(Vec2::new(pill_width, 26.0), Sense::hover());
                        ui.painter().rect_filled(pill, 13.0, soft_tint(color, 0.16));
                        // The dot of the pill breathes while something runs.
                        let pulse = {
                            let time = ctx.input(|input| input.time) as f32;
                            ((time * 2.2).sin() * 0.5 + 0.5).clamp(0.0, 1.0)
                        };
                        let dot_color = if active > 0 {
                            mix(panel_fill(self.prefs.theme), color, 0.45 + 0.55 * pulse)
                        } else {
                            color
                        };
                        ui.painter().circle_filled(
                            egui::pos2(pill.left() + 12.0, pill.center().y),
                            3.5,
                            dot_color,
                        );
                        ui.painter().text(
                            egui::pos2(pill.left() + 21.0, pill.center().y),
                            Align2::LEFT_CENTER,
                            text,
                            FontId::proportional(11.0),
                            color,
                        );
                        ui.add_space(10.0);
                        let unread = self.unread_notices();
                        let label = if unread > 0 {
                            format!("Activity  ({unread})")
                        } else {
                            "Activity".to_string()
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).size(11.0))
                                    .min_size(Vec2::new(0.0, 26.0)),
                            )
                            .on_hover_text("Notifications and the recent events")
                            .clicked()
                        {
                            self.show_notices = true;
                            self.notices_seen = self.notices.len();
                        }
                    });
                });
            });
        action
    }

    fn draw_insights(&self, ctx: &egui::Context) {
        if !self.prefs.show_dashboard || self.view == View::Dashboard {
            return;
        }
        egui::TopBottomPanel::top("insights")
            .exact_height(92.0)
            .frame(
                egui::Frame::NONE
                    .fill(panel_fill(self.prefs.theme))
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 74.0), Sense::hover());
                let painter = ui.painter().with_clip_rect(rect);
                let gap = 10.0;
                let card_w = 150.0;
                let cards_width = card_w * 3.0 + gap * 2.0;
                let graph_w = (rect.width() - cards_width - gap).max(190.0);
                let mut x = rect.left();
                let active = self.active_count();
                let finished = self.count_for(Filter::Finished);
                let unfinished = self.count_for(Filter::Unfinished);
                draw_stat_card(
                    &painter,
                    Rect::from_min_size(
                        egui::pos2(x, rect.top()),
                        Vec2::new(card_w, rect.height()),
                    ),
                    "ACTIVE NOW",
                    &active.to_string(),
                    &format!("{} unfinished", unfinished),
                    accent(),
                    self.prefs.theme,
                );
                x += card_w + gap;
                draw_stat_card(
                    &painter,
                    Rect::from_min_size(
                        egui::pos2(x, rect.top()),
                        Vec2::new(card_w, rect.height()),
                    ),
                    "FINISHED",
                    &finished.to_string(),
                    &format!("{} in the list", self.rows.len()),
                    green(),
                    self.prefs.theme,
                );
                x += card_w + gap;
                draw_stat_card(
                    &painter,
                    Rect::from_min_size(
                        egui::pos2(x, rect.top()),
                        Vec2::new(card_w, rect.height()),
                    ),
                    "DOWNLOADED",
                    &short_bytes(self.total_saved()),
                    "across this list",
                    design::accent_deep(),
                    self.prefs.theme,
                );
                x += card_w + gap;
                draw_speed_card(
                    &painter,
                    Rect::from_min_size(
                        egui::pos2(x, rect.top()),
                        Vec2::new(graph_w, rect.height()),
                    ),
                    &self.speed_history,
                    self.total_speed(),
                    self.prefs.theme,
                );
            });
    }

    /// The numbers the dashboard shows, computed once per frame.
    fn dashboard_data(&self) -> DashData {
        let mut categories: Vec<(Category, u64, usize)> = Vec::new();
        for row in &self.rows {
            if let Some(entry) = categories
                .iter_mut()
                .find(|(category, _, _)| *category == row.d.category)
            {
                entry.1 += row.d.total_bytes;
                entry.2 += 1;
            } else {
                categories.push((row.d.category, row.d.total_bytes, 1));
            }
        }
        categories.sort_by_key(|item| std::cmp::Reverse(item.1));
        let recent = self
            .notices
            .iter()
            .take(6)
            .map(|notice| {
                (
                    notice.kind,
                    notice.text.clone(),
                    describe_ago(notice.at.elapsed()),
                )
            })
            .collect();
        let mut largest: Vec<(String, u64)> = self
            .rows
            .iter()
            .filter(|row| row.d.total_bytes > 0)
            .map(|row| (row.d.filename.clone(), row.d.total_bytes))
            .collect();
        largest.sort_by_key(|item| std::cmp::Reverse(item.1));
        largest.truncate(5);
        DashData {
            active: self.active_count(),
            queued: self.count_for(Filter::Queued),
            finished: self.count_for(Filter::Finished),
            unfinished: self.count_for(Filter::Unfinished),
            speed: self.total_speed(),
            today_bytes: self.stats.bytes,
            today_files: self.stats.files,
            all_bytes: self.stats.total_bytes,
            all_files: self.stats.total_files,
            categories,
            recent,
            largest,
        }
    }

    /// The dashboard page: the numbers of the app, the live graph, the
    /// categories and the recent activity, in cards.
    ///
    /// Every value is live: the frame is repainted twice a second, so the
    /// numbers move while a download runs.
    fn draw_dashboard_page(&mut self, ui: &mut egui::Ui) {
        let data = self.dashboard_data();
        let theme = self.prefs.theme;
        let mut add_url = false;
        let mut start_all = false;
        let mut pause_all = false;
        let mut open_all = false;
        let mut review_pending = false;
        let mut open_transfer = None;
        let mut toggle_transfer = None;
        let recent = recent_downloads(&self.rows);
        let pending = self.pending_approvals().len();
        let can_start = self.rows.iter().any(|row| {
            matches!(
                row.d.status,
                Status::Paused | Status::Queued | Status::Error
            )
        });
        let can_pause = self
            .rows
            .iter()
            .any(|row| matches!(row.d.status, Status::Downloading | Status::Queued));

        // The numbers ease towards their new value instead of jumping; the
        // frame keeps being repainted, so the animation is smooth.
        let ctx = ui.ctx().clone();
        let active_shown =
            ctx.animate_value_with_time(egui::Id::new("dash-active"), data.active as f32, 0.35);
        let queued_shown =
            ctx.animate_value_with_time(egui::Id::new("dash-queued"), data.queued as f32, 0.35);
        let finished_shown =
            ctx.animate_value_with_time(egui::Id::new("dash-finished"), data.finished as f32, 0.35);
        let total_shown =
            ctx.animate_value_with_time(egui::Id::new("dash-total"), data.today_bytes as f32, 0.6)
                as u64;
        let speed_shown =
            ctx.animate_value_with_time(egui::Id::new("dash-speed"), data.speed as f32, 0.3) as f64;
        let pulse = {
            let time = ctx.input(|input| input.time) as f32;
            (time * 2.2).sin() * 0.5 + 0.5
        };

        // The page is a shade darker than the cards: the central panel paints
        // the colour of the list, so the dashboard paints its own background.
        let background = ui.max_rect();
        ui.painter().rect_filled(background, 0.0, panel_fill(theme));

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);

                // The title and the quick actions.
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Dashboard")
                                .size(21.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} active  ·  {} queued  ·  {} finished",
                                data.active, data.queued, data.finished
                            ))
                            .size(11.0)
                            .color(muted_color()),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(can_pause, egui::Button::new("Pause all"))
                            .clicked()
                        {
                            pause_all = true;
                        }
                        if ui
                            .add_enabled(can_start, egui::Button::new("Start all"))
                            .clicked()
                        {
                            start_all = true;
                        }
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Add URL").size(12.0).strong(),
                            ))
                            .clicked()
                        {
                            add_url = true;
                        }
                    });
                });
                ui.add_space(12.0);

                // The four numbers of the moment.
                let gap = 10.0;
                let card_w = ((ui.available_width() - gap * 3.0) / 4.0).max(110.0);
                let card_h = 88.0;
                ui.horizontal(|ui| {
                    dashboard_card(ui, theme, card_w, card_h, "Active now", |ui| {
                        ui.horizontal(|ui| {
                            let (dot, _) =
                                ui.allocate_exact_size(Vec2::new(11.0, 11.0), Sense::hover());
                            // A live dot: it breathes while something downloads.
                            let color = if data.active > 0 {
                                mix(panel_fill(theme), accent(), 0.35 + 0.65 * pulse)
                            } else {
                                green()
                            };
                            ui.painter().circle_filled(dot.center(), 4.2, color);
                            ui.label(
                                RichText::new(format!("{}", active_shown.round() as u64))
                                    .size(26.0)
                                    .strong()
                                    .color(if data.active > 0 { accent() } else { green() }),
                            );
                        });
                        ui.label(
                            RichText::new(if data.active > 0 {
                                format!(
                                    "{} · {} unfinished",
                                    format_speed(speed_shown),
                                    data.unfinished
                                )
                            } else {
                                "nothing running".to_string()
                            })
                            .size(10.0)
                            .color(muted_color()),
                        );
                    });
                    ui.add_space(gap);
                    dashboard_card(ui, theme, card_w, card_h, "Queued", |ui| {
                        ui.label(
                            RichText::new(format!("{}", queued_shown.round() as u64))
                                .size(26.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new("waiting for a free slot")
                                .size(10.0)
                                .color(muted_color()),
                        );
                    });
                    ui.add_space(gap);
                    dashboard_card(ui, theme, card_w, card_h, "Finished", |ui| {
                        ui.label(
                            RichText::new(format!("{}", finished_shown.round() as u64))
                                .size(26.0)
                                .strong()
                                .color(green()),
                        );
                        ui.label(
                            RichText::new(format!("{} in the list", self.rows.len()))
                                .size(10.0)
                                .color(muted_color()),
                        );
                    });
                    ui.add_space(gap);
                    dashboard_card(ui, theme, card_w, card_h, "Downloaded", |ui| {
                        ui.label(
                            RichText::new(short_bytes(total_shown))
                                .size(26.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} file(s) today · {} all time",
                                data.today_files,
                                short_bytes(data.all_bytes)
                            ))
                            .size(10.0)
                            .color(muted_color()),
                        )
                        .on_hover_text(format!(
                            "{} files finished since the list was started",
                            data.all_files
                        ));
                    });
                });
                ui.add_space(10.0);

                // Nothing in the list: the page explains where a download
                // comes from instead of showing empty cards.
                if self.rows.is_empty() {
                    let width = ui.available_width();
                    dashboard_card(ui, theme, width, 196.0, "Welcome", |ui| {
                        ui.label(
                            RichText::new("No download yet.")
                                .size(16.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Paste a download link to get started.")
                                .size(11.0)
                                .color(muted_color()),
                        );
                        ui.add_space(10.0);
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Add a URL").size(12.0).strong(),
                            ))
                            .clicked()
                        {
                            add_url = true;
                        }
                        ui.add_space(8.0);
                        for tip in [
                            "Use Add URL to download a file from the web.",
                            "Pause, resume and inspect transfers from the downloads list.",
                            "Search the list or choose a category to find your files.",
                        ] {
                            ui.label(
                                RichText::new(format!("·  {tip}"))
                                    .size(10.5)
                                    .color(muted_color()),
                            );
                        }
                    });
                    ui.add_space(14.0);
                    if add_url {
                        self.open_add();
                    }
                    if start_all {
                        self.start_all();
                    }
                    if pause_all {
                        self.pause_all();
                    }
                    return;
                }

                // The overview reads the same live download rows as the list.
                // Actions are deferred until after drawing so a transfer can
                // never be started merely by painting or reviewing the page.
                if pending > 0 {
                    egui::Frame::NONE
                        .fill(design::fade(amber(), 0.10))
                        .stroke(Stroke::new(1.0_f32, design::fade(amber(), 0.35)))
                        .corner_radius(10.0)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("{pending} waiting for approval"))
                                        .strong()
                                        .color(amber()),
                                );
                                ui.label(
                                    RichText::new("These transfers will not start until approved.")
                                        .size(11.0)
                                        .color(muted_color()),
                                );
                                if ui.button("Review").clicked() {
                                    review_pending = true;
                                }
                            });
                        });
                    ui.add_space(10.0);
                }

                if !recent.is_empty() {
                    let width = ui.available_width();
                    let height = 72.0 + recent.len() as f32 * 54.0;
                    dashboard_card(ui, theme, width, height, "Recent transfers", |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Your latest downloads · click a name for details")
                                    .size(11.0)
                                    .color(muted_color()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("View all").clicked() {
                                    open_all = true;
                                }
                            });
                        });
                        ui.add_space(5.0);
                        for download in &recent {
                            ui.push_id(download.id, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width((width - 172.0).max(100.0));
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(ellipsize(
                                                        &download.filename,
                                                        58,
                                                    ))
                                                    .size(12.0)
                                                    .strong()
                                                    .color(text_color()),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text(&download.filename)
                                            .clicked()
                                        {
                                            open_transfer = Some(download.id);
                                        }
                                        ui.add(
                                            egui::ProgressBar::new(download.fraction())
                                                .desired_width(ui.available_width())
                                                .desired_height(5.0),
                                        );
                                    });
                                    ui.vertical(|ui| {
                                        ui.set_min_width(110.0);
                                        ui.label(
                                            RichText::new(download.status.label())
                                                .size(10.5)
                                                .color(status_color(download.status)),
                                        );
                                        let label = recent_action_label(download.status);
                                        if ui.small_button(label).clicked() {
                                            if download.status == Status::PendingApproval {
                                                open_transfer = Some(download.id);
                                            } else {
                                                toggle_transfer = Some(download.id);
                                            }
                                        }
                                    });
                                });
                                ui.add_space(4.0);
                            });
                        }
                    });
                    ui.add_space(10.0);
                }

                // The live graph and the categories.
                let wide = (ui.available_width() * 0.58).max(280.0);
                let narrow = (ui.available_width() - wide - gap).max(190.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(wide, 156.0), Sense::hover());
                    draw_speed_card(ui.painter(), rect, &self.speed_history, speed_shown, theme);
                    ui.add_space(gap);
                    dashboard_card(ui, theme, narrow, 156.0, "By category", |ui| {
                        if data.categories.is_empty() {
                            ui.label(
                                RichText::new("Nothing in the list yet.")
                                    .size(11.0)
                                    .color(muted_color()),
                            );
                            return;
                        }
                        let biggest = data
                            .categories
                            .first()
                            .map(|entry| entry.1)
                            .unwrap_or(1)
                            .max(1);
                        for (category, size, count) in data.categories.iter().take(5) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(category.label().to_string())
                                        .size(10.5)
                                        .color(text_color()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {}",
                                            short_bytes(*size),
                                            count
                                        ))
                                        .size(9.5)
                                        .color(muted_color()),
                                    );
                                });
                            });
                            let (bar, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 4.0),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(bar, 2.0, card_border(theme));
                            let fraction = (*size as f32 / biggest as f32).clamp(0.02, 1.0);
                            let filled = Rect::from_min_size(
                                bar.min,
                                Vec2::new(bar.width() * fraction, bar.height()),
                            );
                            ui.painter().rect_filled(
                                filled,
                                2.0,
                                status_color_for_category(*category, theme),
                            );
                            ui.add_space(5.0);
                        }
                    });
                });
                ui.add_space(10.0);

                // The activity and the biggest files.
                ui.horizontal(|ui| {
                    dashboard_card(ui, theme, wide, 150.0, "Recent activity", |ui| {
                        if data.recent.is_empty() {
                            ui.label(
                                RichText::new("Nothing happened yet.")
                                    .size(11.0)
                                    .color(muted_color()),
                            );
                            return;
                        }
                        for (kind, text, when) in data.recent.iter().take(5) {
                            ui.horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(Vec2::new(9.0, 9.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 3.2, kind.color());
                                let text = if text.chars().count() > 46 {
                                    let short: String = text.chars().take(46).collect();
                                    format!("{short}…")
                                } else {
                                    text.clone()
                                };
                                ui.label(RichText::new(text).size(10.5).color(text_color()));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(when.as_str()).size(9.0).color(muted_color()),
                                    );
                                });
                            });
                        }
                    });
                    ui.add_space(gap);
                    dashboard_card(ui, theme, narrow, 150.0, "Biggest files", |ui| {
                        if data.largest.is_empty() {
                            ui.label(
                                RichText::new("No size known yet.")
                                    .size(11.0)
                                    .color(muted_color()),
                            );
                            return;
                        }
                        for (name, size) in data.largest.iter().take(5) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(name.as_str()).size(10.5).color(text_color()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(short_bytes(*size))
                                            .size(9.5)
                                            .color(muted_color()),
                                    );
                                });
                            });
                            ui.add_space(3.0);
                        }
                    });
                });
                ui.add_space(14.0);
            });

        if add_url {
            self.open_add();
        }
        if start_all {
            self.start_all();
        }
        if pause_all {
            self.pause_all();
        }
        if let Some(id) = toggle_transfer {
            self.toggle_row(id);
        }
        if open_all || review_pending || open_transfer.is_some() {
            self.view = View::Downloads;
            self.active_queue.clear();
            self.search.clear();
            self.filter = if review_pending {
                Filter::PendingApproval
            } else {
                Filter::All
            };
            if let Some(id) = open_transfer {
                self.select_only(id);
                self.prefs.show_details = true;
                self.dirty = true;
            }
        }
    }

    /// A thin banner under the toolbar when a newer version exists.
    fn draw_update_banner(&mut self, ctx: &egui::Context) {
        if self.update_note.is_empty() {
            return;
        }
        egui::TopBottomPanel::top("update_banner")
            .frame(egui::Frame::NONE.fill(accent().gamma_multiply(0.16)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("↻").size(14.0).strong().color(accent()));
                    ui.label(
                        RichText::new(&self.update_note)
                            .size(11.5)
                            .color(text_color()),
                    );
                    if !self.update_url.is_empty() && ui.button("Download update").clicked() {
                        let url = self.update_url.clone();
                        let _ = crate::update::open_url(&url);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("✕").clicked() {
                            self.update_note.clear();
                        }
                    });
                });
            });
    }

    fn draw_status(&mut self, ctx: &egui::Context) {
        let locale = self.prefs.locale;
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(30.0) // --statusbar-h
            .frame(egui::Frame::NONE.fill(status_bar_fill(self.prefs.theme)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter();
                // The top edge of the bar is the rim of the glass in Prism
                // (`edge-top`): a hairline and the key light above it.
                painter.line_segment(
                    [
                        egui::pos2(rect.left(), rect.top() + 0.5),
                        egui::pos2(rect.right(), rect.top() + 0.5),
                    ],
                    Stroke::new(
                        1.0_f32,
                        if self.prefs.theme == Theme::Dark {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                        } else {
                            Color32::from_rgba_unmultiplied(16, 20, 40, 14)
                        },
                    ),
                );
                let active = self.active_count();
                let queued = self.count_for_queue(Filter::Queued);
                let note = if self
                    .note_until
                    .map(|until| until > Instant::now())
                    .unwrap_or(false)
                    && !self.status_note.is_empty()
                {
                    self.status_note.clone()
                } else if active > 0 {
                    format!(
                        "{} {} {}",
                        locale.tr("downloading"),
                        active,
                        if active == 1 { "file" } else { "files" }
                    )
                } else {
                    locale.tr("ready").to_string()
                };
                let speed: f64 = self.rows.iter().map(|r| r.d.speed).sum();
                let left = format!("{note}    |    {queued} {}", locale.tr("queued"));
                // The limit that is in force now (the schedule of the clock
                // can be the one that gives it).
                let per_file = self.schedule_limit_kbps();
                let limit = match (per_file, self.prefs.speed_limit_total_kbps) {
                    (0, 0) => locale.tr("no_limit").to_string(),
                    (per, 0) => format!(
                        "{} {}",
                        format_speed(per as f64 * 1024.0),
                        locale.tr("per_file")
                    ),
                    (0, total) => format!(
                        "{} {}",
                        format_speed(total as f64 * 1024.0),
                        locale.tr("in_total")
                    ),
                    (per, total) => format!(
                        "{} {} / {} {}",
                        format_speed(per as f64 * 1024.0),
                        locale.tr("per_file"),
                        format_speed(total as f64 * 1024.0),
                        locale.tr("in_total")
                    ),
                };
                // The schedule of the clock is shown when it is on.
                let limit = if self.schedule_is_busy() {
                    format!("{limit} (busy hours)")
                } else if self.prefs.speed_schedule.enabled {
                    format!("{limit} (free hours)")
                } else {
                    limit
                };
                // The free space of the folder the files go to, the way IDM
                // and Prism put it in their status bar: the number a user
                // checks before starting a large download.
                let free = free_space(&self.prefs.default_folder);
                let right = match free {
                    Some(bytes) => format!(
                        "{} free     |     {}     |     {} {}     |     {}",
                        short_bytes(bytes),
                        format_speed(speed),
                        self.prefs.max_concurrent,
                        locale.tr("at_a_time"),
                        limit
                    ),
                    None => format!(
                        "{}     |     {} {}     |     {}",
                        format_speed(speed),
                        self.prefs.max_concurrent,
                        locale.tr("at_a_time"),
                        limit
                    ),
                };
                painter.text(
                    egui::pos2(rect.left() + 14.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    left,
                    FontId::proportional(11.5),
                    muted_color(),
                );
                painter.text(
                    egui::pos2(rect.right() - 126.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    right,
                    FontId::proportional(11.5),
                    muted_color(),
                );
                // The limit is a control, not only a number: clicking it opens
                // the same presets as the toolbar (Prism's `StatusBar.tsx`
                // does exactly this for its `openLimitMenu`).
                let limit_width = (limit.chars().count() as f32 * 6.0).clamp(70.0, 220.0);
                let limit_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - 126.0 - limit_width, rect.top() + 1.0),
                    Vec2::new(limit_width, rect.height() - 2.0),
                );
                let limit_hit =
                    ui.interact(limit_rect, ui.id().with("status-limit"), Sense::click());
                if limit_hit.hovered() {
                    ui.painter()
                        .rect_filled(limit_rect, 5.0, soft_tint(text_color(), 0.07));
                }
                if limit_hit.clicked() {
                    self.show_limit_menu = !self.show_limit_menu;
                }
                // The theme switch, at the far right of the bar.
                let theme_rect = Rect::from_min_max(
                    egui::pos2(rect.right() - 108.0, rect.top() + 2.0),
                    egui::pos2(rect.right() - 14.0, rect.bottom() - 2.0),
                );
                let theme_hit =
                    ui.interact(theme_rect, ui.id().with("status-theme"), Sense::click());
                let label = match self.prefs.theme {
                    Theme::Light => "Theme: dark",
                    Theme::Dark => "Theme: light",
                };
                if theme_hit.hovered() {
                    ui.painter()
                        .rect_filled(theme_rect, 6.0, soft_tint(text_color(), 0.08));
                }
                ui.painter().text(
                    theme_rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(10.5),
                    if theme_hit.hovered() {
                        text_color()
                    } else {
                        muted_color()
                    },
                );
                if theme_hit.clicked() {
                    self.prefs.theme = match self.prefs.theme {
                        Theme::Light => Theme::Dark,
                        Theme::Dark => Theme::Light,
                    };
                    apply_style(ctx, self.prefs.theme);
                    self.dirty = true;
                }
            });
    }

    /// The presets of the speed limit, opened from the status bar.
    ///
    /// The same numbers as the toolbar's menu; the toolbar keeps its own
    /// because a menu of a toolbar button cannot be opened from the bar.
    fn draw_limit_menu(&mut self, ctx: &egui::Context) {
        if !self.show_limit_menu {
            return;
        }
        let mut chosen: Option<u32> = None;
        let mut close = false;
        egui::Area::new(egui::Id::new("limit_menu"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-120.0, -40.0))
            .show(ctx, |ui| {
                egui::Frame::popup(&ctx.style()).show(ui, |ui| {
                    ui.set_min_width(170.0);
                    ui.label(
                        RichText::new("Limit all the downloads together")
                            .size(10.5)
                            .strong()
                            .color(muted_color()),
                    );
                    for (label, kbps) in [
                        ("No limit", 0u32),
                        ("256 KB/s", 256),
                        ("512 KB/s", 512),
                        ("1 MB/s", 1024),
                        ("2 MB/s", 2048),
                        ("5 MB/s", 5120),
                        ("10 MB/s", 10240),
                    ] {
                        let chosen_now = self.prefs.speed_limit_total_kbps == kbps;
                        if ui.selectable_label(chosen_now, label).clicked() {
                            chosen = Some(kbps);
                        }
                    }
                });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if let Some(kbps) = chosen {
            self.prefs.speed_limit_total_kbps = kbps;
            self.apply_speed_limits();
            self.dirty = true;
            self.set_note(if kbps == 0 {
                "No speed limit.".to_string()
            } else {
                format!("Every download together: {} KB/s.", kbps)
            });
            close = true;
        }
        if close {
            self.show_limit_menu = false;
        }
    }

    fn draw_details(&mut self, ctx: &egui::Context) {
        let selected = self.selected_download();
        let mut action: Option<(RowAction, u64)> = None;
        egui::TopBottomPanel::bottom("details_panel")
            .exact_height(128.0)
            .frame(
                egui::Frame::NONE
                    .fill(toolbar_fill(self.prefs.theme))
                    .inner_margin(Margin::symmetric(18, 10)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left(), rect.top()),
                        egui::pos2(rect.right(), rect.top()),
                    ],
                    Stroke::new(1.0_f32, card_border(self.prefs.theme)),
                );
                let Some(d) = &selected else {
                    ui.add_space(18.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Select a download to see its details")
                                .size(13.0)
                                .color(muted_color()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Add a web address, or pick one from the list above.")
                                .size(11.0)
                                .color(Color32::from_rgb(0x8A, 0x95, 0xA6)),
                        );
                    });
                    return;
                };

                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                    paint_file_icon(ui.painter(), icon_rect, d.category, &d.filename, 46.0);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 235.0).max(220.0));
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new(&d.filename)
                                .size(15.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(d.status.label())
                                    .size(11.5)
                                    .strong()
                                    .color(status_color(d.status)),
                            );
                            ui.label(RichText::new("•").size(11.0).color(muted_color()));
                            ui.label(
                                RichText::new(engine::describe_size(
                                    d.downloaded_bytes,
                                    d.total_bytes,
                                ))
                                .size(11.5)
                                .color(muted_color()),
                            );
                            if d.speed > 1.0 {
                                ui.label(RichText::new("•").size(11.0).color(muted_color()));
                                ui.label(
                                    RichText::new(format_speed(d.speed))
                                        .size(11.5)
                                        .color(accent()),
                                );
                            }
                            if d.status == Status::Downloading && self.prefs.connections > 1 {
                                ui.label(RichText::new("•").size(11.0).color(muted_color()));
                                ui.label(
                                    RichText::new(format!(
                                        "{} parallel pieces",
                                        self.prefs.connections
                                    ))
                                    .size(11.0)
                                    .color(muted_color()),
                                );
                            }
                        });
                        let url = ellipsize(&d.url, 92);
                        ui.label(
                            RichText::new(format!("Address: {url}"))
                                .size(11.0)
                                .color(muted_color()),
                        )
                        .on_hover_text(&d.url);
                        let saved = ellipsize(&format!("{}\\{}", d.folder, d.filename), 86);
                        ui.label(
                            RichText::new(format!("Saved to: {saved}"))
                                .size(11.0)
                                .color(muted_color()),
                        )
                        .on_hover_text(d.path().to_string_lossy());
                        ui.add_space(6.0);
                        let width = ui.available_width().max(120.0);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(width, 9.0), Sense::hover());
                        paint_progress(
                            ui.painter(),
                            bar_rect,
                            d.fraction(),
                            d.status,
                            9.0,
                            self.prefs.theme,
                            ui.input(|input| input.time) as f32,
                        );
                        ui.add_space(2.0);
                        let detail = if d.status == Status::Error {
                            d.error
                                .clone()
                                .unwrap_or_else(|| "The download failed.".to_string())
                        } else if !d.description.trim().is_empty() {
                            d.description.clone()
                        } else {
                            format!("{}% complete", (d.fraction() * 100.0).round() as u32)
                        };
                        ui.label(RichText::new(ellipsize(&detail, 100)).size(10.5).color(
                            if d.status == Status::Error {
                                red()
                            } else {
                                MUTED
                            },
                        ));
                    });

                    ui.with_layout(Layout::top_down(Align::RIGHT), |ui| {
                        ui.horizontal(|ui| {
                            if action_button(
                                ui,
                                if d.status == Status::Downloading {
                                    "Pause"
                                } else if d.status == Status::Complete {
                                    "Open file"
                                } else {
                                    "Resume"
                                },
                                true,
                                88.0,
                            ) {
                                action = Some((
                                    if d.status == Status::Complete {
                                        RowAction::OpenFile
                                    } else {
                                        RowAction::ToggleRun
                                    },
                                    d.id,
                                ));
                            }
                            if action_button(ui, "Open folder", true, 92.0) {
                                action = Some((RowAction::OpenFolder, d.id));
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if action_button(ui, "Copy link", true, 88.0) {
                                action = Some((RowAction::CopyLink, d.id));
                            }
                            if action_button(ui, "Remove", true, 92.0) {
                                action = Some((RowAction::Remove, d.id));
                            }
                        });
                    });
                });
            });

        if let Some((row_action, id)) = action {
            match row_action {
                RowAction::OpenFile => {
                    if let Some(index) = self.index_of(id) {
                        let path = self.rows[index].d.path();
                        if let Err(message) = engine::open_file(&path) {
                            self.set_note(message);
                        }
                    }
                }
                RowAction::OpenFolder => {
                    if let Some(index) = self.index_of(id) {
                        let path = self.rows[index].d.path();
                        engine::open_in_explorer(&path, true);
                    }
                }
                RowAction::CopyLink => {
                    if let Some(index) = self.index_of(id) {
                        ctx.copy_text(self.rows[index].d.url.clone());
                        self.set_note("Address copied to the clipboard.");
                    }
                }
                RowAction::ToggleRun => self.toggle_row(id),
                RowAction::Remove => self.confirm_remove = Some(id),
            }
        }
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut chosen = None;
        let mut new_queue = false;
        let mut new_queue_name = String::new();
        let locale = self.prefs.locale;
        egui::SidePanel::left("categories_panel")
            .exact_width(236.0) // --sidebar-w
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(sidebar_fill(self.prefs.theme == Theme::Dark))
                    .inner_margin(Margin::symmetric(12, 12)),
            )
            .show(ctx, |ui| {
                // The edge of the glass panel, facing the content: a hairline
                // that is a little stronger at the top, where the light is.
                let panel = ui.max_rect();
                let edge = panel.right() - 0.5;
                let dark = self.prefs.theme == Theme::Dark;
                for (from, to, alpha) in [(0.0, 0.35, 16u8), (0.35, 0.75, 10), (0.75, 1.0, 6)] {
                    let top = panel.top() + panel.height() * from;
                    let bottom = panel.top() + panel.height() * to;
                    ui.painter().line_segment(
                        [egui::pos2(edge, top), egui::pos2(edge, bottom)],
                        Stroke::new(
                            1.0_f32,
                            if dark {
                                Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
                            } else {
                                Color32::from_rgba_unmultiplied(16, 20, 40, alpha)
                            },
                        ),
                    );
                }
                ui.add_space(4.0);
                let dashboard_open = self.view == View::Dashboard;
                if view_tab(ui, self.prefs.theme, "Dashboard", dashboard_open) {
                    self.view = View::Dashboard;
                }
                if view_tab(ui, self.prefs.theme, "Downloads", !dashboard_open) {
                    self.view = View::Downloads;
                }
                ui.add_space(12.0);
                ui.label(
                    RichText::new(locale.tr("categories").to_uppercase())
                        .size(9.5)
                        .strong()
                        .color(Color32::from_rgb(0x7C, 0x89, 0x9C)),
                );
                ui.add_space(6.0);
                let all = self.count_for_queue(Filter::All);
                if category_row(
                    ui,
                    locale.tr("all_downloads"),
                    all,
                    self.filter == Filter::All,
                    None,
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::All);
                }
                let unfinished = self.count_for_queue(Filter::Unfinished);
                if category_row(
                    ui,
                    locale.tr("unfinished"),
                    unfinished,
                    self.filter == Filter::Unfinished,
                    Some(accent()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Unfinished);
                }
                let finished = self.count_for_queue(Filter::Finished);
                if category_row(
                    ui,
                    locale.tr("finished"),
                    finished,
                    self.filter == Filter::Finished,
                    Some(green()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Finished);
                }
                let queued = self.count_for_queue(Filter::Queued);
                if category_row(
                    ui,
                    locale.tr("queued"),
                    queued,
                    self.filter == Filter::Queued,
                    Some(amber()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Queued);
                }
                let failed = self.count_for_queue(Filter::Failed);
                if category_row(
                    ui,
                    "Failed",
                    failed,
                    self.filter == Filter::Failed,
                    Some(red()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Failed);
                }
                let big = self.count_for_queue(Filter::Big);
                if category_row(
                    ui,
                    "Big files",
                    big,
                    self.filter == Filter::Big,
                    Some(accent()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Big);
                }
                let today = self.count_for_queue(Filter::Today);
                if category_row(
                    ui,
                    "Today",
                    today,
                    self.filter == Filter::Today,
                    Some(green()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Today);
                }
                let important = self.count_for_queue(Filter::Priority(Priority::High));
                if category_row(
                    ui,
                    "Important",
                    important,
                    self.filter == Filter::Priority(Priority::High),
                    Some(red()),
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Priority(Priority::High));
                }
                let history = self.count_for_queue(Filter::Archived);
                if category_row(
                    ui,
                    "History",
                    history,
                    self.filter == Filter::Archived,
                    None,
                    self.prefs.theme,
                ) {
                    chosen = Some(Filter::Archived);
                }

                // --- the lists (the queues) ---------------------------------
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("LISTS")
                            .size(9.5)
                            .strong()
                            .color(Color32::from_rgb(0x7C, 0x89, 0x9C)),
                    );
                    if ui
                        .add(
                            egui::Button::new(RichText::new("+").size(11.0).color(accent()))
                                .frame(false),
                        )
                        .on_hover_text("Make a new list")
                        .clicked()
                    {
                        new_queue = true;
                    }
                });
                ui.add_space(6.0);
                if new_queue {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut new_queue_name)
                                .hint_text("Name of the list")
                                .desired_width(120.0),
                        );
                        if ui.button("Add").clicked() {
                            new_queue = false;
                            let name = new_queue_name.trim().to_string();
                            if !name.is_empty() && !self.prefs.queues.iter().any(|q| q.name == name)
                            {
                                self.prefs.queues.push(Queue::new(&name));
                                self.dirty = true;
                            }
                            new_queue_name.clear();
                        }
                    });
                }
                for (qindex, queue) in self.prefs.queues.clone().into_iter().enumerate() {
                    let count = self.rows.iter().filter(|r| r.d.queue == queue.name).count();
                    let selected = self.active_queue == queue.name;
                    ui.horizontal(|ui| {
                        // A play/pause glyph toggles whether this list starts downloads.
                        // The first list (default) always stays enabled.
                        let can_toggle = qindex != 0;
                        let glyph = if queue.enabled {
                            "\u{25B6}"
                        } else {
                            "\u{23F8}"
                        };
                        if ui
                            .add_enabled(can_toggle, egui::Button::new(glyph).small())
                            .clicked()
                        {
                            if let Some(q) = self.prefs.queues.get_mut(qindex) {
                                q.enabled = !q.enabled;
                                if qindex == 0 {
                                    q.enabled = true;
                                }
                                self.dirty = true;
                            }
                        }
                        if category_row(
                            ui,
                            &queue.name,
                            count,
                            selected,
                            Some(accent()),
                            self.prefs.theme,
                        ) {
                            self.active_queue = if selected {
                                String::new()
                            } else {
                                queue.name.clone()
                            };
                            self.filter = Filter::All;
                        }
                    });
                }

                ui.add_space(14.0);
                ui.label(
                    RichText::new("FILE TYPES")
                        .size(9.5)
                        .strong()
                        .color(Color32::from_rgb(0x7C, 0x89, 0x9C)),
                );
                ui.add_space(6.0);
                for category in Category::ALL {
                    let filter = Filter::Category(category);
                    let count = self.count_for(filter);
                    if category_row(
                        ui,
                        category.label(),
                        count,
                        self.filter == filter,
                        Some(category_color(category)),
                        self.prefs.theme,
                    ) {
                        chosen = Some(filter);
                    }
                }

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(8.0);
                    let folder = self.prefs.default_folder.clone();
                    let name = Path::new(&folder)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| folder.clone());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Saving to").size(10.0).color(muted_color()));
                        ui.label(RichText::new(name).size(10.0).strong().color(text_color()))
                            .on_hover_text(folder);
                    });
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Change folder").size(10.0).color(accent()),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        self.show_options = true;
                    }
                });
            });
        chosen.map(Action::SetFilter)
    }

    fn draw_main(&mut self, ctx: &egui::Context) {
        let visible = self.visible_indices();
        let total = self.rows.len();
        let mut clicked: Option<(u64, bool, bool)> = None;
        let mut checked: Vec<u64> = Vec::new();
        let mut double: Option<u64> = None;
        let mut add_clicked = false;
        let mut menu_action: Option<(u64, RowMenu)> = None;
        let mut sort_click: Option<SortKey> = None;
        // The buttons that appear over a hovered row.
        let mut hover_toggle: Option<u64> = None;
        let mut hover_remove: Option<u64> = None;
        let mut hover_folder: Option<u64> = None;
        // The rects of the visible rows, filled while they are drawn: the
        // drag-select below needs them, and the ScrollArea only knows its
        // offset after the frame.
        let mut row_rects: Vec<(u64, Rect)> = Vec::new();

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(toolbar_fill(self.prefs.theme)))
            .show(ctx, |ui| {
                if self.view == View::Dashboard {
                    self.draw_dashboard_page(ui);
                    return;
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(self.filter.title())
                                .size(19.0)
                                .strong()
                                .color(text_color()),
                        );
                        let count_text = if visible.len() == total {
                            format!("{total} download{}", if total == 1 { "" } else { "s" })
                        } else {
                            format!("{} of {} downloads", visible.len(), total)
                        };
                        ui.label(RichText::new(count_text).size(11.0).color(muted_color()));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(18.0);
                        let search = ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Search downloads")
                                .desired_width(190.0),
                        );
                        if search.changed() {
                            self.dirty = true;
                        }
                        if self.focus_search {
                            search.request_focus();
                            self.focus_search = false;
                        }
                        if !self.search.is_empty()
                            && ui
                                .add(egui::Button::new(RichText::new("x").size(11.0)).frame(false))
                                .on_hover_text("Clear search")
                                .clicked()
                        {
                            self.search.clear();
                        }
                        ui.label(RichText::new("Search").size(11.0).color(muted_color()));
                    });
                });
                ui.add_space(10.0);
                ui.painter().line_segment(
                    [
                        egui::pos2(ui.max_rect().left(), ui.cursor().top()),
                        egui::pos2(ui.max_rect().right(), ui.cursor().top()),
                    ],
                    Stroke::new(1.0_f32, GRID),
                );
                ui.add_space(1.0);

                // The captures that wait for a yes/no. They come first, they
                // say where they came from, and neither Start All nor the
                // queue can touch them: this strip is the only way in.
                let waiting = self.pending_approvals();
                if !waiting.is_empty() {
                    let mut approve: Option<u64> = None;
                    let mut reject: Option<u64> = None;
                    let mut approve_all = false;
                    let mut reject_all = false;
                    egui::Frame::NONE
                        .fill(design::fade(amber(), 0.10))
                        .stroke(Stroke::new(1.0_f32, design::fade(amber(), 0.35)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({})",
                                        self.tr("pending_approval"),
                                        waiting.len()
                                    ))
                                    .strong()
                                    .color(amber()),
                                );
                                ui.label(
                                    RichText::new(self.tr("pending_help"))
                                        .size(11.0)
                                        .color(muted_color()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button(self.tr("approve_all")).clicked() {
                                        approve_all = true;
                                    }
                                    if ui.button(self.tr("reject_all")).clicked() {
                                        reject_all = true;
                                    }
                                });
                            });
                            // One line per capture, with its own two buttons:
                            // the decision stays per file unless the user
                            // presses "approve all" above. The lines are a
                            // snapshot, so the buttons do not borrow the list
                            // that the answer is about to change.
                            let lines: Vec<(u64, String, String)> = waiting
                                .iter()
                                .take(5)
                                .filter_map(|id| {
                                    self.rows.iter().find(|r| r.d.id == *id).map(|row| {
                                        (row.d.id, row.d.filename.clone(), row.d.url.clone())
                                    })
                                })
                                .collect();
                            for (id, filename, url) in lines {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(ellipsize(&filename, 48))
                                            .size(11.5)
                                            .color(text_color()),
                                    );
                                    ui.label(
                                        RichText::new(ellipsize(&url, 60))
                                            .size(10.0)
                                            .color(muted_color()),
                                    );
                                    if ui.small_button(self.tr("approve")).clicked() {
                                        approve = Some(id);
                                    }
                                    if ui.small_button(self.tr("reject")).clicked() {
                                        reject = Some(id);
                                    }
                                });
                            }
                        });
                    if approve_all {
                        for id in &waiting {
                            self.approve_row(*id);
                        }
                    } else if let Some(id) = approve {
                        self.approve_row(id);
                    }
                    if reject_all {
                        for id in &waiting {
                            self.reject_row(*id);
                        }
                    } else if let Some(id) = reject {
                        self.reject_row(id);
                    }
                    ui.add_space(6.0);
                }

                if self.rows.is_empty() {
                    draw_empty_state(ui, &mut add_clicked, self.prefs.theme, self.prefs.locale);
                    return;
                }
                if visible.is_empty() {
                    ui.add_space(70.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("No downloads match this view")
                                .size(14.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Try another category or clear the search.")
                                .size(11.5)
                                .color(muted_color()),
                        );
                        ui.add_space(10.0);
                        if !self.search.trim().is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Nothing matches \"{}\"",
                                    self.search.trim()
                                ))
                                .size(11.0)
                                .color(card_muted(self.prefs.theme)),
                            );
                            ui.add_space(6.0);
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Show all downloads").clicked() {
                                self.filter = Filter::All;
                                self.active_queue.clear();
                                self.search.clear();
                            }
                            if !self.search.trim().is_empty()
                                && ui.button("Clear the search").clicked()
                            {
                                self.search.clear();
                            }
                        });
                    });
                    return;
                }

                // Ctrl+A takes every row the view shows; Ctrl+C copies their
                // addresses (the two keys a file list answers to).
                if self.select_all_visible {
                    self.select_all_visible = false;
                    self.selection = visible.iter().map(|index| self.rows[*index].d.id).collect();
                    self.select_anchor = self.selection.last().copied();
                }
                if self.copy_selected {
                    self.copy_selected = false;
                    let links: Vec<String> = visible
                        .iter()
                        .map(|index| &self.rows[*index])
                        .filter(|row| self.selection.contains(&row.d.id))
                        .map(|row| row.d.url.clone())
                        .collect();
                    if links.is_empty() {
                        self.set_note("Select a download first.");
                    } else {
                        self.clipboard_set(links.join("\n"));
                        self.set_note(format!("{} address(es) copied.", links.len()));
                    }
                }
                let (header_rect, header_response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.0), Sense::click());
                if header_response.clicked() {
                    if let Some(pos) = header_response.interact_pointer_pos() {
                        sort_click = columns(
                            header_rect.shrink2(Vec2::new(12.0, 0.0)),
                            &self.prefs.columns,
                        )
                        .sort_at(pos.x);
                    }
                }
                let sort_hint = format!(
                    "Sorted by {} ({}). Click a column to change it.",
                    self.sort.label(),
                    if self.sort_asc {
                        "ascending"
                    } else {
                        "descending"
                    }
                );
                let header_response = header_response.on_hover_text(sort_hint);
                let _ = header_response;
                paint_table_header(
                    ui.painter(),
                    header_rect,
                    self.sort,
                    self.sort_asc,
                    self.prefs.theme,
                    &self.prefs.columns,
                    self.prefs.locale,
                );

                set_row_height(self.prefs.density.row_height());
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (position, index) in visible.iter().enumerate() {
                            let row = &self.rows[*index];
                            let is_selected = self.selection.contains(&row.d.id);
                            // The small picture of an image file: it is read
                            // once and kept.
                            let thumb =
                                if self.prefs.show_thumbnails && row.d.status == Status::Complete {
                                    self.thumbs.get(&row.d.path())
                                } else {
                                    None
                                };
                            let hit = draw_download_row(
                                ui,
                                row,
                                is_selected,
                                position % 2 == 1,
                                self.prefs.theme,
                                &self.prefs.columns,
                                thumb.as_ref(),
                            );
                            let row_rect = Rect::from_min_size(
                                ui.cursor().min,
                                Vec2::new(ui.available_width(), row_height()),
                            );
                            row_rects.push((row.d.id, row_rect));
                            if hit.check_clicked {
                                checked.push(row.d.id);
                            } else if hit.clicked {
                                clicked = Some((row.d.id, hit.ctrl, hit.shift));
                            }
                            if hit.double_clicked {
                                double = Some(row.d.id);
                            }
                            if let Some(menu) = hit.menu {
                                menu_action = Some((row.d.id, menu));
                            }
                            match hit.action {
                                Some(HoverAction::Toggle) => hover_toggle = Some(row.d.id),
                                Some(HoverAction::Remove) => hover_remove = Some(row.d.id),
                                Some(HoverAction::Folder) => hover_folder = Some(row.d.id),
                                None => {}
                            }
                        }
                        ui.add_space(12.0);
                    });

                // Dragging over the rows selects them, the way a file list
                // does (Prism's `DownloadTable.tsx`). The gesture is read from
                // the pointer after the rows were drawn, so `row_rects` is
                // complete and `self` is no longer borrowed by the scroll area.
                let (down, delta, shift) = ui.input(|input| {
                    (
                        input.pointer.primary_down(),
                        input.pointer.delta(),
                        input.modifiers.shift,
                    )
                });
                let hover = ui.input(|input| input.pointer.hover_pos());
                if down && delta != Vec2::ZERO && !shift {
                    if let Some(pos) = hover {
                        for (id, rect) in &row_rects {
                            if rect.contains(pos) && !self.selection.contains(id) {
                                self.selection.push(*id);
                            }
                        }
                    }
                }
            });

        if let Some(key) = sort_click {
            if self.sort == key {
                self.sort_asc = !self.sort_asc;
            } else {
                self.sort = key;
                self.sort_asc = true;
            }
        }
        if let Some((id, menu)) = menu_action {
            match menu {
                RowMenu::OpenFile => {
                    if let Some(index) = self.index_of(id) {
                        let path = self.rows[index].d.path();
                        if let Err(message) = engine::open_file(&path) {
                            self.set_note(message);
                        }
                    }
                }
                RowMenu::OpenFolder => {
                    if let Some(index) = self.index_of(id) {
                        let path = self.rows[index].d.path();
                        engine::open_in_explorer(&path, true);
                    }
                }
                RowMenu::CopyLink => {
                    if let Some(index) = self.index_of(id) {
                        let url = self.rows[index].d.url.clone();
                        ctx.copy_text(url.clone());
                        // The app copied the link itself: do not offer it.
                        self.clipboard.ignore(&url);
                        self.set_note("Address copied to the clipboard.");
                    }
                }
                RowMenu::ToggleRun => self.toggle_row(id),
                RowMenu::SetPriority(priority) => {
                    if let Some(index) = self.index_of(id) {
                        self.rows[index].d.priority = priority;
                        self.dirty = true;
                        self.set_note(format!(
                            "{} is now a {} priority download.",
                            self.rows[index].d.filename,
                            priority.label().to_ascii_lowercase()
                        ));
                    }
                }
                RowMenu::SetLimit(kbps) => {
                    if let Some(index) = self.index_of(id) {
                        self.rows[index].d.speed_limit_kbps = kbps;
                        self.dirty = true;
                        // The download that is running follows at once.
                        if let Some(rt) = &self.rows[index].rt {
                            rt.set_limit_kbps(if kbps > 0 {
                                kbps
                            } else {
                                self.prefs.speed_limit_kbps
                            });
                        }
                        let text = if kbps > 0 {
                            format!("{} KB/s", kbps)
                        } else {
                            "the limit of the app".to_string()
                        };
                        self.set_note(format!("The limit of this file is now {text}."));
                    }
                }
                RowMenu::ScheduleLater => {
                    // Stop the live worker first, then schedule; the poll loop
                    // must not flip it back to Downloading while scheduled.
                    // (File Info > Options has the precise start time; this is a
                    // one-hour shortcut. +3600 seconds.)
                    self.pause_specific(id);
                    if let Some(index) = self.index_of(id) {
                        self.rows[index].d.scheduled_at = Some(now_seconds() + 3600);
                        self.rows[index].d.status = Status::Paused;
                        self.rows[index].d.speed = 0.0;
                        self.dirty = true;
                        self.set_note("The download starts in one hour.");
                    }
                }
                RowMenu::FileInfo => self.open_file_info(id),
                RowMenu::TransferWindow => self.transfer_id = Some(id),
                RowMenu::MoveUp => self.move_row(id, -1),
                RowMenu::MoveDown => self.move_row(id, 1),
                RowMenu::MoveTop => self.move_to_top(id),
                RowMenu::Remove => self.confirm_remove = Some(id),
                RowMenu::RefreshAddress => self.refresh_address(id),
            }
        }
        for id in checked {
            if let Some(at) = self.selection.iter().position(|x| *x == id) {
                self.selection.remove(at);
            } else {
                self.selection.push(id);
            }
            self.select_anchor = Some(id);
        }
        if let Some((id, ctrl, shift)) = clicked {
            let (selection, anchor) = Self::select_click(
                &visible,
                &self.rows,
                &self.selection,
                self.select_anchor,
                id,
                ctrl,
                shift,
            );
            self.selection = selection;
            self.select_anchor = anchor;
        }
        if let Some(id) = double {
            self.select_only(id);
            self.toggle_row(id);
        }
        // The buttons of a hovered row: they act on the row they belong to and
        // do not change the selection.
        if let Some(id) = hover_toggle {
            self.toggle_row(id);
        }
        if let Some(id) = hover_remove {
            self.confirm_remove = Some(id);
        }
        if let Some(id) = hover_folder {
            self.open_row_folder(id);
        }
        if add_clicked {
            self.open_add();
        }
    }

    fn draw_dialogs(&mut self, ctx: &egui::Context) {
        self.draw_add_dialog(ctx);
        self.draw_options_dialog(ctx);
        self.draw_browser_dialog(ctx);
        self.draw_scheduler_dialog(ctx);
        self.draw_grabber_dialog(ctx);
        self.draw_media_sniffer_dialog(ctx);
        self.draw_about_dialog(ctx);
        self.draw_whats_new(ctx);
        self.draw_transfer_dialog(ctx);
        self.draw_complete_dialog(ctx);
        self.draw_file_info_dialog(ctx);
        self.draw_stats_dialog(ctx);
        self.draw_duplicate_dialog(ctx);
        self.draw_remove_dialog(ctx);
        self.draw_remove_many_dialog(ctx);
        self.draw_post_banner(ctx);
        self.draw_onboarding(ctx);
        self.draw_link_prompt(ctx);
        self.draw_notices(ctx);
        self.draw_toasts(ctx);
        self.draw_transfer_window(ctx);
    }

    /// The transfer window: the progress of one download with its connections,
    /// the way the progress dialog of IDM looks.
    fn draw_transfer_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.transfer_id else {
            return;
        };
        let Some(index) = self.index_of(id) else {
            self.transfer_id = None;
            return;
        };
        let d = self.rows[index].d.clone();
        let segments = self.rows[index].segments.clone();
        let theme = self.prefs.theme;
        let mut open = true;
        let mut close_clicked = false;
        let mut toggle = false;
        let mut folder = false;
        let mut remove = false;
        let mut open_file = false;
        let complete = d.status == Status::Complete;
        egui::Window::new(self.tr("transfer_window"))
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(&d.filename)
                        .size(13.5)
                        .strong()
                        .color(text_color()),
                );
                ui.label(RichText::new(&d.url).size(10.0).color(muted_color()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let color = status_color(d.status);
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, color);
                    ui.label(RichText::new(d.status.label()).size(11.5).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(engine::describe_size(d.downloaded_bytes, d.total_bytes))
                                .size(11.0)
                                .color(muted_color()),
                        );
                    });
                });
                ui.add_space(5.0);
                let (bar, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
                paint_progress(
                    ui.painter(),
                    bar,
                    d.fraction(),
                    d.status,
                    12.0,
                    theme,
                    ui.input(|input| input.time) as f32,
                );
                // The map of the pieces, as the connections draw it.
                if segments.len() > 1 {
                    let (map, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
                    paint_segment_map(ui.painter(), map, &segments);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format_speed(d.speed)).size(11.0).color(
                        if d.status == Status::Downloading {
                            accent()
                        } else {
                            muted_color()
                        },
                    ));
                    ui.label(
                        RichText::new(format!(
                            "| {} left",
                            d.eta_seconds()
                                .map(format_eta)
                                .unwrap_or_else(|| "-".to_string())
                        ))
                        .size(11.0)
                        .color(muted_color()),
                    );
                    ui.label(
                        RichText::new(format!("| {} part(s)", segments.len().max(1)))
                            .size(11.0)
                            .color(muted_color()),
                    );
                });
                // The lanes of the connections (Prism's graph, one line per
                // part): a numbered lane, its beam, and what it carries.
                if segments.len() > 1 {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (number, segment) in segments.iter().enumerate() {
                                connection_lane(ui, number, segment);
                            }
                        });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if complete {
                        if action_button(ui, "Open file", true, 104.0) {
                            open_file = true;
                        }
                    } else {
                        let running = matches!(d.status, Status::Downloading | Status::Queued);
                        if action_button(ui, if running { "Pause" } else { "Resume" }, false, 96.0)
                        {
                            toggle = true;
                        }
                    }
                    if action_button(ui, "Open folder", false, 110.0) {
                        folder = true;
                    }
                    if action_button(ui, "Remove", false, 96.0) {
                        remove = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if action_button(ui, "Close", false, 88.0) {
                            close_clicked = true;
                        }
                    });
                });
            });
        if toggle {
            self.toggle_row(id);
        }
        if folder {
            self.open_row_folder(id);
        }
        if remove {
            self.confirm_remove = Some(id);
        }
        if open_file {
            if let Some(index) = self.index_of(id) {
                let path = self.rows[index].d.path();
                if let Err(message) = engine::open_file(&path) {
                    self.set_note(message);
                }
            }
        }
        if close_clicked || !open {
            self.transfer_id = None;
        }
    }

    /// The activity centre: the recent events of the app (captures, finished
    /// downloads, failures), newest first.
    /// The countdown before the machine does something by itself.
    ///
    /// Prism shows this banner above its queue when a post-action is armed
    /// (`PostActionBanner.tsx`): a tinted strip, the sentence, the seconds
    /// that are left, and one button that takes it back. The strip is drawn
    /// over the list so it is seen from anywhere in the window.
    fn draw_post_banner(&mut self, ctx: &egui::Context) {
        let Some(deadline) = self.post_waiting else {
            return;
        };
        let left = deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f32();
        let shown = if design::motion_transitions() {
            design::animated(ctx, "post-countdown", left, design::DUR_BASE)
        } else {
            left
        };
        let mut cancel = false;
        egui::TopBottomPanel::top("post_action_banner")
            .frame(
                egui::Frame::NONE
                    .fill(accent().gamma_multiply(0.16))
                    .inner_margin(Margin::symmetric(14, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // The mark of the action, so the strip is read at a glance.
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    let painter = ui.painter();
                    let colour = self.prefs.post_action;
                    painter.circle_stroke(
                        rect.center(),
                        6.5,
                        Stroke::new(1.4_f32, accent_of_post(colour)),
                    );
                    painter.line_segment(
                        [
                            rect.center(),
                            egui::pos2(rect.center().x, rect.center().y - 3.6),
                        ],
                        Stroke::new(1.4_f32, accent_of_post(colour)),
                    );
                    painter.line_segment(
                        [
                            rect.center(),
                            egui::pos2(rect.center().x + 2.8, rect.center().y + 0.6),
                        ],
                        Stroke::new(1.4_f32, accent_of_post(colour)),
                    );
                    ui.label(
                        RichText::new(self.prefs.post_action.line(shown.max(0.0).ceil() as u32))
                            .size(12.0)
                            .strong()
                            .color(text_color()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if action_button(ui, "Cancel", false, 80.0) {
                            cancel = true;
                        }
                    });
                });
            });
        if cancel {
            self.post_waiting = None;
            self.set_note("The post-action was cancelled.");
        }
    }

    /// The toasts of the corner: a finished download with its two buttons, a
    /// captured link with "Open folder", the copy of a checksum…
    ///
    /// Prism keeps a stack (`ToastHost.tsx`) that enters from the bottom right,
    /// stays four seconds and fades. egui has no stacking animation, so the
    /// entrance is the pop of `design::ease` for the first 0.2 s, and the
    /// stack itself is drawn bottom-up with the newest at the bottom.
    fn draw_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts
            .retain(|toast| now.duration_since(toast.at).as_secs_f32() < toast.life);
        if self.toasts.is_empty() {
            return;
        }
        let theme = self.prefs.theme;
        let mut dismiss: Option<usize> = None;
        let mut run: Option<ToastAction> = None;
        // One Area per toast, stacked from the bottom right. `Area` is the
        // only way to have a clickable rect anywhere on the screen: the card
        // owns its own `Ui`, and the painter of a layer has no input.
        for (index, toast) in self.toasts.iter().enumerate() {
            let age = now.duration_since(toast.at).as_secs_f32();
            let enter = if design::motion_transitions() {
                design::ease(design::Ease::Out, (age / design::DUR_BASE).clamp(0.0, 1.0))
            } else {
                1.0
            };
            let width = 320.0;
            let height = if toast.action.is_some() { 74.0 } else { 54.0 };
            let offset = Vec2::new(
                -18.0 - (1.0 - enter) * 6.0,
                -20.0 - index as f32 * (height + 8.0) + (1.0 - enter) * 10.0,
            );
            egui::Area::new(egui::Id::new(("toast", index)))
                .order(egui::Order::Foreground)
                .anchor(Align2::RIGHT_BOTTOM, offset)
                .interactable(true)
                .show(ctx, |ui| {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 10.0, card_fill(theme));
                    painter.rect_stroke(
                        rect,
                        10.0,
                        Stroke::new(1.0_f32, toast.kind.color().gamma_multiply(0.45)),
                        egui::StrokeKind::Inside,
                    );
                    // The colour bar of the left edge.
                    let bar =
                        Rect::from_min_max(rect.min, egui::pos2(rect.left() + 3.0, rect.bottom()));
                    painter.rect_filled(bar, 2.0, toast.kind.color());
                    // The close mark of the corner.
                    painter.text(
                        egui::pos2(rect.right() - 14.0, rect.top() + 13.0),
                        Align2::CENTER_CENTER,
                        "x",
                        FontId::proportional(11.0),
                        card_muted(theme),
                    );
                    painter.text(
                        egui::pos2(rect.left() + 14.0, rect.top() + 14.0),
                        Align2::LEFT_CENTER,
                        ellipsize(&toast.title, 36),
                        FontId::proportional(12.0),
                        card_text(theme),
                    );
                    painter.text(
                        egui::pos2(rect.left() + 14.0, rect.top() + 31.0),
                        Align2::LEFT_CENTER,
                        ellipsize(&toast.body, 46),
                        FontId::proportional(10.0),
                        card_muted(theme),
                    );
                    // The button of the action, in the corner.
                    if let Some(action) = &toast.action {
                        let button = Rect::from_min_size(
                            egui::pos2(rect.right() - 112.0, rect.bottom() - 27.0),
                            Vec2::new(96.0, 21.0),
                        );
                        let hit = ui.interact(
                            button,
                            egui::Id::new(("toast-act", index)),
                            Sense::click(),
                        );
                        painter.rect_filled(
                            button,
                            5.0,
                            if hit.hovered() {
                                accent().gamma_multiply(0.22)
                            } else {
                                soft_tint(card_text(theme), 0.06)
                            },
                        );
                        painter.text(
                            button.center(),
                            Align2::CENTER_CENTER,
                            action.label(),
                            FontId::proportional(10.5),
                            accent(),
                        );
                        if hit.clicked() {
                            run = Some(action.clone());
                            dismiss = Some(index);
                        }
                    }
                    // A click on the card itself closes it (unless the button
                    // of the action was the one that was pressed).
                    if response.clicked() && dismiss.is_none() {
                        dismiss = Some(index);
                    }
                });
        }
        if let Some(index) = dismiss {
            if index < self.toasts.len() {
                self.toasts.remove(index);
            }
        }
        if let Some(action) = run {
            self.run_toast_action(action);
        }
        ctx.request_repaint();
    }

    /// The button of a toast was pressed.
    fn run_toast_action(&mut self, action: ToastAction) {
        match action {
            ToastAction::OpenFile(path) => {
                let _ = crate::update::open_path(&path);
            }
            ToastAction::OpenFolder(path) => {
                let _ = crate::update::open_folder(&path);
            }
            ToastAction::CopyText(text) => {
                self.clipboard_set(text.clone());
                self.set_note("Copied to the clipboard.");
            }
            ToastAction::RemoveRow(id) => {
                self.remove_row(id);
            }
        }
    }

    /// Adds a toast to the corner and asks for frames while it lives.
    fn toast(&mut self, toast: Toast) {
        self.toasts.push(toast);
        // Three at a time: a fourth pushes the oldest out.
        while self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    /// The mini window: a 360 x 220 card that floats over other programs with
    /// the running downloads.
    ///
    /// Prism has the same window (`MiniWindow.tsx`, `windows.rs:62`:
    /// `"mini" => s(360.0, 220.0, true, false, "Prism Mini")`), and so does
    /// IDM with its drop target box: the point is not to switch to the
    /// manager to see whether the file is still coming.
    ///
    /// egui draws a second viewport with a closure that must be `'static`, so
    /// the closure cannot borrow `self`. The main loop copies what the mini
    /// window shows into an `Arc<Mutex<..>>` and the closure reads it — which
    /// also keeps the two frames from fighting over one `&mut`.
    fn draw_mini(&mut self, ctx: &egui::Context) {
        if !self.prefs.mini_window {
            if self.mini.take().is_some() {
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::from_hash_of("flowget-mini"),
                    egui::ViewportCommand::Close,
                );
            }
            return;
        }
        // The picture of the moment, one per frame.
        let mut active: Vec<(String, f32, Status)> = Vec::new();
        for row in &self.rows {
            if matches!(
                row.d.status,
                Status::Downloading | Status::Queued | Status::Paused
            ) {
                active.push((row.d.filename.clone(), row.d.fraction(), row.d.status));
            }
            if active.len() >= 6 {
                break;
            }
        }
        let total: f64 = self.rows.iter().map(|r| r.d.speed).sum();
        let running = self.active_count();
        let theme = self.prefs.theme;
        let snapshot = MiniSnapshot {
            rows: active,
            speed: total,
            running,
            theme,
            reduce_motion: !design::motion_transitions(),
        };
        if let Some(state) = &self.mini_state {
            if let Ok(mut guard) = state.lock() {
                *guard = snapshot;
            }
        }
        if self.mini.is_some() {
            return;
        }
        let id = egui::ViewportId::from_hash_of("flowget-mini");
        self.mini = Some(id);
        // Only the `Arc` crosses into the closure: it is `Send + Sync`, which
        // the deferred viewport requires, and the app itself is neither.
        let state = self.mini_state.clone();
        let builder = egui::ViewportBuilder::default()
            .with_title("FlowGet Mini")
            .with_inner_size([360.0, 220.0])
            .with_min_inner_size([320.0, 140.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top();
        ctx.show_viewport_deferred(id, builder, move |ctx, _class| {
            // Only the `Arc` is captured: the closure must be `Send + Sync`
            // and `'static`, so it cannot borrow the app.
            // The design statics (accent, motion, dark) are process-wide, so
            // the second viewport paints with the same ones.
            let shown = state
                .as_ref()
                .and_then(|state| state.lock().ok().map(|guard| guard.clone()))
                .unwrap_or_default();
            egui::CentralPanel::default().show(ctx, |ui| {
                draw_mini_body(ui, &shown, ctx.input(|input| input.time) as f32);
            });
            // Dragging the card moves the window, the way a title-less window
            // of Prism is moved by its header. The position of the viewport is
            // read from `viewport().outer_rect` (monitor space, in points).
            let (down, moved, start) = ctx.input(|input| {
                let info = input.viewport();
                (
                    input.pointer.primary_down() && input.pointer.delta() != Vec2::ZERO,
                    input.pointer.delta(),
                    info.outer_rect.map(|rect| rect.min),
                )
            });
            if down {
                if let Some(start) = start {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(start + moved));
                }
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        });
    }

    /// The four steps of the first opening, the way Prism welcomes a new    /// The four steps of the first opening, the way Prism welcomes a new
    /// installation (`Onboarding.tsx`): what the app is, the browser
    /// companion, the folder and the skin, and then the button that starts.
    ///
    /// It is shown once (`Prefs::onboarding_done`) and can be reopened from
    /// the Help menu; a user who closes it is not asked again.
    fn draw_onboarding(&mut self, ctx: &egui::Context) {
        let Some(step) = self.onboarding_step else {
            return;
        };
        let theme = self.prefs.theme;
        let mut next = false;
        let mut back = false;
        let mut close = false;
        egui::Window::new("Welcome to FlowGet")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(theme)))
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                // The four dots of the progress, the chosen one in the accent.
                ui.horizontal(|ui| {
                    for index in 0..4u8 {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        let painter = ui.painter();
                        if index == step {
                            painter.circle_filled(rect.center(), 4.0, accent());
                        } else {
                            painter.circle_stroke(
                                rect.center(),
                                3.4,
                                Stroke::new(1.0_f32, card_border(theme)),
                            );
                        }
                        if index < step {
                            painter.circle_filled(rect.center(), 3.0, accent().gamma_multiply(0.4));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .label(RichText::new("Skip").size(10.5).color(card_muted(theme)))
                            .interact(Sense::click())
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);
                match step {
                    0 => {
                        ui.label(
                            RichText::new("One beam, many rays.")
                                .size(22.0)
                                .strong()
                                .color(card_text(theme)),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "FlowGet takes a link and pulls the file over several \
                                 connections at once, shows every piece as it lands, and \
                                 keeps the list when the window is closed.",
                            )
                            .size(12.0)
                            .color(card_muted(theme)),
                        );
                    }
                    1 => {
                        ui.label(
                            RichText::new("The browser hands a download over")
                                .size(17.0)
                                .strong()
                                .color(card_text(theme)),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Install the companion once, and a click in Chrome, Edge or \
                                 Firefox is taken over by FlowGet with the cookies and the \
                                 referrer of the page.",
                            )
                            .size(12.0)
                            .color(card_muted(theme)),
                        );
                        ui.add_space(8.0);
                        if action_button(ui, "Open the browser page", false, 190.0) {
                            self.show_browser = true;
                        }
                    }
                    2 => {
                        ui.label(
                            RichText::new("Where the files go, and how they look")
                                .size(17.0)
                                .strong()
                                .color(card_text(theme)),
                        );
                        ui.add_space(8.0);
                        egui::Grid::new("onboarding_prefs")
                            .num_columns(2)
                            .spacing([12.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("Folder");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.prefs.default_folder)
                                            .desired_width(300.0),
                                    );
                                    if ui.button("Choose").clicked() {
                                        self.prefs.default_folder = default_download_folder();
                                    }
                                });
                                ui.end_row();
                                ui.label("Theme");
                                ui.horizontal(|ui| {
                                    let before = self.prefs.theme;
                                    for theme in [Theme::Light, Theme::Dark] {
                                        ui.selectable_value(
                                            &mut self.prefs.theme,
                                            theme,
                                            match theme {
                                                Theme::Light => "Light",
                                                Theme::Dark => "Dark",
                                            },
                                        );
                                    }
                                    if self.prefs.theme != before {
                                        apply_style(ctx, self.prefs.theme);
                                        self.dirty = true;
                                    }
                                });
                                ui.end_row();
                                ui.label("Language");
                                ui.horizontal(|ui| {
                                    for locale in Locale::ALL {
                                        ui.selectable_value(
                                            &mut self.prefs.locale,
                                            locale,
                                            locale.name(),
                                        );
                                    }
                                });
                                ui.end_row();
                                ui.label("Accent");
                                ui.horizontal(|ui| {
                                    for (index, colour) in design::ACCENTS.iter().enumerate() {
                                        let (rect, hit) = ui
                                            .allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                        let painter = ui.painter();
                                        painter.circle_filled(rect.center(), 8.0, *colour);
                                        if self.prefs.accent as usize == index {
                                            painter.circle_stroke(
                                                rect.center(),
                                                10.0,
                                                Stroke::new(1.6_f32, card_text(theme)),
                                            );
                                        }
                                        if hit.clicked() {
                                            self.prefs.accent = index as u8;
                                            design::set_accent(self.prefs.accent);
                                            self.dirty = true;
                                        }
                                    }
                                });
                                ui.end_row();
                                ui.label("Rows");
                                ui.horizontal(|ui| {
                                    for density in Density::ALL {
                                        ui.selectable_value(
                                            &mut self.prefs.density,
                                            density,
                                            density.label(),
                                        );
                                    }
                                });
                                ui.end_row();
                                ui.label("Motion");
                                ui.horizontal(|ui| {
                                    for motion in MotionPref::ALL {
                                        ui.selectable_value(
                                            &mut self.prefs.motion,
                                            motion,
                                            motion.label(),
                                        );
                                    }
                                });
                                ui.end_row();
                            });
                    }
                    _ => {
                        ui.label(
                            RichText::new("That is everything")
                                .size(17.0)
                                .strong()
                                .color(card_text(theme)),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Paste a link with Ctrl+V, or add one with Ctrl+N. The \
                                 details of a file, the checksum included, wait behind \
                                 the Enter key.",
                            )
                            .size(12.0)
                            .color(card_muted(theme)),
                        );
                    }
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let last = step >= 3;
                    if action_button(
                        ui,
                        if last { "Start using FlowGet" } else { "Next" },
                        true,
                        if last { 170.0 } else { 90.0 },
                    ) {
                        next = true;
                    }
                    if step > 0 && action_button(ui, "Back", false, 80.0) {
                        back = true;
                    }
                });
            });
        if next {
            if step >= 3 {
                self.finish_onboarding();
            } else {
                self.onboarding_step = Some(step + 1);
            }
        } else if back {
            self.onboarding_step = Some(step.saturating_sub(1));
        } else if close {
            self.finish_onboarding();
        }
    }

    /// The welcome is done: it is remembered, so it is not shown twice.
    fn finish_onboarding(&mut self) {
        self.onboarding_step = None;
        if !self.prefs.onboarding_done {
            self.prefs.onboarding_done = true;
            self.dirty = true;
        }
    }

    fn draw_notices(&mut self, ctx: &egui::Context) {
        if !self.show_notices {
            return;
        }
        let theme = self.prefs.theme;
        let mut open = true;
        let mut clear = false;
        egui::Window::new(self.tr("activity_title"))
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(400.0)
            .default_height(340.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} event(s)", self.notices.len()))
                            .size(11.0)
                            .color(muted_color()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.notices.is_empty(),
                                egui::Button::new(RichText::new("Clear").size(11.0)),
                            )
                            .clicked()
                        {
                            clear = true;
                        }
                    });
                });
                ui.separator();
                if self.notices.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Nothing happened yet.")
                                .size(12.0)
                                .color(muted_color()),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("Captures, finished files and failures show up here.")
                                .size(10.5)
                                .color(muted_color()),
                        );
                    });
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for notice in &self.notices {
                            ui.horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(Vec2::new(9.0, 9.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(dot.center(), 3.5, notice.kind.color());
                                ui.label(
                                    RichText::new(notice.text.as_str())
                                        .size(11.5)
                                        .color(text_color()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(describe_ago(notice.at.elapsed()))
                                            .size(9.5)
                                            .color(muted_color()),
                                    );
                                });
                            });
                            ui.add_space(2.0);
                        }
                    });
            });
        if clear {
            self.notices.clear();
            self.notices_seen = 0;
        }
        if !open {
            self.show_notices = false;
            self.notices_seen = self.notices.len();
        }
    }

    /// The FlowGet way of working: a link that was copied shows up in the corner
    /// of the window with a button to download it.
    fn draw_link_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.link_prompt.clone() else {
            return;
        };
        if prompt.at.elapsed() > Duration::from_secs(20) {
            self.link_prompt = None;
            return;
        }
        let mut download = false;
        let mut dismiss = false;
        egui::Window::new("A link was copied")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::Vec2::new(-18.0, -18.0))
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .fixed_size([330.0, 0.0])
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("A link was copied")
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(ellipsize(&prompt.url, 46))
                        .size(11.0)
                        .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if action_button(ui, "Download", true, 100.0) {
                        download = true;
                    }
                    if action_button(ui, "Dismiss", false, 90.0) {
                        dismiss = true;
                    }
                });
            });
        if download {
            self.link_prompt = None;
            let folder = self.prefs.default_folder.clone();
            let filename = filename_from_url(&prompt.url);
            let category = Category::from_filename(&filename);
            match self.insert_download(
                NewDownload {
                    url: prompt.url.clone(),
                    folder,
                    filename,
                    description: "Copied to the clipboard".to_string(),
                    category,
                    start_now: true,
                    pending_approval: false,
                    quiet: true,
                },
                AddOverrides::default(),
            ) {
                Ok(_) => self.set_note("Download started from the clipboard link."),
                Err(message) => self.set_note(message),
            }
        } else if dismiss {
            self.link_prompt = None;
        }
    }

    /// The browser bridge settings. They live here in the app; the extension
    /// reads them from the app, so there is only one place to change them.
    fn draw_browser_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_browser {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        let mut reset = false;
        let mut test = false;
        let mut settings = self.prefs.browser.clone();

        egui::Window::new(self.tr("browser_integration"))
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(self.tr("browser_intro"))
                        .size(12.0)
                        .color(muted_color()),
                );
                ui.add_space(8.0);

                egui::Grid::new("browser_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(self.tr("browser_auto_capture"));
                        ui.checkbox(&mut settings.auto_capture, self.tr("browser_intercept"));
                        ui.end_row();

                        ui.label(self.tr("browser_show_notifications"));
                        ui.checkbox(&mut settings.notifications, self.tr("browser_tell_notify"));
                        ui.end_row();

                        ui.label(self.tr("browser_capture_media"));
                        ui.checkbox(&mut settings.media, self.tr("browser_take_streams"));
                        ui.end_row();

                        ui.label(self.tr("browser_video_button"));
                        ui.checkbox(
                            &mut settings.video_button,
                            "Show \"Download this video\" over videos (YouTube MP4/MP3)",
                        );
                        ui.end_row();

                        ui.label(self.tr("browser_ask"));
                        ui.checkbox(
                            &mut settings.ask_before_download,
                            "Open the \"Download file info\" window for every link",
                        );
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("browser_file_types"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.label(
                    RichText::new(self.tr("browser_file_types_hint"))
                        .size(11.0)
                        .color(muted_color()),
                );
                egui::ScrollArea::vertical()
                    .max_height(90.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut settings.file_types)
                                .desired_width(f32::INFINITY)
                                .desired_rows(3),
                        );
                    });

                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("browser_excluded"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.label(
                    RichText::new(self.tr("browser_excluded_hint"))
                        .size(11.0)
                        .color(muted_color()),
                );
                egui::ScrollArea::vertical()
                    .max_height(80.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut settings.excluded_sites)
                                .desired_width(f32::INFINITY)
                                .desired_rows(3),
                        );
                    });

                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("browser_menu_options"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.checkbox(
                    &mut settings.menu_download,
                    self.tr("browser_download_link"),
                );
                ui.checkbox(&mut settings.menu_sniff, self.tr("browser_sniff"));
                ui.checkbox(&mut settings.menu_open, self.tr("browser_menu_open"));

                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("browser_capture_panel"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                egui::Grid::new("browser_capture")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(self.tr("browser_alt_click"));
                        ui.checkbox(&mut settings.alt_click, self.tr("browser_take_alt"));
                        ui.end_row();
                        ui.label(self.tr("browser_page_panel"));
                        ui.checkbox(&mut settings.panel, self.tr("browser_show_panel"));
                        ui.end_row();
                        ui.label(self.tr("browser_notify_complete"));
                        ui.checkbox(
                            &mut settings.notify_complete,
                            self.tr("browser_notify_file"),
                        );
                        ui.end_row();
                        ui.label(self.tr("browser_panel_links"));
                        ui.add(
                            egui::DragValue::new(&mut settings.panel_max_links)
                                .range(10..=500)
                                .speed(10),
                        );
                        ui.end_row();
                        ui.label(self.tr("browser_socket_wait"));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut settings.capture_delay_ms)
                                    .range(100..=5000)
                                    .speed(50),
                            );
                            ui.label("ms");
                        });
                        ui.end_row();
                        ui.label(self.tr("browser_send_referrer"));
                        ui.checkbox(
                            &mut settings.send_referrer,
                            self.tr("browser_send_page_referrer"),
                        );
                        ui.end_row();
                        ui.label(self.tr("browser_capture_local"));
                        ui.checkbox(&mut settings.capture_local, self.tr("browser_take_local"));
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.label(
                    RichText::new(self.tr("browser_all_images"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.horizontal(|ui| {
                    ui.label(self.tr("browser_min_image"));
                    ui.add(
                        egui::DragValue::new(&mut settings.min_image_kb)
                            .range(0..=100_000)
                            .speed(10),
                    );
                });
                ui.add(
                    egui::TextEdit::singleline(&mut settings.image_exts)
                        .desired_width(f32::INFINITY)
                        .hint_text("jpg jpeg png gif webp ..."),
                );

                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("browser_advanced"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                egui::Grid::new("browser_advanced")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(self.tr("browser_host_name"));
                        ui.label(
                            RichText::new(crate::native_host::HOST_NAME)
                                .size(12.0)
                                .monospace()
                                .color(text_color()),
                        );
                        ui.end_row();
                        ui.label(self.tr("browser_extension_id"));
                        ui.label(
                            RichText::new(crate::native_host::EXTENSION_ID)
                                .size(12.0)
                                .monospace()
                                .color(text_color()),
                        );
                        ui.end_row();
                    });

                ui.add_space(10.0);
                ui.label(
                    RichText::new(self.tr("capture_log"))
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                // The audit trail of the bridge: what the browser asked for and
                // what the app decided. It is the only record of a capture that
                // never became a row, so it is readable from here instead of
                // being a file the user has to know about.
                egui::ScrollArea::vertical()
                    .id_salt("capture_log_scroll")
                    .max_height(120.0)
                    .show(ui, |ui| {
                        let lines = capture_log_tail(40);
                        if lines.is_empty() {
                            ui.label(
                                RichText::new(self.tr("capture_log_empty"))
                                    .size(11.0)
                                    .color(muted_color()),
                            );
                        }
                        for line in lines {
                            ui.label(
                                RichText::new(line)
                                    .size(10.5)
                                    .monospace()
                                    .color(muted_color()),
                            );
                        }
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if action_button(ui, "Reset to Defaults", false, 160.0) {
                        reset = true;
                    }
                    if action_button(ui, "Test connection", false, 120.0) {
                        test = true;
                    }
                });
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Close", true, 80.0) {
                        close_clicked = true;
                    }
                });
            });

        if reset {
            settings = BrowserSettings::default();
            self.set_note("The browser settings are back to the the defaults.");
        }
        if test {
            let message = self.browser_connection_note();
            self.set_note(message);
        }
        self.prefs.browser = settings;
        self.dirty = true;
        // The native messaging host reads them from beside the program.
        save_browser_settings(&self.prefs.browser);
        if !open || close_clicked {
            self.show_browser = false;
            self.persist();
        }
    }

    /// What the browser did the last time it talked to the app.
    fn browser_connection_note(&self) -> String {
        match self.last_browser_contact {
            Some(at) => format!(
                "The browser talked to the app {} ago.",
                describe_ago(at.elapsed())
            ),
            None => "The browser has not talked to the app yet.".to_string(),
        }
    }

    /// The "Download complete" dialog from the original: title, bytes, address,
    /// where it was saved, and Open / Open with / Open folder / Close plus a
    /// "Don't show this dialog again" box.
    fn draw_complete_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.complete_dialog else {
            return;
        };
        let Some(index) = self.index_of(id) else {
            self.complete_dialog = None;
            return;
        };
        let d = self.rows[index].d.clone();
        let mut open = true;
        let mut close_clicked = false;
        let mut open_file = false;
        let mut open_with = false;
        let mut open_folder = false;
        egui::Window::new(self.tr("download_complete"))
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    // The spectral burst of Prism (`shell.css` `.burst`): eight
                    // arcs of the spectrum breathe around the file tile, so the
                    // dialog says "this one is done" before a word is read.
                    // The halo is painted *before* the tile and inside the 64 px
                    // square it is allocated in (the frames are requested while
                    // the dialog is open, see `update`); the phase comes from
                    // `input.time`, so nothing is stored between frames.
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    let time = ui.input(|input| input.time) as f32;
                    design::paint_burst(ui.painter(), rect.center(), 30.0, time);
                    let tile = Rect::from_center_size(rect.center(), Vec2::splat(46.0));
                    paint_file_icon(ui.painter(), tile, d.category, &d.filename, 46.0);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Download complete")
                                .size(13.5)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Downloaded {} ({} bytes)",
                                format_bytes(d.downloaded_bytes.max(d.total_bytes)),
                                d.downloaded_bytes.max(d.total_bytes)
                            ))
                            .size(11.0)
                            .color(muted_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Address")
                        .size(10.5)
                        .strong()
                        .color(muted_color()),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut d.url.clone())
                        .desired_width(f32::INFINITY)
                        .interactive(false),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("The file saved as")
                        .size(10.5)
                        .strong()
                        .color(muted_color()),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut d.path().to_string_lossy().to_string())
                        .desired_width(f32::INFINITY)
                        .interactive(false),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if action_button(ui, "Open", true, 88.0) {
                        open_file = true;
                    }
                    if action_button(ui, "Open with...", true, 104.0) {
                        open_with = true;
                    }
                    if action_button(ui, "Open folder", true, 104.0) {
                        open_folder = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if action_button(ui, "Close", true, 88.0) {
                            close_clicked = true;
                        }
                    });
                });
                ui.add_space(6.0);
                let mut dont_show = self.prefs.dont_show_complete;
                if ui
                    .checkbox(&mut dont_show, "Don't show this dialog again")
                    .changed()
                {
                    self.prefs.dont_show_complete = dont_show;
                    self.dirty = true;
                }
            });
        if open_file || open_with {
            if let Err(message) = engine::open_file(&d.path()) {
                self.set_note(message);
            }
            self.complete_dialog = None;
        } else if open_folder {
            engine::open_in_explorer(&d.path(), true);
        } else if close_clicked || !open {
            self.complete_dialog = None;
        }
    }

    /// The window with the numbers: how many files were downloaded, how much
    /// was fetched, and how many files each day.
    fn draw_stats_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_stats {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        let total = self.rows.len();
        let finished = self
            .rows
            .iter()
            .filter(|r| r.d.status == Status::Complete)
            .count();
        let failed = self
            .rows
            .iter()
            .filter(|r| r.d.status == Status::Error)
            .count();
        let bytes: u64 = self.rows.iter().map(|r| r.d.downloaded_bytes).sum();
        let today = chrono::Local::now().date_naive();

        // The files of each of the last seven days.
        let mut days: Vec<(String, usize)> = Vec::new();
        for offset in (0..7).rev() {
            let day = today - chrono::Duration::days(offset);
            let mut count = 0usize;
            for row in &self.rows {
                let added = chrono::DateTime::from_timestamp(row.d.added_at, 0)
                    .map(|at| at.date_naive())
                    .unwrap_or(day);
                if added == day {
                    count += 1;
                }
            }
            let label = day.format("%a").to_string();
            days.push((label, count));
        }
        let peak = days
            .iter()
            .map(|(_, count)| *count)
            .max()
            .unwrap_or(1)
            .max(1);

        egui::Window::new("Statistics")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                egui::Grid::new("stats_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Files in the list");
                        ui.label(RichText::new(total.to_string()).strong());
                        ui.end_row();
                        ui.label("Finished");
                        ui.label(RichText::new(finished.to_string()).strong());
                        ui.end_row();
                        ui.label("Failed");
                        ui.label(RichText::new(failed.to_string()).strong());
                        ui.end_row();
                        ui.label("Downloaded");
                        ui.label(RichText::new(format_bytes(bytes)).strong());
                        ui.end_row();
                    });
                ui.add_space(12.0);
                ui.label(
                    RichText::new("The last seven days")
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.add_space(6.0);
                // The bars of the week.
                let (rect, _) = ui.allocate_exact_size(Vec2::new(400.0, 120.0), Sense::hover());
                let painter = ui.painter();
                let slot = rect.width() / days.len().max(1) as f32;
                for (index, (label, count)) in days.iter().enumerate() {
                    let bar_w = (slot - 12.0).max(8.0);
                    let height = (rect.height() - 22.0) * (*count as f32 / peak as f32);
                    let x = rect.left() + index as f32 * slot + 6.0;
                    let bar = Rect::from_min_max(
                        egui::pos2(x, rect.bottom() - 20.0 - height),
                        egui::pos2(x + bar_w, rect.bottom() - 20.0),
                    );
                    painter.rect_filled(bar, 4.0, design::accent_soft());
                    painter.rect_stroke(
                        bar,
                        4.0,
                        Stroke::new(1.0_f32, accent()),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        egui::pos2(x + bar_w / 2.0, rect.bottom() - 10.0),
                        Align2::CENTER_CENTER,
                        label.clone(),
                        FontId::proportional(10.0),
                        muted_color(),
                    );
                    painter.text(
                        egui::pos2(x + bar_w / 2.0, bar.top() - 8.0),
                        Align2::CENTER_CENTER,
                        format!("{count}"),
                        FontId::proportional(10.0),
                        text_color(),
                    );
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Close", true, 80.0) {
                        close_clicked = true;
                    }
                });
            });
        if !open || close_clicked {
            self.show_stats = false;
        }
    }

    /// The file info window that shows the details of a file before it is
    /// fetched.
    ///
    /// It is the same window as the one of FlowGet: the address, the category with
    /// a button to make a new one, the place the file is saved to, the note
    /// about it, the size of the file, and the three buttons at the bottom
    /// ("Download later", "Start download" and "Cancel").
    fn draw_file_info_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.file_info else {
            return;
        };
        let Some(index) = self.index_of(id) else {
            self.file_info = None;
            self.file_info_form = None;
            return;
        };

        // The form is kept between the frames, so the text the user types is
        // not lost.
        if self
            .file_info_form
            .as_ref()
            .map(|form| form.id != id)
            .unwrap_or(true)
        {
            let d = self.rows[index].d.clone();
            let size = d.total_bytes;
            let remember = self
                .prefs
                .category_folders
                .get(d.category.label())
                .map(|folder| folder == &d.folder)
                .unwrap_or(false);
            self.file_info_form = Some(FileInfoForm::from_download(&d, remember, size));
        }
        let mut form = self.file_info_form.clone().unwrap_or_default();

        // The size of the file, when the server answered the question.
        let mut probed: Option<u64> = None;
        if let Some((probe_id, receiver)) = self.file_info_probe.as_ref() {
            if *probe_id == id {
                match receiver.try_recv() {
                    Ok(Ok(total)) => probed = Some(total),
                    Ok(Err(_)) => {}
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {}
                }
            }
        }
        if probed.is_some() {
            self.file_info_probe = None;
        }
        if let Some(total) = probed {
            if total > 0 {
                form.size = total;
                // The list of the downloads shows it too.
                if let Some(index) = self.index_of(id) {
                    self.rows[index].d.total_bytes = total;
                    self.dirty = true;
                }
            }
        }

        let mut open = true;
        let mut start_now = false;
        let mut later = false;
        let mut cancel = false;
        let mut refresh = false;
        let mut add_category = false;
        let mut browse = false;
        let mut new_category_name = self.new_category_name.clone();

        // The box of Windows that asks for a folder: when it is closed, the
        // folder it gave is taken here.
        if let Some(receiver) = self.folder_pick.as_ref() {
            if let Ok(picked) = receiver.try_recv() {
                self.folder_pick = None;
                if let Some(folder) = picked {
                    form.folder = folder.clone();
                    form.path = path_in(&form.folder, &form.filename);
                }
            }
        }

        egui::Window::new(self.tr("file_info_title"))
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(580.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(2.0);

                // --- the two pages of the window -----------------------------
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            form.tab == FileInfoTab::File,
                            RichText::new("File").size(11.5).strong(),
                        )
                        .clicked()
                    {
                        form.tab = FileInfoTab::File;
                    }
                    if ui
                        .selectable_label(
                            form.tab == FileInfoTab::Options,
                            RichText::new("Options").size(11.5).strong(),
                        )
                        .clicked()
                    {
                        form.tab = FileInfoTab::Options;
                    }
                });
                ui.separator();
                ui.add_space(6.0);

                if form.tab == FileInfoTab::File {
                ui.horizontal_top(|ui| {
                    // --- the fields of FlowGet --------------------------------------
                    egui::Grid::new("file_info_grid")
                        .num_columns(2)
                        .spacing([8.0, 7.0])
                        .show(ui, |ui| {
                            // --- URL -------------------------------------------
                            ui.label(
                                RichText::new("URL").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut form.url)
                                    .desired_width(330.0)
                                    .interactive(false),
                            );
                            // Re-probe a failed/expired address and re-queue, off the UI thread.
                            let can_refresh = self
                                .index_of(form.id)
                                .map(|i| matches!(self.rows[i].d.status, Status::Error | Status::Paused))
                                .unwrap_or(false);
                            if ui.add_enabled(can_refresh, egui::Button::new("Refresh address...")).clicked() {
                                refresh = true;
                            }
                            ui.end_row();
                            // The probe message on failure; the row is kept as it was.
                            if let Some(message) = self.refresh_message.clone() {
                                ui.label(RichText::new(message).size(10.5).color(muted_color()));
                                ui.end_row();
                            }

                            // --- category --------------------------------------
                            ui.label(
                                RichText::new("Category").size(11.0).color(muted_color()),
                            );
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("file_info_category")
                                    .selected_text(form.category_label.clone())
                                    .width(160.0)
                                    .show_ui(ui, |ui| {
                                        for category in Category::ALL {
                                            let label = category.label().to_string();
                                            if ui
                                                .selectable_label(
                                                    form.category_label == label,
                                                    label.clone(),
                                                )
                                                .clicked()
                                            {
                                                form.category = category;
                                                form.category_label = label;
                                                form.custom_category = None;
                                            }
                                        }
                                        let custom = self.prefs.custom_categories.clone();
                                        for category in &custom {
                                            if !category.is_usable() {
                                                continue;
                                            }
                                            let label = category.name.trim().to_string();
                                            if ui
                                                .selectable_label(
                                                    form.category_label == label,
                                                    label.clone(),
                                                )
                                                .clicked()
                                            {
                                                form.category_label = label.clone();
                                                form.custom_category = Some(label);
                                            }
                                        }
                                    });
                                // The "+" of FlowGet: a new category, made right away.
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("+").size(13.0).strong())
                                            .min_size(Vec2::new(24.0, 24.0)),
                                    )
                                    .on_hover_text("Make a new category")
                                    .clicked()
                                {
                                    add_category = true;
                                }
                            });
                            ui.end_row();

                            if add_category {
                                ui.label("");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut new_category_name)
                                            .hint_text("Name of the new category")
                                            .desired_width(200.0),
                                    );
                                    if ui.button("Add").clicked() {
                                        add_category = false;
                                        let name = new_category_name.trim().to_string();
                                        if !name.is_empty() {
                                            self.prefs.custom_categories.push(CustomCategory {
                                                name: name.clone(),
                                                extensions: String::new(),
                                                folder: String::new(),
                                            });
                                            self.dirty = true;
                                            new_category_name.clear();
                                        }
                                    }
                                });
                                ui.end_row();
                            }

                            // --- save as ---------------------------------------
                            ui.label(
                                RichText::new("Save As").size(11.0).color(muted_color()),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut form.path)
                                        .desired_width(240.0),
                                );
                                // The list of the places the file was saved to.
                                ui.menu_button("▼", |ui| {
                                    let remembered = self
                                        .prefs
                                        .category_folders
                                        .get(form.category_label.as_str())
                                        .cloned();
                                    if let Some(folder) = remembered {
                                        if ui.button(&folder).clicked() {
                                            form.folder = folder.clone();
                                            form.path = path_in(&form.folder, &form.filename);
                                            ui.close_menu();
                                        }
                                    }
                                    let default_folder = self.prefs.default_folder.clone();
                                    if ui.button(&default_folder).clicked() {
                                        form.folder = default_folder.clone();
                                        form.path = path_in(&form.folder, &form.filename);
                                        ui.close_menu();
                                    }
                                    for (label, folder) in [
                                        ("Downloads", default_download_folder()),
                                        ("Desktop", known_folder("Desktop")),
                                        ("Documents", known_folder("Documents")),
                                        ("Pictures", known_folder("Pictures")),
                                    ] {
                                        if ui.button(label).clicked() {
                                            form.folder = folder.clone();
                                            form.path = path_in(&form.folder, &form.filename);
                                            ui.close_menu();
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("Choose another folder...").clicked() {
                                        browse = true;
                                        ui.close_menu();
                                    }
                                });
                                // The "..." of FlowGet.
                                if ui.button("...").clicked() {
                                    browse = true;
                                }
                            });
                            ui.end_row();

                            // --- the folder, greyed out ---------------------------
                            ui.label("");
                            ui.add(
                                egui::TextEdit::singleline(&mut form.folder)
                                    .desired_width(330.0)
                                    .interactive(false),
                            );
                            ui.end_row();

                            // --- remember the path ---------------------------------
                            ui.label("");
                            ui.checkbox(
                                &mut form.remember_path,
                                format!(
                                    "Remember this path for \"{}\" category",
                                    form.category_label
                                ),
                            );
                            ui.end_row();

                            // --- description ---------------------------------------
                            ui.label(
                                RichText::new("Description").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut form.note)
                                    .desired_width(330.0),
                            );
                            ui.end_row();
                        });

                    // --- the icon and the size, on the right -------------------
                    ui.vertical(|ui| {
                        ui.set_width(92.0);
                        ui.add_space(22.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                        paint_file_icon(
                            ui.painter(),
                            rect,
                            form.category,
                            &form.filename,
                            52.0,
                        );
                        ui.add_space(6.0);
                        if form.size > 0 {
                            ui.label(
                                RichText::new(format_bytes(form.size))
                                    .size(11.0)
                                    .color(muted_color()),
                            );
                        }
                    });
                });
                } else {
                    // --- the options of this file ---------------------------
                    egui::Grid::new("file_info_options")
                        .num_columns(2)
                        .spacing([8.0, 7.0])
                        .show(ui, |ui| {
                            // --- the order ------------------------------------
                            ui.label(
                                RichText::new("Priority").size(11.0).color(muted_color()),
                            );
                            egui::ComboBox::from_id_salt("file_info_priority")
                                .selected_text(form.priority.label())
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for priority in [
                                        Priority::High,
                                        Priority::Normal,
                                        Priority::Low,
                                    ] {
                                        if ui
                                            .selectable_label(
                                                form.priority == priority,
                                                priority.label(),
                                            )
                                            .clicked()
                                        {
                                            form.priority = priority;
                                        }
                                    }
                                });
                            ui.end_row();

                            // --- the list --------------------------------------
                            ui.label(
                                RichText::new("List").size(11.0).color(muted_color()),
                            );
                            egui::ComboBox::from_id_salt("file_info_queue")
                                .selected_text(form.queue.clone())
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for queue in &self.prefs.queues {
                                        if ui
                                            .selectable_label(
                                                form.queue == queue.name,
                                                queue.name.clone(),
                                            )
                                            .clicked()
                                        {
                                            form.queue = queue.name.clone();
                                        }
                                    }
                                });
                            ui.end_row();

                            // --- the speed limit -------------------------------
                            ui.label(
                                RichText::new("Speed limit").size(11.0).color(muted_color()),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut form.speed_limit_kbps)
                                        .range(0..=1_048_576)
                                        .speed(64)
                                        .suffix(" KB/s"),
                                );
                                ui.label(
                                    RichText::new("0 = the limit of the app")
                                        .size(10.0)
                                        .color(muted_color()),
                                );
                            });
                            ui.end_row();

                            // --- stop at ----------------------------------------
                            ui.label(
                                RichText::new("Stop at").size(11.0).color(muted_color()),
                            );
                            ui.horizontal(|ui| {
                                let mut megabytes = form.stop_at_bytes.unwrap_or(0) / (1024 * 1024);
                                if ui
                                    .add(egui::DragValue::new(&mut megabytes).range(0..=1_048_576).suffix(" MB"))
                                    .changed()
                                {
                                    form.stop_at_bytes = if megabytes > 0 {
                                        Some(megabytes * 1024 * 1024)
                                    } else {
                                        None
                                    };
                                }
                                ui.label(
                                    RichText::new("0 = the whole file")
                                        .size(10.0)
                                        .color(muted_color()),
                                );
                            });
                            ui.end_row();

                            // --- start at ---------------------------------------
                            ui.label(
                                RichText::new("Start at").size(11.0).color(muted_color()),
                            );
                            ui.horizontal(|ui| {
                                let mut in_minutes = form
                                    .scheduled_at
                                    .map(|at| ((at - now_seconds()) / 60).max(0))
                                    .unwrap_or(0);
                                if ui
                                    .add(egui::DragValue::new(&mut in_minutes).range(0..=100_000).suffix(" min"))
                                    .changed()
                                {
                                    form.scheduled_at = if in_minutes > 0 {
                                        Some(now_seconds() + in_minutes * 60)
                                    } else {
                                        None
                                    };
                                }
                                ui.label(
                                    RichText::new("0 = right now")
                                        .size(10.0)
                                        .color(muted_color()),
                                );
                            });
                            ui.end_row();

                            // --- the cookies ------------------------------------
                            ui.label(
                                RichText::new("Cookies").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut form.cookies)
                                    .hint_text("name=value; other=value")
                                    .desired_width(330.0),
                            );
                            ui.end_row();

                            // --- the login of the site --------------------------
                            ui.label(
                                RichText::new("Login").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut form.auth)
                                    .hint_text("user:password (Basic)")
                                    .desired_width(330.0),
                            );
                            ui.end_row();

                            // --- the proxy of this download -------------------
                            ui.label(
                                RichText::new("Proxy").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut form.proxy)
                                    .hint_text("host:port (empty = the one of the settings)")
                                    .desired_width(330.0),
                            );
                            ui.end_row();

                            // --- the name of the file ---------------------------
                            ui.label(
                                RichText::new("Name template").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut form.name_template)
                                    .hint_text("{name} - {quality} [{date}].{ext}")
                                    .desired_width(330.0),
                            );
                            ui.end_row();

                            // --- the mirrors -----------------------------------
                            ui.label(
                                RichText::new("Mirrors").size(11.0).color(muted_color()),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut form.mirrors)
                                    .hint_text("https://another-server.com/file.zip")
                                    .desired_width(330.0)
                                    .desired_rows(2),
                            );
                            ui.end_row();

                            // --- the checksum of the file -----------------------
                            ui.label(
                                RichText::new("Checksum").size(11.0).color(muted_color()),
                            );
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut form.checksum)
                                        .hint_text("SHA-256 (empty = the one of the server)")
                                        .desired_width(330.0),
                                );
                            });
                            ui.end_row();

                            // --- the date of the server --------------------------
                            ui.label(
                                RichText::new("Date of the site").size(11.0).color(muted_color()),
                            );
                            ui.checkbox(&mut form.remote_time, "Put it on the finished file");
                            ui.end_row();
                        });

                    ui.label(
                        RichText::new(
                            "One address per line: when the first one does not answer, the file is looked for in the next one.",
                        )
                        .size(10.5)
                        .color(muted_color()),
                    );

                    // The name the template gives.
                    let preview = if form.name_template.trim().is_empty() {
                        form.filename.clone()
                    } else {
                        apply_name_template(
                            &form.name_template,
                            &form.filename,
                            &form.category,
                            &form.url,
                            form.size,
                        )
                    };
                    ui.label(
                        RichText::new(format!("The file will be called: {preview}"))
                            .size(10.5)
                            .color(muted_color()),
                    );
                    ui.label(
                        RichText::new(
                            "The words of the template: {name} {ext} {date} {time} {category} {size} {host} {quality}",
                        )
                        .size(10.0)
                        .color(muted_color()),
                    );
                }

                ui.add_space(10.0);
                // The three buttons of FlowGet, at the left of the bottom.
                ui.horizontal(|ui| {
                    if action_button(ui, self.tr("download_later"), false, 112.0) {
                        later = true;
                    }
                    if action_button(ui, self.tr("start_download"), true, 120.0) {
                        start_now = true;
                    }
                    if action_button(ui, self.tr("cancel"), false, 88.0) {
                        cancel = true;
                    }
                });
            });

        self.new_category_name = new_category_name;

        // The folder of the file: the path of the "Save As" box is taken
        // apart, so the name and the folder are known.
        form.sync_from_path();

        // Refresh-address probe message is shown via refresh_message next frame.
        if refresh {
            self.refresh_address(form.id);
        }

        if browse {
            // The box of Windows is shown in a thread of its own: the window
            // of the app keeps answering the browser while it is open.
            let current = form.folder.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            self.folder_pick = Some(rx);
            std::thread::spawn(move || {
                let picked = folder_picker(&current);
                let _ = tx.send(picked);
            });
        }

        if start_now || later {
            self.apply_file_info(form, start_now);
            self.file_info = None;
            self.file_info_form = None;
        } else if cancel {
            // Cancel discards the download added before asking; nothing is
            // written to disk. Capture id first, then drop the inbox entry so
            // it is not re-added on the next drain_inbox.
            let id = form.id;
            let source_id = self
                .index_of(id)
                .and_then(|i| self.rows[i].d.source_id.clone());
            self.file_info = None;
            self.file_info_form = None;
            self.remove_row(id);
            if let Some(source_id) = source_id {
                crate::inbox::remove_entry(&source_id);
            }
            self.set_note("The download was discarded.");
        } else if !open {
            self.file_info = None;
            self.file_info_form = None;
        } else {
            self.file_info_form = Some(form);
        }
    }

    /// The window that asks what to do with a file that is already in the
    /// folder. FlowGet asks the same question.
    fn draw_duplicate_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.duplicate_dialog else {
            return;
        };
        let Some(index) = self.index_of(id) else {
            self.duplicate_dialog = None;
            return;
        };
        let d = self.rows[index].d.clone();
        let mut open = true;
        let mut overwrite = false;
        let mut keep_both = false;
        let mut skip = false;

        egui::Window::new("The file is already there")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(d.filename.clone())
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.label(
                    RichText::new(format!("is already in {}", d.folder))
                        .size(11.0)
                        .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("What should FlowGet do with it?")
                        .size(11.5)
                        .color(muted_color()),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if action_button(ui, "Overwrite", false, 104.0) {
                        overwrite = true;
                    }
                    if action_button(ui, "Keep both", true, 100.0) {
                        keep_both = true;
                    }
                    if action_button(ui, "Do not download", false, 128.0) {
                        skip = true;
                    }
                });
            });

        if overwrite || keep_both || skip {
            self.duplicate_dialog = None;
            if keep_both {
                self.rename_duplicate(id);
            }
            if skip {
                if let Some(index) = self.index_of(id) {
                    self.rows[index].d.status = Status::Paused;
                    self.set_note("The file is already there - nothing was downloaded.");
                    self.dirty = true;
                }
            } else {
                // The old file is replaced: the download starts. force=true
                // skips the duplicate check, or the dialog would re-open forever.
                // No manual Paused: the row was never started in this branch.
                self.start_specific(id, true);
            }
        } else if !open {
            self.duplicate_dialog = None;
        }
    }

    /// Writes the changes of the "Download file info" window back into the
    /// download.
    fn apply_file_info(&mut self, form: FileInfoForm, start_now: bool) {
        let Some(index) = self.index_of(form.id) else {
            return;
        };
        let filename = sanitize_filename(form.filename.trim());
        let filename = if filename.is_empty() {
            filename_from_url(&form.url)
        } else {
            filename
        };
        let folder = if form.folder.trim().is_empty() {
            self.prefs.default_folder.clone()
        } else {
            form.folder.trim().to_string()
        };

        // The checksum of a finished file changed: its jobs run again after
        // the borrow of the row is done.
        let mut recheck = false;
        {
            let row = &mut self.rows[index];
            row.d.filename = filename;
            row.d.folder = folder.clone();
            // The note of the user replaces the address of the page only when
            // there is one: an empty box leaves the file as it was.
            let note = form.note.trim();
            if !note.is_empty() {
                row.d.description = note.to_string();
            }
            row.d.category = form.category;
            row.d.custom_category = form.custom_category.clone();
            row.d.priority = form.priority;
            if !form.queue.trim().is_empty() {
                row.d.queue = form.queue.trim().to_string();
            }
            row.d.speed_limit_kbps = form.speed_limit_kbps;
            row.d.stop_at_bytes = form.stop_at_bytes;
            row.d.scheduled_at = form.scheduled_at;
            row.d.cookies = form.cookies.trim().to_string();
            row.d.auth = form.auth.trim().to_string();
            row.d.proxy = form.proxy.trim().to_string();
            row.d.name_template = form.name_template.trim().to_string();
            // The checksum of the file: a SHA-256, or a `Digest` line of a
            // server (`sha-256=…`); it is compared when the file finishes.
            let wanted = form.checksum.trim().to_string();
            let wanted = if wanted.is_empty() {
                None
            } else {
                Some(engine::normalize_checksum(&wanted))
            };
            // A new checksum on a file that is already here is checked again:
            // the old fingerprint belongs to the old answer.
            if row.d.expected_checksum != wanted {
                row.d.checksum = None;
                recheck = true;
            }
            row.d.expected_checksum = wanted;
            row.d.remote_time = form.remote_time;
            // The other addresses of the same file (the mirrors).
            row.d.mirrors = form
                .mirror_list()
                .into_iter()
                .filter(|address| address != &row.d.url)
                .collect();
            // The name of the file can be built from a template.
            if !row.d.name_template.is_empty() {
                let built = apply_name_template(
                    &row.d.name_template,
                    &row.d.filename,
                    &row.d.category,
                    &row.d.url,
                    row.d.total_bytes,
                );
                row.d.filename = sanitize_filename(&built);
            }
            // A file that was already started keeps its bytes only when it
            // stays in the same place. We do not set Paused here and restart
            // in the same frame; poll_tasks transitions it once the worker
            // has stopped, then a pending start runs.
            if row.d.status == Status::Downloading {
                if let Some(rt) = &row.rt {
                    rt.request_pause();
                }
            }
        }

        // A new checksum was given to a file that is already finished: the
        // sweep of the background jobs may start the hash again.
        if recheck {
            self.post_jobs_started.remove(&form.id);
        }

        // The folder of the category is remembered for the next file.
        if form.remember_path {
            self.prefs
                .category_folders
                .insert(form.category_label.clone(), folder);
            self.dirty = true;
        }

        if start_now {
            // Restart only after the previous worker has fully stopped.
            self.pending_start = Some(form.id);
            self.dirty = true;
        } else {
            self.dirty = true;
        }
        self.set_note(format!("{} is ready.", self.rows[index].d.filename));
    }

    fn draw_add_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_add {
            return;
        }
        let mut open = true;
        let existing_urls: Vec<String> = self.rows.iter().map(|r| r.d.url.clone()).collect();
        let probe_message = self.probe.message.clone();
        let probe_good = self.probe.good;
        let probe_running = self.probe.running;
        let auto_organize = self.prefs.auto_organize;
        let mut check_clicked = false;
        let mut form = std::mem::take(&mut self.add);

        // Auto-fill from clipboard if available
        if let Some(url) = self.clipboard_url.take() {
            if !form.batch && form.url.trim().is_empty() {
                form.url = url.clone();
                form.filename = filename_from_url(&url);
                form.category = Category::from_filename(&form.filename);
            }
        }

        let mut outcome: Option<AddIntent> = None;

        egui::Window::new(self.tr("add_download_title"))
        .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
        .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(580.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Paste a web address, or several at once, and choose where they go.")
                        .size(11.5)
                        .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.checkbox(&mut form.batch, "Add several links at once");
                ui.add_space(8.0);

                if form.batch {
                    ui.label(
                        RichText::new("One address per line")
                            .size(11.0)
                            .color(muted_color()),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut form.batch_text)
                            .desired_width(520.0)
                            .desired_rows(7)
                            .hint_text("https://example.com/first.zip\nhttps://example.com/second.pdf"),
                    );
                } else {
                    egui::Grid::new("add_grid")
                        .num_columns(2)
                        .spacing([12.0, 9.0])
                        .show(ui, |ui| {
                            ui.label("Address");
                            ui.horizontal(|ui| {
                                let url_resp = ui.add(
                                    egui::TextEdit::singleline(&mut form.url)
                                        .hint_text("https://example.com/file.zip")
                                        .desired_width(306.0),
                                );
                                if url_resp.changed() && !form.filename_touched {
                                    form.filename = filename_from_url(&form.url);
                                    form.category = Category::from_filename(&form.filename);
                                }
                                let can_check = !probe_running && is_web_url(&form.url);
                                if ui
                                    .add_enabled(
                                        can_check,
                                        egui::Button::new(
                                            RichText::new(if probe_running { "Checking" } else { "Check" })
                                                .size(11.5),
                                        )
                                        .min_size(Vec2::new(56.0, 24.0)),
                                    )
                                    .on_hover_text("Ask the server about this link before downloading")
                                    .clicked()
                                {
                                    check_clicked = true;
                                }
                            });
                            ui.end_row();

                            ui.label("File name");
                            let name_resp = ui.add(
                                egui::TextEdit::singleline(&mut form.filename)
                                    .desired_width(390.0),
                            );
                            if name_resp.changed() {
                                form.filename_touched = true;
                                form.category = Category::from_filename(&form.filename);
                            }
                            ui.end_row();

                            ui.label("Description");
                            ui.add(
                                egui::TextEdit::singleline(&mut form.description)
                                    .hint_text("Optional note")
                                    .desired_width(390.0),
                            );
                            ui.end_row();

                            ui.label("Category");
                            egui::ComboBox::from_id_salt("add_category")
                                .selected_text(form.category.label())
                                .width(150.0)
                                .show_ui(ui, |ui| {
                                    for category in Category::ALL {
                                        ui.selectable_value(
                                            &mut form.category,
                                            category,
                                            category.label(),
                                        );
                                    }
                                });
                            ui.end_row();
                        });
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Save As");
                    ui.add(
                        egui::TextEdit::singleline(&mut form.folder).desired_width(340.0),
                    );
                    if ui.button("Downloads").clicked() {
                        form.folder = default_download_folder();
                    }
                });
                if auto_organize {
                    ui.label(
                        RichText::new(
                            "Auto-organize is on: a subfolder for the file type is added automatically.",
                        )
                        .size(10.0)
                        .color(muted_color()),
                    );
                }

                if probe_running {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Asking the server…").size(11.0).color(muted_color()));
                    });
                } else if let Some(message) = &probe_message {
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new(message)
                            .size(10.8)
                            .color(if probe_good { green() } else { red() }),
                    );
                }

                if !form.batch {
                    let duplicate = existing_urls
                        .iter()
                        .any(|url| !form.url.trim().is_empty() && url == form.url.trim());
                    if duplicate {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("This address is already in the list.")
                                .size(10.8)
                                .color(amber()),
                        );
                    }
                }

                // The fingerprint of the file, when it is computed.
                if let Some(row) = self.rows.iter().find(|r| r.d.id == self.file_info.unwrap_or(0)) {
                    if let Some(hash) = &row.d.checksum {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("SHA-256: {hash}"))
                                .size(10.8)
                                .color(muted_color()),
                        );
                    }
                    if let Some(folder) = &row.d.extracted_to {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!("Archive opened in {folder}"))
                                .size(10.8)
                                .color(muted_color()),
                        );
                    }
                }

                ui.add_space(8.0);
                ui.checkbox(
                    &mut form.start_now,
                    if form.batch {
                        "Start all of them right away"
                    } else {
                        "Start downloading right away"
                    },
                );
                if let Some(error) = &form.error {
                    ui.add_space(4.0);
                    ui.colored_label(red(), error);
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let primary = if form.batch {
                        "Add all links".to_string()
                    } else if form.start_now {
                        self.tr("start_download").to_string()
                    } else {
                        self.tr("download_later").to_string()
                    };
                    if action_button(ui, &primary, true, 124.0) {
                        outcome = Some(if form.batch {
                            AddIntent::Batch
                        } else {
                            AddIntent::Single(form.start_now)
                        });
                    }
                    if action_button(ui, self.tr("cancel"), false, 80.0) {
                        outcome = Some(AddIntent::Cancel);
                    }
                });
            });

        self.add = form;

        if check_clicked && !self.show_add {
            self.show_add = true;
        }
        if check_clicked && outcome.is_none() {
            let url = self.add.url.trim().to_string();
            if !is_web_url(&url) {
                self.probe.message = Some("Enter a full web address first.".to_string());
                self.probe.good = false;
            } else {
                let (tx, rx) = mpsc::channel();
                let target = url.clone();
                let referrer = self.add.description.clone();
                let profile = self.request_profile(&Download::default());
                std::thread::spawn(move || {
                    let _ = tx.send(engine::probe(&target, &referrer, &profile));
                });
                self.probe = ProbeState {
                    running: true,
                    rx: Some(rx),
                    message: None,
                    good: false,
                };
            }
        }

        match outcome {
            Some(AddIntent::Single(start_now)) if start_now => {
                let form = self.add.clone();
                match self.insert_download(
                    NewDownload {
                        url: form.url,
                        folder: form.folder,
                        filename: form.filename,
                        description: form.description,
                        category: form.category,
                        start_now: true,
                        pending_approval: false,
                        quiet: false,
                    },
                    AddOverrides::default(),
                ) {
                    Ok(_) => {
                        self.show_add = false;
                        self.probe = ProbeState::default();
                        self.set_note("Download added.");
                    }
                    Err(message) => {
                        self.add.error = Some(message);
                        self.show_add = true;
                    }
                }
            }
            Some(AddIntent::Single(_)) => {
                let form = self.add.clone();
                match self.insert_download(
                    NewDownload {
                        url: form.url,
                        folder: form.folder,
                        filename: form.filename,
                        description: form.description,
                        category: form.category,
                        start_now: false,
                        pending_approval: false,
                        quiet: false,
                    },
                    AddOverrides::default(),
                ) {
                    Ok(_) => {
                        self.show_add = false;
                        self.probe = ProbeState::default();
                        self.set_note("Download added and held in the queue.");
                    }
                    Err(message) => {
                        self.add.error = Some(message);
                        self.show_add = true;
                    }
                }
            }
            Some(AddIntent::Batch) => {
                let urls: Vec<String> = self
                    .add
                    .batch_text
                    .lines()
                    .map(|line| line.trim().to_string())
                    .filter(|line| !line.is_empty())
                    .collect();
                if urls.is_empty() {
                    self.add.error = Some("Add at least one web address.".to_string());
                    self.show_add = true;
                } else if let Some(bad) = urls.iter().find(|url| !is_web_url(url)) {
                    self.add.error = Some(format!(
                        "\"{}\" is not a full web address (it should start with http:// or https://).",
                        ellipsize(bad, 44)
                    ));
                    self.show_add = true;
                } else {
                    let folder = self.add.folder.clone();
                    let start_now = self.add.start_now;
                    let mut added = 0usize;
                    let mut first_error: Option<String> = None;
                    for url in urls {
                        let guessed = filename_from_url(&url);
                        let category = Category::from_filename(&guessed);
                        match self.insert_download(
                            NewDownload {
                                url,
                                folder: folder.clone(),
                                filename: String::new(),
                                description: String::new(),
                                category,
                                start_now,
                                pending_approval: false,
                                quiet: false,
                            },
                            AddOverrides::default(),
                        ) {
                            Ok(_) => added += 1,
                            Err(message) => {
                                if first_error.is_none() {
                                    first_error = Some(message);
                                }
                            }
                        }
                    }
                    if added > 0 {
                        self.show_add = false;
                        self.probe = ProbeState::default();
                        self.set_note(format!("Added {added} link(s) to the list."));
                    } else {
                        self.add.error = Some(
                            first_error.unwrap_or_else(|| "No links could be added.".to_string()),
                        );
                        self.show_add = true;
                    }
                }
            }
            // Cancel: close, reset, add nothing.
            Some(AddIntent::Cancel) => {
                self.show_add = false;
                self.probe = ProbeState::default();
                self.add = AddForm::default();
            }
            // The window's own X keeps doing the same as Cancel.
            None => {
                if !open {
                    self.show_add = false;
                    self.probe = ProbeState::default();
                    self.add = AddForm::default();
                }
            }
        }
    }

    fn draw_options_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_options {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        let mut prefs = self.prefs.clone();
        let mut speed_limited = prefs.speed_limit_kbps > 0;
        let mut total_limited = prefs.speed_limit_total_kbps > 0;
        let mut remove_category: Option<usize> = None;
        let mut remove_folder: Option<String> = None;
        let mut remove_queue: Option<usize> = None;
        let mut remove_watch: Option<usize> = None;
        let mut new_watch_folder = String::new();
        let mut tab = self.pref_tab;
        egui::Window::new(self.tr("preferences"))
        .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
        .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(540.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                // --- the tabs ---------------------------------------------------
                ui.horizontal(|ui| {
                    for page in PrefTab::all() {
                        let selected = tab == page;
                        let text = RichText::new(page.label())
                            .size(12.0)
                            .strong()
                            .color(if selected {
                                accent()
                            } else {
                                muted_color()
                            });
                        if ui.selectable_label(selected, text).clicked() {
                            tab = page;
                        }
                    }
                });
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(8.0);

                match tab {
                    PrefTab::General => {
                        egui::Grid::new("prefs_general")
                            .num_columns(2)
                            .spacing([12.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("Default folder");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut prefs.default_folder)
                                            .desired_width(300.0),
                                    );
                                    if ui.button("Downloads").clicked() {
                                        prefs.default_folder = default_download_folder();
                                    }
                                });
                                ui.end_row();

                                ui.label("Appearance theme");
                                ui.horizontal(|ui| {
                                    let old_theme = prefs.theme;
                                    ui.selectable_value(&mut prefs.theme, Theme::Light, "Light");
                                    ui.selectable_value(&mut prefs.theme, Theme::Dark, "Dark");
                                    if prefs.theme != old_theme {
                                        apply_style(ctx, prefs.theme);
                                    }
                                });
                                ui.end_row();

                                ui.label("Language");
                                ui.horizontal(|ui| {
                                    for locale in Locale::ALL {
                                        ui.selectable_value(
                                            &mut prefs.locale,
                                            locale,
                                            locale.name(),
                                        );
                                    }
                                });
                                ui.end_row();
                            });
                        if prefs.locale.rtl() {
                            ui.label(
                                RichText::new("Right-to-left layout is active for this language.")
                                    .size(10.0)
                                    .color(muted_color()),
                            );
                        }
                        ui.add_space(6.0);
                        ui.checkbox(
                            &mut prefs.clipboard_monitor,
                            "Monitor clipboard for download links (auto-detect copied URLs)",
                        );
                        if prefs.clipboard_monitor != self.clipboard.enabled {
                            self.clipboard.set_enabled(prefs.clipboard_monitor);
                        }
                        ui.checkbox(
                            &mut prefs.auto_organize,
                            "Sort new downloads into a folder for their file type",
                        );
                        ui.checkbox(&mut prefs.show_details, "Show the details panel");
                        ui.checkbox(
                            &mut prefs.show_thumbnails,
                            "Show a small picture of the image files in the list",
                        );
                        ui.checkbox(
                            &mut prefs.show_dashboard,
                            "Show the activity dashboard and speed graph",
                        );
                        ui.checkbox(&mut prefs.close_to_tray, "Close to the tray instead of quitting");
                        ui.checkbox(
                            &mut prefs.always_on_top,
                            "Keep the window on top of the others",
                        );
                        ui.checkbox(&mut prefs.shortcuts, "Use the keyboard shortcuts");
                        ui.label(
                            RichText::new(
                                "Ctrl+N new · Ctrl+F search · Space pause · Del remove · Ctrl+D copy · Ctrl+T start all",
                            )
                            .size(10.0)
                            .color(muted_color()),
                        );

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Updates")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.checkbox(
                            &mut prefs.updates.check_on_start,
                            "Check for a new version when the app starts",
                        );
                        ui.horizontal(|ui| {
                            ui.label("Update URL");
                            ui.add(
                                egui::TextEdit::singleline(&mut prefs.updates.check_url)
                                    .desired_width(320.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Access token");
                            ui.add(
                                egui::TextEdit::singleline(&mut prefs.updates.token)
                                    .password(true)
                                    .hint_text("only for a private repository")
                                    .desired_width(220.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Check now").clicked() {
                                self.start_update_check();
                            }
                            if !prefs.updates.note.is_empty() {
                                ui.label(
                                    RichText::new(&prefs.updates.note)
                                        .size(10.5)
                                        .color(muted_color()),
                                );
                            }
                        });
                        if !prefs.updates.found_version.is_empty()
                            && crate::update::is_newer(
                                env!("CARGO_PKG_VERSION"),
                                &prefs.updates.found_version,
                            )
                        {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Version {} is available.",
                                        prefs.updates.found_version
                                    ))
                                    .size(11.0)
                                    .color(accent()),
                                );
                                if ui.button("Open download page").clicked() {
                                    let url = prefs.updates.found_url.clone();
                                    if !url.is_empty() {
                                        let _ = crate::update::open_url(&url);
                                    }
                                }
                            });
                        }
                        ui.label(
                            RichText::new(
                                "The app told you as soon as a newer version is published on the release page.",
                            )
                            .size(10.0)
                            .color(muted_color()),
                        );

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Import and export")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "The list of the downloads can be written in a file and read again, on this computer or on another one.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Export the list…").clicked() {
                                self.transfer.open = true;
                            }
                            if ui.button("Import a list…").clicked() {
                                self.transfer.open = true;
                            }
                            if ui.button("Import the downloads of the browser").clicked() {
                                self.transfer.open = true;
                            }
                        });
                        ui.label(
                            RichText::new(
                                "The browser gives the files it downloaded before, so the old list can be brought back.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                    }

                    PrefTab::Downloads => {
                        egui::Grid::new("prefs_downloads")
                            .num_columns(2)
                            .spacing([12.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("At the same time");
                                ui.horizontal(|ui| {
                                    design::slider(ui, &mut prefs.max_concurrent, 1..=8, "");
                                    ui.label("files");
                                });
                                ui.end_row();

                                ui.label("Pieces per file");
                                ui.horizontal(|ui| {
                                    design::slider(
                                        ui,
                                        &mut prefs.connections,
                                        1..=engine::MAX_CONNECTIONS,
                                        "",
                                    );
                                    ui.label("parallel connections");
                                    // A preview of the spectrum: the number of
                                    // connections is what colours the map of a
                                    // download, so the setting shows its own
                                    // colours here.
                                    let (preview, _) = ui.allocate_exact_size(
                                        Vec2::new(96.0, 12.0),
                                        Sense::hover(),
                                    );
                                    let block = preview.width()
                                        / prefs.connections.max(1) as f32;
                                    for index in 0..prefs.connections.max(1) {
                                        let cell = Rect::from_min_size(
                                            egui::pos2(
                                                preview.left() + block * index as f32,
                                                preview.top(),
                                            ),
                                            Vec2::new((block - 1.5).max(1.5), preview.height()),
                                        );
                                        ui.painter().rect_filled(
                                            cell,
                                            2.0,
                                            design::spectrum(index, self.prefs.theme == Theme::Dark),
                                        );
                                    }
                                });
                                ui.end_row();

                                ui.label("Speed limit");
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut speed_limited, "Limit each download");
                                    if !speed_limited {
                                        prefs.speed_limit_kbps = 0;
                                    } else if prefs.speed_limit_kbps == 0 {
                                        prefs.speed_limit_kbps = 1024;
                                    }
                                    ui.add_enabled(
                                        speed_limited,
                                        egui::DragValue::new(&mut prefs.speed_limit_kbps)
                                            .range(16..=1_048_576)
                                            .speed(64)
                                            .suffix(" KB/s"),
                                    );
                                });
                                ui.end_row();

                                ui.label("All together");
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut total_limited,
                                        "Limit all the downloads together",
                                    );
                                    if !total_limited {
                                        prefs.speed_limit_total_kbps = 0;
                                    } else if prefs.speed_limit_total_kbps == 0 {
                                        prefs.speed_limit_total_kbps = 4096;
                                    }
                                    ui.add_enabled(
                                        total_limited,
                                        egui::DragValue::new(
                                            &mut prefs.speed_limit_total_kbps,
                                        )
                                        .range(16..=1_048_576)
                                        .speed(64)
                                        .suffix(" KB/s"),
                                    );
                                });
                                ui.end_row();

                                // The limit can follow the clock: the line is
                                // busy in the day and free at night.
                                ui.label("Follow the clock");
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut prefs.speed_schedule.enabled,
                                        "Change the limit with the hours",
                                    );
                                    ui.label("from");
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut prefs.speed_schedule.start_hour,
                                        )
                                        .range(0..=23)
                                        .speed(1),
                                    );
                                    ui.label(":");
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut prefs.speed_schedule.start_minute,
                                        )
                                        .range(0..=59)
                                        .speed(1),
                                    );
                                    ui.label("to");
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut prefs.speed_schedule.stop_hour,
                                        )
                                        .range(0..=23)
                                        .speed(1),
                                    );
                                    ui.label(":");
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut prefs.speed_schedule.stop_minute,
                                        )
                                        .range(0..=59)
                                        .speed(1),
                                    );
                                });
                                ui.end_row();

                                ui.label("Busy hours");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut prefs.speed_schedule.limit_kbps,
                                        )
                                        .range(0..=1_048_576)
                                        .speed(64)
                                        .suffix(" KB/s"),
                                    );
                                    ui.label("free hours");
                                    ui.add(
                                        egui::DragValue::new(
                                            &mut prefs.speed_schedule.free_kbps,
                                        )
                                        .range(0..=1_048_576)
                                        .speed(64)
                                        .suffix(" KB/s"),
                                    );
                                });
                                ui.end_row();
                            });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "The limit can be changed while the downloads run: the speed follows at once. A file can also have its own limit (File info -> Options).",
                            )
                            .size(10.0)
                            .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        ui.checkbox(&mut prefs.auto_start, "Start queued downloads automatically");
                        ui.add_space(4.0);
                        // The switch that decides whether a captured link is
                        // fetched at once or waits for the user. It is off by
                        // default: a download nobody asked for must not start.
                        ui.checkbox(
                            &mut prefs.auto_start_captures,
                            self.tr("auto_start_captures"),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} - {}",
                                self.tr("pending_approval"),
                                self.tr("pending_help")
                            ))
                            .size(10.0)
                            .color(muted_color()),
                        );
                        ui.add_space(4.0);
                        // The IDM way: the details of the file are shown while
                        // the bytes are already coming.
                        ui.checkbox(
                            &mut prefs.start_while_asking,
                            "Start downloading while the File Info window is open",
                        );
                        ui.checkbox(
                            &mut prefs.show_transfer_window,
                            "Open the transfer window when a download starts",
                        );
                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut prefs.verify_checksum,
                            "Keep the fingerprint (SHA-256) of the finished files",
                        );
                        ui.checkbox(
                            &mut prefs.remote_time,
                            "Put the date of the server on the finished files (remote time)",
                        );
                        if prefs.remote_time {
                            ui.label(
                                RichText::new(
                                    "The file keeps the date the site gave it, so a backup tool can skip it next time.",
                                )
                                .size(10.0)
                                .color(muted_color()),
                            );
                        }
                        ui.checkbox(
                            &mut prefs.auto_extract,
                            "Open the zip archives when the download is finished",
                        );
                        if prefs.auto_extract {
                            ui.checkbox(
                                &mut prefs.delete_archive_after_extract,
                                "Remove the archive once it is open",
                            );
                        }
                        ui.label(
                            RichText::new(
                                "The archives are open in a folder of their own, next to the file.",
                            )
                            .size(10.0)
                            .color(muted_color()),
                        );
                        ui.label(
                            RichText::new(
                                "The file info window: the name, the category and the folder are chosen before the file is fetched.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Partial files pause safely and continue from where they left off when the server supports it. More pieces can be faster, but some servers prefer fewer.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Streams: join video + audio")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "YouTube and other sites serve the video and the sound separately. Put the two files together into one MP4 with ffmpeg.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.checkbox(
                            &mut prefs.merge_dash,
                            "Join the tracks of a stream automatically when both are downloaded",
                        );
                        ui.horizontal(|ui| {
                            ui.label("ffmpeg path");
                            ui.add(
                                egui::TextEdit::singleline(&mut prefs.ffmpeg_path)
                                    .desired_width(220.0)
                                    .hint_text("ffmpeg (from PATH)"),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Video");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.merge_video)
                                    .desired_width(180.0)
                                    .hint_text("video.mp4"),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Audio");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.merge_audio)
                                    .desired_width(180.0)
                                    .hint_text("audio.m4a"),
                            );
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Join into MP4").clicked() {
                                let video = PathBuf::from(self.merge_video.trim());
                                let audio = PathBuf::from(self.merge_audio.trim());
                                let output = video.with_extension("joined.mp4");
                                let pair = DashPair::new(video, audio, output);
                                self.merge_status = match pair.merge(&prefs.ffmpeg_path) {
                                    Ok(path) => format!("Saved: {}", path.display()),
                                    Err(err) => format!("Could not join: {err}"),
                                };
                            }
                            if ui.button("Check ffmpeg").clicked() {
                                self.merge_status = if media_merge::ffmpeg_available(&prefs.ffmpeg_path) {
                                    "ffmpeg is available".to_string()
                                } else {
                                    "ffmpeg not found — set its path above".to_string()
                                };
                            }
                        });
                        if !self.merge_status.is_empty() {
                            ui.label(
                                RichText::new(&self.merge_status)
                                    .size(10.5)
                                    .color(muted_color()),
                            );
                        }

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("External tools")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "yt-dlp hands a video page to FlowGet as a file (it picks the best video + audio and asks ffmpeg to join them). Both are found next to the app, in its tool folder, or on PATH — and the official build can be downloaded here.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        self.tool_row(ui, &mut prefs, crate::tools::Tool::YtDlp, 0);
                        self.tool_row(ui, &mut prefs, crate::tools::Tool::Ffmpeg, 1);
                    }

                    PrefTab::Categories => {
                        ui.label(
                            RichText::new("Your own file groups")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "A file with one of these extensions is saved in its own folder when sorting is on.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        egui::Grid::new("custom_categories_grid")
                            .num_columns(4)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Name").size(10.0).strong().color(muted_color()),
                                );
                                ui.label(
                                    RichText::new("Extensions")
                                        .size(10.0)
                                        .strong()
                                        .color(muted_color()),
                                );
                                ui.label(
                                    RichText::new("Folder")
                                        .size(10.0)
                                        .strong()
                                        .color(muted_color()),
                                );
                                ui.label("");
                                ui.end_row();
                                for (index, category) in prefs.custom_categories.iter_mut().enumerate() {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut category.name)
                                            .desired_width(105.0)
                                            .hint_text("Design"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut category.extensions)
                                            .desired_width(140.0)
                                            .hint_text("psd ai sketch"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut category.folder)
                                            .desired_width(125.0)
                                            .hint_text("Design"),
                                    );
                                    if ui.small_button("Remove").clicked() {
                                        remove_category = Some(index);
                                    }
                                    ui.end_row();
                                }
                            });
                        if let Some(index) = remove_category {
                            if index < prefs.custom_categories.len() {
                                prefs.custom_categories.remove(index);
                            }
                        }
                        ui.add_space(4.0);
                        if ui.button("+ Add category").clicked() {
                            prefs.custom_categories.push(CustomCategory::default());
                        }

                        // The folders that were remembered for a category.
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Remembered folders")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "The \"Download file info\" window remembers the folder of a category when the box is ticked.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.add_space(4.0);
                        let folders: Vec<(String, String)> = prefs
                            .category_folders
                            .iter()
                            .map(|(name, folder)| (name.clone(), folder.clone()))
                            .collect();
                        if folders.is_empty() {
                            ui.label(
                                RichText::new("No folder is remembered yet.")
                                    .size(10.5)
                                    .color(muted_color()),
                            );
                        }
                        for (name, folder) in folders {
                            let forget = name.clone();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(name).size(11.0).strong().color(text_color()),
                                );
                                ui.label(
                                    RichText::new(folder).size(10.5).color(muted_color()),
                                );
                                if ui.small_button("Forget").clicked() {
                                    remove_folder = Some(forget.clone());
                                }
                            });
                        }
                        if let Some(name) = remove_folder {
                            prefs.category_folders.remove(&name);
                        }
                    }

                    PrefTab::Columns => {
                        ui.label(
                            RichText::new("Columns of the download list")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new("The file name is always shown. Uncheck a column to hide it.")
                                .size(10.5)
                                .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut prefs.columns.status, "Status");
                            ui.checkbox(&mut prefs.columns.size, "Size");
                            ui.checkbox(&mut prefs.columns.progress, "Progress");
                            ui.checkbox(&mut prefs.columns.speed, "Transfer rate");
                            ui.checkbox(&mut prefs.columns.eta, "Time left");
                            ui.checkbox(&mut prefs.columns.priority, "Priority");
                        });
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("The panels of the window")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(6.0);
                        ui.checkbox(&mut prefs.show_details, "Show the details panel");
                        ui.checkbox(
                            &mut prefs.show_dashboard,
                            "Show the activity dashboard and speed graph",
                        );
                    }

                    PrefTab::Lists => {
                        ui.label(
                            RichText::new("The lists of downloads")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "Every download belongs to a list. The list that is open in the side bar shows only its own downloads.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        egui::Grid::new("queues_grid")
                            .num_columns(4)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Name").size(10.0).strong().color(muted_color()),
                                );
                                ui.label(
                                    RichText::new("Downloads")
                                        .size(10.0)
                                        .strong()
                                        .color(muted_color()),
                                );
                                ui.label("");
                                ui.end_row();
                                for index in 0..prefs.queues.len() {
                                    let count = self
                                        .rows
                                        .iter()
                                        .filter(|r| r.d.queue == prefs.queues[index].name)
                                        .count();
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut prefs.queues[index].name,
                                        )
                                        .desired_width(160.0),
                                    );
                                    ui.label(RichText::new(count.to_string()).size(11.0));
                                    // Per-list concurrent limit (0 = app default).
                                    ui.add(egui::DragValue::new(&mut prefs.queues[index].max_concurrent).range(0..=99));
                                    if ui.small_button("Remove").clicked() {
                                        remove_queue = Some(index);
                                    }
                                    ui.end_row();
                                }
                            });
                        if let Some(index) = remove_queue {
                            if index < prefs.queues.len() {
                                let name = prefs.queues[index].name.clone();
                                prefs.queues.remove(index);
                                // The downloads of the list go back to the
                                // first one.
                                for row in self.rows.iter_mut() {
                                    if row.d.queue == name {
                                        row.d.queue = prefs
                                            .queues
                                            .first()
                                            .map(|q| q.name.clone())
                                            .unwrap_or_default();
                                    }
                                }
                            }
                        }
                        ui.add_space(4.0);
                        if ui.button("+ Add a list").clicked() {
                            prefs.queues.push(Queue::new("New list"));
                        }

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("The folders that are watched")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new(
                                "Every new link file (.url, .magnet, .txt) in these folders starts a download.",
                            )
                            .size(10.5)
                            .color(muted_color()),
                        );
                        ui.add_space(6.0);
                        let folders = prefs.watch_folders.clone();
                        for (index, folder) in folders.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(folder.clone())
                                        .size(11.0)
                                        .color(text_color()),
                                );
                                if ui.small_button("Remove").clicked() {
                                    remove_watch = Some(index);
                                }
                            });
                        }
                        if let Some(index) = remove_watch {
                            if index < prefs.watch_folders.len() {
                                prefs.watch_folders.remove(index);
                            }
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut new_watch_folder)
                                    .hint_text("D:\\Downloads\\Inbox")
                                    .desired_width(300.0),
                            );
                            if ui.button("Add").clicked() {
                                let folder = new_watch_folder.trim().to_string();
                                if !folder.is_empty()
                                    && !prefs.watch_folders.iter().any(|f| f == &folder)
                                {
                                    prefs.watch_folders.push(folder);
                                }
                                new_watch_folder.clear();
                            }
                        });
                    }

                    PrefTab::Appearance => {
                        // The page Prism calls "Appearance": the accent, the
                        // density of the list, the motion, and the two windows
                        // that are always on top.
                        ui.label(
                            RichText::new("The look of the window")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(8.0);
                        egui::Grid::new("appearance_grid")
                            .num_columns(2)
                            .spacing([14.0, 12.0])
                            .show(ui, |ui| {
                                ui.label("Accent");
                                ui.horizontal(|ui| {
                                    for (index, colour) in design::ACCENTS.iter().enumerate() {
                                        let (rect, hit) = ui
                                            .allocate_exact_size(Vec2::splat(22.0), Sense::click());
                                        let painter = ui.painter();
                                        painter.circle_filled(rect.center(), 8.5, *colour);
                                        if prefs.accent as usize == index {
                                            painter.circle_stroke(
                                                rect.center(),
                                                10.5,
                                                Stroke::new(1.8_f32, text_color()),
                                            );
                                        }
                                        let picked = hit.clicked();
                                        if hit.hovered() {
                                            hit.clone().on_hover_text(
                                                [
                                                    "Indigo", "Violet", "Blue", "Cyan", "Teal",
                                                    "Rose",
                                                ][index.min(5)],
                                            );
                                        }
                                        if picked {
                                            prefs.accent = index as u8;
                                            design::set_accent(prefs.accent);
                                        }
                                    }
                                });
                                ui.end_row();

                                ui.label("Row density");
                                ui.horizontal(|ui| {
                                    for density in Density::ALL {
                                        ui.selectable_value(
                                            &mut prefs.density,
                                            density,
                                            density.label(),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(if prefs.density.compact() {
                                            "One line per row"
                                        } else {
                                            "Two lines and the map of the pieces"
                                        })
                                        .size(10.5)
                                        .color(muted_color()),
                                    );
                                });
                                ui.end_row();

                                ui.label("Motion");
                                ui.horizontal(|ui| {
                                    for motion in MotionPref::ALL {
                                        ui.selectable_value(
                                            &mut prefs.motion,
                                            motion,
                                            motion.label(),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(match prefs.motion {
                                            MotionPref::Full => "Everything moves",
                                            MotionPref::Reduced => "The loops stop",
                                            MotionPref::Off => "Nothing moves",
                                        })
                                        .size(10.5)
                                        .color(muted_color()),
                                    );
                                });
                                ui.end_row();

                                ui.label("Zoom");
                                ui.horizontal(|ui| {
                                    for (step, label) in [(-2, "80 %"), (0, "100 %"), (2, "120 %")] {
                                        let chosen = self.zoom_step == step;
                                        if ui.selectable_label(chosen, label).clicked() {
                                            self.zoom_step = step;
                                        }
                                    }
                                    ui.label(
                                        RichText::new("Ctrl + / Ctrl - / Ctrl 0")
                                            .size(10.5)
                                            .color(muted_color()),
                                    );
                                });
                                ui.end_row();
                            });

                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("The windows")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(8.0);
                        egui::Grid::new("appearance_windows")
                            .num_columns(2)
                            .spacing([14.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("Mini window");
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut prefs.mini_window, "");
                                    ui.label(
                                        RichText::new(
                                            "A 360 x 220 card over the other programs, \
                                             with the running downloads",
                                        )
                                        .size(10.5)
                                        .color(muted_color()),
                                    );
                                });
                                ui.end_row();
                                ui.label("Always on top");
                                ui.checkbox(&mut prefs.always_on_top, "Keep the window over the others");
                                ui.end_row();
                            });

                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("When everything has finished")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(8.0);
                        egui::Grid::new("appearance_post")
                            .num_columns(2)
                            .spacing([14.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("Post-action");
                                egui::ComboBox::from_id_salt("post_action")
                                    .selected_text(prefs.post_action.label())
                                    .width(210.0)
                                    .show_ui(ui, |ui| {
                                        for action in PostAction::ALL {
                                            ui.selectable_value(
                                                &mut prefs.post_action,
                                                action,
                                                action.label(),
                                            );
                                        }
                                    });
                                ui.end_row();
                                ui.label("");
                                ui.label(
                                    RichText::new(crate::power::describe(prefs.post_action))
                                        .size(10.5)
                                        .color(muted_color()),
                                );
                                ui.end_row();
                                ui.label("Countdown");
                                ui.horizontal(|ui| {
                                    let mut delay = prefs.post_action_delay as i32;
                                    design::slider(ui, &mut delay, 0..=300, " s");
                                    prefs.post_action_delay = delay.max(0) as u32;
                                    ui.label(
                                        RichText::new("0 runs it at once")
                                            .size(10.5)
                                            .color(muted_color()),
                                    );
                                });
                                ui.end_row();
                            });

                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if action_button(ui, "Show the welcome again", false, 190.0) {
                                self.prefs.onboarding_done = false;
                                self.onboarding_step = Some(0);
                                self.dirty = true;
                            }
                        });
                    }
                    PrefTab::Network => {
                        ui.label(
                            RichText::new("The requests of the app")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add_space(6.0);
                        egui::Grid::new("network_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Browser name");
                                ui.add(
                                    egui::TextEdit::singleline(&mut prefs.user_agent)
                                        .hint_text("The usual Chrome name")
                                        .desired_width(300.0),
                                );
                                ui.end_row();
                                ui.label("Proxy");
                                ui.add(
                                    egui::TextEdit::singleline(&mut prefs.proxy)
                                        .hint_text("127.0.0.1:8080")
                                        .desired_width(300.0),
                                );
                                ui.end_row();
                                ui.label("Torrent program");
                                ui.add(
                                    egui::TextEdit::singleline(&mut prefs.torrent_handler)
                                        .hint_text("default handler")
                                        .desired_width(300.0),
                                );
                                ui.end_row();
                                ui.label("The file that is already there");
                                egui::ComboBox::from_id_salt("prefs_duplicate")
                                    .selected_text(prefs.duplicate_action.label())
                                    .width(220.0)
                                    .show_ui(ui, |ui| {
                                        for action in [
                                            DuplicateAction::Ask,
                                            DuplicateAction::Overwrite,
                                            DuplicateAction::Rename,
                                            DuplicateAction::Skip,
                                        ] {
                                            if ui
                                                .selectable_label(
                                                    prefs.duplicate_action == action,
                                                    action.label(),
                                                )
                                                .clicked()
                                            {
                                                prefs.duplicate_action = action;
                                            }
                                        }
                                    });
                                ui.end_row();
                            });
                        ui.add_space(8.0);
                        ui.checkbox(
                            &mut prefs.auto_retry,
                            "Try again the downloads that failed",
                        );
                        ui.horizontal(|ui| {
                            ui.label("How many times");
                            ui.add(
                                egui::DragValue::new(&mut prefs.auto_retry_times)
                                    .range(1..=10),
                            );
                        });
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("The name of a new file")
                                .size(13.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut prefs.name_template)
                                .hint_text("{name} - {quality} [{date}].{ext}")
                                .desired_width(330.0),
                        );
                        ui.label(
                            RichText::new(
                                "The words of the template: {name} {ext} {date} {time} {category} {size} {host} {quality}",
                            )
                            .size(10.0)
                            .color(muted_color()),
                        );
                        ui.add_space(8.0);
                        ui.checkbox(&mut prefs.sound_on_complete, "Play a sound when a file is finished");
                        // The eleven chimes of Prism, with a Play button: a
                        // picker that cannot be heard is a list of names.
                        if prefs.sound_on_complete {
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                let mut chosen = prefs.complete_sound;
                                egui::ComboBox::from_id_salt("complete_sound")
                                    .selected_text(chosen.label())
                                    .width(170.0)
                                    .show_ui(ui, |ui| {
                                        for choice in SoundChoice::ALL {
                                            let selected = choice == chosen;
                                            if ui
                                                .selectable_label(selected, choice.label())
                                                .clicked()
                                            {
                                                chosen = choice;
                                            }
                                        }
                                    });
                                prefs.complete_sound = chosen;
                                if ui.button("Play").clicked() {
                                    crate::sound::complete(prefs.complete_sound);
                                }
                            });
                        }
                        ui.checkbox(
                            &mut prefs.sound_on_failed,
                            "Play a sound when a download has failed for good",
                        );
                        ui.checkbox(
                            &mut prefs.notify_on_complete,
                            "Show the number of finished files next to the icon of the tray",
                        );
                        ui.checkbox(
                            &mut prefs.windows_toast,
                            "Show a Windows notification when a file is finished",
                        );
                        ui.checkbox(&mut prefs.keep_history, "Keep the finished files in the list");
                        ui.horizontal(|ui| {
                            ui.label("Keep them for");
                            ui.add(egui::DragValue::new(&mut prefs.history_days).range(1..=3650));
                            ui.label("days");
                        });
                    }
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Close", true, 80.0) {
                        close_clicked = true;
                    }
                });
            });
        self.pref_tab = tab;
        self.prefs = prefs;
        if !open || close_clicked {
            self.show_options = false;
            self.dirty = true;
        }
    }

    fn draw_scheduler_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_scheduler {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        let mut scheduler = self.prefs.scheduler.clone();
        let now = chrono::Local::now();
        let allowed = scheduler.allows_now(now.hour() * 60 + now.minute());
        egui::Window::new(self.tr("scheduler"))
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Only start queued downloads inside a daily time window.")
                        .size(11.5)
                        .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.checkbox(&mut scheduler.enabled, "Use a schedule");
                ui.add_space(8.0);
                ui.add_enabled_ui(scheduler.enabled, |ui| {
                    egui::Grid::new("sched_grid")
                        .num_columns(4)
                        .spacing([8.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("From");
                            ui.add(
                                egui::DragValue::new(&mut scheduler.start_hour)
                                    .range(0..=23)
                                    .speed(1),
                            );
                            ui.label(":");
                            ui.add(
                                egui::DragValue::new(&mut scheduler.start_minute)
                                    .range(0..=59)
                                    .speed(1),
                            );
                            ui.end_row();
                            ui.label("To");
                            ui.add(
                                egui::DragValue::new(&mut scheduler.stop_hour)
                                    .range(0..=23)
                                    .speed(1),
                            );
                            ui.label(":");
                            ui.add(
                                egui::DragValue::new(&mut scheduler.stop_minute)
                                    .range(0..=59)
                                    .speed(1),
                            );
                            ui.end_row();
                        });
                });
                ui.add_space(6.0);
                let state = if !scheduler.enabled {
                    "The schedule is off, so the queue can run any time."
                } else if allowed {
                    "The queue is inside its window right now."
                } else {
                    "The queue is outside its window right now."
                };
                ui.label(RichText::new(state).size(11.0).color(muted_color()));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Close", true, 80.0) {
                        close_clicked = true;
                    }
                });
            });
        self.prefs.scheduler = scheduler;
        if !open || close_clicked {
            self.show_scheduler = false;
            self.dirty = true;
        }
    }

    fn draw_grabber_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_grabber {
            return;
        }
        let mut open = true;
        let mut grabber = std::mem::take(&mut self.grabber);
        let mut outcome: Option<Vec<GrabLink>> = None;
        let mut close = false;

        egui::Window::new(self.tr("grabber"))
        .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
        .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(720.0)
            .default_height(520.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(2.0);
                // The three steps of the page grabber, the way Prism's
                // `GrabberSheet.tsx` numbers them: a long dialog that says
                // where one is and what comes next.
                let step = if !grabber.items.is_empty() || grabber.scanning {
                    2
                } else if !grabber.url.trim().is_empty() {
                    1
                } else {
                    0
                };
                ui.horizontal(|ui| {
                    for (index, label) in ["Paste the page", "Scan it", "Choose the files"]
                        .into_iter()
                        .enumerate()
                    {
                        let index = index as u8;
                        let done = step > index;
                        let here = step == index;
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        let painter = ui.painter();
                        if done {
                            painter.circle_filled(dot.center(), 6.5, green());
                            painter.text(
                                dot.center(),
                                Align2::CENTER_CENTER,
                                "v",
                                FontId::proportional(8.5),
                                WHITE,
                            );
                        } else if here {
                            painter.circle_filled(dot.center(), 6.5, accent());
                            painter.text(
                                dot.center(),
                                Align2::CENTER_CENTER,
                                format!("{}", index + 1),
                                FontId::proportional(9.0),
                                design::on_accent(),
                            );
                        } else {
                            painter.circle_stroke(
                                dot.center(),
                                6.0,
                                Stroke::new(1.2_f32, card_border(self.prefs.theme)),
                            );
                            painter.text(
                                dot.center(),
                                Align2::CENTER_CENTER,
                                format!("{}", index + 1),
                                FontId::proportional(9.0),
                                muted_color(),
                            );
                        }
                        ui.label(
                            RichText::new(label)
                                .size(10.5)
                                .color(if here { text_color() } else { muted_color() }),
                        );
                        if index < 2 {
                            let (line, _) =
                                ui.allocate_exact_size(Vec2::new(18.0, 1.0), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    egui::pos2(line.left(), line.center().y),
                                    egui::pos2(line.right(), line.center().y),
                                ],
                                Stroke::new(1.0_f32, card_border(self.prefs.theme)),
                            );
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Scan a web page for files and add the ones you want to the download list.",
                    )
                    .size(11.5)
                    .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut grabber.url)
                            .hint_text("https://example.com/downloads")
                            .desired_width(360.0),
                    );
                    let current_filter = grabber.filter();
                    egui::ComboBox::from_id_salt("grab_filter")
                        .selected_text(current_filter.label())
                        .width(130.0)
                        .show_ui(ui, |ui| {
                            for filter in [
                                GrabFilter::All,
                                GrabFilter::Video,
                                GrabFilter::Music,
                                GrabFilter::Documents,
                                GrabFilter::Programs,
                                GrabFilter::Compressed,
                            ] {
                                if ui
                                    .selectable_label(
                                        current_filter == filter,
                                        filter.label(),
                                    )
                                    .clicked()
                                {
                                    grabber.filter = Some(filter);
                                }
                            }
                        });
                    let scan = ui.add_enabled(
                        !grabber.scanning && is_web_url(&grabber.url),
                        egui::Button::new(RichText::new("Scan page").size(13.0).color(design::on_accent()))
                            .min_size(Vec2::new(92.0, 30.0))
                            .fill(accent()),
                    );
                    if scan.clicked() {
                        grabber.items.clear();
                        grabber.error = None;
                        grabber.scanning = true;
                        let (tx, rx) = mpsc::channel();
                        let url = grabber.url.clone();
                        let filter = grabber.filter();
                        std::thread::spawn(move || {
                            let _ = tx.send(engine::scan_links(&url, filter));
                        });
                        grabber.rx = Some(rx);
                    }
                    // A page a scanner cannot read (a player that is a script)
                    // is a job for yt-dlp: it is the one tool that reads the
                    // page the way a browser does and hands back one file.
                    if crate::tools::available(crate::tools::Tool::YtDlp, &self.prefs.ytdlp_path)
                        && ui
                            .add_enabled(
                                !grabber.scanning && is_web_url(&grabber.url),
                                egui::Button::new("Download with yt-dlp"),
                            )
                            .on_hover_text(
                                "yt-dlp reads the page itself and saves the best video + audio as one file",
                            )
                            .clicked()
                    {
                        use crate::tools;
                        grabber.items.clear();
                        grabber.error = None;
                        grabber.scanning = true;
                        grabber.ytdlp = true;
                        let (tx, rx) = mpsc::channel();
                        let url = grabber.url.clone();
                        let ytdlp = self.prefs.ytdlp_path.clone();
                        let ffmpeg = self.prefs.ffmpeg_path.clone();
                        std::thread::spawn(move || {
                            let result = tools::read_media(&url, &ytdlp, &ffmpeg);
                            let _ = tx.send(result);
                        });
                        grabber.rx = Some(rx);
                    }
                });
                if grabber.scanning {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Reading the page...").size(11.5).color(muted_color()));
                    });
                }
                if let Some(error) = &grabber.error {
                    ui.add_space(6.0);
                    ui.colored_label(red(), error);
                }
                ui.add_space(8.0);
                if !grabber.items.is_empty() {
                    ui.horizontal(|ui| {
                        let selected = grabber.items.iter().filter(|i| i.selected).count();
                        ui.label(
                            RichText::new(format!(
                                "{} file{} found, {} selected",
                                grabber.items.len(),
                                if grabber.items.len() == 1 { "" } else { "s" },
                                selected
                            ))
                            .size(11.0)
                            .color(muted_color()),
                        );
                        if ui.button("Select all").clicked() {
                            for item in &mut grabber.items {
                                item.selected = true;
                            }
                        }
                        if ui.button("Select none").clicked() {
                            for item in &mut grabber.items {
                                item.selected = false;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for item in &mut grabber.items {
                                let dashed = engine::is_dash_manifest(&item.url);
                                ui.horizontal(|ui| {
                                    if dashed {
                                        item.selected = false;
                                        ui.add_enabled(
                                            false,
                                            egui::Checkbox::new(&mut item.selected, ""),
                                        );
                                    } else {
                                        ui.checkbox(&mut item.selected, "");
                                    }
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(22.0),
                                        Sense::hover(),
                                    );
                                    paint_file_icon(
                                        ui.painter(),
                                        rect,
                                        item.category,
                                        &item.name,
                                        22.0,
                                    );
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(ellipsize(&item.name, 62))
                                                .size(12.0)
                                                .color(text_color()),
                                        );
                                        ui.label(
                                            RichText::new(ellipsize(&item.url, 88))
                                                .size(9.5)
                                                .color(muted_color()),
                                        );
                                        if dashed {
                                            ui.label(
                                                RichText::new(
                                                    "DASH manifest - not downloaded yet; play the video in the browser and capture its stream",
                                                )
                                                .size(9.0)
                                                .color(amber()),
                                            );
                                        }
                                    });
                                });
                                ui.add_space(2.0);
                            }
                        });
                } else if !grabber.scanning && grabber.error.is_none() {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("Scan a page to see the files it links to.")
                            .size(11.5)
                            .color(muted_color()),
                    );
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let selected: Vec<GrabLink> = grabber
                        .items
                        .iter()
                        .filter(|i| i.selected)
                        .cloned()
                        .collect();
                    let can_add = !selected.is_empty();
                    let label = if can_add {
                        format!("Add {} selected", selected.len())
                    } else {
                        "Add selected".to_string()
                    };
                    if action_button(ui, &label, true, 130.0) && can_add {
                        outcome = Some(selected);
                    }
                    if action_button(ui, "Close", false, 80.0) {
                        close = true;
                    }
                });
            });

        self.grabber = grabber;
        if let Some(items) = outcome {
            let folder = self.prefs.default_folder.clone();
            let mut added = 0;
            for item in items {
                if self
                    .insert_download(
                        NewDownload {
                            url: item.url,
                            folder: folder.clone(),
                            filename: item.name,
                            description: String::new(),
                            category: item.category,
                            start_now: true,
                            pending_approval: false,
                            quiet: false,
                        },
                        AddOverrides::default(),
                    )
                    .is_ok()
                {
                    added += 1;
                }
            }
            if added > 0 {
                self.set_note(format!("Added {added} file(s) from the page."));
                self.show_grabber = false;
            }
        } else if close || !open {
            self.show_grabber = false;
        }
    }

    fn draw_media_sniffer_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_media_sniffer {
            return;
        }
        let mut open = true;
        let mut sniffer = std::mem::take(&mut self.sniffer);
        let mut outcome: Option<Vec<engine::MediaStream>> = None;
        let mut found_to_add: Vec<FoundStream> = Vec::new();
        let mut close = false;

        egui::Window::new(self.tr("media_sniffer"))
        .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
        .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(720.0)
            .default_height(520.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Scan a web page for video/audio streams (m3u8, mpd, mp4, YouTube, Vimeo, etc.)",
                    )
                    .size(11.5)
                    .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut sniffer.url)
                            .hint_text("https://example.com/video-page")
                            .desired_width(420.0),
                    );
                    let scan = ui.add_enabled(
                        !sniffer.scanning && is_web_url(&sniffer.url),
                        egui::Button::new(RichText::new("Scan for Media").size(13.0).color(design::on_accent()))
                            .min_size(Vec2::new(110.0, 30.0))
                            .fill(accent()),
                    );
                    if scan.clicked() {
                        sniffer.streams.clear();
                        sniffer.error = None;
                        sniffer.scanning = true;
                        let (tx, rx) = mpsc::channel();
                        let url = sniffer.url.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(engine::scan_media_streams(&url));
                        });
                        sniffer.rx = Some(rx);
                    }
                });
                if sniffer.scanning {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Scanning for media streams...").size(11.5).color(muted_color()));
                    });
                }
                if let Some(error) = &sniffer.error {
                    ui.add_space(6.0);
                    ui.colored_label(red(), error);
                }
                // The streams the browser found in the pages: the extension
                // watches the answers and the media elements of the page.
                if !self.found_streams.is_empty() {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(format!(
                            "Found by the browser ({} stream{})",
                            self.found_streams.len(),
                            if self.found_streams.len() == 1 { "" } else { "s" }
                        ))
                        .size(11.5)
                        .strong(),
                    );
                    ui.add_space(2.0);
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for stream in self.found_streams.iter().rev() {
                                ui.horizontal(|ui| {
                                    let type_color = match stream.stream_type() {
                                        engine::MediaStreamType::M3u8 => Color32::from_rgb(0x1F, 0x6F, 0xD0),
                                        engine::MediaStreamType::Mpd => Color32::from_rgb(0x7A, 0x57, 0xC2),
                                        engine::MediaStreamType::Mp4 => green(),
                                        engine::MediaStreamType::Webm => Color32::from_rgb(0x0E, 0x9A, 0x8A),
                                        engine::MediaStreamType::Mp3 => Color32::from_rgb(0xE0, 0x7A, 0x1B),
                                        engine::MediaStreamType::Other => Color32::from_rgb(0x64, 0x74, 0x8B),
                                    };
                                    ui.label(
                                        RichText::new(stream.stream_type().label())
                                            .size(10.0)
                                            .strong()
                                            .color(type_color),
                                    );
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(ellipsize(&stream.title(), 56))
                                                .size(12.0)
                                                .color(text_color()),
                                        );
                                        let detail = if stream.kind.is_empty() {
                                            ellipsize(&stream.url, 82)
                                        } else {
                                            format!("{} · {}", stream.kind, ellipsize(&stream.url, 72))
                                        };
                                        ui.label(
                                            RichText::new(detail).size(9.5).color(muted_color()),
                                        );
                                    });
                                    if stream.stream_type() == engine::MediaStreamType::Mpd {
                                        ui.add_enabled(
                                            false,
                                            egui::Button::new(RichText::new("Add").size(10.0)),
                                        )
                                        .on_disabled_hover_text(
                                            "DASH manifests are not downloaded yet: play the video in the browser and capture its stream.",
                                        );
                                    } else if ui.small_button("Add").clicked() {
                                        found_to_add.push(stream.clone());
                                    }
                                });
                                ui.add_space(2.0);
                            }
                        });
                }
                ui.add_space(8.0);
                if !sniffer.streams.is_empty() {
                    ui.horizontal(|ui| {
                        let selected = sniffer.streams.iter().filter(|s| s.selected).count();
                        ui.label(
                            RichText::new(format!(
                                "{} stream{} found, {} selected",
                                sniffer.streams.len(),
                                if sniffer.streams.len() == 1 { "" } else { "s" },
                                selected
                            ))
                            .size(11.0)
                            .color(muted_color()),
                        );
                        if ui.button("Select all").clicked() {
                            for stream in &mut sniffer.streams {
                                stream.selected = true;
                            }
                        }
                        if ui.button("Select none").clicked() {
                            for stream in &mut sniffer.streams {
                                stream.selected = false;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for stream in &mut sniffer.streams {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut stream.selected, "");
                                    let type_color = match stream.stream_type {
                                        engine::MediaStreamType::M3u8 => Color32::from_rgb(0x1F, 0x6F, 0xD0),
                                        engine::MediaStreamType::Mpd => Color32::from_rgb(0x7A, 0x57, 0xC2),
                                        engine::MediaStreamType::Mp4 => green(),
                                        engine::MediaStreamType::Webm => Color32::from_rgb(0x0E, 0x9A, 0x8A),
                                        engine::MediaStreamType::Mp3 => Color32::from_rgb(0xE0, 0x7A, 0x1B),
                                        engine::MediaStreamType::Other => Color32::from_rgb(0x64, 0x74, 0x8B),
                                    };
                                    ui.label(
                                        RichText::new(stream.stream_type.label())
                                            .size(10.0)
                                            .strong()
                                            .color(type_color),
                                    );
                                    if let Some(q) = &stream.quality {
                                        ui.label(
                                            RichText::new(format!("[{}]", q))
                                                .size(9.5)
                                                .color(muted_color()),
                                        );
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(ellipsize(&stream.title, 62))
                                                .size(12.0)
                                                .color(text_color()),
                                        );
                                        ui.label(
                                            RichText::new(ellipsize(&stream.url, 88))
                                                .size(9.5)
                                                .color(muted_color()),
                                        );
                                    });
                                });
                                ui.add_space(2.0);
                            }
                        });
                } else if !sniffer.scanning && sniffer.error.is_none() {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("Scan a page to find video/audio streams.")
                            .size(11.5)
                            .color(muted_color()),
                    );
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // A DASH manifest cannot be downloaded yet: it is filtered
                    // out of the batch, so the button never promises it.
                    let selected: Vec<engine::MediaStream> = sniffer
                        .streams
                        .iter()
                        .filter(|s| {
                            s.selected
                                && engine::direct_media_type(&s.url)
                                    != Some(engine::MediaStreamType::Mpd)
                        })
                        .cloned()
                        .collect();
                    let skipped = sniffer
                        .streams
                        .iter()
                        .filter(|s| {
                            s.selected
                                && engine::direct_media_type(&s.url)
                                    == Some(engine::MediaStreamType::Mpd)
                        })
                        .count();
                    let can_add = !selected.is_empty();
                    let label = if can_add {
                        format!("Add {} selected", selected.len())
                    } else {
                        "Add selected".to_string()
                    };
                    if action_button(ui, &label, true, 130.0) && can_add {
                        outcome = Some(selected);
                    }
                    if skipped > 0 {
                        ui.label(
                            RichText::new(format!(
                                "{skipped} DASH manifest(s) skipped"
                            ))
                            .size(9.5)
                            .color(amber()),
                        );
                    }
                    if action_button(ui, "Close", false, 80.0) {
                        close = true;
                    }
                });
            });

        self.sniffer = sniffer;
        // The streams the user added from the list of the browser.
        if !found_to_add.is_empty() {
            let folder = self.prefs.default_folder.clone();
            let mut added = 0;
            for stream in found_to_add {
                let stream_type = stream.stream_type();
                let title = stream.title();
                if self
                    .insert_download(
                        NewDownload {
                            url: stream.url,
                            folder: folder.clone(),
                            filename: title,
                            description: stream.referrer,
                            category: stream_type.category(),
                            start_now: true,
                            pending_approval: false,
                            quiet: false,
                        },
                        AddOverrides::default(),
                    )
                    .is_ok()
                {
                    added += 1;
                }
            }
            if added > 0 {
                self.set_note(format!(
                    "Added {} media stream(s) found by the browser.",
                    added
                ));
            }
        }
        if let Some(streams) = outcome {
            let folder = self.prefs.default_folder.clone();
            let mut added = 0;
            for stream in streams {
                if self
                    .insert_download(
                        NewDownload {
                            url: stream.url,
                            folder: folder.clone(),
                            filename: stream.title,
                            description: String::new(),
                            category: stream.stream_type.category(),
                            start_now: true,
                            pending_approval: false,
                            quiet: false,
                        },
                        AddOverrides::default(),
                    )
                    .is_ok()
                {
                    added += 1;
                }
            }
            if added > 0 {
                self.set_note(format!("Added {} media stream(s).", added));
                self.show_media_sniffer = false;
            }
        } else if close || !open {
            self.show_media_sniffer = false;
        }
    }

    /// The window that imports and exports the list of the downloads.
    fn draw_transfer_dialog(&mut self, ctx: &egui::Context) {
        if !self.transfer.open {
            return;
        }
        let mut open = true;
        let mut export_now = false;
        let mut import_now = false;
        let mut ask_browser = false;
        let mut close_clicked = false;
        let mut import_history: Option<Vec<crate::transfer::BrowserEntry>> = None;

        egui::Window::new("Import and export")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(470.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("The list of the downloads")
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.label(
                    RichText::new(
                        "A list is a small text file: it can be kept as a backup or moved to another computer.",
                    )
                    .size(11.0)
                    .color(muted_color()),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("File");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.transfer.path)
                            .hint_text("C:\\Users\\you\\Desktop\\flowget-list.json")
                            .desired_width(300.0),
                    );
                    if ui.button("…").clicked() {
                        export_now = true;
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Export").clicked() {
                        export_now = true;
                    }
                    if ui.button("Import").clicked() {
                        import_now = true;
                    }
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("The downloads of the browser")
                        .size(13.0)
                        .strong()
                        .color(text_color()),
                );
                ui.label(
                    RichText::new(
                        "The browser gives the files it downloaded before, so the old list can be brought back.",
                    )
                    .size(11.0)
                    .color(muted_color()),
                );
                ui.add_space(6.0);
                if ui.button("Ask the browser for its downloads").clicked() {
                    ask_browser = true;
                }
                if !self.transfer.browser_entries.is_empty() {
                    ui.add_space(6.0);
                    let mut all = true;
                    for chosen in &self.transfer.chosen {
                        if !*chosen {
                            all = false;
                            break;
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button(if all { "Uncheck all" } else { "Check all" }).clicked() {
                            let value = !all;
                            for chosen in self.transfer.chosen.iter_mut() {
                                *chosen = value;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    let entries = self.transfer.browser_entries.clone();
                    let mut chosen = self.transfer.chosen.clone();
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for (index, entry) in entries.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    if index < chosen.len() {
                                        ui.checkbox(&mut chosen[index], "");
                                    }
                                    let name = if entry.filename.trim().is_empty() {
                                        crate::model::filename_from_url(&entry.url)
                                    } else {
                                        entry.filename.clone()
                                    };
                                    ui.label(
                                        RichText::new(name)
                                            .size(11.0)
                                            .color(text_color()),
                                    );
                                });
                            }
                        });
                    self.transfer.chosen = chosen;
                    ui.add_space(6.0);
                    if ui.button("Bring them back into the list").clicked() {
                        let mut picked: Vec<crate::transfer::BrowserEntry> = Vec::new();
                        for (index, entry) in self.transfer.browser_entries.iter().enumerate() {
                            if self.transfer.chosen.get(index).copied().unwrap_or(false) {
                                picked.push(entry.clone());
                            }
                        }
                        import_history = Some(picked);
                    }
                }
                if !self.transfer.note.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(self.transfer.note.clone())
                            .size(11.0)
                            .color(muted_color()),
                    );
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Close", true, 80.0) {
                        close_clicked = true;
                    }
                });
            });

        if close_clicked || !open {
            self.transfer.open = false;
            self.transfer.browser_entries.clear();
            self.transfer.chosen.clear();
        }
        if export_now {
            self.transfer_list();
        }
        if import_now {
            self.import_list();
        }
        if ask_browser {
            self.ask_browser_for_history();
        }
        if let Some(entries) = import_history {
            self.import_browser_history(entries);
        }
    }

    /// Writes the list of the downloads in a file.
    fn transfer_list(&mut self) {
        let path = self.transfer.path.trim().to_string();
        if path.is_empty() {
            self.transfer.note = "Write the name of the file first.".to_string();
            return;
        }
        let path = PathBuf::from(path);
        let downloads: Vec<crate::model::Download> =
            self.rows.iter().map(|row| row.d.clone()).collect();
        match crate::transfer::export_to_file(&path, &downloads, None) {
            Ok(()) => {
                self.transfer.note = format!(
                    "{} downloads were written in {}.",
                    downloads.len(),
                    path.display()
                );
            }
            Err(message) => {
                self.transfer.note = message;
            }
        }
    }

    /// Reads a list of downloads from a file.
    fn import_list(&mut self) {
        let path = self.transfer.path.trim().to_string();
        if path.is_empty() {
            self.transfer.note = "Write the name of the file first.".to_string();
            return;
        }
        let file = match crate::transfer::import_from_file(&PathBuf::from(path)) {
            Ok(file) => file,
            Err(message) => {
                self.transfer.note = message;
                return;
            }
        };
        let mut added = 0;
        for mut download in file.downloads {
            // The id of the app is given to the new ones.
            download.id = self.next_id;
            self.next_id += 1;
            let url = download.url.clone();
            if self.rows.iter().any(|row| row.d.url == url) {
                continue;
            }
            download.status = crate::model::Status::Paused;
            download.speed = 0.0;
            self.rows.push(Row {
                d: download,
                rt: None,
                handle: None,
                segments: Vec::new(),
                pause_requested: false,
            });
            added += 1;
        }
        self.dirty = true;
        self.transfer.note = format!("{added} downloads were added to the list.");
    }

    /// Asks the browser for the files it downloaded.
    ///
    /// It cannot: the v2 companion has no browser-history message (it was the
    /// WebSocket of v1 that carried it), so the row says so instead of
    /// pretending a request went out. `browser_history` is still understood
    /// when it arrives through the native host (`handle_command`), which is
    /// the door a future companion would use.
    fn ask_browser_for_history(&mut self) {
        self.transfer.note =
            "The browser companion of this version cannot list its history.".to_string();
    }

    /// Brings the downloads of the browser back into the list.
    fn import_browser_history(&mut self, entries: Vec<crate::transfer::BrowserEntry>) {
        let existing: Vec<crate::model::Download> =
            self.rows.iter().map(|row| row.d.clone()).collect();
        let folder = self.prefs.default_folder.clone();
        let mut downloads = crate::transfer::downloads_from_browser(&entries, &existing, &folder);
        let added = downloads.len();
        for mut download in downloads.drain(..) {
            download.id = self.next_id;
            self.next_id += 1;
            self.rows.push(Row {
                d: download,
                rt: None,
                handle: None,
                segments: Vec::new(),
                pause_requested: false,
            });
        }
        self.dirty = true;
        self.transfer.browser_entries.clear();
        self.transfer.chosen.clear();
        self.transfer.note = format!("{added} downloads were brought back into the list.");
    }

    fn draw_about_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        egui::Window::new(self.tr("about"))
        .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
        .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(390.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    paint_logo(ui.painter(), rect, &self.logo);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(APP_NAME).size(20.0).strong().color(text_color()));
                        ui.label(
                            RichText::new("A friendly desktop download manager")
                                .size(11.0)
                                .color(muted_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new(
                        "Queue and resume downloads over several parallel pieces, cap the speed, sort the list by any column, add links in batches, and grab files linked from a web page.",
                    )
                    .size(11.5)
                    .color(text_color()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION")))
                        .size(10.5)
                        .color(muted_color()),
                );
                if !self.update_note.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&self.update_note).size(10.5).color(accent()));
                        if !self.update_url.is_empty() && ui.small_button("Download").clicked() {
                            let url = self.update_url.clone();
                            let _ = crate::update::open_url(&url);
                        }
                    });
                }
                ui.label(
                    RichText::new("Built with Rust and egui. Independent project; not affiliated with any other download manager.")
                        .size(10.0)
                        .color(muted_color()),
                );
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Close", true, 80.0) {
                        close_clicked = true;
                    }
                });
            });
        if close_clicked || !open {
            self.show_about = false;
        }
    }

    /// The sheet of the changes (Prism's `WhatsNewSheet`): the notes of the
    /// version that was just installed, once. Closing it — with the button or
    /// the ✕ — writes the version to `Prefs`, so it is not asked again.
    fn draw_whats_new(&mut self, ctx: &egui::Context) {
        let Some(release) =
            crate::whats_new::notes_for(env!("CARGO_PKG_VERSION"), &self.prefs.whats_new_seen)
        else {
            self.show_whats_new = false;
            return;
        };
        if !self.show_whats_new {
            return;
        }
        let mut open = true;
        let mut done = false;
        egui::Window::new("What's new")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    paint_logo(ui.painter(), rect, &self.logo);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("FlowGet {}", release.version))
                                .size(17.0)
                                .strong()
                                .color(text_color()),
                        );
                        ui.label(
                            RichText::new("What changed in this version")
                                .size(10.5)
                                .color(muted_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                for note in release.notes {
                    ui.horizontal_top(|ui| {
                        // The bullet is the accent of what is new, not a
                        // status: a small beam, the way the list marks a row.
                        let (beam, _) =
                            ui.allocate_exact_size(Vec2::new(3.0, 14.0), Sense::hover());
                        ui.painter().rect_filled(beam, 1.5, accent());
                        ui.add_space(2.0);
                        ui.label(RichText::new(*note).size(11.5).color(text_color()));
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Got it", true, 90.0) {
                        done = true;
                    }
                    if !self.update_url.is_empty() && ui.button("Download update").clicked() {
                        let url = self.update_url.clone();
                        let _ = crate::update::open_url(&url);
                    }
                });
            });
        if done || !open {
            self.prefs.whats_new_seen = release.version.to_string();
            self.show_whats_new = false;
            self.dirty = true;
        }
    }

    fn draw_remove_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.confirm_remove else {
            return;
        };
        let name = self
            .index_of(id)
            .map(|i| self.rows[i].d.filename.clone())
            .unwrap_or_else(|| "this download".to_string());
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Remove download")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Remove \"{}\" from the list?",
                        ellipsize(&name, 46)
                    ))
                    .size(12.5)
                    .color(text_color()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("The file already saved on your computer will not be deleted.")
                        .size(11.0)
                        .color(muted_color()),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, "Remove", true, 90.0) {
                        confirm = true;
                    }
                    if action_button(ui, "Cancel", false, 80.0) {
                        cancel = true;
                    }
                });
            });
        if confirm {
            self.remove_row(id);
            self.confirm_remove = None;
        } else if cancel || !open {
            self.confirm_remove = None;
        }
    }

    /// The question before many rows go: the same dialog as one row, with the
    /// count and the names of the first three.
    fn draw_remove_many_dialog(&mut self, ctx: &egui::Context) {
        if self.confirm_remove_many.is_empty() {
            return;
        }
        let names: Vec<String> = self
            .confirm_remove_many
            .iter()
            .filter_map(|id| self.index_of(*id))
            .map(|index| self.rows[index].d.filename.clone())
            .collect();
        let count = self.confirm_remove_many.len();
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Remove downloads")
            .frame(egui::Frame::window(&ctx.style()).fill(card_fill(self.prefs.theme)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Remove {count} downloads from the list?"))
                        .size(12.5)
                        .color(text_color()),
                );
                ui.add_space(6.0);
                for name in names.iter().take(3) {
                    ui.label(
                        RichText::new(format!("  - {}", ellipsize(name, 52)))
                            .size(11.0)
                            .color(card_muted(self.prefs.theme)),
                    );
                }
                if count > 3 {
                    ui.label(
                        RichText::new(format!("  ... and {} more", count - 3))
                            .size(11.0)
                            .color(card_muted(self.prefs.theme)),
                    );
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new("The files already saved on your computer will not be deleted.")
                        .size(11.0)
                        .color(muted_color()),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, &format!("Remove {count}"), true, 110.0) {
                        confirm = true;
                    }
                    if action_button(ui, "Cancel", false, 80.0) {
                        cancel = true;
                    }
                });
            });
        if confirm {
            let chosen = std::mem::take(&mut self.confirm_remove_many);
            for id in chosen {
                self.remove_row(id);
            }
            self.selection.clear();
            self.set_note("Removed the chosen downloads. The files on disk were left alone.");
        } else if cancel || !open {
            self.confirm_remove_many.clear();
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_none() {
            return;
        }
        ctx.request_repaint();

        let shot = ctx.input(|input| {
            input.events.iter().find_map(|event| {
                if let egui::Event::Screenshot { image, .. } = event {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });

        let mut close = false;
        if let Some(image) = shot {
            if let Some(shot) = &self.screenshot {
                if let Some(parent) = shot.path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match save_png(&shot.path, &image) {
                    Ok(()) => eprintln!("saved screenshot to {}", shot.path.display()),
                    Err(message) => eprintln!("could not save screenshot: {message}"),
                }
            }
            close = true;
        }

        if let Some(shot) = &mut self.screenshot {
            shot.frames += 1;
            if shot.frames >= 120 && !shot.requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                shot.requested = true;
            }
            if shot.frames >= 200 {
                close = true;
            }
        }
        if close {
            self.persist();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl FlowGetApp {
    /// Non-drawing per-frame orchestration, separated from drawing so it can
    /// run even when no redraw is delivered. Called once per frame from update().
    fn tick(&mut self, ctx: &egui::Context) {
        // Count frames so we can measure the event loop from outside.
        self.frames.fetch_add(1, Ordering::Relaxed);

        // Reap finished worker threads once per frame, before drawing; never block.
        self.reap_threads();

        self.poll_tasks();
        self.poll_probe();
        self.poll_grabber();
        self.poll_sniffer();
        self.poll_update();
        self.poll_tool_job();
        self.poll_jobs();
        self.sample_speed();
        self.handle_ipc(ctx);
        self.handle_api(ctx);
        if !self.demo {
            self.apply_history_pass();
            self.check_schedule();
            self.check_watch_folders();
            self.pump();
            self.autosave();
        }
        self.apply_speed_limits();
        self.poll_refresh_probe();
        // The extension gets the state of the downloads pushed to it.
        // The three choices of the look (accent, motion, dark) are read by the
        // pure painters of `design`, so they are registered once a frame.
        self.sync_design();
        self.tick_post_action(ctx);
        // Ctrl + / Ctrl - / Ctrl 0: the window scales, the layout does not
        // change. `set_zoom_factor` is cheap and idempotent, but it is only
        // called when the number moves.
        let wanted_zoom = (1.0 + 0.1 * self.zoom_step as f32).clamp(0.8, 2.0);
        if (wanted_zoom - self.zoom_applied).abs() > 0.001 {
            self.zoom_applied = wanted_zoom;
            ctx.set_zoom_factor(wanted_zoom);
        }
        // A text set by the toolbar or a toast goes out on the frame after.
        if let Some(text) = self.pending_clipboard.take() {
            ctx.copy_text(text);
        }
    }

    /// Hands the look of the window to the design layer: the accent chosen in
    /// Preferences, the motion setting and the theme. The painters ask
    /// `design::accent()` / `design::motion_loops()`; nothing else is passed
    /// down forty call sites.
    fn sync_design(&mut self) {
        design::set_accent(self.prefs.accent);
        design::set_dark(self.prefs.theme == Theme::Dark);
        design::set_motion(match self.prefs.motion {
            MotionPref::Full => 0,
            MotionPref::Reduced => 1,
            MotionPref::Off => 2,
        });
    }

    /// The countdown of the post-action, and the moment it fires.
    ///
    /// Prism shows the same banner per queue (`PostActionBanner.tsx`): the
    /// machine is about to do something the user must be able to stop, so it
    /// says so, counts down, and one button takes it back. The countdown starts
    /// only once every download of every list is finished.
    fn tick_post_action(&mut self, ctx: &egui::Context) {
        // Turning the action off takes the countdown with it, at once.
        if self.prefs.post_action == PostAction::Nothing && self.post_waiting.is_some() {
            self.post_waiting = None;
        }
        if self.post_waiting.is_some() {
            // A new download arrived while the countdown ran: cancel it, the
            // user is clearly still there.
            if self.rows.iter().any(|row| row.d.status.is_unfinished()) {
                self.post_waiting = None;
                self.set_note("A new download arrived: the post-action was cancelled.");
                return;
            }
            let Some(deadline) = self.post_waiting else {
                return;
            };
            if Instant::now() >= deadline {
                self.post_waiting = None;
                self.run_post_action(ctx);
            } else {
                ctx.request_repaint();
            }
            return;
        }
        if self.demo || self.prefs.post_action == PostAction::Nothing || self.rows.is_empty() {
            return;
        }
        // Something must have finished for the action to make sense.
        let any_finished = self
            .rows
            .iter()
            .any(|row| row.d.status == Status::Complete && !row.d.archived);
        if !any_finished || self.rows.iter().any(|row| row.d.status.is_unfinished()) {
            return;
        }
        if self.prefs.post_action_delay == 0 {
            // No countdown was asked for: do it now.
            self.run_post_action(ctx);
            return;
        }
        self.post_waiting =
            Some(Instant::now() + Duration::from_secs(self.prefs.post_action_delay as u64));
        self.notice(
            NoticeKind::Info,
            self.prefs.post_action.line(self.prefs.post_action_delay),
        );
        ctx.request_repaint();
    }

    /// Does what the user asked for when everything has finished.
    fn run_post_action(&mut self, ctx: &egui::Context) {
        match self.prefs.post_action {
            PostAction::Nothing => {}
            PostAction::CloseApp => {
                self.notice(
                    NoticeKind::Done,
                    "Every download is finished: FlowGet closes.",
                );
                self.quit(ctx);
            }
            PostAction::Sleep => {
                self.notice(
                    NoticeKind::Done,
                    "Every download is finished: the computer sleeps.",
                );
                crate::power::sleep();
            }
            PostAction::Shutdown => {
                self.notice(
                    NoticeKind::Done,
                    "Every download is finished: the computer shuts down.",
                );
                crate::power::shutdown();
            }
            PostAction::Lock => {
                self.notice(
                    NoticeKind::Done,
                    "Every download is finished: the session locks.",
                );
                crate::power::lock();
            }
        }
    }
}

impl eframe::App for FlowGetApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Initialize tray on first run
        if self.tray_icon.is_none() {
            self.init_tray();
        }

        // Keep the runtime close-to-tray flag in sync with the preference.
        if self.prefs.close_to_tray != self.close_to_tray {
            self.close_to_tray = self.prefs.close_to_tray;
        }

        // Non-drawing orchestration runs in tick(), separate from drawing.
        self.tick(ctx);

        if self.bring_front {
            self.bring_to_front(ctx);
            self.bring_front = false;
        }
        self.handle_shortcuts(ctx);

        // The window can stay on top of the others.
        if self.prefs.always_on_top != self.always_on_top_applied {
            self.always_on_top_applied = self.prefs.always_on_top;
            let level = if self.always_on_top_applied {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }
        // Keep the UI (and the browser command channel) alive even when the
        // window is idle, so the extension is answered right away.
        ctx.request_repaint_after(Duration::from_millis(250));
        // While something downloads the bars and the numbers move: the frames
        // are asked for continuously, then the window goes back to 4 a second.
        // The dialog of a finished file breathes (the spectral burst), so the
        // frames keep coming while it is on the screen too.
        if !self.demo
            && (self.active_count() > 0
                || self.unread_notices() > 0 && self.show_notices
                || self.complete_dialog.is_some())
        {
            ctx.request_repaint();
        }

        // Clipboard monitoring: a copied link waits for a decision in the
        // corner of the window, the way FlowGet asks.
        if self.prefs.clipboard_monitor {
            if let Some(url) = self.clipboard.check(ctx) {
                self.clipboard_url = Some(url.clone());
                self.link_prompt = Some(LinkPrompt {
                    url,
                    at: Instant::now(),
                });
            }
        }

        // Handle tray icon events
        self.handle_tray_events(ctx);

        // The close button of the window: when the user asked for it, the app
        // hides in the tray and keeps downloading; otherwise it really quits.
        if self.quitting {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.close_to_tray
            // A demo / screenshot run must really quit: it has no user to
            // bring the window back from the tray.
            && !self.demo
            && self.tray_icon.is_some()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            // Hiding in the tray does not persist anything.
            self.hidden_to_tray = true;
        }

        // The mini window is a second viewport: it is declared before the
        // panels, and the state it reads is written every frame.
        self.draw_mini(ctx);
        self.draw_update_banner(ctx);
        let mut action = self.draw_menu(ctx);
        if action.is_none() {
            action = self.draw_toolbar(ctx);
        }
        if action.is_none() {
            if let Some(side_action) = self.draw_sidebar(ctx) {
                action = Some(side_action);
            }
        }
        self.draw_insights(ctx);
        self.draw_status(ctx);
        self.draw_limit_menu(ctx);
        if self.prefs.show_details {
            self.draw_details(ctx);
        }
        self.draw_main(ctx);
        self.draw_dialogs(ctx);

        if let Some(action) = action {
            self.apply_action(ctx, action);
        }

        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                if let Some(d) = self.selected_download() {
                    self.confirm_remove = Some(d.id);
                }
            }
            self.handle_paste(ctx);
        }

        self.handle_screenshot(ctx);
    }
}

impl Drop for FlowGetApp {
    fn drop(&mut self) {
        // A forced final save; never block exit, but report a failure.
        if !self.persist() {
            eprintln!("flowget: could not save state on exit");
        }
    }
}

/// Uses the font of the system when it exists, so the window looks native.
///
/// Nothing is bundled: the file is read from the fonts folder of Windows, and
/// the built-in font of egui is kept as the fallback, so a machine that does
/// not have the file still starts.
fn install_system_font(ctx: &egui::Context) {
    let candidates = [
        // Segoe UI is what Windows itself uses: the same letters as Explorer
        // and Settings.
        (r"C:\Windows\Fonts\segoeui.ttf", "segoe"),
        (r"C:\Windows\Fonts\segoeui.ttf", "segoe-ui"),
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut installed = false;
    for (path, name) in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts.font_data.insert(
            name.to_string(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name.to_string());
        installed = true;
        break;
    }
    if installed {
        ctx.set_fonts(fonts);
    }
}

/// The egui theme that belongs to the chosen one: pinned, never "follow the
/// system", so a Windows theme change cannot repaint half of the window.
fn flowget_theme_preference(theme: Theme) -> egui::ThemePreference {
    match theme {
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    }
}

fn apply_style(ctx: &egui::Context, theme: Theme) {
    DARK_MODE.store(theme == Theme::Dark, Ordering::Relaxed);
    // The painters of `design` ask the same question; the two are set
    // together, here, so they can never disagree.
    design::set_dark(theme == Theme::Dark);
    ctx.set_theme(flowget_theme_preference(theme));
    let mut visuals = match theme {
        Theme::Light => egui::Visuals::light(),
        Theme::Dark => egui::Visuals::dark(),
    };

    if theme == Theme::Dark {
        // "Obsidian": near-black solids, cool neutral greys, a violet accent.
        visuals.panel_fill = Color32::from_rgb(0x0D, 0x0E, 0x13); // --surface-base
        visuals.window_fill = Color32::from_rgb(0x14, 0x15, 0x1C); // --surface-raised
        visuals.extreme_bg_color = Color32::from_rgb(0x09, 0x0A, 0x0E); // --surface-sunken
        visuals.faint_bg_color = Color32::from_rgb(0x1A, 0x1B, 0x23); // --surface-overlay
        visuals.code_bg_color = Color32::from_rgb(0x09, 0x0A, 0x0E);
        let accent = accent();
        visuals.selection.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
        visuals.selection.stroke = Stroke::new(1.0_f32, accent);
        visuals.override_text_color = Some(text_color());
        visuals.hyperlink_color = accent;
        // --control-bg is white at 6 % on a raised surface; it is painted as a
        // solid so a button does not darken twice where two surfaces overlap.
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(0x1A, 0x1B, 0x23);
        visuals.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(0x14, 0x15, 0x1C);
        visuals.widgets.noninteractive.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0x26, 0x28, 0x32));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x1C, 0x1E, 0x26);
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1A, 0x1B, 0x23);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x23, 0x25, 0x2F);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x20, 0x22, 0x2B);
        visuals.widgets.active.bg_fill = Color32::from_rgb(0x2A, 0x2C, 0x38);
    } else {
        // "Porcelain": cool off-white sheets, ink typography.
        visuals.panel_fill = BG; // --bg-canvas
        visuals.window_fill = WHITE; // --surface-raised
        visuals.extreme_bg_color = Color32::from_rgb(0xFB, 0xFB, 0xFD); // --surface-base
        visuals.faint_bg_color = Color32::from_rgb(0xF0, 0xF1, 0xF5); // --surface-sunken
        visuals.code_bg_color = Color32::from_rgb(0xF0, 0xF1, 0xF5);
        let accent = accent();
        visuals.selection.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 28);
        visuals.selection.stroke = Stroke::new(1.0_f32, accent);
        visuals.override_text_color = Some(TEXT);
        visuals.hyperlink_color = accent;
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        visuals.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(0xFB, 0xFB, 0xFD);
        visuals.widgets.noninteractive.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0xE3, 0xE5, 0xEB));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xFB, 0xFB, 0xFD);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0xF4, 0xF5, 0xFA);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xF8, 0xF9, 0xFC);
        visuals.widgets.active.bg_fill = Color32::from_rgb(0xEC, 0xEE, 0xF6);
    }

    // The radii of `tokens.css` §radii, not numbers chosen here: a dialog is
    // 16, a panel 12, a menu 10, a control 8, a small button 6.
    visuals.window_corner_radius = 16.0.into();
    visuals.menu_corner_radius = 10.0.into();
    visuals.widgets.noninteractive.corner_radius = 12.0.into();
    visuals.widgets.inactive.corner_radius = 8.0.into();
    visuals.widgets.hovered.corner_radius = 8.0.into();
    visuals.widgets.active.corner_radius = 8.0.into();
    visuals.widgets.open.corner_radius = 10.0.into();

    // Edges and depth. In the light theme a card and the panel used to be two
    // whites a few steps apart, so the window looked flat: the page is a shade
    // darker, the cards keep a hairline, and the windows get a soft shadow.
    match theme {
        Theme::Light => {
            // --border-subtle 6 %, --border-default 10 %, --border-strong 17 %
            // of ink on a white sheet.
            let line = Color32::from_rgb(0xEE, 0xEF, 0xF3);
            let strong = Color32::from_rgb(0xD4, 0xD6, 0xDF);
            visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line);
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, strong);
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, strong);
            visuals.window_stroke = Stroke::new(1.0_f32, line);
            // --shadow-3: two passes, a tight one and a wide one.
            visuals.window_shadow = egui::epaint::Shadow {
                offset: [0, 6],
                blur: 24,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(16, 20, 40, 40),
            };
            visuals.popup_shadow = egui::epaint::Shadow {
                offset: [0, 4],
                blur: 18,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(16, 20, 40, 34),
            };
        }
        Theme::Dark => {
            // The same borders as white at 6 % / 10 % / 16 % over #14151c.
            let line = Color32::from_rgb(0x20, 0x21, 0x2A);
            let strong = Color32::from_rgb(0x2C, 0x2E, 0x38);
            visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line);
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, strong);
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, strong);
            visuals.window_stroke = Stroke::new(1.0_f32, line);
            // --shadow-4, which on an almost-black canvas is a black bloom.
            visuals.window_shadow = egui::epaint::Shadow {
                offset: [0, 10],
                blur: 32,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
            };
            visuals.popup_shadow = egui::epaint::Shadow {
                offset: [0, 6],
                blur: 22,
                spread: 0,
                color: Color32::from_rgba_unmultiplied(0, 0, 0, 120),
            };
        }
    }
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    // The rhythm of the window: 8 px between blocks, a control 30 px high.
    // The numbers are `tokens.css` §spacing on a 4 px grid, so a patch that
    // adds a block to a dialog lands on the same line as the one next to it.
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 5.0);
    style.spacing.interact_size.y = 30.0; // --control-h
    style.spacing.scroll.bar_width = 9.0;
    // A solid scrollbar instead of a floating one: it reads as part of the
    // window, not a hint. The thumb is a shade lighter than the track.
    style.spacing.scroll.floating = false;
    style.spacing.menu_margin = Margin::symmetric(8, 8);
    style.spacing.window_margin = Margin::symmetric(16, 16);
    // The type scale of `tokens.css` §typography: 10 / 11 / 12 / 13 / 14 /
    // 16 / 20 / 26. egui has five named styles, so the five used most get a
    // step of that scale and the rest of the window asks for a size itself.
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(12.5));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(12.0));
    // The metrics of the shell (`tokens.css` §layout): the heights the panels
    // below ask for are these, so a change lands in one place.
    ctx.set_style(style);
}

fn demo_rows() -> Vec<Row> {
    let folder = default_download_folder();
    let make = |id: u64,
                name: &str,
                status: Status,
                total: u64,
                done: u64,
                speed: f64,
                description: &str| Row {
        d: Download {
            id,
            url: format!("https://downloads.example.com/media/{name}"),
            filename: name.to_string(),
            folder: folder.clone(),
            description: description.to_string(),
            category: Category::from_filename(name),
            status,
            total_bytes: total,
            downloaded_bytes: done,
            speed,
            error: None,
            source_id: None,
            custom_category: None,
            added_at: now_seconds(),
            ..Default::default()
        },
        rt: None,
        handle: None,
        segments: Vec::new(),
        pause_requested: false,
    };
    vec![
        make(
            1,
            "product-showcase.mp4",
            Status::Downloading,
            78_200_000,
            54_800_000,
            6_700_000.0,
            "Launch film, final cut",
        ),
        make(
            2,
            "resource-bundle.zip",
            Status::Complete,
            134_600_000,
            134_600_000,
            0.0,
            "Design resources and fonts",
        ),
        make(
            3,
            "episode-014.mp3",
            Status::Queued,
            44_100_000,
            0,
            0.0,
            "Weekly show, episode 14",
        ),
        make(
            4,
            "quarterly-report.pdf",
            Status::Paused,
            3_980_000,
            2_430_000,
            0.0,
            "Finance pack",
        ),
        make(
            5,
            "setup-toolkit.exe",
            Status::Complete,
            89_100_000,
            89_100_000,
            0.0,
            "Desktop setup helper",
        ),
        make(
            6,
            "tutorial-series.mp4",
            Status::Downloading,
            156_400_000,
            88_200_000,
            3_250_000.0,
            "Editing basics, part one",
        ),
        make(
            7,
            "brand-guidelines.pdf",
            Status::Paused,
            8_460_000,
            3_120_000,
            0.0,
            "Logo and color rules",
        ),
        make(
            8,
            "photoshoot-raw.zip",
            Status::Error,
            1_240_000_000,
            0,
            0.0,
            "Studio selects",
        ),
        make(
            9,
            "campaign-assets.zip",
            Status::Complete,
            212_800_000,
            212_800_000,
            0.0,
            "Social launch pack",
        ),
    ]
}

/// The seconds since 1970. It is the time stamp of the downloads.
pub fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Puts a date (seconds since 1970) on a file: the `--remote-time` of aria2.
///
/// The file keeps its name, only its modified time changes. The setting of
/// the file is optional on purpose: a filesystem that refuses it (a FAT
/// volume with a date out of range, a folder that became read-only) must not
/// turn a finished download into a failure.
fn set_file_modified(path: &Path, seconds: i64) {
    // A stamp that overflows `SystemTime` (a date far in the future) is not
    // worth failing the download for.
    let Some(stamp) =
        std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(seconds.max(0) as u64))
    else {
        return;
    };
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(stamp);
    }
}

/// The colour of a status, readable on both themes.
///
/// The light values are picked against white (>= 4.5:1); the dark values are
/// picked against the dark panel, where the accent itself would be unreadable.
fn status_color(status: Status) -> Color32 {
    use design::{status_tone, StatusTone};
    let dark = DARK_MODE.load(Ordering::Relaxed);
    match status {
        Status::Queued => status_tone(StatusTone::Idle, dark),
        // A capture that waits for a yes/no is not idle: the user has a
        // decision in front of them, and the row must say so.
        Status::PendingApproval => status_tone(StatusTone::Waiting, dark),
        // A transfer that runs is the accent of the user, not a fixed blue:
        // the speed card, the bar and the dot of the row say the same thing.
        Status::Downloading => accent(),
        Status::Paused => status_tone(StatusTone::Waiting, dark),
        Status::Complete => status_tone(StatusTone::Done, dark),
        Status::Error => status_tone(StatusTone::Failed, dark),
    }
}

/// The colour of the mark of a post-action: the accent for the gentle ones
/// (close, lock), the warning and the danger for the two that interrupt.
fn accent_of_post(action: PostAction) -> Color32 {
    match action {
        PostAction::Nothing | PostAction::CloseApp | PostAction::Lock => accent(),
        PostAction::Sleep => amber(),
        PostAction::Shutdown => red(),
    }
}

/// The bytes that are free on the disk of a folder.
///
/// Windows answers with one call (`GetDiskFreeSpaceExW`); a folder that does
/// not exist yet is walked up to its first existing parent, so a default
/// folder that is not created still gives a number.
#[cfg(target_os = "windows")]
fn free_space(folder: &str) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut path = std::path::PathBuf::from(folder);
    while !path.exists() {
        if !path.pop() {
            return None;
        }
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free: u64 = 0;
    // SAFETY: the path is a NUL-terminated UTF-16 string that outlives the
    // call, and `free` is a valid u64 for the third argument.
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(
                directory: *const u16,
                free_bytes_available: *mut u64,
                total_bytes: *mut u64,
                total_free_bytes: *mut u64,
            ) -> i32;
        }
        if GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == 0
        {
            return None;
        }
    }
    Some(free)
}

#[cfg(not(target_os = "windows"))]
fn free_space(_folder: &str) -> Option<u64> {
    None
}

/// The size of a file, the way FlowGet writes it: "11.60 MB".
fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.2} MB", value / MB)
    } else if value >= KB {
        format!("{:.2} KB", value / KB)
    } else {
        format!("{bytes} bytes")
    }
}

/// The whole path of a file: the folder and the name of the file.
fn path_in(folder: &str, filename: &str) -> String {
    Path::new(folder)
        .join(filename)
        .to_string_lossy()
        .to_string()
}

/// Lets the user choose a folder with the box of Windows.
///
/// The box is a window of the system, so it is shown by a small script of
/// PowerShell and the folder it gave is written in a file that is read
/// afterwards. No new library is needed for this.
fn folder_picker(current: &str) -> Option<String> {
    let out = std::env::temp_dir().join(format!("flowget-folder-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = 'Choose the folder of the file'; \
         $d.SelectedPath = '{start}'; \
         if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ \
         [System.IO.File]::WriteAllText('{out}', $d.SelectedPath) }}",
        start = current.replace('\'', "''"),
        out = out.to_string_lossy().replace('\'', "''")
    );
    let _ = std::process::Command::new("powershell")
        .args([
            "-STA",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .status();
    let text = std::fs::read_to_string(&out).ok()?;
    let _ = std::fs::remove_file(&out);
    let text = text.trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
    )
}

/// The letter of the tile of a file: V for video, M for music, and so on. A
/// letter is used instead of an icon because it survives every font and every
/// language, and it is what the eye learns in a minute.
fn kind_mark(category: Category) -> &'static str {
    match category {
        Category::Video => "V",
        Category::Music => "M",
        Category::Documents => "D",
        Category::Programs => "P",
        Category::Compressed => "Z",
        Category::Other => "?",
    }
}

/// The mark of the app as an image for the window.
///
/// `logo` draws bytes; `egui` owns the picture type. The wrapper is here, in
/// the crate that has a window, so a build without one (the tests of the
/// engine, the setup program) never pulls `egui` in through the logo.
fn logo_image(size: u32) -> egui::ColorImage {
    let rgba = crate::logo::logo_rgba(size);
    egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], &rgba)
}

/// The last `count` lines of the browser log, oldest first.
///
/// The file is small (the host rotates it at 64 KB) and read only while the
/// Browser window is open, so it is read whole: a partial tail would cut a
/// line in half and show half a URL, which is worse than no line.
fn capture_log_tail(count: usize) -> Vec<String> {
    let path = crate::model::browser_log_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let all: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = all.len().saturating_sub(count);
    all[start..].iter().map(|line| line.to_string()).collect()
}

fn ellipsize(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    let mut out: String = text.chars().take(keep).collect();
    out.push_str("...");
    out
}

/// The icon of a toolbar button, drawn with lines and shapes (no icon font).
#[derive(Clone, Copy)]
enum ToolIcon {
    Play,
    Pause,
    Remove,
    Gear,
    Globe,
    Clock,
    Grabber,
    Media,
    /// Start the queue (the files that wait).
    QueueStart,
    /// Stop the queue.
    QueueStop,
}

fn paint_tool_icon(painter: &egui::Painter, rect: Rect, icon: ToolIcon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 2.0;
    match icon {
        ToolIcon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - s * 0.5, c.y - s * 0.78),
                    egui::pos2(c.x - s * 0.5, c.y + s * 0.78),
                    egui::pos2(c.x + s * 0.8, c.y),
                ],
                color,
                Stroke::NONE,
            ));
        }
        ToolIcon::Pause => {
            let width = s * 0.34;
            let height = s * 1.5;
            painter.rect_filled(
                Rect::from_center_size(egui::pos2(c.x - s * 0.36, c.y), Vec2::new(width, height)),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(egui::pos2(c.x + s * 0.36, c.y), Vec2::new(width, height)),
                1.0,
                color,
            );
        }
        ToolIcon::Remove => {
            let d = s * 0.7;
            let stroke = Stroke::new(1.6_f32, color);
            painter.line_segment(
                [egui::pos2(c.x - d, c.y - d), egui::pos2(c.x + d, c.y + d)],
                stroke,
            );
            painter.line_segment(
                [egui::pos2(c.x - d, c.y + d), egui::pos2(c.x + d, c.y - d)],
                stroke,
            );
        }
        ToolIcon::Gear => {
            painter.circle_stroke(c, s * 0.62, Stroke::new(1.4_f32, color));
            for tooth in 0..8 {
                let angle = tooth as f32 * std::f32::consts::TAU / 8.0;
                painter.line_segment(
                    [
                        egui::pos2(c.x + angle.cos() * s * 0.78, c.y + angle.sin() * s * 0.78),
                        egui::pos2(c.x + angle.cos() * s, c.y + angle.sin() * s),
                    ],
                    Stroke::new(1.4_f32, color),
                );
            }
        }
        ToolIcon::Globe => {
            painter.circle_stroke(c, s * 0.82, Stroke::new(1.3_f32, color));
            painter.line_segment(
                [
                    egui::pos2(c.x - s * 0.82, c.y),
                    egui::pos2(c.x + s * 0.82, c.y),
                ],
                Stroke::new(1.2_f32, color),
            );
            painter.line_segment(
                [
                    egui::pos2(c.x, c.y - s * 0.82),
                    egui::pos2(c.x, c.y + s * 0.82),
                ],
                Stroke::new(1.2_f32, color),
            );
        }
        ToolIcon::Clock => {
            painter.circle_stroke(c, s * 0.82, Stroke::new(1.3_f32, color));
            painter.line_segment(
                [c, egui::pos2(c.x, c.y - s * 0.5)],
                Stroke::new(1.3_f32, color),
            );
            painter.line_segment(
                [c, egui::pos2(c.x + s * 0.42, c.y + s * 0.2)],
                Stroke::new(1.3_f32, color),
            );
        }
        ToolIcon::Grabber => {
            painter.circle_stroke(
                egui::pos2(c.x - s * 0.2, c.y - s * 0.2),
                s * 0.58,
                Stroke::new(1.4_f32, color),
            );
            painter.line_segment(
                [
                    egui::pos2(c.x + s * 0.22, c.y + s * 0.22),
                    egui::pos2(c.x + s * 0.82, c.y + s * 0.82),
                ],
                Stroke::new(1.8_f32, color),
            );
        }
        ToolIcon::Media => {
            let body = Rect::from_center_size(c, Vec2::new(s * 1.8, s * 1.25));
            painter.rect_stroke(
                body,
                2.0,
                Stroke::new(1.3_f32, color),
                egui::StrokeKind::Inside,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - s * 0.22, c.y - s * 0.32),
                    egui::pos2(c.x - s * 0.22, c.y + s * 0.32),
                    egui::pos2(c.x + s * 0.36, c.y),
                ],
                color,
                Stroke::NONE,
            ));
        }
        ToolIcon::QueueStart | ToolIcon::QueueStop => {
            // The queue: three waiting lines on the left, the action on the
            // right (a triangle to start it, a square to stop it).
            let left = c.x - s * 0.85;
            for line in 0..3 {
                let y = c.y + (line as f32 - 1.0) * s * 0.55;
                painter.line_segment(
                    [egui::pos2(left, y), egui::pos2(left + s * 0.7, y)],
                    Stroke::new(1.3_f32, color),
                );
            }
            if matches!(icon, ToolIcon::QueueStart) {
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(c.x + s * 0.15, c.y - s * 0.35),
                        egui::pos2(c.x + s * 0.15, c.y + s * 0.35),
                        egui::pos2(c.x + s * 0.75, c.y),
                    ],
                    color,
                    Stroke::NONE,
                ));
            } else {
                painter.rect_filled(
                    Rect::from_center_size(egui::pos2(c.x + s * 0.45, c.y), Vec2::splat(s * 0.6)),
                    1.0,
                    color,
                );
            }
        }
    }
}

/// A toolbar button that is only an icon (the tooltip says what it does), the
/// way the toolbar of IDM is built.
fn icon_tool_button(ui: &mut egui::Ui, icon: ToolIcon, tooltip: &str, enabled: bool) -> bool {
    icon_tool_button_keyed(ui, icon, tooltip, None, enabled)
}

/// The same button, with the shortcut that does the same thing printed under
/// the label: a button that is pressed three times should not hide its key.
fn icon_tool_button_keyed(
    ui: &mut egui::Ui,
    icon: ToolIcon,
    tooltip: &str,
    key: Option<&str>,
    enabled: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let painter = ui.painter();
    if enabled && response.hovered() {
        painter.rect_filled(rect, 8.0, control_fill());
    }
    let color = if enabled {
        text_color()
    } else {
        disabled_text()
    };
    paint_tool_icon(painter, rect.shrink(8.0), icon, color);
    // The tooltip carries the key that does the same thing: a user who uses
    // the button three times should not have to guess there is a shortcut
    // (Prism's `TooltipHost.tsx` prints the `kbd` the same way).
    let response = response.on_hover_ui(|ui| {
        ui.label(RichText::new(tooltip).size(11.5).color(text_color()));
        if let Some(key) = key {
            ui.label(RichText::new(key).size(10.0).color(muted_color()));
        }
    });
    response.clicked() && enabled
}

/// The fill of a secondary control (a toolbar button, a dialog button).
fn control_fill() -> Color32 {
    if dark_mode() {
        Color32::from_rgb(0x23, 0x2A, 0x36)
    } else {
        Color32::from_rgb(0xF1, 0xF4, 0xF9)
    }
}

/// The colour of the text of a control that cannot be used right now.
fn disabled_text() -> Color32 {
    if dark_mode() {
        Color32::from_rgb(0x5E, 0x68, 0x75)
    } else {
        Color32::from_rgb(0xA8, 0xB2, 0xC0)
    }
}

/// A soft tint of a colour on the background of the current theme (the pill of
/// a status, the square of a file kind).
fn soft_tint(color: Color32, amount: f32) -> Color32 {
    let base = if dark_mode() {
        Color32::from_rgb(0x14, 0x15, 0x1C) // --surface-raised
    } else {
        WHITE
    };
    mix(color, base, 1.0 - amount.clamp(0.0, 1.0))
}

/// The empty part of a progress bar or of a piece of the segment map.
/// `--track-bg` of the two themes: white at 7.5 % on the almost-black canvas,
/// ink at 7.5 % on the near-white one.
fn track_fill() -> Color32 {
    if dark_mode() {
        Color32::from_rgb(0x1C, 0x1D, 0x24)
    } else {
        Color32::from_rgb(0xE8, 0xE9, 0xEE)
    }
}

fn action_button(ui: &mut egui::Ui, label: &str, primary: bool, width: f32) -> bool {
    let text = RichText::new(label).size(12.0).color(if primary {
        design::on_accent()
    } else {
        text_color()
    });
    let mut button = egui::Button::new(text)
        .min_size(Vec2::new(width, 32.0))
        .corner_radius(8.0);
    if primary {
        button = button.fill(accent());
    } else {
        button = button.fill(control_fill());
    }
    ui.add(button).clicked()
}

fn vertical_separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 26.0), Sense::hover());
    ui.painter().line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(1.0_f32, BORDER),
    );
}

fn paint_logo(painter: &egui::Painter, rect: Rect, logo: &egui::TextureHandle) {
    painter.image(
        logo.id(),
        rect,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
}

fn paint_file_icon(
    painter: &egui::Painter,
    rect: Rect,
    category: Category,
    filename: &str,
    _size: f32,
) {
    let color = category_color(category);
    painter.rect_filled(rect, 5.0, soft_tint(color, 0.14));
    let ext = extension_of(filename).to_uppercase();
    let label = if ext.is_empty() {
        "FILE".to_string()
    } else {
        ext.chars().take(4).collect::<String>()
    };
    let font_size = if label.len() > 3 { 8.0 } else { 9.5 };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(font_size),
        color,
    );
}

fn paint_progress(
    painter: &egui::Painter,
    rect: Rect,
    fraction: f32,
    status: Status,
    height: f32,
    _theme: Theme,
    time: f32,
) {
    // --radius-xs, not a pill: Prism's bars are small rounded rectangles, and
    // a pill on a 6 px bar rounds into a lens.
    let radius = 3.0_f32.min(height / 2.0);
    let track = track_fill();
    painter.rect_filled(rect, radius, track);
    let color = match status {
        Status::Complete => green(),
        Status::Error => red(),
        Status::Paused => amber(),
        Status::Queued | Status::PendingApproval => Color32::from_rgb(0x9A, 0xA6, 0xB6),
        Status::Downloading => accent(),
    };
    if fraction <= 0.0 {
        // Nothing yet: a faint hint that the bar is waiting for the first byte.
        if status == Status::Downloading {
            let pulse = design::pulse_amount(time);
            painter.rect_filled(rect, radius, mix(track, color, 0.10 + 0.18 * pulse));
        }
        return;
    }
    let width = (rect.width() * fraction.clamp(0.0, 1.0)).max(2.0);
    let filled = Rect::from_min_size(rect.min, Vec2::new(width, rect.height()));
    if status == Status::Downloading {
        // --progress-fill: the accent into its bright end, not a flat colour.
        paint_accent_gradient(painter, filled, radius);
    } else {
        painter.rect_filled(filled, radius, color);
    }
    // A soft band runs along the filled part while the file is moving: the
    // window says "this is alive" without a number that jumps around. The
    // timing and the span come from the design layer (Prism's shimmer: 1.8 s,
    // eased, never over the empty track).
    if status == Status::Downloading {
        let band = design::shimmer_rect(filled, time);
        if band.width() > 1.0 {
            painter.rect_filled(band, radius, mix(color, Color32::WHITE, 0.30));
        }
    }
}

/// Draws the map of the pieces of the file.
///
/// Every piece of the file is a block whose **width** follows its share of the
/// file, and the block fills as the piece comes in — Prism's `FileMap`
/// (`components/Visuals.tsx`), where the width is the byte range and the colour
/// is the connection. The hue of a block comes from [`design::spectrum`], which
/// is the one place the eight "spectrum" colours are meant for; a piece that is
/// done keeps its colour but goes quiet, so the eye finds the running ones.
/// One lane of the transfer window: the number of the part, a line that fills
/// with its bytes, and the two ends of the range it covers.
///
/// It is Prism's graph (`Visuals.tsx`, the connection lanes) in the shape of
/// egui: the colour of the lane is the spectrum of its number, so the map of
/// the pieces and the lanes have the same colours and the eye matches a block
/// with its line without reading a number.
fn connection_lane(ui: &mut egui::Ui, number: usize, segment: &engine::SegmentState) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    let painter = ui.painter();
    let centre = row.center().y;
    let colour = design::spectrum(number, dark_mode());
    // "01" to "64": the monospace number never moves the line beside it.
    painter.text(
        egui::pos2(row.left(), centre),
        Align2::LEFT_CENTER,
        format!("{:02}", number + 1),
        egui::FontId::monospace(10.0),
        muted_color(),
    );
    // A part that has already arrived keeps a quiet line (its colour at
    // 55 %), the one that is running keeps the full beam: the eye finds the
    // work left at a glance, the same rule as the map above.
    let done = segment.len > 0 && segment.done >= segment.len;
    let fraction = if segment.len == 0 {
        0.0
    } else {
        (segment.done as f32 / segment.len as f32).clamp(0.0, 1.0)
    };
    let track = Rect::from_min_max(
        egui::pos2(row.left() + 26.0, centre - 3.0),
        egui::pos2(row.right() - 150.0, centre + 3.0),
    );
    if track.width() > 4.0 {
        painter.rect_filled(track, 3.0, track_fill());
        if fraction > 0.0 {
            let beam = Rect::from_min_max(
                track.min,
                egui::pos2(track.left() + track.width() * fraction, track.bottom()),
            );
            painter.rect_filled(
                beam,
                3.0,
                if done {
                    design::fade(colour, 0.55)
                } else {
                    colour
                },
            );
        }
    }
    // The two ends of the range, in the bytes of the file (Prism prints the
    // same pair under its lanes).
    let range = Rect::from_min_max(
        egui::pos2(row.right() - 146.0, row.top()),
        egui::pos2(row.right(), row.bottom()),
    );
    painter.text(
        range.left_center(),
        Align2::LEFT_CENTER,
        format!(
            "{}–{}",
            short_bytes(segment.start),
            short_bytes(segment.start + segment.len)
        ),
        egui::FontId::monospace(9.5),
        muted_color(),
    );
}

fn paint_segment_map(painter: &egui::Painter, rect: Rect, segments: &[engine::SegmentState]) {
    let count = segments.len();
    if count == 0 {
        return;
    }
    let dark = dark_mode();
    let total: u64 = segments.iter().map(|s| s.len).sum();
    let track = track_fill();
    // The gap of Prism (2 px) is dropped on the flows where the blocks would be
    // thinner than the gap itself (the 64 pieces of a big file), and the widths
    // become equal there: a 1 px gap still says "separate connections".
    let gap = if rect.width() / count as f32 > 6.0 {
        2.0
    } else {
        1.0
    };
    let usable = (rect.width() - gap * (count as f32 - 1.0)).max(1.0);
    // A block is at least 2 px, so a piece of a file with a few kilobytes is
    // still visible next to a piece of a gigabyte.
    let mut widths: Vec<f32> = Vec::with_capacity(count);
    for segment in segments {
        let share = if total == 0 {
            1.0 / count as f32
        } else {
            segment.len as f32 / total as f32
        };
        widths.push((usable * share).max(2.0));
    }
    let sum: f32 = widths.iter().sum();
    if sum > 0.0 && (sum - usable).abs() > 0.5 {
        let scale = usable / sum;
        for width in &mut widths {
            *width = (*width * scale).max(1.0);
        }
    }

    let mut x = rect.left();
    for (index, segment) in segments.iter().enumerate() {
        let size = widths[index];
        if x >= rect.right() {
            break;
        }
        // `max(0.5)`: a rect of a negative width would be "inside out" and
        // egui would draw nothing (or a warning in debug); half a pixel is
        // the smallest piece that still reads as "a connection is here".
        let block = Rect::from_min_size(
            egui::pos2(x, rect.top()),
            Vec2::new((rect.right() - x).min(size).max(0.5), rect.height()),
        );
        painter.rect_filled(block, 2.0, track);
        let fraction = if segment.len == 0 {
            0.0
        } else {
            (segment.done as f32 / segment.len as f32).clamp(0.0, 1.0)
        };
        if fraction > 0.0 {
            let colour = design::spectrum(index, dark);
            // A done connection goes quiet (its colour at 55 %), the running
            // one keeps the full beam: the eye finds the work left at a glance.
            let colour = if fraction >= 1.0 {
                design::fade(colour, 0.55)
            } else {
                colour
            };
            let height = design::head_height(fraction, rect.height());
            let filled = Rect::from_min_size(
                egui::pos2(block.left(), block.bottom() - height),
                Vec2::new(block.width(), height),
            );
            let colour = if fraction >= 0.999 {
                design::mix(colour, track, 0.55)
            } else {
                colour
            };
            painter.rect_filled(filled, 2.0, colour);
            // The write head of Prism's lanes: a 1 px line where the bytes stop
            // right now, so two connections at 48 % are told apart from one at
            // 96 % without reading a number.
            if fraction < 0.999 && height > 3.0 {
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(filled.left(), filled.top() - 1.0),
                        egui::pos2(filled.right(), filled.top()),
                    ),
                    0.0,
                    design::mix(colour, Color32::WHITE, 0.5),
                );
            }
        }
        x += block.width() + gap;
    }
}

fn draw_stat_card(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    value: &str,
    sub: &str,
    accent: Color32,
    theme: Theme,
) {
    let fill = card_fill(theme);
    let border = card_border(theme);
    let text = card_text(theme);
    let muted = card_muted(theme);
    // A raised card: the shadow first, then the sheet on top of it.
    design::paint_shadow(painter, rect, 12.0, matches!(theme, Theme::Dark));
    painter.rect_filled(rect, 12.0, fill);
    painter.rect_stroke(
        rect,
        12.0,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    // The rim of the glass, the way Prism's cards catch the light.
    design::paint_glass_rim(painter, rect, 12.0, matches!(theme, Theme::Dark));
    painter.rect_filled(
        Rect::from_min_size(
            egui::pos2(rect.left() + 1.0, rect.top() + 12.0),
            Vec2::new(3.0, (rect.height() - 24.0).max(4.0)),
        ),
        1.5,
        accent,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 15.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(9.5),
        accent,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 30.0),
        Align2::LEFT_TOP,
        value,
        FontId::proportional(21.0),
        text,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.bottom() - 14.0),
        Align2::LEFT_BOTTOM,
        sub,
        FontId::proportional(10.0),
        muted,
    );
}

fn draw_speed_card(
    painter: &egui::Painter,
    rect: Rect,
    history: &VecDeque<f32>,
    current: f64,
    theme: Theme,
) {
    let fill = card_fill(theme);
    let border = card_border(theme);
    let text = card_text(theme);
    let muted = card_muted(theme);
    let graph_bg = match theme {
        Theme::Light => Color32::from_rgb(0xF0, 0xF1, 0xF5), // --surface-sunken
        Theme::Dark => Color32::from_rgb(0x09, 0x0A, 0x0E),  // --surface-sunken
    };
    let graph_line = match theme {
        Theme::Light => Color32::from_rgb(0xEE, 0xEF, 0xF3), // --border-subtle
        Theme::Dark => Color32::from_rgb(0x20, 0x21, 0x2A),  // --border-subtle
    };
    let max_label = match theme {
        Theme::Light => MUTED,                              // --text-tertiary
        Theme::Dark => Color32::from_rgb(0x88, 0x8D, 0xA1), // --text-tertiary
    };

    design::paint_shadow(painter, rect, 12.0, matches!(theme, Theme::Dark));
    painter.rect_filled(rect, 12.0, fill);
    painter.rect_stroke(
        rect,
        12.0,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    design::paint_glass_rim(painter, rect, 12.0, matches!(theme, Theme::Dark));
    let text_w = (rect.width() * 0.42).clamp(118.0, 156.0);
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 15.0),
        Align2::LEFT_TOP,
        "NETWORK SPEED",
        FontId::proportional(9.5),
        accent(),
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 31.0),
        Align2::LEFT_TOP,
        format_speed(current),
        FontId::proportional(19.0),
        text,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.bottom() - 14.0),
        Align2::LEFT_BOTTOM,
        "live, last 30 seconds",
        FontId::proportional(10.0),
        muted,
    );

    let graph = Rect::from_min_size(
        egui::pos2(rect.left() + text_w, rect.top() + 16.0),
        Vec2::new(
            (rect.width() - text_w - 14.0).max(24.0),
            (rect.height() - 32.0).max(18.0),
        ),
    );
    painter.rect_filled(graph, 4.0, graph_bg);
    for step in 1..4 {
        let y = graph.top() + graph.height() * step as f32 / 4.0;
        painter.line_segment(
            [egui::pos2(graph.left(), y), egui::pos2(graph.right(), y)],
            Stroke::new(1.0_f32, graph_line),
        );
    }

    let max = history.iter().copied().fold(0.0_f32, f32::max).max(4096.0);
    // The curve itself comes from the design layer: Catmull-Rom, the area
    // faded by a mesh. It replaces the hand-built `convex_polygon` of the old
    // card — a speed graph goes up *and down*, and a convex polygon is only
    // right for shapes that do not bend inwards (the valleys were filled
    // wrong on a busy line).
    let samples: Vec<f32> = history.iter().copied().collect();
    if samples.len() >= 2 {
        design::paint_sparkline(painter, graph, &samples, max, accent(), 2.0);
    } else {
        painter.line_segment(
            [
                egui::pos2(graph.left(), graph.center().y),
                egui::pos2(graph.right(), graph.center().y),
            ],
            Stroke::new(1.5_f32, accent()),
        );
    }
    painter.text(
        egui::pos2(graph.right() - 4.0, graph.top() + 2.0),
        Align2::RIGHT_TOP,
        format_speed(max as f64),
        FontId::proportional(8.5),
        max_label,
    );
    // The axis on the left, the way Prism's SpeedChart labels its grid: three
    // ticks instead of the single maximum, so a line at mid-height means
    // something without looking at the number above it.
    if graph.width() > 90.0 {
        for tick in [0.5_f32] {
            let y = design::graph_y(graph, max * tick, max);
            painter.text(
                egui::pos2(graph.left() + 3.0, y - 1.0),
                Align2::LEFT_BOTTOM,
                format_speed((max * tick) as f64),
                FontId::proportional(8.0),
                max_label,
            );
        }
    }
    // The dot of the last sample: where the line is *now*.
    if let Some(last) = samples.last() {
        let dot = egui::pos2(graph.right() - 1.0, design::graph_y(graph, *last, max));
        painter.circle_filled(dot, 2.4, accent());
        painter.circle_filled(dot, 4.6, accent().gamma_multiply(0.22));
    }
    // Prism's `data-tip-now`: the sample under the pointer gets a line, a dot
    // and its speed. The samples are `history` oldest first, so the pointer's
    // x is the index — no extra state, and the tip follows the pointer at once.
    let hovered = painter
        .ctx()
        .pointer_hover_pos()
        .filter(|pos| graph.contains(*pos));
    if let Some(pointer) = hovered.filter(|_| !samples.is_empty()) {
        let step = graph.width() / (samples.len() - 1).max(1) as f32;
        let index = (((pointer.x - graph.left()) / step).round() as usize).min(samples.len() - 1);
        let x = graph.left() + index as f32 * step;
        let y = design::graph_y(graph, samples[index], max);
        painter.line_segment(
            [egui::pos2(x, graph.top()), egui::pos2(x, graph.bottom())],
            Stroke::new(1.0_f32, muted.gamma_multiply(0.55)),
        );
        painter.circle_filled(egui::pos2(x, y), 3.0, accent());
        painter.circle_filled(egui::pos2(x, y), 5.6, accent().gamma_multiply(0.22));
        // The age of the sample: the newest is "now", the oldest 30 s.
        let ago = ((samples.len() - 1 - index) as f32 * 0.25).max(0.0);
        let label = if index + 1 == samples.len() {
            format!("{} · now", format_speed(samples[index] as f64))
        } else {
            format!("{} · {ago:.1}s ago", format_speed(samples[index] as f64))
        };
        let galley = painter.layout_no_wrap(label, FontId::proportional(9.5), text);
        let half = galley.size() / 2.0;
        let bubble = Rect::from_center_size(
            egui::pos2(
                x.clamp(graph.left() + half.x + 4.0, graph.right() - half.x - 4.0),
                (y - 18.0).max(graph.top() + half.y + 2.0),
            ),
            galley.size() + Vec2::new(10.0, 5.0),
        );
        painter.rect_filled(bubble, 4.0, fill.gamma_multiply(0.96));
        painter.rect_stroke(
            bubble,
            4.0,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        painter.galley(bubble.center() - galley.size() / 2.0, galley, text);
    }
    // The rim of Prism's glass, on the card itself: a hairline and a key light.
    design::paint_glass_rim(painter, rect, 8.0, matches!(theme, Theme::Dark));
}

fn paint_table_header(
    painter: &egui::Painter,
    rect: Rect,
    sort: SortKey,
    ascending: bool,
    theme: Theme,
    vis: &ColumnSettings,
    locale: Locale,
) {
    // The head of the table is a soft band with a line under it.
    painter.rect_filled(rect, 0.0, table_header_fill(theme));
    painter.line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() - 0.5),
            egui::pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, grid_fill(theme)),
    );
    let cols = columns(rect.shrink2(Vec2::new(12.0, 0.0)), vis);
    let y = rect.center().y;
    let font = FontId::proportional(10.5);
    // The headers are translated with the language chosen in Preferences.
    let l_name = locale.display("file_name").to_uppercase();
    let l_status = locale.display("status").to_uppercase();
    let l_size = locale.display("size").to_uppercase();
    let l_progress = locale.display("progress").to_uppercase();
    let l_speed = locale.display("speed").to_uppercase();
    let l_eta = locale.display("time_left").to_uppercase();
    for (shown, x, key, label) in [
        (true, cols.name_x, SortKey::Name, l_name.as_str()),
        (vis.priority, cols.priority_x, SortKey::Priority, "PRI"),
        (
            vis.status,
            cols.status_x,
            SortKey::Status,
            l_status.as_str(),
        ),
        (
            vis.size,
            cols.size_x + cols.size_w - 6.0,
            SortKey::Size,
            l_size.as_str(),
        ),
        (
            vis.progress,
            cols.progress_x,
            SortKey::Progress,
            l_progress.as_str(),
        ),
        (vis.speed, cols.speed_x, SortKey::Speed, l_speed.as_str()),
        (vis.eta, cols.eta_x, SortKey::Eta, l_eta.as_str()),
    ] {
        if !shown {
            continue;
        }
        let active = sort == key;
        // --text-tertiary, and the accent only on the sorted column.
        let color = if active {
            accent_text_color()
        } else if theme == Theme::Dark {
            Color32::from_rgb(0x88, 0x8D, 0xA1)
        } else {
            // 5.8:1 on the header band, so a 10 px label is still readable.
            MUTED
        };
        let align = if key == SortKey::Size {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        };
        let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), color);
        let width = galley.size().x;
        let left = match align {
            Align2::RIGHT_CENTER => x - width,
            _ => x,
        };
        painter.galley(egui::pos2(left, y - galley.size().y / 2.0), galley, color);
        if active {
            let tip = left + width + 5.0;
            let shape = if ascending {
                vec![
                    egui::pos2(tip, y - 2.5),
                    egui::pos2(tip + 6.0, y - 2.5),
                    egui::pos2(tip + 3.0, y + 2.0),
                ]
            } else {
                vec![
                    egui::pos2(tip, y + 2.5),
                    egui::pos2(tip + 6.0, y + 2.5),
                    egui::pos2(tip + 3.0, y - 2.0),
                ]
            };
            painter.add(egui::Shape::convex_polygon(shape, accent(), Stroke::NONE));
        }
    }
}

struct Cols {
    name_x: f32,
    name_w: f32,
    priority_x: f32,
    priority_w: f32,
    status_x: f32,
    status_w: f32,
    size_x: f32,
    size_w: f32,
    progress_x: f32,
    progress_w: f32,
    speed_x: f32,
    speed_w: f32,
    eta_x: f32,
    eta_w: f32,
    /// Which columns are on. A hidden column has a width of zero and is skipped
    /// by the header, the rows and the sort hit test.
    show_status: bool,
    show_size: bool,
    show_progress: bool,
    show_speed: bool,
    show_eta: bool,
    show_priority: bool,
}

impl Cols {
    fn sort_at(&self, x: f32) -> Option<SortKey> {
        let mut edge = self.name_x + self.name_w;
        if x < edge {
            return Some(SortKey::Name);
        }
        if self.show_priority {
            edge += self.priority_w;
            if x < edge {
                return Some(SortKey::Priority);
            }
        }
        for (shown, width, key) in [
            (self.show_status, self.status_w, SortKey::Status),
            (self.show_size, self.size_w, SortKey::Size),
            (self.show_progress, self.progress_w, SortKey::Progress),
            (self.show_speed, self.speed_w, SortKey::Speed),
            (self.show_eta, self.eta_w, SortKey::Eta),
        ] {
            if !shown {
                continue;
            }
            edge += width;
            if x < edge {
                return Some(key);
            }
        }
        None
    }
}

fn columns(rect: Rect, vis: &ColumnSettings) -> Cols {
    let compact = rect.width() < 820.0;
    let status_w = if vis.status {
        if compact {
            80.0
        } else {
            94.0
        }
    } else {
        0.0
    };
    let size_w = if vis.size {
        if compact {
            102.0
        } else {
            122.0
        }
    } else {
        0.0
    };
    let progress_w = if vis.progress {
        if compact {
            132.0
        } else {
            168.0
        }
    } else {
        0.0
    };
    let speed_w = if vis.speed {
        if compact {
            68.0
        } else {
            84.0
        }
    } else {
        0.0
    };
    let eta_w = if vis.eta {
        if compact {
            66.0
        } else {
            80.0
        }
    } else {
        0.0
    };
    // The column of the mark: the checkbox of the row (14 px) and the picture
    // (20/30 px) share it, the way a file list puts its tick before its icon.
    let icon = 46.0;
    let right_pad = 14.0;
    let priority_w = if vis.priority { 26.0 } else { 0.0 };
    let name_w = (rect.width()
        - icon
        - priority_w
        - status_w
        - size_w
        - progress_w
        - speed_w
        - eta_w
        - right_pad)
        .max(120.0);
    let name_x = rect.left() + icon;
    let priority_x = name_x + name_w;
    let status_x = priority_x + priority_w;
    let size_x = status_x + status_w;
    let progress_x = size_x + size_w;
    let speed_x = progress_x + progress_w;
    let eta_x = speed_x + speed_w;
    Cols {
        name_x,
        name_w,
        priority_x,
        priority_w,
        status_x,
        status_w,
        size_x,
        size_w,
        progress_x,
        progress_w,
        speed_x,
        speed_w,
        eta_x,
        eta_w,
        show_status: vis.status,
        show_size: vis.size,
        show_progress: vis.progress,
        show_speed: vis.speed,
        show_eta: vis.eta,
        show_priority: vis.priority,
    }
}

struct RowHit {
    clicked: bool,
    /// The Ctrl / Shift of the click, so a row can be added to the selection
    /// or a range picked, the way a file list of Explorer behaves.
    ctrl: bool,
    shift: bool,
    /// The checkbox of the row was pressed: add it to the selection or take it
    /// out, without touching the rest.
    check_clicked: bool,
    double_clicked: bool,
    menu: Option<RowMenu>,
    /// The button of the hovered row that was clicked, if any.
    action: Option<HoverAction>,
}

/// The buttons that appear over a row when the mouse rests on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HoverAction {
    /// Start, pause or resume the download.
    Toggle,
    /// Remove it from the list (after the confirmation).
    Remove,
    /// Open the folder of the file.
    Folder,
}

impl HoverAction {
    fn id(self) -> u8 {
        match self {
            HoverAction::Toggle => 0,
            HoverAction::Remove => 1,
            HoverAction::Folder => 2,
        }
    }

    fn label(self) -> &'static str {
        match self {
            HoverAction::Toggle => "Start or pause this download",
            HoverAction::Remove => "Remove it from the list",
            HoverAction::Folder => "Open its folder",
        }
    }
}

/// The height of a row of the list, read by the row painter.
///
/// The density lives in `Prefs`, and `draw_download_row` is a free function
/// that receives the row's data only. The chosen height is kept in a static
/// for the duration of the frame (the list writes it once in `draw_main`), so
/// the painter stays a pure function of what it is given.
static ROW_HEIGHT_NOW: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(f32::to_bits(design::ROW_HEIGHT));

fn row_height() -> f32 {
    f32::from_bits(ROW_HEIGHT_NOW.load(Ordering::Relaxed))
}

fn set_row_height(height: f32) {
    ROW_HEIGHT_NOW.store(height.to_bits(), Ordering::Relaxed);
}

fn draw_download_row(
    ui: &mut egui::Ui,
    row: &Row,
    selected: bool,
    striped: bool,
    theme: Theme,
    vis: &ColumnSettings,
    thumb: Option<&egui::TextureHandle>,
) -> RowHit {
    let height = row_height();
    // The compact row says one line instead of two and has no map of pieces:
    // three hundred downloads then fit on a screen (Prism's `data-density`).
    let compact = height <= design::ROW_COMPACT + 2.0;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let d = &row.d;

    // The row is a card: rounded, with a soft border and a little space around it.
    let card = Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, rect.top() + 2.0),
        egui::pos2(rect.right() - 6.0, rect.bottom() - 2.0),
    );
    // --radius-md on a row; the selected row is --state-selected over the sheet.
    let radius = 8.0;
    let surface = match theme {
        Theme::Light => WHITE,                              // --surface-base
        Theme::Dark => Color32::from_rgb(0x0D, 0x0E, 0x13), // --surface-base
    };
    let background = if selected {
        accent_soft_color(theme) // --state-selected
    } else if response.hovered() {
        // --state-hover: white at 4.5 % on the dark sheet, ink at 4 % on light.
        match theme {
            Theme::Light => Color32::from_rgb(0xF7, 0xF8, 0xFA),
            Theme::Dark => Color32::from_rgb(0x14, 0x15, 0x1B),
        }
    } else if striped {
        match theme {
            Theme::Light => Color32::from_rgb(0xFB, 0xFB, 0xFD),
            Theme::Dark => Color32::from_rgb(0x11, 0x12, 0x17),
        }
    } else {
        surface
    };
    painter.rect_filled(card, radius, background);
    let border = if selected {
        accent()
    } else {
        card_border(theme)
    };
    painter.rect_stroke(
        card,
        radius,
        Stroke::new(if selected { 1.4_f32 } else { 1.0_f32 }, border),
        egui::StrokeKind::Inside,
    );

    let cols = columns(card.shrink2(Vec2::new(12.0, 0.0)), vis);
    let cy = card.center().y;

    // The tile of the kind of file: a rounded square in the colour of the
    // category (`--type-*` of Prism), with the initial of the kind in it. It
    // is what lets the eye sort a list of a hundred names before reading one.
    let tile = Rect::from_center_size(egui::pos2(card.left() + 52.0, cy), Vec2::splat(26.0));
    let kind_color = design::type_color(d.category, theme == Theme::Dark);
    painter.rect_filled(tile, 6.0, mix(background, kind_color, 0.16));
    painter.rect_stroke(
        tile,
        6.0,
        Stroke::new(1.0_f32, mix(background, kind_color, 0.35)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        tile.center(),
        Align2::CENTER_CENTER,
        kind_mark(d.category),
        FontId::proportional(11.0),
        kind_color,
    );

    // The mark of the order: a double arrow for the important files, a small
    // one for the files that can wait.
    if cols.show_priority && d.priority != Priority::Normal {
        let color = if d.priority == Priority::High {
            red()
        } else {
            MUTED
        };
        let x = cols.priority_x + 8.0;
        let size = if d.priority == Priority::High {
            4.0
        } else {
            3.0
        };
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x - size, cy - 6.0),
                egui::pos2(x + size, cy - 6.0),
                egui::pos2(x, cy - 1.0),
            ],
            color,
            Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x - size, cy + 6.0),
                egui::pos2(x + size, cy + 6.0),
                egui::pos2(x, cy + 1.0),
            ],
            color,
            Stroke::NONE,
        ));
    }

    // The checkbox of the row: it appears with the mouse, and stays while the
    // row is chosen. It is the way a whole page of downloads is picked.
    let check = Rect::from_center_size(egui::pos2(card.left() + 14.0, cy), Vec2::splat(14.0));
    let mut check_clicked = false;
    if response.hovered() || selected {
        let check_hit = ui.interact(check, ui.id().with(("row-check", d.id)), Sense::click());
        check_clicked = check_hit.clicked();
        let boxed = Rect::from_center_size(check.center(), Vec2::splat(13.0));
        painter.rect_stroke(
            boxed,
            3.0,
            Stroke::new(
                1.2_f32,
                if check_hit.hovered() || selected {
                    accent()
                } else {
                    card_border_stroke(theme)
                },
            ),
            egui::StrokeKind::Inside,
        );
        if selected {
            painter.rect_filled(boxed.shrink(1.0), 2.5, accent());
            painter.line_segment(
                [
                    egui::pos2(boxed.left() + 3.0, boxed.center().y),
                    egui::pos2(boxed.center().x - 0.5, boxed.bottom() - 3.5),
                ],
                Stroke::new(1.6_f32, WHITE),
            );
            painter.line_segment(
                [
                    egui::pos2(boxed.center().x - 0.5, boxed.bottom() - 3.5),
                    egui::pos2(boxed.right() - 2.5, boxed.top() + 3.5),
                ],
                Stroke::new(1.6_f32, WHITE),
            );
        }
    }

    let icon_size = if compact { 20.0 } else { 30.0 };
    let icon_rect = Rect::from_center_size(
        egui::pos2(card.left() + if compact { 34.0 } else { 36.0 }, cy),
        Vec2::splat(icon_size),
    );
    // A picture that was downloaded shows itself; the other files show the
    // mark of their kind.
    match thumb {
        Some(texture) => {
            // The picture keeps its shape: a wide picture stays wide.
            let size = egui::Vec2::new(texture.size()[0] as f32, texture.size()[1] as f32);
            let scale = icon_size / size.x.max(size.y).max(1.0);
            let shown = size * scale;
            let rect = Rect::from_center_size(icon_rect.center(), shown);
            // The picture is drawn in the place of the mark.
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
        }
        None => paint_file_icon(&painter, icon_rect, d.category, &d.filename, icon_size),
    }

    let max_name_chars = ((cols.name_w - 10.0) / 6.6).max(10.0) as usize;
    if compact {
        painter.text(
            egui::pos2(cols.name_x, cy),
            Align2::LEFT_CENTER,
            ellipsize(&d.filename, max_name_chars),
            FontId::proportional(12.5),
            card_text(theme),
        );
    } else {
        painter.text(
            egui::pos2(cols.name_x, cy - 9.0),
            Align2::LEFT_CENTER,
            ellipsize(&d.filename, max_name_chars),
            FontId::proportional(13.5),
            card_text(theme),
        );
    }
    let sub = if d.status == Status::Error {
        d.error
            .clone()
            .unwrap_or_else(|| "The download failed".to_string())
    } else if !d.description.trim().is_empty() {
        d.description.clone()
    } else {
        domain_of(&d.url)
    };
    if !compact {
        painter.text(
            egui::pos2(cols.name_x, cy + 9.0),
            Align2::LEFT_CENTER,
            ellipsize(&sub, max_name_chars + 6),
            FontId::proportional(10.5),
            if d.status == Status::Error {
                red()
            } else {
                card_muted(theme)
            },
        );
    }

    // The status is a small pill with a dot.
    if cols.show_status {
        let status_color = status_color(d.status);
        let label = d.status.label();
        let label_size = FontId::proportional(11.0);
        let text_width = label.chars().count() as f32 * 5.9;
        let pill = Rect::from_min_size(
            egui::pos2(cols.status_x, cy - 10.0),
            Vec2::new(text_width + 24.0, 20.0),
        );
        painter.rect_filled(pill, 10.0, mix(background, status_color, 0.14));
        painter.circle_filled(egui::pos2(pill.left() + 9.0, cy), 3.5, status_color);
        painter.text(
            egui::pos2(pill.left() + 18.0, cy),
            Align2::LEFT_CENTER,
            label,
            label_size,
            status_color,
        );
    }

    if cols.show_size {
        let size_text = if d.total_bytes > 0 {
            format!(
                "{} / {}",
                short_bytes(d.downloaded_bytes),
                short_bytes(d.total_bytes)
            )
        } else if d.downloaded_bytes > 0 {
            short_bytes(d.downloaded_bytes)
        } else {
            "-".to_string()
        };
        painter.text(
            egui::pos2(cols.size_x + cols.size_w - 6.0, cy),
            Align2::RIGHT_CENTER,
            size_text,
            FontId::proportional(10.5),
            muted_color(),
        );
    }

    if cols.show_progress {
        let bar_width = (cols.progress_w - 45.0).max(30.0);
        let bar_rect = Rect::from_center_size(
            egui::pos2(cols.progress_x + bar_width / 2.0, cy),
            Vec2::new(bar_width, 6.0),
        );
        paint_progress(
            &painter,
            bar_rect,
            d.fraction(),
            d.status,
            6.0,
            theme,
            ui.input(|input| input.time) as f32,
        );
        let percent = if d.status == Status::Complete {
            "100%".to_string()
        } else if d.total_bytes == 0 {
            "-".to_string()
        } else {
            format!("{:.0}%", d.fraction() * 100.0)
        };
        painter.text(
            egui::pos2(cols.progress_x + bar_width + 7.0, cy),
            Align2::LEFT_CENTER,
            percent,
            FontId::proportional(10.5),
            muted_color(),
        );
        // The map of the pieces of the file, under the bar (the way FlowGet
        // shows the connections of a download).
        if row.segments.len() > 1 && !compact {
            let map_rect = Rect::from_min_size(
                egui::pos2(cols.progress_x, cy + 7.0),
                Vec2::new(bar_width, 9.0),
            );
            paint_segment_map(&painter, map_rect, &row.segments);
        }
    }

    if cols.show_speed {
        painter.text(
            egui::pos2(cols.speed_x + cols.speed_w - 4.0, cy),
            Align2::RIGHT_CENTER,
            if d.status == Status::Downloading {
                format_speed(d.speed)
            } else {
                "-".to_string()
            },
            FontId::proportional(10.5),
            if d.status == Status::Downloading {
                accent()
            } else {
                MUTED
            },
        );
    }

    if cols.show_eta {
        let eta = d
            .eta_seconds()
            .map(format_eta)
            .unwrap_or_else(|| "-".to_string());
        painter.text(
            egui::pos2(cols.eta_x + cols.eta_w - 4.0, cy),
            Align2::RIGHT_CENTER,
            if d.status == Status::Downloading {
                eta
            } else {
                "-".to_string()
            },
            FontId::proportional(10.5),
            muted_color(),
        );
    }

    // The buttons that appear while the mouse rests on the row: start/pause,
    // open the folder and remove. They are drawn over the last columns, the way
    // a file list of Explorer does.
    let mut action = None;
    if response.hovered() {
        let button = 22.0;
        let gap = 3.0;
        let mut right = card.right() - 10.0;
        let mut slots: Vec<(HoverAction, egui::Pos2)> = Vec::new();
        for which in [
            HoverAction::Remove,
            HoverAction::Toggle,
            HoverAction::Folder,
        ] {
            slots.push((which, egui::pos2(right - button / 2.0, cy)));
            right -= button + gap;
        }
        for (which, center) in slots {
            let rect = Rect::from_center_size(center, Vec2::splat(button));
            let id = ui.id().with(("row-action", d.id, which.id()));
            let hit = ui
                .interact(rect, id, Sense::click())
                .on_hover_text(which.label());
            if hit.hovered() {
                painter.circle_filled(center, button / 2.0, soft_tint(card_text(theme), 0.10));
            }
            let color = if hit.hovered() {
                card_text(theme)
            } else {
                card_muted(theme)
            };
            match which {
                HoverAction::Remove => {
                    let s = 3.5;
                    painter.line_segment(
                        [
                            egui::pos2(center.x - s, center.y - s),
                            egui::pos2(center.x + s, center.y + s),
                        ],
                        Stroke::new(1.4_f32, color),
                    );
                    painter.line_segment(
                        [
                            egui::pos2(center.x - s, center.y + s),
                            egui::pos2(center.x + s, center.y - s),
                        ],
                        Stroke::new(1.4_f32, color),
                    );
                }
                HoverAction::Toggle => {
                    if matches!(d.status, Status::Downloading | Status::Queued) {
                        // Two bars: the download is stopped by this button.
                        painter.rect_filled(
                            Rect::from_center_size(
                                egui::pos2(center.x - 2.2, center.y),
                                Vec2::new(2.2, 9.0),
                            ),
                            1.0,
                            color,
                        );
                        painter.rect_filled(
                            Rect::from_center_size(
                                egui::pos2(center.x + 2.2, center.y),
                                Vec2::new(2.2, 9.0),
                            ),
                            1.0,
                            color,
                        );
                    } else {
                        // A triangle: the download starts.
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(center.x - 3.0, center.y - 4.5),
                                egui::pos2(center.x - 3.0, center.y + 4.5),
                                egui::pos2(center.x + 4.5, center.y),
                            ],
                            color,
                            Stroke::NONE,
                        ));
                    }
                }
                HoverAction::Folder => {
                    let body = Rect::from_center_size(center, Vec2::new(13.0, 9.0));
                    painter.rect_stroke(
                        body,
                        1.5,
                        Stroke::new(1.3_f32, color),
                        egui::StrokeKind::Inside,
                    );
                    painter.line_segment(
                        [
                            egui::pos2(body.left() + 2.0, body.top()),
                            egui::pos2(body.left() + 6.5, body.top()),
                        ],
                        Stroke::new(2.2_f32, color),
                    );
                }
            }
            if hit.clicked() {
                action = Some(which);
            }
        }
    }

    let response = response.on_hover_ui(|ui| {
        ui.label(RichText::new(&d.filename).strong().color(text_color()));
        ui.label(RichText::new(&d.url).size(10.5).color(muted_color()));
        ui.label(
            RichText::new(format!("Saved to {}", d.folder))
                .size(10.5)
                .color(muted_color()),
        );
        // The map of the pieces: how many there are and how many are done.
        if row.segments.len() > 1 {
            let done = row
                .segments
                .iter()
                .filter(|s| s.len > 0 && s.done >= s.len)
                .count();
            // A part is not a connection: a piece that was cut in two while
            // the download ran made a part without opening a connection. The
            // lines that are busy are the parts that still have bytes to
            // come (plus one for a finished map).
            let lanes = row
                .segments
                .iter()
                .filter(|s| s.len > 0 && s.done < s.len)
                .count()
                .max(1);
            ui.label(
                RichText::new(format!(
                    "{} connections - {} of {} parts done",
                    lanes,
                    done,
                    row.segments.len()
                ))
                .size(10.5)
                .color(muted_color()),
            );
        }
        // The fingerprint of the file.
        if let Some(hash) = &d.checksum {
            ui.label(
                RichText::new(format!("SHA-256: {}", short_hash(hash)))
                    .size(10.5)
                    .color(muted_color()),
            );
        }
        if let Some(folder) = &d.extracted_to {
            ui.label(
                RichText::new(format!("Archive opened in {folder}"))
                    .size(10.5)
                    .color(muted_color()),
            );
        }
        if let Some(error) = &d.error {
            ui.colored_label(red(), error);
        }
    });

    let mut menu = None;
    response.context_menu(|ui| {
        if ui.button("Open file").clicked() {
            menu = Some(RowMenu::OpenFile);
            ui.close_menu();
        }
        if ui.button("Show in folder").clicked() {
            menu = Some(RowMenu::OpenFolder);
            ui.close_menu();
        }
        if ui.button("Copy address").clicked() {
            menu = Some(RowMenu::CopyLink);
            ui.close_menu();
        }
        if ui.button("File info...").clicked() {
            menu = Some(RowMenu::FileInfo);
            ui.close_menu();
        }
        if ui.button("Transfer window...").clicked() {
            menu = Some(RowMenu::TransferWindow);
            ui.close_menu();
        }
        ui.separator();
        let toggle = if d.status == Status::Downloading {
            "Pause"
        } else {
            "Start"
        };
        if ui.button(toggle).clicked() {
            menu = Some(RowMenu::ToggleRun);
            ui.close_menu();
        }
        ui.menu_button("Priority", |ui| {
            for priority in [Priority::High, Priority::Normal, Priority::Low] {
                if ui
                    .selectable_label(d.priority == priority, priority.label())
                    .clicked()
                {
                    menu = Some(RowMenu::SetPriority(priority));
                    ui.close_menu();
                }
            }
        });
        if ui.button("Download later (1 hour)").clicked() {
            menu = Some(RowMenu::ScheduleLater);
            ui.close_menu();
        }
        if ui.button("Refresh address...").clicked() {
            menu = Some(RowMenu::RefreshAddress);
            ui.close_menu();
        }
        ui.menu_button("Limit speed", |ui| {
            for (label, kbps) in [
                ("No limit", 0u32),
                ("64 KB/s", 64),
                ("256 KB/s", 256),
                ("512 KB/s", 512),
                ("1 MB/s", 1024),
                ("2 MB/s", 2048),
            ] {
                if ui.button(label).clicked() {
                    menu = Some(RowMenu::SetLimit(kbps));
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if ui.button("Move up").clicked() {
            menu = Some(RowMenu::MoveUp);
            ui.close_menu();
        }
        if ui.button("Move down").clicked() {
            menu = Some(RowMenu::MoveDown);
            ui.close_menu();
        }
        if ui.button("Move to top").clicked() {
            menu = Some(RowMenu::MoveTop);
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Remove from list").clicked() {
            menu = Some(RowMenu::Remove);
            ui.close_menu();
        }
    });

    let modifiers = ui.input(|input| input.modifiers);
    RowHit {
        // A click on the checkbox belongs to the checkbox: the row is not
        // selected a second time by the same press.
        clicked: response.clicked() && !check_clicked,
        ctrl: modifiers.ctrl || modifiers.command,
        shift: modifiers.shift,
        check_clicked,
        double_clicked: response.double_clicked(),
        menu,
        action,
    }
}

/// Truncates a checksum for display without splitting a multi-byte character.
fn short_hash(hash: &str) -> String {
    hash.chars().take(24).collect()
}

/// Recent non-archived transfers, newest first, independent of the list filter.
fn recent_downloads(rows: &[Row]) -> Vec<Download> {
    let mut downloads: Vec<Download> = rows
        .iter()
        .filter(|row| !row.d.archived)
        .map(|row| row.d.clone())
        .collect();
    downloads.sort_by_key(|download| std::cmp::Reverse((download.added_at, download.id)));
    downloads.truncate(4);
    downloads
}

/// The button tells the user exactly what the existing download action will do.
fn recent_action_label(status: Status) -> &'static str {
    match status {
        Status::Queued => "Start",
        Status::PendingApproval => "Review",
        Status::Downloading => "Pause",
        Status::Paused => "Resume",
        Status::Complete => "Open file",
        Status::Error => "Retry",
    }
}

/// A card of the dashboard: its title and a body built by the caller.
fn dashboard_card(
    ui: &mut egui::Ui,
    theme: Theme,
    width: f32,
    height: f32,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_min_size(Vec2::new(width, height));
            egui::Frame::NONE
                .fill(card_fill(theme))
                .stroke(Stroke::new(1.0_f32, card_border(theme)))
                .corner_radius(10.0)
                .inner_margin(Margin::symmetric(13, 11))
                .show(ui, |ui| {
                    ui.set_min_width((width - 26.0).max(10.0));
                    ui.label(
                        RichText::new(title.to_uppercase())
                            .size(9.5)
                            .strong()
                            .color(accent_text_color()),
                    );
                    ui.add_space(6.0);
                    body(ui);
                });
        },
    );
}

/// A tab of the sidebar that switches the page (Dashboard / Downloads).
fn view_tab(ui: &mut egui::Ui, theme: Theme, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let fill = if selected {
        accent_soft_color(theme)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, fill);
    if selected {
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(rect.left(), rect.top() + 6.0),
                Vec2::new(3.0, rect.height() - 12.0),
            ),
            1.5,
            accent(),
        );
    }
    painter.text(
        egui::pos2(rect.left() + 11.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        if selected {
            accent_text_color()
        } else {
            muted_color()
        },
    );
    response.clicked()
}

/// A distinct colour for every category, so the bars of the dashboard are read
/// without a legend.
fn status_color_for_category(category: Category, theme: Theme) -> Color32 {
    design::category_tone(category, matches!(theme, Theme::Dark))
}

fn category_row(
    ui: &mut egui::Ui,
    label: &str,
    count: usize,
    selected: bool,
    dot: Option<Color32>,
    theme: Theme,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let painter = ui.painter();
    // The chosen category is a pill, not a line.
    let radius = 8.0;
    if selected {
        painter.rect_filled(rect, radius, accent_soft_color(theme));
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, mix(accent_soft_color(theme), accent(), 0.35)),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        painter.rect_filled(
            rect,
            radius,
            mix(sidebar_fill(theme == Theme::Dark), card_text(theme), 0.06),
        );
    }
    let mut x = rect.left() + 10.0;
    if let Some(color) = dot {
        painter.circle_filled(egui::pos2(x + 3.5, rect.center().y), 3.5, color);
        x += 14.0;
    }
    // `.side-item` of Prism: --text-secondary (a step quieter than the text
    // of a sheet), a medium weight, and the accent only on the icon/current
    // item. A category is a place to go, not a headline.
    painter.text(
        egui::pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        if selected {
            accent()
        } else {
            card_muted(theme)
        },
    );
    // The number of the items is a little badge.
    let number = count.to_string();
    let badge_width = number.chars().count() as f32 * 6.5 + 12.0;
    let badge = Rect::from_center_size(
        egui::pos2(rect.right() - 8.0 - badge_width / 2.0, rect.center().y),
        Vec2::new(badge_width, 18.0),
    );
    painter.rect_filled(
        badge,
        9.0,
        if selected {
            mix(accent_soft_color(theme), accent(), 0.18)
        } else {
            // `.count` has no fill of its own: it is the number, quietly.
            Color32::TRANSPARENT
        },
    );
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        number,
        FontId::proportional(10.5),
        if selected {
            accent()
        } else {
            card_muted(theme)
        },
    );
    response.clicked()
}

/// Draws the inside of the mini window from a snapshot.
///
/// The same primitives as the list (a section caption, the total speed, one
/// thin bar per file), at the size the card allows.
fn draw_mini_body(ui: &mut egui::Ui, shown: &MiniSnapshot, time: f32) {
    let theme = shown.theme;
    egui::Frame::NONE
        .fill(card_fill(theme))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("FLOWGET").size(9.0).strong().color(accent()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} at a time", shown.running))
                            .size(9.5)
                            .color(card_muted(theme)),
                    );
                });
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format_speed(shown.speed))
                        .size(20.0)
                        .strong()
                        .color(card_text(theme)),
                );
                ui.label(RichText::new("/s").size(10.0).color(card_muted(theme)));
            });
            ui.add_space(4.0);
            if shown.rows.is_empty() {
                ui.label(
                    RichText::new("Nothing is downloading.")
                        .size(11.0)
                        .color(card_muted(theme)),
                );
                return;
            }
            for (name, fraction, status) in &shown.rows {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
                let painter = ui.painter();
                painter.text(
                    egui::pos2(rect.left(), rect.top() + 4.0),
                    Align2::LEFT_TOP,
                    ellipsize(name, 34),
                    FontId::proportional(10.5),
                    card_text(theme),
                );
                let bar = Rect::from_min_size(
                    egui::pos2(rect.left(), rect.top() + 18.0),
                    Vec2::new(rect.width(), 4.0),
                );
                let mut inner_time = time;
                if shown.reduce_motion {
                    // The value is information: the bar keeps its width, only
                    // the band stops running.
                    inner_time = 0.0;
                }
                paint_progress(painter, bar, *fraction, *status, 4.0, theme, inner_time);
            }
        });
}

fn draw_empty_state(
    ui: &mut egui::Ui,
    add_clicked: &mut bool,
    theme: Theme,
    locale: crate::i18n::Locale,
) {
    ui.add_space(58.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::hover());
        let painter = ui.painter();
        let (outer_ring, inner_ring) = match theme {
            Theme::Light => (
                Color32::from_rgb(0xEA, 0xF1, 0xFA),
                Color32::from_rgb(0xD8, 0xE7, 0xF8),
            ),
            Theme::Dark => (
                Color32::from_rgb(0x2A, 0x2D, 0x32),
                Color32::from_rgb(0x1E, 0x20, 0x24),
            ),
        };
        painter.circle_filled(rect.center(), 36.0, outer_ring);
        painter.circle_filled(rect.center(), 27.0, inner_ring);
        let center = rect.center();
        painter.rect_filled(
            Rect::from_center_size(egui::pos2(center.x, center.y - 5.0), Vec2::new(5.0, 16.0)),
            2.0,
            accent(),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(center.x - 10.0, center.y + 2.0),
                egui::pos2(center.x + 10.0, center.y + 2.0),
                egui::pos2(center.x, center.y + 14.0),
            ],
            accent(),
            Stroke::NONE,
        ));
        ui.add_space(10.0);
        ui.label(
            RichText::new(locale.tr("nothing_downloading"))
                .size(16.0)
                .strong()
                .color(card_text(theme)),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(locale.tr("paste_hint"))
                .size(11.5)
                .color(card_muted(theme)),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("Add a link to start a transfer, then follow its progress here.")
                .size(10.0)
                .color(card_muted(theme)),
        );
        ui.add_space(12.0);
        let button = egui::Button::new(
            RichText::new("+  Add your first download")
                .size(12.5)
                .strong()
                .color(design::on_accent()),
        )
        .min_size(Vec2::new(190.0, 34.0))
        .fill(accent());
        if ui.add(button).clicked() {
            *add_clicked = true;
        }
    });
}

/// The index of the queued row to start next: smallest priority rank first,
/// then scheduled-in-the-past/unscheduled, then original list order.
/// Queued rows scheduled in the future are skipped.
#[cfg(test)]
fn next_queued(rows: &[Row], now: i64) -> Option<usize> {
    next_queued_q(rows, now, &[])
}

/// Like [`next_queued`], but also skips queued rows in a disabled list and
/// lists that already run their per-list concurrent limit.
fn next_queued_q(rows: &[Row], now: i64, queues: &[Queue]) -> Option<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| r.d.status == Status::Queued)
        .filter(|(_, r)| queue_allows(r, rows, queues))
        // A download scheduled for later must wait until its time comes.
        .filter(|(_, r)| r.d.scheduled_at.map(|at| at <= now).unwrap_or(true))
        .min_by_key(|(index, r)| {
            (
                r.d.priority.rank(),
                // unscheduled (0) and scheduled-in-past both sort as ready
                r.d.scheduled_at.unwrap_or(0) <= now,
                *index,
            )
        })
        .map(|(index, _)| index)
}

/// A queued row may start only if its list is enabled and the list is under
/// its own concurrent limit. Empty `queues` means no per-list restriction.
fn queue_allows(row: &Row, rows: &[Row], queues: &[Queue]) -> bool {
    if queues.is_empty() {
        return true;
    }
    let name = row.d.queue.trim();
    let queue = queues
        .iter()
        .find(|q| q.name == name || (name.is_empty() && q.name.is_empty()));
    let Some(queue) = queue else {
        // Unknown list: treat as enabled, app-wide limit applies.
        return true;
    };
    if !queue.enabled {
        return false;
    }
    if queue.max_concurrent == 0 {
        return true;
    }
    let running = rows
        .iter()
        .filter(|r| r.d.status == Status::Downloading && r.d.queue == row.d.queue)
        .count();
    running < queue.max_concurrent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_can_carry_the_checksum_and_the_date_of_the_site() {
        // What the API/extension puts in the payload reaches the download, and
        // the checksum comes out in the shape the comparison uses (hex).
        let hex = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let (tx, _rx) = std::sync::mpsc::channel();
        let request = crate::ipc::IpcRequest {
            payload: serde_json::json!({
                "action": "download",
                "url": "https://example.com/hello.bin",
                "checksum": "sha-256=LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=",
                "remote_time": "yes",
            }),
            reply: tx,
        };
        assert_eq!(
            engine::normalize_checksum(request.str_field("checksum").unwrap()),
            hex
        );
        assert_eq!(request.bool_field("remote_time"), Some(true));
        // No field: the download keeps the defaults (no check, local date).
        let (tx, _rx) = std::sync::mpsc::channel();
        let empty = crate::ipc::IpcRequest {
            payload: serde_json::json!({ "action": "download" }),
            reply: tx,
        };
        assert!(empty.str_field("checksum").is_none());
        assert_eq!(empty.bool_field("remote_time"), None);
    }

    #[test]
    fn only_a_link_that_can_never_be_added_is_refused_for_good() {
        assert!(capture_refused_for_good(
            "Enter a full web address starting with http:// or https://"
        ));
        assert!(capture_refused_for_good(
            r"The save folder is not allowed: C:\Windows"
        ));
        // A folder that could not be created right now is transient.
        assert!(!capture_refused_for_good(
            "The save folder could not be created: access denied"
        ));
    }

    #[test]
    fn a_folder_from_a_command_is_checked() {
        // A plain folder is accepted, and comes back absolute.
        let safe = safe_download_folder(r"C:\Users\public\Downloads").unwrap();
        assert!(safe.ends_with("Downloads"));
        // Network shares and device paths are refused.
        assert!(safe_download_folder(r"\\server\share").is_none());
        assert!(safe_download_folder(r"\\?\C:\Windows").is_none());
        // Walking upwards is refused.
        assert!(safe_download_folder(r"C:\Downloads\..\..\Windows").is_none());
        // The folders of the system are refused even when spelled out.
        assert!(safe_download_folder(r"C:\Windows\System32").is_none());
        assert!(safe_download_folder(
            r"C:\Users\x\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup"
        )
        .is_none());
        assert!(safe_download_folder("   ").is_none());
    }

    fn queued_row(id: u64, priority: Priority, scheduled_at: Option<i64>) -> Row {
        Row {
            d: Download {
                id,
                status: Status::Queued,
                priority,
                scheduled_at,
                ..Default::default()
            },
            rt: None,
            handle: None,
            segments: Vec::new(),
            pause_requested: false,
        }
    }

    #[test]
    fn dashboard_recent_downloads_are_sorted_and_hide_archived() {
        let mut rows: Vec<Row> = (0..6)
            .map(|id| queued_row(id, Priority::Normal, None))
            .collect();
        for row in &mut rows {
            row.d.added_at = row.d.id as i64;
        }
        rows[5].d.archived = true;
        let ids: Vec<u64> = recent_downloads(&rows).iter().map(|d| d.id).collect();
        assert_eq!(ids, vec![4, 3, 2, 1]);
        assert_eq!(recent_action_label(Status::PendingApproval), "Review");
        assert_eq!(recent_action_label(Status::Complete), "Open file");
        assert_eq!(recent_action_label(Status::Downloading), "Pause");
    }

    #[test]
    fn a_click_chooses_one_row_ctrl_toggles_shift_takes_the_range() {
        // The three gestures of a file list, on six rows, without a window.
        let rows: Vec<Row> = (0..6u64)
            .map(|id| queued_row(id, Priority::Normal, None))
            .collect();
        let visible: Vec<usize> = (0..6).collect();

        // A plain click takes one row and moves the anchor.
        let (selection, anchor) =
            FlowGetApp::select_click(&visible, &rows, &[], None, 2, false, false);
        assert_eq!(selection, vec![2]);
        assert_eq!(anchor, Some(2));

        // Ctrl adds a row, then takes it out again.
        let (selection, anchor) =
            FlowGetApp::select_click(&visible, &rows, &[2], Some(2), 4, true, false);
        assert_eq!(selection, vec![2, 4]);
        assert_eq!(anchor, Some(4));
        let (selection, _) =
            FlowGetApp::select_click(&visible, &rows, &[2, 4], Some(4), 2, true, false);
        assert_eq!(selection, vec![4]);

        // Shift takes everything between the anchor and the click.
        let (selection, anchor) =
            FlowGetApp::select_click(&visible, &rows, &[1], Some(1), 4, false, true);
        assert_eq!(selection, vec![1, 2, 3, 4]);
        assert_eq!(anchor, Some(1), "the anchor does not move with Shift");
        // Shift with no anchor behaves like a plain click.
        let (selection, anchor) =
            FlowGetApp::select_click(&visible, &rows, &[], None, 3, false, true);
        assert_eq!(selection, vec![3]);
        assert_eq!(anchor, Some(3));
    }

    #[test]
    fn the_density_is_two_heights_and_compact_drops_the_second_line() {
        assert_eq!(Density::default(), Density::Comfortable);
        assert!(Density::Comfortable.row_height() > Density::Compact.row_height());
        assert!(Density::Compact.compact());
        assert!(!Density::Comfortable.compact());
    }

    #[test]
    fn the_motion_setting_decides_what_moves() {
        assert!(MotionPref::Full.loops());
        assert!(!MotionPref::Reduced.loops());
        assert!(!MotionPref::Off.loops());
        assert!(MotionPref::Reduced.transitions());
        assert!(!MotionPref::Off.transitions());
    }

    fn stream(url: &str) -> FoundStream {
        FoundStream {
            url: url.to_string(),
            kind: "video".to_string(),
            referrer: "https://site.com/watch".to_string(),
        }
    }

    #[test]
    fn the_name_of_a_found_stream_is_the_last_part_of_the_link() {
        assert_eq!(
            stream("https://site.com/video/master.m3u8").title(),
            "master.m3u8"
        );
        // The query of the link is not part of the name.
        assert_eq!(
            stream("https://site.com/video/master.m3u8?token=42").title(),
            "master.m3u8"
        );
    }

    #[test]
    fn the_kind_of_a_found_stream_is_read_from_the_link() {
        assert_eq!(
            stream("https://site.com/a/master.m3u8").stream_type(),
            engine::MediaStreamType::M3u8
        );
        assert_eq!(
            stream("https://site.com/a/movie.mp4").stream_type(),
            engine::MediaStreamType::Mp4
        );
        assert_eq!(
            stream("https://site.com/a/song.mp3").stream_type(),
            engine::MediaStreamType::Mp3
        );
        // A link without a known ending is still a stream.
        assert_eq!(
            stream("https://site.com/live/12345").stream_type(),
            engine::MediaStreamType::Other
        );
    }

    #[test]
    fn next_queued_orders_by_priority_then_index() {
        // Three queued downloads, Low/High/Normal: High, Normal, Low.
        let rows = vec![
            queued_row(0, Priority::Low, None),
            queued_row(1, Priority::High, None),
            queued_row(2, Priority::Normal, None),
        ];
        assert_eq!(next_queued(&rows, 0), Some(1));
        let mut rows2 = vec![
            queued_row(0, Priority::Low, None),
            queued_row(2, Priority::Normal, None),
        ];
        assert_eq!(next_queued(&rows2, 0), Some(1));
        rows2.remove(1);
        assert_eq!(next_queued(&rows2, 0), Some(0));
    }

    #[test]
    fn next_queued_skips_future_scheduled() {
        let now = 1000;
        let rows = vec![
            queued_row(0, Priority::High, Some(now + 100)),
            queued_row(1, Priority::Low, None),
        ];
        // The future-scheduled high-priority row is skipped.
        assert_eq!(next_queued(&rows, now), Some(1));
        // A scheduled-in-past row is eligible.
        let rows = vec![queued_row(0, Priority::High, Some(now - 5))];
        assert_eq!(next_queued(&rows, now), Some(0));
    }

    #[test]
    fn short_hash_truncates_on_char_boundaries() {
        // A non-ASCII checksum from disk/JSON must not panic.
        let hash = "a\u{20AC}\u{20AC}\u{20AC}\u{20AC}\u{20AC}\u{20AC}\u{20AC}\u{20AC}".to_string();
        let d = Download {
            checksum: Some(hash),
            ..Default::default()
        };
        let h = d.checksum.clone().unwrap_or_default();
        let short = short_hash(&h);
        assert_eq!(short.chars().count(), 9);
        assert!(short.starts_with('a'));
        assert_eq!(short_hash("abcdef"), "abcdef");
    }

    #[test]
    fn apply_name_template_empty_returns_input() {
        assert_eq!(
            apply_name_template("", "movie.mp4", &Category::Video, "https://x.test/a.mp4", 0),
            "movie.mp4"
        );
        assert_eq!(
            apply_name_template(
                "   ",
                "movie.mp4",
                &Category::Video,
                "https://x.test/a.mp4",
                0
            ),
            "movie.mp4"
        );
    }

    #[test]
    fn apply_name_template_restores_extension() {
        let out = apply_name_template(
            "{name} - {date}",
            "movie.mp4",
            &Category::Video,
            "https://x.test/a.mp4",
            0,
        );
        assert!(out.ends_with(".mp4"), "{out}");
        assert!(out.starts_with("movie - "), "{out}");
    }
}
