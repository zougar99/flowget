use crate::i18n::Locale;
use crate::settings::UpdateSettings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "FlowGet";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Status {
    #[default]
    Queued,
    /// A capture from a browser (or any automatic source) that has not been
    /// approved yet: no byte is fetched while a row is here. It exists so the
    /// app can say "this is waiting for you" instead of "paused", which is
    /// what an unapproved download used to look like.
    PendingApproval,
    Downloading,
    Paused,
    Complete,
    Error,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "Queued",
            Status::PendingApproval => "Waiting for approval",
            Status::Downloading => "Downloading",
            Status::Paused => "Paused",
            Status::Complete => "Complete",
            Status::Error => "Error",
        }
    }

    pub fn is_unfinished(self) -> bool {
        matches!(
            self,
            Status::Queued
                | Status::PendingApproval
                | Status::Downloading
                | Status::Paused
                | Status::Error
        )
    }

    /// Sort order used by the download table: active work first, finished last.
    /// A row that waits for the user comes before the queue: it is the only
    /// thing in the list that cannot make progress on its own.
    pub fn rank(self) -> u8 {
        match self {
            Status::PendingApproval => 0,
            Status::Downloading => 1,
            Status::Queued => 2,
            Status::Paused => 3,
            Status::Error => 4,
            Status::Complete => 5,
        }
    }

    /// True for the one state where the engine must not be started.
    pub fn waits_for_the_user(self) -> bool {
        self == Status::PendingApproval
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Category {
    Video,
    Music,
    Documents,
    Programs,
    Compressed,
    #[default]
    Other,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Video,
        Category::Music,
        Category::Documents,
        Category::Programs,
        Category::Compressed,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Video => "Video",
            Category::Music => "Music",
            Category::Documents => "Documents",
            Category::Programs => "Programs",
            Category::Compressed => "Compressed",
            Category::Other => "Other",
        }
    }

    pub fn folder_name(self) -> &'static str {
        match self {
            Category::Video => "Video",
            Category::Music => "Music",
            Category::Documents => "Documents",
            Category::Programs => "Programs",
            Category::Compressed => "Archives",
            Category::Other => "Other",
        }
    }

    /// The colour of the category, as plain bytes (`R, G, B`).
    ///
    /// The domain does not know about a window toolkit: `Color32` is a type of
    /// `egui`, and a model that names it can never be built into a crate that
    /// has no UI (a command-line tool, a server, the test suite of the engine).
    /// The UI turns these three bytes into its own colour (see
    /// `theme::category_color`), so the palette stays in one place and the
    /// domain stays free of `eframe`.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Category::Video => [0x5B, 0x6C, 0xD6],
            Category::Music => [0x0E, 0x9A, 0x8A],
            Category::Documents => [0xE0, 0x7A, 0x1B],
            Category::Programs => [0x7A, 0x57, 0xC2],
            Category::Compressed => [0x8A, 0x6D, 0x3B],
            Category::Other => [0x64, 0x74, 0x8B],
        }
    }

    pub fn from_filename(name: &str) -> Category {
        let ext = extension_of(name);
        // Extension groups are the ones Internet Download Manager ships in its own
        // string table (read out of the original download manager), so a file lands in the same category.
        match ext.as_str() {
            // FlowGet Video list: avi mpg mpe mpeg asf wmv mov qt rm mp4 flv m4v webm ogv ogg mkv ts tsv
            // (m3u8 / mpd are added: they are the stream playlists FlowGet downloads.)
            "avi" | "mpg" | "mpe" | "mpeg" | "asf" | "wmv" | "mov" | "qt" | "rm" | "mp4"
            | "flv" | "m4v" | "webm" | "ogv" | "ogg" | "mkv" | "ts" | "tsv" | "m3u8" | "mpd" => {
                Category::Video
            }
            // FlowGet Music list: mp3 wav wma mpa ram ra aac aif m4a tsa
            "mp3" | "wav" | "wma" | "mpa" | "ram" | "ra" | "aac" | "aif" | "aiff" | "m4a"
            | "tsa" => Category::Music,
            // FlowGet Documents list: doc pdf ppt pps docx pptx
            "doc" | "pdf" | "ppt" | "pps" | "docx" | "pptx" => Category::Documents,
            // FlowGet Programs list: exe msi (plus installer families)
            "exe" | "msi" | "msu" | "apk" => Category::Programs,
            // FlowGet Compressed list: zip rar r0* r1* arj gz sit sitx sea ace bz2 7z
            "zip" | "rar" | "r0" | "r1" | "arj" | "gz" | "gzip" | "sit" | "sitx" | "sea"
            | "ace" | "bz2" | "7z" => Category::Compressed,
            _ => Category::Other,
        }
    }
}

pub fn extension_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// A category the user defined themselves.
///
/// The built-in [`Category`] groups are the ones FlowGet ships. This one lets the
/// user say "every .psd and .ai file goes into Design", which FlowGet does with its
/// own editable category list.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomCategory {
    pub name: String,
    /// The extensions, separated by spaces or commas ("psd ai .sketch").
    pub extensions: String,
    /// The folder of the files. A plain name is created inside the download
    /// folder, a full path is used as it is.
    pub folder: String,
}

impl CustomCategory {
    /// The extensions as a clean lowercase list.
    pub fn extension_list(&self) -> Vec<String> {
        self.extensions
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// True when the file name belongs to this category.
    pub fn matches(&self, name: &str) -> bool {
        let ext = extension_of(name);
        !ext.is_empty() && self.extension_list().contains(&ext)
    }

    /// True when the category has enough settings to be used.
    pub fn is_usable(&self) -> bool {
        !self.name.trim().is_empty() && !self.extension_list().is_empty()
    }
}

/// The order of a download: the important ones go first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

impl Priority {
    pub fn label(self) -> &'static str {
        match self {
            Priority::High => "High",
            Priority::Normal => "Normal",
            Priority::Low => "Low",
        }
    }

    /// The order of the list: the high priority first.
    pub fn rank(self) -> u8 {
        match self {
            Priority::High => 0,
            Priority::Normal => 1,
            Priority::Low => 2,
        }
    }
}

/// What happens when the file is already in the folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DuplicateAction {
    /// The user is asked.
    #[default]
    Ask,
    /// The old file is replaced.
    Overwrite,
    /// A new name is made (`file (2).zip`).
    Rename,
    /// The download is not started.
    Skip,
}

impl DuplicateAction {
    pub fn label(self) -> &'static str {
        match self {
            DuplicateAction::Ask => "Ask every time",
            DuplicateAction::Overwrite => "Overwrite",
            DuplicateAction::Rename => "Make a new name",
            DuplicateAction::Skip => "Do not download",
        }
    }
}

/// How tall a row of the list is and how much it says.
///
/// Prism calls the same switch "row density" (`tokens.css`:
/// `--row-h-comfortable: 44px` / `--row-h-compact: 30px`). FlowGet's row is
/// taller than either because it carries a two-line name and a map of the
/// pieces, so the two steps are 58 and 40 px. `Compact` drops the second line,
/// the thumbnail and the map: three hundred downloads then fit on a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Density {
    pub const ALL: [Density; 2] = [Density::Comfortable, Density::Compact];

    pub fn label(self) -> &'static str {
        match self {
            Density::Comfortable => "Comfortable",
            Density::Compact => "Compact",
        }
    }

    /// The height of one row of the list, in pixels.
    ///
    /// 44 and 30 are the two numbers Prism uses (`--row-h-comfortable`,
    /// `--row-h-compact`); FlowGet's comfortable row used to be 58, which put
    /// four rows in the space of six. A two-line row still fits: the name, the
    /// bar and the numbers share 44 px, and the compact 30 px is one line.
    pub fn row_height(self) -> f32 {
        match self {
            Density::Comfortable => 44.0,
            Density::Compact => 30.0,
        }
    }

    pub fn compact(self) -> bool {
        matches!(self, Density::Compact)
    }
}

/// The motion of the window: full, reduced, or none.
///
/// This is accessibility first (motion sickness, epilepsy, a laptop in a
/// meeting) and taste second. It follows Prism's `prefers-reduced-motion` plus
/// its own `reduce-motion` class: the information (a progress bar, a speed
/// number) still updates, only the decoration stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MotionPref {
    /// Shimmer, pulse, the completion burst: everything moves.
    #[default]
    Full,
    /// The loops stop (shimmer, pulse, burst); entrances stay short.
    Reduced,
    /// Nothing animates; progress bars jump from value to value.
    Off,
}

impl MotionPref {
    pub const ALL: [MotionPref; 3] = [MotionPref::Full, MotionPref::Reduced, MotionPref::Off];

    pub fn label(self) -> &'static str {
        match self {
            MotionPref::Full => "Full",
            MotionPref::Reduced => "Reduced",
            MotionPref::Off => "Off",
        }
    }

    /// True when the repeating decorations (shimmer, pulse, burst) are drawn.
    pub fn loops(self) -> bool {
        matches!(self, MotionPref::Full)
    }

    /// False when the window should jump straight to the new value.
    pub fn transitions(self) -> bool {
        !matches!(self, MotionPref::Off)
    }
}

/// What happens by itself when every download has finished.
///
/// Prism asks this per queue (`PostActionBanner.tsx`); FlowGet keeps one
/// setting and one delay, which is the part that people actually use: the
/// machine goes to sleep after the night's downloads, with fifteen seconds to
/// change one's mind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PostAction {
    /// Nothing: the app stays open and quiet.
    #[default]
    Nothing,
    /// The window closes (the downloads did finish).
    CloseApp,
    /// The whole computer sleeps.
    Sleep,
    /// The whole computer shuts down.
    Shutdown,
    /// The session is locked.
    Lock,
}

impl PostAction {
    pub const ALL: [PostAction; 5] = [
        PostAction::Nothing,
        PostAction::CloseApp,
        PostAction::Sleep,
        PostAction::Shutdown,
        PostAction::Lock,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PostAction::Nothing => "Nothing",
            PostAction::CloseApp => "Close FlowGet",
            PostAction::Sleep => "Sleep the computer",
            PostAction::Shutdown => "Shut the computer down",
            PostAction::Lock => "Lock the session",
        }
    }

    /// The line the countdown shows.
    pub fn line(self, seconds: u32) -> String {
        let what = match self {
            PostAction::Nothing => return String::new(),
            PostAction::CloseApp => "FlowGet closes",
            PostAction::Sleep => "the computer sleeps",
            PostAction::Shutdown => "the computer shuts down",
            PostAction::Lock => "the session locks",
        };
        format!("Everything is finished: {what} in {seconds}s.")
    }
}

/// A list of downloads (a queue). FlowGet has several of them, one for each kind
/// of file, and the user switches between them.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    pub name: String,
    /// The colour of the point in the list, as a name ("blue", "green", ...).
    pub color: String,
    /// Per-list concurrent limit; 0 = app-wide default.
    #[serde(default)]
    pub max_concurrent: usize,
    /// A disabled list does not start anything (first list always stays on).
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            name: "Downloads".to_string(),
            color: "accent".to_string(),
            max_concurrent: 0,
            enabled: true,
        }
    }
}

impl Queue {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            color: "accent".to_string(),
            max_concurrent: 0,
            enabled: true,
        }
    }

    pub fn is_usable(&self) -> bool {
        !self.name.trim().is_empty()
    }
}

/// Which columns the download table shows.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnSettings {
    pub status: bool,
    pub size: bool,
    pub progress: bool,
    pub speed: bool,
    pub eta: bool,
    /// The order of the download is shown as a small mark.
    pub priority: bool,
}

impl Default for ColumnSettings {
    fn default() -> Self {
        Self {
            status: true,
            size: true,
            progress: true,
            speed: true,
            eta: true,
            priority: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub filename: String,
    pub folder: String,
    pub description: String,
    pub category: Category,
    pub status: Status,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub speed: f64,
    pub error: Option<String>,
    /// Id of the inbox entry this download came from. It keeps a capture that
    /// arrives while the app is closed from being added twice.
    #[serde(default)]
    pub source_id: Option<String>,
    /// The name of the user category the file was sorted into, if any.
    #[serde(default)]
    pub custom_category: Option<String>,
    /// The order of the download: the important ones go first.
    #[serde(default)]
    pub priority: Priority,
    /// The speed limit of this file alone, in KB/s. Zero means no limit.
    #[serde(default)]
    pub speed_limit_kbps: u32,
    /// The download stops by itself when it reaches this size.
    #[serde(default)]
    pub stop_at_bytes: Option<u64>,
    /// The download starts at this moment (seconds since 1970). It is the
    /// "download later" of FlowGet, for one file only.
    #[serde(default)]
    pub scheduled_at: Option<i64>,
    /// The cookies that are sent with the request. Some sites only give the
    /// file to a browser that is already connected.
    #[serde(default)]
    pub cookies: String,
    /// The name of the file is built from a template ("{name} - {date}.{ext}").
    #[serde(default)]
    pub name_template: String,
    /// The list (queue) the download belongs to.
    #[serde(default)]
    pub queue: String,
    /// When the download was added (seconds since 1970).
    #[serde(default)]
    pub added_at: i64,
    /// How many times the download failed and was tried again.
    #[serde(default)]
    pub retries: u32,
    /// When the next try happens (seconds since 1970).
    #[serde(default)]
    pub retry_at: Option<i64>,
    /// The file is finished and is only kept in the history.
    #[serde(default)]
    pub archived: bool,
    /// The fingerprint of the file (SHA-256), computed when it is finished.
    ///
    /// It is the same idea as aria2's `--checksum`, but with no flag to turn
    /// on: the hash is taken *while* the file is being finished, in the same
    /// pass that already reads every byte to join the pieces, so a finished
    /// file always carries a fingerprint and it costs no second read.
    #[serde(default)]
    pub checksum: Option<String>,
    /// The fingerprint the *server* gave (the `Digest` header, `sha-256=…`),
    /// or the one the user asked for. It is compared with `checksum` when the
    /// file finishes: a mismatch means the bytes arrived from a cache, a proxy
    /// or a mirror that served another file, and FlowGet says so instead of
    /// keeping a corrupt file.
    #[serde(default)]
    pub expected_checksum: Option<String>,
    /// Put the date of the server on the finished file (aria2's
    /// `--remote-time`). It comes from the `Last-Modified` of the response, so
    /// the file in the folder reads "the date of the site", not "the date I
    /// downloaded it" — what a backup tool needs to skip it next time.
    #[serde(default)]
    pub remote_time: bool,
    /// The folder the archive was opened in.
    #[serde(default)]
    pub extracted_to: Option<String>,
    /// The other addresses of the same file.
    ///
    /// When the main address fails, the next one is tried: a file that is
    /// on a server that is down can still come from another one. The list
    /// is also used to continue a download that was interrupted.
    #[serde(default)]
    pub mirrors: Vec<String>,
    /// The page the file was captured on. It is sent as the `Referer` header;
    /// it is not the note of the user (`description` is).
    #[serde(default)]
    pub referrer: String,
    /// The user agent of the browser that captured the link. Empty means "use
    /// the one of the settings".
    #[serde(default)]
    pub user_agent: String,
    /// The login of the site ("user:password"), sent as a Basic header.
    #[serde(default)]
    pub auth: String,
    /// The proxy of this download ("host:port"). Empty means "the one of the
    /// settings".
    #[serde(default)]
    pub proxy: String,
    /// The other track of the DASH pair this download is half of, and the name
    /// of the file the two make. The pair survives a restart, so the merge is
    /// not lost when the app is closed between the two downloads.
    #[serde(default)]
    pub dash_pair: Option<DashHalf>,
}

/// One half of a DASH pair: which track this is, the URL of the other one, and
/// the name of the joined file (`video.mp4`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DashHalf {
    /// "video" or "audio".
    pub track: String,
    /// The URL of the other track.
    pub other_url: String,
    /// The name of the joined file, in the folder of this download.
    pub output: String,
}

impl Download {
    pub fn path(&self) -> PathBuf {
        Path::new(&self.folder).join(&self.filename)
    }

    /// The referrer that is sent with the request.
    ///
    /// Downloads captured before the field existed kept it in `description`;
    /// they keep working because that value is still used when it is a real
    /// address. Writing a note can never destroy the referer any more.
    pub fn referrer(&self) -> &str {
        if !self.referrer.trim().is_empty() {
            return self.referrer.trim();
        }
        if self.description.trim().starts_with("http") {
            return self.description.trim();
        }
        ""
    }

    pub fn fraction(&self) -> f32 {
        if self.status == Status::Complete {
            return 1.0;
        }
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.downloaded_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }

    pub fn eta_seconds(&self) -> Option<u64> {
        if self.status == Status::Complete {
            return Some(0);
        }
        if self.speed < 1.0 || self.total_bytes == 0 || self.downloaded_bytes >= self.total_bytes {
            return None;
        }
        Some(((self.total_bytes - self.downloaded_bytes) as f64 / self.speed).ceil() as u64)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Scheduler {
    pub enabled: bool,
    pub start_hour: u32,
    pub start_minute: u32,
    pub stop_hour: u32,
    pub stop_minute: u32,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self {
            enabled: false,
            start_hour: 9,
            start_minute: 0,
            stop_hour: 18,
            stop_minute: 0,
        }
    }
}

impl Scheduler {
    pub fn start_minutes(&self) -> u32 {
        self.start_hour * 60 + self.start_minute
    }

    pub fn stop_minutes(&self) -> u32 {
        self.stop_hour * 60 + self.stop_minute
    }

    pub fn allows_now(&self, minutes_now: u32) -> bool {
        if !self.enabled {
            return true;
        }
        let start = self.start_minutes();
        let stop = self.stop_minutes();
        if start == stop {
            true
        } else if start < stop {
            minutes_now >= start && minutes_now < stop
        } else {
            minutes_now >= start || minutes_now < stop
        }
    }
}

/// The limit of the speed follows the clock.
///
/// The way FlowGet does it: the line is busy in the day, so the downloads are
/// slow; at night the line is free, so they go fast.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeedSchedule {
    /// The schedule is on.
    pub enabled: bool,
    /// The window of the busy hours starts at this hour and minute.
    pub start_hour: u32,
    pub start_minute: u32,
    /// The window of the busy hours ends at this hour and minute.
    pub stop_hour: u32,
    pub stop_minute: u32,
    /// The limit inside the window, in KB/s. Zero means no limit.
    pub limit_kbps: u32,
    /// The limit outside the window, in KB/s. Zero means no limit.
    pub free_kbps: u32,
}

impl Default for SpeedSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            start_hour: 8,
            start_minute: 0,
            stop_hour: 23,
            stop_minute: 0,
            limit_kbps: 512,
            free_kbps: 0,
        }
    }
}

impl SpeedSchedule {
    fn minutes(hour: u32, minute: u32) -> u32 {
        hour.min(23) * 60 + minute.min(59)
    }

    pub fn start_minutes(&self) -> u32 {
        Self::minutes(self.start_hour, self.start_minute)
    }

    pub fn stop_minutes(&self) -> u32 {
        Self::minutes(self.stop_hour, self.stop_minute)
    }

    /// True when the clock is inside the window of the busy hours.
    pub fn is_busy_at(&self, minutes_now: u32) -> bool {
        let start = self.start_minutes();
        let stop = self.stop_minutes();
        if start == stop {
            false
        } else if start < stop {
            minutes_now >= start && minutes_now < stop
        } else {
            minutes_now >= start || minutes_now < stop
        }
    }

    /// The limit of a download at this moment, in KB/s.
    ///
    /// Zero means "no limit".
    pub fn limit_at(&self, minutes_now: u32) -> u32 {
        if self.is_busy_at(minutes_now) {
            self.limit_kbps
        } else {
            self.free_kbps
        }
    }

    /// A short text of the window, for the settings.
    pub fn window_text(&self) -> String {
        format!(
            "{}:{:02} - {}:{:02}",
            self.start_hour, self.start_minute, self.stop_hour, self.stop_minute
        )
    }
}

/// The "a file is finished" chime, from the eleven Prism ships. `Classic` is
/// `complete.wav` (the one FlowGet's old `MessageBeep` had a cousin of); every
/// other choice is `complete-<id>.wav`.
///
/// The values are written to `state.json` by name (serde), so a choice added
/// later does not move the meaning of an old file; the `#[default]` is the
/// classic chime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SoundChoice {
    #[default]
    Classic,
    Prism,
    Pop,
    Kalimba,
    Snap,
    Cascade,
    Glide,
    Harp,
    Droplet,
    MusicBox,
    Sparkle,
}

impl SoundChoice {
    /// The eleven choices in the order of the picker (the order of Prism's
    /// Settings › Sounds).
    pub const ALL: [SoundChoice; 11] = [
        SoundChoice::Classic,
        SoundChoice::Prism,
        SoundChoice::Pop,
        SoundChoice::Kalimba,
        SoundChoice::Snap,
        SoundChoice::Cascade,
        SoundChoice::Glide,
        SoundChoice::Harp,
        SoundChoice::Droplet,
        SoundChoice::MusicBox,
        SoundChoice::Sparkle,
    ];

    /// The file of this choice, without its extension.
    ///
    /// It was an `impl SoundChoice` in `src/sound.rs` before the split: an
    /// inherent impl is only legal in the crate that defines the type, and
    /// `sound.rs` now belongs to the binary. The name of the file is data
    /// about the choice, so it belongs beside the choice; `sound.rs` keeps
    /// the bytes and the player.
    pub fn slug(self) -> &'static str {
        match self {
            SoundChoice::Classic => "complete",
            SoundChoice::Prism => "complete-prism",
            SoundChoice::Pop => "complete-pop",
            SoundChoice::Kalimba => "complete-kalimba",
            SoundChoice::Snap => "complete-snap",
            SoundChoice::Cascade => "complete-cascade",
            SoundChoice::Glide => "complete-glide",
            SoundChoice::Harp => "complete-harp",
            SoundChoice::Droplet => "complete-droplet",
            SoundChoice::MusicBox => "complete-music-box",
            SoundChoice::Sparkle => "complete-sparkle",
        }
    }

    /// The name shown in the picker.
    pub fn label(self) -> &'static str {
        match self {
            SoundChoice::Classic => "Classic",
            SoundChoice::Prism => "Prism",
            SoundChoice::Pop => "Pop",
            SoundChoice::Kalimba => "Kalimba",
            SoundChoice::Snap => "Snap",
            SoundChoice::Cascade => "Cascade",
            SoundChoice::Glide => "Glide",
            SoundChoice::Harp => "Harp",
            SoundChoice::Droplet => "Droplet",
            SoundChoice::MusicBox => "Music box",
            SoundChoice::Sparkle => "Sparkle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

/// The settings of the browser bridge.
///
/// They live in the app — the extension reads them from here — so there is one
/// place where they are changed and one place where they are stored.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct BrowserSettings {
    /// Intercept the downloads of the browser.
    pub auto_capture: bool,
    /// Show a notification in the browser when a link is captured.
    pub notifications: bool,
    /// Also capture the stream playlists (m3u8, mpd).
    pub media: bool,
    /// The file extensions that are captured, separated by spaces.
    pub file_types: String,
    /// The sites that are never captured, one pattern per line.
    pub excluded_sites: String,
    /// The three entries of the right-click menu of the extension.
    pub menu_download: bool,
    pub menu_sniff: bool,
    pub menu_open: bool,
    /// The floating "Download this video" button over the videos of a page.
    pub video_button: bool,
    /// Show the "Download file info" window for every link of the browser, so
    /// the name and the folder can be chosen before the file is fetched.
    pub ask_before_download: bool,
    /// Take over a link with Alt+click when the app is running.
    pub alt_click: bool,
    /// Show the FlowGet panel of page links on pages.
    pub panel: bool,
    /// Notify in the browser when a download finishes.
    pub notify_complete: bool,
    /// How many links the page panel shows at most.
    pub panel_max_links: u32,
    /// Smallest image (in KB) collected by "Download all images".
    pub min_image_kb: u32,
    /// The image extensions collected by "Download all images".
    pub image_exts: String,
    /// Try the local WebSocket before native messaging.
    pub prefer_websocket: bool,
    /// Milliseconds to wait for the app's WebSocket before native fallback.
    pub capture_delay_ms: u32,
    /// Send the referrer of the page with a captured link.
    pub send_referrer: bool,
    /// Capture links that point at localhost or a private address.
    pub capture_local: bool,
}

/// The default image extensions collected by "Download all images".
pub const DEFAULT_IMAGE_EXTS: &str = "jpg jpeg png gif webp bmp svg avif tif tiff ico";

/// The file types FlowGet takes over (read out of its own string table).
/// The fragments of a stream (`ts`, `mts`, `m2ts`) are left out: they are
/// pieces of a video, not files the user wants on their own.
pub const DEFAULT_FILE_TYPES: &str = "3gp avi flv mkv mov mp4 m4v mpeg mpg mpe wmv webm ogv vob asf rm rmvb mp3 m4a aac ogg oga wav flac wma ape opus zip rar 7z tar gz gzip bz2 xz iso cab arj lzh ace sit sitx sea z zst exe msi msu apk app dmg pkg pdf doc docx ppt pptx xls xlsx odt ods img vhd vmdk bin dat torrent magnet";

/// The sites FlowGet never captures.
pub const DEFAULT_EXCLUDED_SITES: &str = "*.update.microsoft.com\n*.download.windowsupdate.com\n*.windowsupdate.com\n*.microsoft.com\n*.voice2page.com";

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            auto_capture: true,
            notifications: true,
            media: true,
            file_types: DEFAULT_FILE_TYPES.to_string(),
            excluded_sites: DEFAULT_EXCLUDED_SITES.to_string(),
            menu_download: true,
            menu_sniff: true,
            menu_open: true,
            video_button: true,
            // The way of FlowGet: the window with the details of the file opens
            // before the file is fetched.
            ask_before_download: true,
            alt_click: true,
            panel: true,
            notify_complete: true,
            panel_max_links: 50,
            min_image_kb: 100,
            image_exts: DEFAULT_IMAGE_EXTS.to_string(),
            prefer_websocket: true,
            capture_delay_ms: 700,
            send_referrer: true,
            capture_local: false,
        }
    }
}

impl BrowserSettings {
    /// The file types as a list.
    pub fn file_type_list(&self) -> Vec<String> {
        self.file_types
            .split_whitespace()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// The excluded sites as a list.
    pub fn excluded_site_list(&self) -> Vec<String> {
        self.excluded_sites
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub default_folder: String,
    pub max_concurrent: usize,
    pub connections: usize,
    /// The limit of every download alone, in KB/s.
    pub speed_limit_kbps: u32,
    /// The limit of all the downloads together, in KB/s. Zero means no
    /// limit.
    pub speed_limit_total_kbps: u32,
    /// The limit of the speed follows the clock (slow in the day, fast at
    /// night).
    pub speed_schedule: SpeedSchedule,
    /// The archives are opened when the download is finished.
    pub auto_extract: bool,
    /// The archive is removed once it is opened.
    pub delete_archive_after_extract: bool,
    /// The fingerprint (SHA-256) of the file is computed when it is
    /// finished.
    pub verify_checksum: bool,
    /// Every new download puts the date of the server on its finished file
    /// (the `--remote-time` of aria2). A download can turn it off for itself
    /// in the "Download file info" window.
    pub remote_time: bool,
    /// A small picture of the image files is shown in the list.
    pub show_thumbnails: bool,
    pub auto_start: bool,
    pub show_details: bool,
    pub show_dashboard: bool,
    pub auto_organize: bool,
    pub dont_show_complete: bool,
    /// A download starts while its "Download file info" window is open (the
    /// way IDM does it): the window shows the details, the bytes are already
    /// coming.
    pub start_while_asking: bool,
    /// Start a **captured** download (browser, watched folder) without asking.
    ///
    /// Off by default: a capture lands in `PendingApproval` and waits. It is
    /// the one switch that turns the old behaviour back on, and it is a
    /// separate decision from `auto_start`, which is about the queue.
    #[serde(default)]
    pub auto_start_captures: bool,
    /// The transfer window (the progress of one download) opens when it starts.
    pub show_transfer_window: bool,
    pub scheduler: Scheduler,
    pub theme: Theme,
    /// How tall a row of the list is, and how much it says.
    pub density: Density,
    /// The moving decorations: full, reduced, or off.
    pub motion: MotionPref,
    /// Which of the six accents is the colour of what is *happening*.
    pub accent: u8,
    /// The small always-on-top window with the running downloads.
    pub mini_window: bool,
    /// The four-step welcome shown the first time the app is opened.
    pub onboarding_done: bool,
    /// What the app does by itself when every download has finished.
    pub post_action: PostAction,
    /// How long the countdown of the post-action lasts, in seconds.
    pub post_action_delay: u32,
    /// The language of the window (French, Darija, Arabic, English).
    pub locale: Locale,
    pub clipboard_monitor: bool,
    pub close_to_tray: bool,
    /// The settings of the browser extension.
    pub browser: BrowserSettings,
    /// The categories the user defined themselves.
    pub custom_categories: Vec<CustomCategory>,
    /// Which columns the download table shows.
    pub columns: ColumnSettings,
    /// The folder that was remembered for a category. The key is the name of
    /// the category, the value the folder of the last download of it.
    pub category_folders: std::collections::BTreeMap<String, String>,
    /// The lists of downloads. The first one is the list that is shown.
    pub queues: Vec<Queue>,
    /// The folders that are watched: every new file in them is added.
    pub watch_folders: Vec<String>,
    /// What happens when the file is already in the folder.
    pub duplicate_action: DuplicateAction,
    /// A sound when a download is finished.
    pub sound_on_complete: bool,
    /// Which chime plays when it is finished.
    pub complete_sound: SoundChoice,
    /// A sound when a download fails for good (after its retries).
    pub sound_on_failed: bool,
    /// A notification of Windows when a download is finished.
    pub notify_on_complete: bool,
    /// The toast of Windows (the little window of the notification) when a
    /// download is finished.
    pub windows_toast: bool,
    /// The failed downloads are tried again.
    pub auto_retry: bool,
    /// How many times a failed download is tried again.
    pub auto_retry_times: u32,
    /// The name of a new file is built from this template.
    pub name_template: String,
    /// The name of the browser that is sent with the requests.
    pub user_agent: String,
    /// The proxy that is used for the downloads ("host:port").
    pub proxy: String,
    /// The path of ffmpeg, used to join DASH video + audio tracks. Empty means
    /// "ffmpeg" from PATH.
    pub ffmpeg_path: String,
    /// The path of yt-dlp, used by "Download with yt-dlp". Empty means the
    /// search of `crate::tools` (next to the app, the app's tool folder, PATH).
    pub ytdlp_path: String,
    /// Join the separate video and audio tracks of a stream automatically.
    pub merge_dash: bool,
    /// The program that opens magnet/.torrent links. Empty means the default
    /// handler of Windows.
    pub torrent_handler: String,
    /// The keyboard shortcuts of the window are on.
    pub shortcuts: bool,
    /// The window is always on top of the others.
    pub always_on_top: bool,
    /// The finished downloads are kept in the history.
    pub keep_history: bool,
    /// How many days the history is kept.
    pub history_days: u32,
    /// The settings of the "check for updates" feature.
    pub updates: UpdateSettings,
    /// The last version whose "what's new" sheet was shown. Empty on a first
    /// run, and the sheet does not appear then (the welcome does that job).
    pub whats_new_seen: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            default_folder: default_download_folder(),
            max_concurrent: 3,
            connections: 8,
            speed_limit_kbps: 0,
            speed_limit_total_kbps: 0,
            speed_schedule: SpeedSchedule::default(),
            auto_extract: false,
            delete_archive_after_extract: false,
            verify_checksum: true,
            remote_time: false,
            show_thumbnails: true,
            auto_start: true,
            show_details: true,
            show_dashboard: true,
            auto_organize: false,
            dont_show_complete: false,
            start_while_asking: true,
            auto_start_captures: false,
            show_transfer_window: true,
            scheduler: Scheduler::default(),
            theme: Theme::Light,
            density: Density::Comfortable,
            motion: MotionPref::Full,
            accent: 0,
            mini_window: false,
            onboarding_done: false,
            post_action: PostAction::Nothing,
            post_action_delay: 60,
            locale: Locale::En,
            clipboard_monitor: true,
            close_to_tray: true,
            browser: BrowserSettings::default(),
            custom_categories: Vec::new(),
            columns: ColumnSettings::default(),
            category_folders: std::collections::BTreeMap::new(),
            queues: vec![Queue::new("Downloads")],
            watch_folders: Vec::new(),
            duplicate_action: DuplicateAction::Ask,
            sound_on_complete: true,
            complete_sound: SoundChoice::default(),
            sound_on_failed: true,
            notify_on_complete: true,
            windows_toast: true,
            auto_retry: true,
            auto_retry_times: 3,
            name_template: "{name}.{ext}".to_string(),
            user_agent: String::new(),
            proxy: String::new(),
            ffmpeg_path: String::new(),
            ytdlp_path: String::new(),
            merge_dash: true,
            torrent_handler: String::new(),
            shortcuts: true,
            always_on_top: false,
            keep_history: true,
            history_days: 30,
            updates: UpdateSettings::default(),
            whats_new_seen: String::new(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub downloads: Vec<Download>,
    pub prefs: Prefs,
    pub next_id: u64,
    pub stats: DayStats,
}

/// What was downloaded on one day, and over the life of the list.
///
/// The dashboard shows "today" and "all time"; the numbers are written with
/// the list, so they survive a restart.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DayStats {
    /// The day the daily numbers belong to ("2026-12-04", local time).
    pub day: String,
    /// The bytes finished that day.
    pub bytes: u64,
    /// How many files finished that day.
    pub files: u64,
    /// The bytes finished over the whole life of the list.
    pub total_bytes: u64,
    /// How many files finished over the whole life of the list.
    pub total_files: u64,
}

impl DayStats {
    /// The date of today, the way it is stored.
    pub fn today() -> String {
        chrono::Local::now().format("%Y-%m-%d").to_string()
    }

    /// Starts the day again when the clock has moved to another one.
    pub fn roll_over(&mut self) {
        let today = Self::today();
        if self.day != today {
            self.day = today;
            self.bytes = 0;
            self.files = 0;
        }
    }

    /// Records one finished file.
    pub fn record(&mut self, bytes: u64) {
        self.roll_over();
        self.bytes = self.bytes.saturating_add(bytes);
        self.files = self.files.saturating_add(1);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.total_files = self.total_files.saturating_add(1);
    }
}

pub fn default_download_folder() -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let downloads = Path::new(&profile).join("Downloads");
        if downloads.is_dir() {
            return downloads.to_string_lossy().to_string();
        }
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| ".".to_string())
}

/// Splits a name into the name itself and its extension.
pub fn split_extension(name: &str) -> (String, String) {
    match name.rfind('.') {
        // A dot at the start is not an extension (".gitignore").
        Some(index) if index > 0 => (name[..index].to_string(), name[index + 1..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

/// The quality of a file, read out of its name ("1080p", "720p", "HD").
pub fn quality_of(name: &str) -> String {
    let lowered = name.to_ascii_lowercase();
    for tag in [
        "2160p", "1440p", "1080p", "720p", "480p", "360p", "4k", "hd",
    ] {
        if lowered.contains(tag) {
            return tag.to_string();
        }
    }
    String::new()
}

/// The name of the host of an address ("www.site.com").
pub fn host_of(url: &str) -> String {
    let text = url.trim();
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let rest = rest.split('/').next().unwrap_or("");
    let rest = rest.split('?').next().unwrap_or("");
    let rest = rest.split('#').next().unwrap_or("");
    // The part before the "@" is the password of the address.
    rest.split('@').next_back().unwrap_or(rest).to_string()
}

/// Builds the name of a file from a template.
///
/// The words of the template are replaced: `{name}`, `{ext}`, `{date}`,
/// `{time}`, `{category}`, `{size}`, `{host}` and `{quality}`. A template
/// that is empty leaves the name alone.
pub fn apply_name_template(
    template: &str,
    filename: &str,
    category: &Category,
    url: &str,
    total_bytes: u64,
) -> String {
    let template = template.trim();
    if template.is_empty() {
        return filename.to_string();
    }
    let (stem, ext) = split_extension(filename);
    let extension = ext.clone();
    let now = chrono::Local::now();
    let date = now.format("%Y-%m-%d").to_string();
    let time = now.format("%H-%M-%S").to_string();
    let mut out = template.to_string();
    let replacements: [(&str, String); 8] = [
        ("{name}", stem),
        ("{ext}", ext),
        ("{date}", date),
        ("{time}", time),
        ("{category}", category.label().to_string()),
        ("{size}", format_bytes(total_bytes)),
        ("{host}", host_of(url)),
        ("{quality}", quality_of(filename)),
    ];
    for (word, value) in replacements {
        out = out.replace(word, &value);
    }
    // A template without an extension gets the one of the file back.
    if !out.contains('.') && !extension.is_empty() {
        out.push('.');
        out.push_str(&extension);
    }
    out
}

/// One of the folders of the user: "Desktop", "Documents", "Pictures", ...
///
/// The name is the English one, so the same list works on every system.
pub fn known_folder(name: &str) -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let folder = Path::new(&profile).join(name);
        if folder.is_dir() {
            return folder.to_string_lossy().to_string();
        }
    }
    default_download_folder()
}

/// The portable mode: the data stays beside the program.
///
/// It is the mode of a key or of a small server: the app can be copied
/// somewhere else and it takes its settings and its list with it. Nothing
/// is written in the profile of the user.
static PORTABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns the portable mode on or off.
///
/// It is called before anything is written, so the state and the settings go
/// to the right place from the very first moment.
pub fn set_portable(on: bool) {
    PORTABLE.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// True when the app runs in the portable mode.
pub fn is_portable() -> bool {
    PORTABLE.load(std::sync::atomic::Ordering::SeqCst)
}

/// The folder of the program, when the app is portable.
fn portable_folder() -> Option<PathBuf> {
    if !is_portable() {
        return None;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|folder| folder.to_path_buf()))
}

/// The folder where the app keeps its data.
///
/// The browser starts the native messaging host **without the environment of
/// the user**, so `APPDATA` cannot be trusted there. The folder is asked from
/// Windows itself (the known folder of the roaming application data).
pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        extern "system" {
            fn SHGetKnownFolderPath(
                folder: *const u8,
                flags: u32,
                token: *mut c_void,
                out: *mut *mut u16,
            ) -> i32;
            fn CoTaskMemFree(ptr: *mut c_void);
        }
        // FOLDERID_RoamingAppData = {62AB5D82-FDC1-4DC3-A9DD-070D1D49DBC3}
        const FOLDERID: [u8; 16] = [
            0x82, 0x5D, 0xAB, 0x62, 0xC1, 0xFD, 0xC3, 0x4D, 0xA9, 0xDD, 0x07, 0x0D, 0x1D, 0x49,
            0xDB, 0xC3,
        ];
        unsafe {
            let mut out: *mut u16 = std::ptr::null_mut();
            if SHGetKnownFolderPath(FOLDERID.as_ptr(), 0, std::ptr::null_mut(), &mut out) == 0
                && !out.is_null()
            {
                let mut length = 0usize;
                while *out.add(length) != 0 {
                    length += 1;
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(out, length));
                CoTaskMemFree(out as *mut c_void);
                if !text.is_empty() {
                    return PathBuf::from(text);
                }
            }
        }
    }
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
}

/// The folder of the program: the app and the native messaging host live in
/// the same one, so they always find each other — even when the browser
/// starts the host without the environment of the user.
pub fn app_folder() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(folder) = exe.parent() {
            if folder.join("flowget.exe").is_file() || folder.join("flowget-host.exe").is_file() {
                return folder.to_path_buf();
            }
        }
    }
    app_data_dir().join(APP_NAME)
}

/// The token that the local HTTP API asks for.
///
/// The API answers on 127.0.0.1, and a web page can POST there without a
/// preflight: the token is what tells a program of the user from a page that
/// just found the port. It lives next to the program, like the settings of the
/// bridge, and is created on first use.
pub fn bridge_token_path() -> PathBuf {
    app_folder().join("bridge.token")
}

/// The token of this installation (created when it does not exist yet).
pub fn bridge_token() -> String {
    let path = bridge_token_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        let token = text.trim().to_string();
        if token.len() >= 16 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            return token;
        }
    }
    let token = new_bridge_token();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // A unique temp name, then a rename: two processes can never half-write it.
    let tmp = path.with_extension(format!("token.tmp{}", std::process::id()));
    if std::fs::write(&tmp, &token).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    token
}

/// 40 hex characters from the clock, the process and the OS entropy pool.
fn new_bridge_token() -> String {
    use sha2::{Digest, Sha256};
    use std::hash::{BuildHasher, Hasher};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(now.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    for _ in 0..2 {
        let mut state = std::collections::hash_map::RandomState::new().build_hasher();
        state.write_u64(now);
        hasher.update(state.finish().to_le_bytes());
    }
    let digest = hasher.finalize();
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()[..40]
        .to_string()
}

pub fn state_path() -> PathBuf {
    // In the portable mode the state stays beside the program.
    if let Some(folder) = portable_folder() {
        return folder.join("state.json");
    }
    app_data_dir().join(APP_NAME).join("state.json")
}

/// Log of the commands the browser sent through the native messaging host.
pub fn browser_log_path() -> PathBuf {
    app_folder().join("browser.log")
}

/// The settings of the browser bridge, next to the program, so the native
/// messaging host can read them without knowing the user.
pub fn browser_settings_path() -> PathBuf {
    app_folder().join("browser-settings.json")
}

/// Writes the settings of the browser bridge next to the program.
pub fn save_browser_settings(settings: &BrowserSettings) {
    if let Ok(text) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(browser_settings_path(), text);
    }
}

/// Reads the settings of the browser bridge from beside the program.
pub fn load_browser_settings() -> Option<BrowserSettings> {
    let text = std::fs::read_to_string(browser_settings_path()).ok()?;
    serde_json::from_str::<BrowserSettings>(&text).ok()
}

/// Reads the persisted state exactly as it is on disk, without changing any
/// status. Used to merge downloads that another process (the browser native
/// messaging host) added while this app was running.
pub fn load_state_raw() -> Option<PersistedState> {
    let path = state_path();
    let text = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str::<PersistedState>(&text).ok()
}

pub fn load_state() -> PersistedState {
    let path = state_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(mut state) = serde_json::from_str::<PersistedState>(&text) {
            // Nothing resumes silently at launch: put interrupted items on hold.
            for d in &mut state.downloads {
                if d.status == Status::Downloading || d.status == Status::Queued {
                    d.status = Status::Paused;
                }
                d.speed = 0.0;
                // Older lists kept the referrer in `description`: move it to the
                // field that is sent as a header, so a note can never destroy it.
                if d.referrer.trim().is_empty() && d.description.trim().starts_with("http") {
                    d.referrer = d.description.trim().to_string();
                    d.description.clear();
                }
            }
            state.next_id = state
                .downloads
                .iter()
                .map(|d| d.id.saturating_add(1))
                .max()
                .unwrap_or(1)
                .max(state.next_id);
            if state.prefs.default_folder.is_empty() {
                state.prefs.default_folder = default_download_folder();
            }
            // A list written yesterday keeps its all-time numbers but starts
            // the daily ones at zero.
            state.stats.roll_over();
            return state;
        }
    }
    PersistedState {
        downloads: Vec::new(),
        prefs: Prefs::default(),
        next_id: 1,
        stats: DayStats::default(),
    }
}

/// Serializes and writes the state atomically; returns a readable message on failure.
pub fn save_state(state: &PersistedState) -> Result<(), String> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create the data folder {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| format!("could not serialize the state: {e}"))?;
    // A unique temp name, so two writers can never corrupt each other.
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, &text) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not write {}: {e}", tmp.display()));
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not replace {}: {e}", path.display()));
    }
    Ok(())
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_speed(bytes_per_second: f64) -> String {
    if bytes_per_second < 1.0 {
        "-".to_string()
    } else {
        format!("{}/s", format_bytes(bytes_per_second as u64))
    }
}

pub fn format_eta(seconds: u64) -> String {
    if seconds == 0 {
        return "-".to_string();
    }
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds % 3600) / 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

pub fn filename_from_url(url: &str) -> String {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let without_query = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);
    let after_scheme = without_query
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(without_query);
    let path = after_scheme
        .split_once('/')
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let trimmed = path.trim_end_matches('/');
    let raw = trimmed.rsplit('/').next().unwrap_or("");
    let decoded = percent_decode(raw);
    let cleaned: String = decoded
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 32 => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches(['.', ' ']).to_string();
    if cleaned.is_empty() {
        "download.bin".to_string()
    } else {
        avoid_reserved_name(cleaned)
    }
}

/// Windows reserves `CON`, `PRN`, `AUX`, `NUL`, `COM1..9` and `LPT1..9` for the
/// devices: a file with that name cannot be created, so it gets an underscore.
fn avoid_reserved_name(name: String) -> String {
    let stem = name.split('.').next().unwrap_or(&name).to_ascii_uppercase();
    let reserved = match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        other => {
            let mut chars = other.chars();
            let prefix: String = chars.by_ref().take(3).collect();
            let rest: String = chars.collect();
            (prefix == "COM" || prefix == "LPT")
                && rest.len() == 1
                && matches!(
                    rest.as_str(),
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                )
        }
    };
    if reserved {
        format!("_{name}")
    } else {
        name
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Makes a name that is safe to put in a folder: no path separators, no
/// reserved characters, no `..`.
pub fn sanitize_filename(name: &str) -> String {
    let mapped: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 32 => '_',
            c => c,
        })
        .collect();
    // A run of dots can never be a path, so keep only the first one.
    let mut cleaned = String::with_capacity(mapped.len());
    let mut previous_was_dot = false;
    for c in mapped.chars() {
        if c == '.' {
            if previous_was_dot {
                continue;
            }
            previous_was_dot = true;
        } else {
            previous_was_dot = false;
        }
        cleaned.push(c);
    }
    let cleaned = cleaned.trim().trim_matches(['.', ' ']).to_string();
    if cleaned.is_empty() || cleaned == "_" {
        String::new()
    } else {
        avoid_reserved_name(cleaned)
    }
}

/// Returns a filename that does not collide with a file on disk or a name already in use.
pub fn unique_filename(folder: &str, wanted: &str, taken: &[String]) -> String {
    let path = Path::new(folder);
    let (stem, ext) = match wanted.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (wanted.to_string(), String::new()),
    };
    let mut candidate = wanted.to_string();
    let mut index = 1;
    loop {
        let exists = path.join(&candidate).exists();
        let used = taken.iter().any(|t| t.eq_ignore_ascii_case(&candidate));
        if !exists && !used {
            return candidate;
        }
        candidate = format!("{} ({}){}", stem, index, ext);
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_settings_have_all_the_capture_options() {
        let settings = BrowserSettings::default();
        assert!(settings.alt_click);
        assert!(settings.panel);
        assert!(settings.notify_complete);
        assert!(settings.prefer_websocket);
        assert!(settings.send_referrer);
        assert!(!settings.capture_local);
        assert_eq!(settings.panel_max_links, 50);
        assert_eq!(settings.min_image_kb, 100);
        assert_eq!(settings.capture_delay_ms, 700);
        assert!(settings.image_exts.contains("png"));

        // The JSON shape the extension reads must carry the new fields.
        let value = serde_json::to_value(&settings).unwrap();
        assert!(value.get("altClick").is_some());
        assert!(value.get("panelMaxLinks").is_some());
        assert!(value.get("imageExts").is_some());
        assert!(value.get("notifyComplete").is_some());
    }

    #[test]
    fn the_data_folder_is_the_real_one() {
        // On Windows the folder comes from the shell, not from the
        // environment: the browser starts the host with a small environment.
        // On the Linux CI it is the `APPDATA` fallback (`temp_dir` when that
        // is unset): the test asks for a real folder, not for a Windows one.
        let folder = app_data_dir();
        println!("the data folder is: {}", folder.display());
        assert!(folder.exists(), "the data folder must exist");
        #[cfg(target_os = "windows")]
        assert!(
            folder.to_string_lossy().to_lowercase().contains("appdata")
                || folder.to_string_lossy().to_lowercase().contains("roaming"),
            "the data folder must be the roaming application data: {}",
            folder.display()
        );
        assert!(
            folder.is_absolute(),
            "a relative data folder would move with the working directory"
        );
    }

    #[test]
    fn names_from_urls() {
        assert_eq!(
            filename_from_url("https://example.com/files/movie%20night.mp4?token=1"),
            "movie night.mp4"
        );
        assert_eq!(filename_from_url("https://example.com/"), "download.bin");
    }

    #[test]
    fn categories_by_extension() {
        assert_eq!(Category::from_filename("a.MP4"), Category::Video);
        assert_eq!(Category::from_filename("a.zip"), Category::Compressed);
        assert_eq!(Category::from_filename("a.unknown"), Category::Other);
    }

    #[test]
    fn a_user_category_matches_its_own_extensions() {
        let category = CustomCategory {
            name: "Design".to_string(),
            // Spaces, commas, semicolons and dots are all separators.
            extensions: "psd, ai .sketch; PSD".to_string(),
            folder: "Design".to_string(),
        };
        assert!(category.is_usable());
        assert_eq!(
            category.extension_list(),
            vec!["psd", "ai", "sketch", "psd"]
        );
        assert!(category.matches("mockup.PSD"));
        assert!(category.matches("logo.ai"));
        assert!(category.matches("board.sketch"));
        assert!(!category.matches("photo.jpg"));
        // A file without an extension must never match an empty extension.
        assert!(!category.matches("README"));
    }

    #[test]
    fn an_unfinished_user_category_is_not_used() {
        assert!(!CustomCategory::default().is_usable());
        let without_name = CustomCategory {
            name: "   ".to_string(),
            extensions: "psd".to_string(),
            folder: String::new(),
        };
        assert!(!without_name.is_usable());
        let without_extensions = CustomCategory {
            name: "Design".to_string(),
            extensions: " , ; ".to_string(),
            folder: String::new(),
        };
        assert!(!without_extensions.is_usable());
        assert!(!without_extensions.matches("a.psd"));
    }

    #[test]
    fn every_column_is_on_by_default() {
        let columns = ColumnSettings::default();
        assert!(columns.status);
        assert!(columns.size);
        assert!(columns.progress);
        assert!(columns.speed);
        assert!(columns.eta);
    }

    #[test]
    fn an_old_state_file_still_loads() {
        // A state.json written before the user categories and the column
        // settings existed must load with the defaults.
        let prefs: Prefs = serde_json::from_str("{}").expect("empty prefs must load");
        assert!(prefs.custom_categories.is_empty());
        assert!(prefs.columns.status);
        assert!(prefs.columns.eta);
        assert!(prefs.category_folders.is_empty());
    }

    #[test]
    fn the_folder_of_a_category_is_remembered() {
        // The "Download file info" window can remember the folder of a
        // category: the next file of that kind goes there.
        let mut prefs = Prefs::default();
        assert!(prefs.category_folders.is_empty());
        prefs
            .category_folders
            .insert("Video".to_string(), "C:\\Downloads\\Video".to_string());
        assert_eq!(
            prefs.category_folders.get("Video").map(String::as_str),
            Some("C:\\Downloads\\Video")
        );
        assert!(!prefs.category_folders.contains_key("Music"));

        // The map survives a round trip through the state file.
        let text = serde_json::to_string(&prefs).expect("prefs must save");
        let back: Prefs = serde_json::from_str(&text).expect("prefs must load");
        assert_eq!(back.category_folders, prefs.category_folders);
    }

    #[test]
    fn save_state_returns_err_for_an_unwritable_path() {
        // Portable mode puts state.json beside the test binary; make
        // `state.json` a directory so the atomic rename cannot succeed.
        set_portable(true);
        let path = state_path();
        let _ = std::fs::create_dir_all(&path);
        let state = PersistedState::default();
        let result = save_state(&state);
        assert!(result.is_err(), "saving onto a directory must fail");
        let _ = std::fs::remove_dir_all(&path);
        set_portable(false);
    }

    #[test]
    fn the_file_info_window_is_on_by_default() {
        // The way of FlowGet: the window with the details of the file opens
        // before the file is fetched.
        let settings = BrowserSettings::default();
        assert!(settings.ask_before_download);
        assert!(settings.video_button);
    }

    #[test]
    fn the_name_is_built_from_a_template() {
        // The template of the name: {name}, {ext}, {category}, {quality}...
        let name = apply_name_template(
            "{category} - {name}.{ext}",
            "Never Gonna Give You Up.mp4",
            &Category::Video,
            "https://www.youtube.com/watch?v=abc",
            12_000_000,
        );
        assert_eq!(name, "Video - Never Gonna Give You Up.mp4");

        // The quality is read out of the name of the file.
        let name = apply_name_template(
            "{quality}.{ext}",
            "clip-1080p.mp4",
            &Category::Video,
            "https://site.com/a",
            0,
        );
        assert_eq!(name, "1080p.mp4");

        // The date and the host are there too.
        let name = apply_name_template(
            "{host}_{date}.{ext}",
            "file.zip",
            &Category::Other,
            "https://www.site.com/a/b",
            0,
        );
        assert!(name.starts_with("www.site.com_"));
        assert!(name.ends_with(".zip"));

        // A template without an extension gets the one of the file back.
        let name = apply_name_template(
            "{name}",
            "file.zip",
            &Category::Other,
            "https://site.com",
            0,
        );
        assert_eq!(name, "file.zip");
    }

    #[test]
    fn the_extension_of_a_name_is_split() {
        assert_eq!(
            split_extension("movie.mp4"),
            ("movie".to_string(), "mp4".to_string())
        );
        assert_eq!(
            split_extension("a.b.c.tar.gz"),
            ("a.b.c.tar".to_string(), "gz".to_string())
        );
        assert_eq!(
            split_extension("noextension"),
            ("noextension".to_string(), String::new())
        );
        // A dot at the start is not an extension.
        assert_eq!(
            split_extension(".gitignore"),
            (".gitignore".to_string(), String::new())
        );
    }

    #[test]
    fn the_host_of_an_address_is_read() {
        assert_eq!(
            host_of("https://www.youtube.com/watch?v=1"),
            "www.youtube.com"
        );
        assert_eq!(host_of("http://site.com/a/b?c=1"), "site.com");
        assert_eq!(host_of("site.com"), "site.com");
    }

    #[test]
    fn the_new_settings_have_their_defaults() {
        // An old state file must still load.
        let prefs: Prefs = serde_json::from_str("{}").expect("empty prefs must load");
        assert_eq!(prefs.queues.len(), 1);
        assert!(prefs.queues[0].is_usable());
        assert!(prefs.watch_folders.is_empty());
        assert_eq!(prefs.duplicate_action, DuplicateAction::Ask);
        assert!(prefs.auto_retry);
        assert_eq!(prefs.auto_retry_times, 3);
        assert_eq!(prefs.name_template, "{name}.{ext}");
        assert!(prefs.shortcuts);
        assert!(prefs.keep_history);
        assert!(!prefs.always_on_top);
        assert!(!prefs.auto_extract);
        assert!(!prefs.delete_archive_after_extract);
        assert!(prefs.verify_checksum);
        // `--remote-time` is off by default: the date of a finished file stays
        // the date of the download, the way Windows shows it.
        assert!(!prefs.remote_time);
        assert!(!prefs.speed_schedule.enabled);
    }

    #[test]
    fn the_speed_schedule_knows_its_window() {
        // The window of the busy hours, in minutes.
        let schedule = SpeedSchedule {
            enabled: true,
            start_hour: 8,
            start_minute: 0,
            stop_hour: 23,
            stop_minute: 0,
            limit_kbps: 512,
            free_kbps: 0,
        };
        // 07:30 -> free.
        assert!(!schedule.is_busy_at(7 * 60 + 30));
        // 08:00 -> busy.
        assert!(schedule.is_busy_at(8 * 60));
        // 22:59 -> busy, 23:00 -> free.
        assert!(schedule.is_busy_at(22 * 60 + 59));
        assert!(!schedule.is_busy_at(23 * 60));
        // The limit of a download follows the clock.
        assert_eq!(schedule.limit_at(7 * 60 + 30), 0);
        assert_eq!(schedule.limit_at(8 * 60), 512);
        // A second window (the night) is read the same way.
        let night = SpeedSchedule {
            enabled: true,
            start_hour: 2,
            start_minute: 0,
            stop_hour: 6,
            stop_minute: 0,
            limit_kbps: 1024,
            free_kbps: 2048,
        };
        assert!(night.is_busy_at(2 * 60));
        assert!(night.is_busy_at(5 * 60 + 59));
        assert!(!night.is_busy_at(23 * 60 + 30));
        assert_eq!(night.limit_at(23 * 60 + 30), 2048);
    }

    #[test]
    fn a_download_carries_its_own_rules() {
        // Every download can have its own order, its own limit and its own
        // time to start.
        let d: Download = serde_json::from_str("{}").expect("an empty download must load");
        assert_eq!(d.priority, Priority::Normal);
        assert_eq!(d.speed_limit_kbps, 0);
        assert!(d.stop_at_bytes.is_none());
        assert!(d.scheduled_at.is_none());
        assert!(d.cookies.is_empty());
        assert!(!d.archived);
    }

    #[test]
    fn the_known_folders_are_found() {
        // The places of the "..." menu of the file info window.
        let folder = known_folder("Downloads");
        assert!(!folder.is_empty());
        assert!(Path::new(&folder).is_dir());
    }

    #[test]
    fn filenames_cannot_escape_the_folder() {
        // The browser can send any name: it must never become a path.
        let name = sanitize_filename("../../Windows/Temp/pwned.bat");
        assert!(!name.contains('/'));
        assert!(!name.contains('\\'));
        assert!(!name.contains(".."));
        assert!(name.ends_with("pwned.bat"));
        assert_eq!(sanitize_filename("   "), "");
        assert_eq!(sanitize_filename("normal name.zip"), "normal name.zip");
    }

    #[test]
    fn the_bridge_token_is_stable_and_hex() {
        // `flowget token` and the API must see the same value, twice.
        let first = bridge_token();
        let second = bridge_token();
        assert_eq!(first, second);
        assert_eq!(first.len(), 40);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(bridge_token_path().is_file());
    }

    #[test]
    fn a_reserved_windows_name_is_made_usable() {
        // A file called `con.zip` cannot be created on Windows.
        assert_eq!(sanitize_filename("con.zip"), "_con.zip");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("lpt1.bin"), "_lpt1.bin");
        assert_eq!(sanitize_filename("com9"), "_com9");
        // An ordinary name is left alone.
        assert_eq!(sanitize_filename("com0.zip"), "com0.zip");
        assert_eq!(sanitize_filename("console.zip"), "console.zip");
        assert_eq!(filename_from_url("https://a.test/aux.bin"), "_aux.bin");
    }

    #[test]
    fn the_daily_numbers_roll_over() {
        let mut stats = DayStats::default();
        stats.record(100);
        assert_eq!(stats.bytes, 100);
        assert_eq!(stats.files, 1);
        assert_eq!(stats.total_bytes, 100);
        assert_eq!(stats.total_files, 1);
        assert_eq!(stats.day, DayStats::today());

        // A list written yesterday starts the day again but keeps the total.
        stats.day = "2000-01-01".to_string();
        stats.roll_over();
        assert_eq!(stats.bytes, 0);
        assert_eq!(stats.files, 0);
        assert_eq!(stats.total_bytes, 100);
        assert_eq!(stats.total_files, 1);
    }

    #[test]
    fn the_halves_of_a_pair_meet_on_the_output_name() {
        // The video row and the audio row of one capture share the name of the
        // joined file and differ by their track: that is what the merge looks
        // for, and it survives a save and a load (an old state has no field).
        let video = Download {
            filename: "film.video.mp4".to_string(),
            dash_pair: Some(DashHalf {
                track: "video".to_string(),
                other_url: "https://cdn.test/audio.m4a".to_string(),
                output: "film.mp4".to_string(),
            }),
            ..Default::default()
        };
        let audio = Download {
            filename: "film.audio.m4a".to_string(),
            dash_pair: Some(DashHalf {
                track: "audio".to_string(),
                other_url: "https://cdn.test/video.mp4".to_string(),
                output: "film.mp4".to_string(),
            }),
            ..Default::default()
        };
        let half = video.dash_pair.as_ref().unwrap();
        let other = audio.dash_pair.as_ref().unwrap();
        assert_eq!(half.output, other.output);
        assert_ne!(half.track, other.track);
        let text = serde_json::to_string(&audio).unwrap();
        let back: Download = serde_json::from_str(&text).unwrap();
        assert_eq!(back.dash_pair, audio.dash_pair);
        // A state file written before the field keeps loading.
        let old = serde_json::from_str::<Download>(r#"{"url":"https://x/y.zip"}"#).unwrap();
        assert!(old.dash_pair.is_none());
    }

    #[test]
    fn the_referrer_is_not_the_note() {
        // A list written before the field existed kept the referrer in the
        // description: it must keep being sent as the Referer header.
        let mut d = Download {
            description: "https://site.test/watch".to_string(),
            ..Default::default()
        };
        assert_eq!(d.referrer(), "https://site.test/watch");

        // Once the referrer has its own field, writing a note cannot destroy it.
        d.referrer = "https://captured.test/page".to_string();
        d.description = "a note written by the user".to_string();
        assert_eq!(d.referrer(), "https://captured.test/page");

        // A note alone is not a referrer.
        d.referrer.clear();
        assert_eq!(d.referrer(), "");
    }

    #[test]
    fn a_capture_waits_for_approval_by_default() {
        // The bug that started this work: a captured link was started with
        // nobody's consent. The default must be "ask", and only the explicit
        // switch can change it.
        let mut prefs = Prefs::default();
        assert!(
            !prefs.auto_start_captures,
            "a fresh install must never start a capture on its own"
        );
        // And the switch must survive a save/load round trip.
        prefs.auto_start_captures = true;
        let json = serde_json::to_string(&prefs).expect("prefs serialize");
        let back: Prefs = serde_json::from_str(&json).expect("prefs load");
        assert!(back.auto_start_captures);
    }

    #[test]
    fn an_old_state_file_waits_for_approval_too() {
        // A state.json written before the switch existed has no
        // `auto_start_captures` key: it must load as "ask", not as "take".
        let prefs: Prefs = serde_json::from_str("{}").expect("empty prefs must load");
        assert!(!prefs.auto_start_captures);
    }

    #[test]
    fn a_waiting_capture_is_unfinished_and_sorts_first() {
        // It is not a failure and not an idle row: it waits for the user, and
        // it belongs at the top of the list, before the paused and queued ones.
        assert!(Status::PendingApproval.is_unfinished());
        assert!(Status::PendingApproval.waits_for_the_user());
        assert!(!Status::Complete.waits_for_the_user());
        assert!(!Status::Error.waits_for_the_user());
        assert!(!Status::Paused.waits_for_the_user());
        assert!(
            Status::PendingApproval.rank() < Status::Queued.rank(),
            "a row that waits for a yes/no is the first thing the eye must find"
        );
        assert_eq!(Status::PendingApproval.label(), "Waiting for approval");
    }

    #[test]
    fn the_new_status_round_trips_and_nothing_else_becomes_it() {
        // A state file written by this build reads back as the same state, and
        // no other word is read as "waiting": an unknown status is an error,
        // never a silent "start it" or a silent "ask".
        let json = serde_json::to_string(&Status::PendingApproval).expect("status serialize");
        let back: Status = serde_json::from_str(&json).expect("the status loads");
        assert_eq!(back, Status::PendingApproval);
        assert_eq!(json, "\"PendingApproval\"");

        let unknown: Result<Status, _> = serde_json::from_str("\"Something else\"");
        assert!(unknown.is_err(), "an unknown status must not be invented");
        // The older states are untouched: a file written before this variant
        // existed loads exactly as it did.
        let old: Status = serde_json::from_str("\"Queued\"").expect("old status loads");
        assert_eq!(old, Status::Queued);
    }
}
