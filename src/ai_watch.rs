use chrono::{DateTime, Days, Local, Utc};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Interval between real filesystem / state scans when `poll()` is invoked at 30fps.
const POLL_THROTTLE: Duration = Duration::from_millis(350);

/// Seconds between Unix epoch (1970-01-01) and CoreFoundation CFAbsoluteTime epoch (2001-01-01).
const CF_ABSOLUTE_TIME_EPOCH_OFFSET: f64 = 978_307_200.0;

/// Staleness thresholds (seconds).
const VIBE_STATE_STALE_SECS: f64 = 180.0;
const VIBE_STATE_NO_PID_STALE_SECS: f64 = 60.0;
const VIBE_LOG_EVENT_STALE_SECS: f64 = 90.0;
const VIBE_FILE_MTIME_FALLBACK_SECS: f64 = 120.0;
const CLAUDE_SESSION_STALE_SECS: f64 = 120.0;
const CLAUDE_JSONL_ACTIVE_SECS: f64 = 6.0;
const CODEX_JSONL_ACTIVE_SECS: f64 = 18.0;
const CODEX_LOCKED_JSONL_ACTIVE_SECS: f64 = 45.0;
const GEMINI_CHAT_ACTIVE_SECS: f64 = 8.0;

/// Maximum bytes read from `vibe-island.log` on initial tail or single poll step.
const VIBE_LOG_INIT_TAIL_BYTES: u64 = 32 * 1024;
const VIBE_LOG_MAX_READ_BYTES: usize = 256 * 1024;
const CODEX_TAIL_READ_BYTES: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiProvider {
    Claude,
    OpenAI,
    Gemini,
}

impl AiProvider {
    fn display_name(self) -> &'static str {
        match self {
            AiProvider::Claude => "Claude",
            AiProvider::OpenAI => "Codex",
            AiProvider::Gemini => "Gemini",
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            AiProvider::Claude => 0,
            AiProvider::OpenAI => 1,
            AiProvider::Gemini => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiActivity {
    pub active: bool,
    pub provider: Option<AiProvider>,
    pub active_count: usize,
    pub status_text: String,
}

#[derive(Debug, Clone)]
struct WatchPaths {
    vibe_lastrun: PathBuf,
    vibe_sessions: PathBuf,
    vibe_log: PathBuf,
    claude_sessions_dir: PathBuf,
    claude_projects_dir: PathBuf,
    codex_sessions_dir: PathBuf,
    codex_locks_dir: PathBuf,
    gemini_tmp_dir: PathBuf,
}

impl WatchPaths {
    fn from_home(home: &Path) -> Self {
        Self {
            vibe_lastrun: home.join(".vibe-island/run/vibe-island.lastrun"),
            vibe_sessions: home.join("Library/Application Support/vibe-island/session-terminals.json"),
            vibe_log: home.join("Library/Logs/VibeIsland/vibe-island.log"),
            claude_sessions_dir: home.join(".claude/sessions"),
            claude_projects_dir: home.join(".claude/projects"),
            codex_sessions_dir: home.join(".codex/sessions"),
            codex_locks_dir: home.join(".codex/thread-writer-locks"),
            gemini_tmp_dir: home.join(".gemini/tmp"),
        }
    }

    fn detect_default() -> Self {
        let home = crate::platform::home_dir().unwrap_or_else(std::env::temp_dir);
        Self::from_home(&home)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    mtime_nanos: u128,
}

impl FileStamp {
    fn from_path(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?;
        let mtime_nanos = modified.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        Some(Self {
            len: meta.len(),
            mtime_nanos,
        })
    }

    fn mtime_unix_secs(&self) -> f64 {
        self.mtime_nanos as f64 / 1_000_000_000.0
    }
}

#[derive(Debug, Clone)]
struct ActiveSession {
    provider: Option<AiProvider>,
    verb: &'static str,
    last_activity_unix: f64,
}

#[derive(Debug, Default)]
struct VibeLogTailer {
    initialized: bool,
    offset: u64,
    skip_partial_next: bool,
    active_sessions: HashMap<String, ActiveSession>,
    stopped_sessions: HashMap<String, f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VibeIslandStatus {
    Alive,
    CleanExit,
    UnknownOrStopped,
}

#[derive(Debug, Default)]
struct VibeStateCache {
    stamp: Option<FileStamp>,
    entries: HashMap<String, VibeTerminalEntry>,
}

#[derive(Debug, Default)]
struct VibeLastRunCache {
    stamp: Option<FileStamp>,
    lastrun: Option<VibeLastRun>,
}

#[derive(Debug, Clone, Deserialize)]
struct VibeLastRun {
    #[serde(default)]
    pid: Option<u32>,
    #[serde(rename = "cleanExit", default)]
    clean_exit: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct VibeTerminalEntry {
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(rename = "lastActivityAt", default)]
    last_activity_at: Option<f64>,
    #[serde(rename = "runtimeModel", default)]
    runtime_model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VibeLogLine {
    #[serde(default)]
    t: Option<String>,
    #[serde(default)]
    c: Option<String>,
    #[serde(default)]
    m: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClaudeSessionFile {
    #[serde(default)]
    pid: Option<u32>,
    #[serde(rename = "sessionId", default)]
    session_id: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(rename = "updatedAt", default)]
    updated_at: Option<u64>,
    #[serde(rename = "statusUpdatedAt", default)]
    status_updated_at: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct CodexRolloutLine {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    payload: Option<CodexRolloutPayload>,
}

#[derive(Debug, Deserialize)]
struct CodexRolloutPayload {
    #[serde(rename = "type", default)]
    kind: Option<String>,
}

pub struct AiWatcher {
    paths: WatchPaths,
    pid_checker: fn(u32) -> bool,
    demo_override: Option<AiProvider>,
    last_poll: Option<Instant>,
    cached_activity: AiActivity,
    vibe_alive: bool,
    vibe_present: bool,
    lastrun_cache: VibeLastRunCache,
    state_cache: VibeStateCache,
    log_tailer: VibeLogTailer,
}

impl Default for AiWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl AiWatcher {
    pub fn new() -> Self {
        let demo_override = std::env::var("DARIO_TIGANG_DEMO")
            .ok()
            .and_then(|v| parse_demo_provider(&v));
        Self::with_paths(
            WatchPaths::detect_default(),
            crate::platform::is_pid_alive,
            demo_override,
        )
    }

    fn with_paths(
        paths: WatchPaths,
        pid_checker: fn(u32) -> bool,
        demo_override: Option<AiProvider>,
    ) -> Self {
        let vibe_present = cfg!(target_os = "macos")
            && (paths.vibe_lastrun.exists() || paths.vibe_sessions.exists());
        Self {
            paths,
            pid_checker,
            demo_override,
            last_poll: None,
            cached_activity: AiActivity::default(),
            vibe_alive: false,
            vibe_present,
            lastrun_cache: VibeLastRunCache::default(),
            state_cache: VibeStateCache::default(),
            log_tailer: VibeLogTailer::default(),
        }
    }

    /// Fast, non-blocking poll safe to call on every 30fps event-loop tick.
    /// Internally throttled to ~350ms so idle CPU cost is near zero.
    pub fn poll(&mut self) -> AiActivity {
        if let Some(provider) = self.demo_override {
            return demo_activity(provider);
        }

        let now = Instant::now();
        if let Some(last) = self.last_poll {
            if now.duration_since(last) < POLL_THROTTLE {
                return self.cached_activity.clone();
            }
        }
        self.last_poll = Some(now);

        let now_unix = current_unix_secs();
        let activity = self.poll_at(now_unix);
        self.cached_activity = activity.clone();
        activity
    }

    #[allow(dead_code)]
    pub fn mode_label(&self) -> String {
        if self.demo_override.is_some() {
            "演示模式".to_string()
        } else if cfg!(target_os = "macos") && self.vibe_alive {
            "Vibe Island + 本地会话（只读）".to_string()
        } else if cfg!(target_os = "macos") && self.vibe_present {
            "本地会话监听（Vibe Island 未运行）".to_string()
        } else {
            "本地会话监听（Claude / Codex / Gemini）".to_string()
        }
    }

    fn poll_at(&mut self, now_unix: f64) -> AiActivity {
        let mut merged: HashMap<String, ActiveSession> = HashMap::new();

        if cfg!(target_os = "macos") {
            let vibe_status = self.check_vibe_island_status();
            let vibe_alive = vibe_status == VibeIslandStatus::Alive;
            self.vibe_alive = vibe_alive;
            self.vibe_present =
                vibe_alive || self.paths.vibe_lastrun.exists() || self.paths.vibe_sessions.exists();

            // Tier 1a: Passive incremental tail of Vibe Island's socket event log.
            self.poll_vibe_log(now_unix, vibe_status);
            for (sid, sess) in &self.log_tailer.active_sessions {
                merge_session(&mut merged, sid.clone(), sess.clone());
            }

            // Tier 1b: Passive read of Vibe Island's persisted session-terminals.json.
            let vibe_state_sessions = self.poll_vibe_sessions_file(now_unix, vibe_status);
            for (sid, sess) in vibe_state_sessions {
                // If the live socket log already recorded a Stop/SessionEnd newer than
                // session-terminals.json's debounced lastActivityAt, respect the newer Stop.
                if let Some(&stop_ts) = self.log_tailer.stopped_sessions.get(&sid) {
                    if stop_ts >= sess.last_activity_unix - 1.0 {
                        continue;
                    }
                }
                merge_session(&mut merged, sid, sess);
            }
        }

        // Tier 2: Pure passive native detection (works on both macOS and Windows).
        self.poll_claude_native(now_unix, &mut merged);
        self.poll_codex_native(now_unix, &mut merged);
        self.poll_gemini_native(now_unix, &mut merged);

        summarize_activity(&merged)
    }

    fn check_vibe_island_status(&mut self) -> VibeIslandStatus {
        let Some(stamp) = FileStamp::from_path(&self.paths.vibe_lastrun) else {
            self.lastrun_cache.stamp = None;
            self.lastrun_cache.lastrun = None;
            return VibeIslandStatus::UnknownOrStopped;
        };
        if self.lastrun_cache.stamp != Some(stamp) {
            self.lastrun_cache.stamp = Some(stamp);
            self.lastrun_cache.lastrun = fs::read_to_string(&self.paths.vibe_lastrun)
                .ok()
                .and_then(|s| serde_json::from_str::<VibeLastRun>(&s).ok());
        }
        let Some(lr) = &self.lastrun_cache.lastrun else {
            return VibeIslandStatus::UnknownOrStopped;
        };
        if lr.clean_exit == Some(true) {
            return VibeIslandStatus::CleanExit;
        }
        if lr.pid.is_some_and(self.pid_checker) {
            VibeIslandStatus::Alive
        } else {
            VibeIslandStatus::UnknownOrStopped
        }
    }

    fn poll_vibe_log(&mut self, now_unix: f64, vibe_status: VibeIslandStatus) {
        self.log_tailer.prune(now_unix);

        if vibe_status == VibeIslandStatus::CleanExit {
            self.log_tailer.active_sessions.clear();
            return;
        }

        let Some(stamp) = FileStamp::from_path(&self.paths.vibe_log) else {
            return;
        };
        if vibe_status != VibeIslandStatus::Alive
            && (now_unix - stamp.mtime_unix_secs()) > VIBE_LOG_EVENT_STALE_SECS
        {
            return;
        }

        let file_len = stamp.len;
        if !self.log_tailer.initialized {
            self.log_tailer.initialized = true;
            if file_len > VIBE_LOG_INIT_TAIL_BYTES {
                self.log_tailer.offset = file_len - VIBE_LOG_INIT_TAIL_BYTES;
                self.log_tailer.skip_partial_next = true;
            } else {
                self.log_tailer.offset = 0;
                self.log_tailer.skip_partial_next = false;
            }
        } else if file_len < self.log_tailer.offset {
            // Log rotated or truncated.
            self.log_tailer.offset = 0;
            self.log_tailer.skip_partial_next = false;
            self.log_tailer.active_sessions.clear();
            self.log_tailer.stopped_sessions.clear();
        }

        if file_len == self.log_tailer.offset {
            return;
        }

        let Ok(mut file) = File::open(&self.paths.vibe_log) else {
            return;
        };
        if file.seek(SeekFrom::Start(self.log_tailer.offset)).is_err() {
            return;
        }

        let to_read = ((file_len - self.log_tailer.offset) as usize).min(VIBE_LOG_MAX_READ_BYTES);
        let mut buf = vec![0u8; to_read];
        let Ok(n) = file.read(&mut buf) else {
            return;
        };
        buf.truncate(n);

        // Only advance offset up to the last complete line to avoid splitting an in-flight write.
        let consume_len = match buf.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => return,
        };
        self.log_tailer.offset += consume_len as u64;
        let skip_first_partial = self.log_tailer.skip_partial_next;
        self.log_tailer.skip_partial_next = false;

        let text = String::from_utf8_lossy(&buf[..consume_len]);
        let mut lines = text.lines();
        if skip_first_partial {
            let _ = lines.next();
        }

        for line in lines {
            if let Some(ev) = parse_vibe_socket_log_line(line) {
                self.log_tailer.apply_event(ev, now_unix);
            }
        }
        self.log_tailer.prune(now_unix);
    }

    fn poll_vibe_sessions_file(
        &mut self,
        now_unix: f64,
        vibe_status: VibeIslandStatus,
    ) -> Vec<(String, ActiveSession)> {
        if vibe_status == VibeIslandStatus::CleanExit {
            return Vec::new();
        }

        let Some(stamp) = FileStamp::from_path(&self.paths.vibe_sessions) else {
            self.state_cache.stamp = None;
            self.state_cache.entries.clear();
            return Vec::new();
        };

        let file_fresh = (now_unix - stamp.mtime_unix_secs()) <= VIBE_FILE_MTIME_FALLBACK_SECS;
        if vibe_status != VibeIslandStatus::Alive && !file_fresh {
            return Vec::new();
        }

        if self.state_cache.stamp != Some(stamp) {
            self.state_cache.stamp = Some(stamp);
            self.state_cache.entries = fs::read_to_string(&self.paths.vibe_sessions)
                .ok()
                .and_then(|s| parse_vibe_session_terminals(&s))
                .unwrap_or_default();
        }

        let mut out = Vec::new();
        for (sid, entry) in &self.state_cache.entries {
            let Some(status) = entry.status.as_deref() else {
                continue;
            };
            let Some(verb) = classify_vibe_status(status) else {
                continue;
            };

            let ts_unix = entry
                .last_activity_at
                .map(cf_or_unix_to_unix_secs)
                .unwrap_or_else(|| stamp.mtime_unix_secs());
            let age = now_unix - ts_unix;
            if age < -60.0 {
                continue;
            }

            let pid_alive = match entry.pid {
                Some(pid) if pid > 0 => {
                    if !(self.pid_checker)(pid) {
                        continue;
                    }
                    true
                }
                _ => false,
            };

            let max_age = if pid_alive {
                VIBE_STATE_STALE_SECS
            } else {
                VIBE_STATE_NO_PID_STALE_SECS
            };
            if age > max_age {
                continue;
            }

            let provider = map_provider(
                entry.source.as_deref().unwrap_or(""),
                entry.runtime_model.as_deref(),
            );
            out.push((
                sid.clone(),
                ActiveSession {
                    provider,
                    verb,
                    last_activity_unix: ts_unix,
                },
            ));
        }
        out
    }

    fn poll_claude_native(&self, now_unix: f64, out: &mut HashMap<String, ActiveSession>) {
        let Ok(entries) = fs::read_dir(&self.paths.claude_sessions_dir) else {
            return;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(sess) = serde_json::from_str::<ClaudeSessionFile>(&content) else {
                continue;
            };

            let Some(pid) = sess.pid else {
                continue;
            };
            if !(self.pid_checker)(pid) {
                continue;
            }

            let sid = sess
                .session_id
                .clone()
                .unwrap_or_else(|| format!("claude-pid-{pid}"));
            let status_ts = sess
                .status_updated_at
                .or(sess.updated_at)
                .map(ms_or_secs_to_unix_secs);

            // 1. Explicit active status in ~/.claude/sessions/<pid>.json.
            if let Some(status) = sess.status.as_deref() {
                if let Some(verb) = classify_claude_session_status(status) {
                    let ts = status_ts.unwrap_or(now_unix);
                    if now_unix - ts <= CLAUDE_SESSION_STALE_SECS {
                        merge_session(
                            out,
                            sid,
                            ActiveSession {
                                provider: Some(AiProvider::Claude),
                                verb,
                                last_activity_unix: ts,
                            },
                        );
                        continue;
                    }
                }
            }

            // 2. Fallback: active transcript JSONL write burst for live Claude session.
            if let (Some(cwd), Some(session_id)) = (sess.cwd.as_deref(), sess.session_id.as_deref())
            {
                if let Some(jsonl_mtime) = self.find_claude_transcript_mtime(cwd, session_id) {
                    let age = now_unix - jsonl_mtime;
                    // Respect explicit idle marker if it was updated at/after the transcript write.
                    let explicitly_idle_after_write = sess
                        .status
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case("idle"))
                        && status_ts.is_some_and(|st| st >= jsonl_mtime - 0.5);

                    if age >= -5.0 && age <= CLAUDE_JSONL_ACTIVE_SECS && !explicitly_idle_after_write
                    {
                        merge_session(
                            out,
                            sid,
                            ActiveSession {
                                provider: Some(AiProvider::Claude),
                                verb: "思考中",
                                last_activity_unix: jsonl_mtime,
                            },
                        );
                    }
                }
            }
        }
    }

    fn find_claude_transcript_mtime(&self, cwd: &str, session_id: &str) -> Option<f64> {
        let filename = format!("{session_id}.jsonl");
        let encoded_slash = encode_claude_project_dir(cwd, false);
        let direct = self
            .paths
            .claude_projects_dir
            .join(&encoded_slash)
            .join(&filename);
        if let Some(stamp) = FileStamp::from_path(&direct) {
            return Some(stamp.mtime_unix_secs());
        }

        let encoded_punct = encode_claude_project_dir(cwd, true);
        if encoded_punct != encoded_slash {
            let alt = self
                .paths
                .claude_projects_dir
                .join(&encoded_punct)
                .join(&filename);
            if let Some(stamp) = FileStamp::from_path(&alt) {
                return Some(stamp.mtime_unix_secs());
            }
        }
        None
    }

    fn poll_codex_native(&self, now_unix: f64, out: &mut HashMap<String, ActiveSession>) {
        if !self.paths.codex_sessions_dir.exists() {
            return;
        }

        let locked_threads = collect_codex_lock_ids(&self.paths.codex_locks_dir);
        let candidate_dirs = codex_recent_date_dirs(&self.paths.codex_sessions_dir, now_unix);

        for dir in candidate_dirs {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !fname.starts_with("rollout-") || !fname.ends_with(".jsonl") {
                    continue;
                }
                let Some(stamp) = FileStamp::from_path(&path) else {
                    continue;
                };
                let mtime = stamp.mtime_unix_secs();
                let age = now_unix - mtime;
                if age < -5.0 || age > CODEX_LOCKED_JSONL_ACTIVE_SECS {
                    continue;
                }

                let thread_id = extract_codex_thread_id(fname);
                let has_lock = thread_id
                    .as_deref()
                    .is_some_and(|tid| locked_threads.contains(tid));
                let window = if has_lock {
                    CODEX_LOCKED_JSONL_ACTIVE_SECS
                } else {
                    CODEX_JSONL_ACTIVE_SECS
                };
                if age > window {
                    continue;
                }

                let Some(tail) = read_file_tail(&path, CODEX_TAIL_READ_BYTES) else {
                    continue;
                };
                let tail_state = inspect_codex_rollout_tail(&tail);
                if tail_state.is_idle {
                    continue;
                }

                let sid = thread_id.unwrap_or_else(|| format!("codex:{fname}"));
                merge_session(
                    out,
                    sid,
                    ActiveSession {
                        provider: Some(AiProvider::OpenAI),
                        verb: tail_state.verb,
                        last_activity_unix: mtime,
                    },
                );
            }
        }
    }

    fn poll_gemini_native(&self, now_unix: f64, out: &mut HashMap<String, ActiveSession>) {
        let Ok(workspaces) = fs::read_dir(&self.paths.gemini_tmp_dir) else {
            return;
        };

        for ws in workspaces.flatten() {
            let chats_dir = ws.path().join("chats");
            let Ok(files) = fs::read_dir(&chats_dir) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Some(stamp) = FileStamp::from_path(&path) else {
                    continue;
                };
                let mtime = stamp.mtime_unix_secs();
                let age = now_unix - mtime;
                if age >= -5.0 && age <= GEMINI_CHAT_ACTIVE_SECS {
                    let sid = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| format!("gemini:{s}"))
                        .unwrap_or_else(|| "gemini:chat".to_string());
                    merge_session(
                        out,
                        sid,
                        ActiveSession {
                            provider: Some(AiProvider::Gemini),
                            verb: "思考中",
                            last_activity_unix: mtime,
                        },
                    );
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ParsedSocketEvent {
    ts_unix: f64,
    event: String,
    source: String,
    session: Option<String>,
}

impl VibeLogTailer {
    fn apply_event(&mut self, ev: ParsedSocketEvent, now_unix: f64) {
        if now_unix - ev.ts_unix > VIBE_LOG_EVENT_STALE_SECS {
            return;
        }
        let sid = ev
            .session
            .unwrap_or_else(|| format!("vibe-src:{}", ev.source));

        if is_vibe_stop_event(&ev.event) {
            self.active_sessions.remove(&sid);
            self.stopped_sessions.insert(sid, ev.ts_unix);
            return;
        }

        if let Some(verb) = classify_vibe_hook_event(&ev.event) {
            let provider = map_provider(&ev.source, None);
            self.stopped_sessions.remove(&sid);
            self.active_sessions.insert(
                sid,
                ActiveSession {
                    provider,
                    verb,
                    last_activity_unix: ev.ts_unix,
                },
            );
        }
    }

    fn prune(&mut self, now_unix: f64) {
        self.active_sessions
            .retain(|_, s| now_unix - s.last_activity_unix <= VIBE_LOG_EVENT_STALE_SECS);
        self.stopped_sessions
            .retain(|_, &mut ts| now_unix - ts <= VIBE_STATE_STALE_SECS);
    }
}

fn merge_session(map: &mut HashMap<String, ActiveSession>, sid: String, incoming: ActiveSession) {
    match map.get_mut(&sid) {
        Some(existing) => {
            if incoming.last_activity_unix > existing.last_activity_unix {
                let provider = incoming.provider.or(existing.provider);
                *existing = ActiveSession {
                    provider,
                    verb: incoming.verb,
                    last_activity_unix: incoming.last_activity_unix,
                };
            } else if existing.provider.is_none() && incoming.provider.is_some() {
                existing.provider = incoming.provider;
            }
        }
        None => {
            map.insert(sid, incoming);
        }
    }
}

fn summarize_activity(sessions: &HashMap<String, ActiveSession>) -> AiActivity {
    if sessions.is_empty() {
        return AiActivity::default();
    }

    let primary = sessions
        .values()
        .max_by(|a, b| {
            a.last_activity_unix
                .total_cmp(&b.last_activity_unix)
                .then_with(|| a.provider.is_some().cmp(&b.provider.is_some()))
                .then_with(|| {
                    let ra = a.provider.map(AiProvider::sort_rank).unwrap_or(99);
                    let rb = b.provider.map(AiProvider::sort_rank).unwrap_or(99);
                    rb.cmp(&ra)
                })
        })
        .expect("non-empty sessions map has a max element");

    let count = sessions.len();
    let status_text = format_status_text(primary.provider, primary.verb, count);

    AiActivity {
        active: true,
        provider: primary.provider,
        active_count: count,
        status_text,
    }
}

fn format_status_text(provider: Option<AiProvider>, verb: &str, count: usize) -> String {
    match (provider, count) {
        (Some(p), 1) => format!("{} {verb}", p.display_name()),
        (Some(p), n) => format!("{} 等 {n} 个 AI {verb}", p.display_name()),
        (None, 1) => format!("AI {verb}"),
        (None, n) => format!("{n} 个 AI {verb}"),
    }
}

fn parse_demo_provider(raw: &str) -> Option<AiProvider> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ai_claude" | "claude" => Some(AiProvider::Claude),
        "ai_openai" | "openai" | "codex" => Some(AiProvider::OpenAI),
        "ai_gemini" | "gemini" => Some(AiProvider::Gemini),
        _ => None,
    }
}

fn demo_activity(provider: AiProvider) -> AiActivity {
    let verb = match provider {
        AiProvider::Claude => "思考中",
        AiProvider::OpenAI => "运行中",
        AiProvider::Gemini => "思考中",
    };
    AiActivity {
        active: true,
        provider: Some(provider),
        active_count: 1,
        status_text: format_status_text(Some(provider), verb, 1),
    }
}

fn parse_vibe_session_terminals(json: &str) -> Option<HashMap<String, VibeTerminalEntry>> {
    serde_json::from_str::<HashMap<String, VibeTerminalEntry>>(json).ok()
}

fn parse_vibe_socket_log_line(line: &str) -> Option<ParsedSocketEvent> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let parsed: VibeLogLine = serde_json::from_str(trimmed).ok()?;
    if parsed.c.as_deref() != Some("socket") {
        return None;
    }
    let msg = parsed.m.as_deref()?;
    let rest = msg.strip_prefix("recv ")?;

    let mut event: Option<String> = None;
    let mut source: Option<String> = None;
    let mut session: Option<String> = None;

    for token in rest.split_whitespace() {
        if let Some((k, v)) = token.split_once('=') {
            match k {
                "event" => event = Some(v.to_string()),
                "source" => source = Some(v.to_string()),
                "session" | "session_id" => session = Some(v.to_string()),
                _ => {}
            }
        }
    }

    let event = event?;
    let source = source.unwrap_or_default();
    let ts_unix = parsed
        .t
        .as_deref()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|dt| dt.timestamp() as f64 + dt.timestamp_subsec_nanos() as f64 / 1_000_000_000.0)?;

    Some(ParsedSocketEvent {
        ts_unix,
        event,
        source,
        session,
    })
}

fn cf_or_unix_to_unix_secs(ts: f64) -> f64 {
    // CFAbsoluteTime for 2020..2040 is roughly 6e8..1.25e9; Unix epoch seconds is > 1.5e9.
    if ts > 1_500_000_000.0 {
        ts
    } else {
        ts + CF_ABSOLUTE_TIME_EPOCH_OFFSET
    }
}

fn ms_or_secs_to_unix_secs(ts: u64) -> f64 {
    if ts > 10_000_000_000 {
        ts as f64 / 1000.0
    } else {
        ts as f64
    }
}

fn map_provider(source: &str, runtime_model: Option<&str>) -> Option<AiProvider> {
    let src = source.trim().to_ascii_lowercase();
    if src.contains("claude") || src.contains("anthropic") {
        return Some(AiProvider::Claude);
    }
    if src.contains("codex") || src.contains("openai") || src.contains("chatgpt") || src == "gpt" {
        return Some(AiProvider::OpenAI);
    }
    if src.contains("gemini") || src.contains("antigravity") || src.contains("google") {
        return Some(AiProvider::Gemini);
    }

    if let Some(model) = runtime_model {
        let m = model.trim().to_ascii_lowercase();
        if m.contains("claude")
            || m.contains("anthropic")
            || m.contains("sonnet")
            || m.contains("opus")
            || m.contains("haiku")
        {
            return Some(AiProvider::Claude);
        }
        if m.contains("openai")
            || m.contains("codex")
            || m.contains("gpt")
            || m.starts_with("o1")
            || m.starts_with("o3")
            || m.starts_with("o4")
            || m.contains("/o1")
            || m.contains("/o3")
            || m.contains("/o4")
        {
            return Some(AiProvider::OpenAI);
        }
        if m.contains("gemini") || m.contains("gemma") || m.contains("google") {
            return Some(AiProvider::Gemini);
        }
    }

    None
}

fn classify_vibe_status(status: &str) -> Option<&'static str> {
    match status.trim().to_ascii_lowercase().as_str() {
        "thinking" => Some("思考中"),
        "running_tool" | "tool" | "tool_use" => Some("执行工具中"),
        "compacting" => Some("整理上下文中"),
        "processing" | "running" | "working" | "busy" | "active" | "streaming" => Some("运行中"),
        _ => None,
    }
}

fn classify_claude_session_status(status: &str) -> Option<&'static str> {
    match status.trim().to_ascii_lowercase().as_str() {
        "thinking" => Some("思考中"),
        "running_tool" | "tool_use" => Some("执行工具中"),
        "compacting" => Some("整理上下文中"),
        "busy" | "running" | "working" | "processing" | "active" | "streaming" => Some("思考中"),
        _ => None,
    }
}

fn classify_vibe_hook_event(event: &str) -> Option<&'static str> {
    match event {
        "UserPromptSubmit" | "BeforeAgent" | "PreInvocation" | "SubagentStart" => Some("思考中"),
        "PreToolUse" | "BeforeTool" | "PostToolUse" | "AfterTool" | "PostToolUseFailure"
        | "PostInvocation" => Some("执行工具中"),
        "PreCompact" | "PostCompact" => Some("整理上下文中"),
        _ => None,
    }
}

fn is_vibe_stop_event(event: &str) -> bool {
    matches!(
        event,
        "Stop"
            | "StopFailure"
            | "SessionEnd"
            | "AfterAgent"
            | "TeammateIdle"
            | "PermissionRequest"
    )
}

fn encode_claude_project_dir(cwd: &str, replace_punct: bool) -> String {
    cwd.chars()
        .map(|c| {
            if c == '/' || c == '\\' || c == ':' || (replace_punct && (c == '.' || c == '_')) {
                '-'
            } else {
                c
            }
        })
        .collect()
}

fn collect_codex_lock_ids(locks_dir: &Path) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Ok(entries) = fs::read_dir(locks_dir) else {
        return ids;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("lock") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                ids.insert(stem.to_string());
            }
        }
    }
    ids
}

fn codex_recent_date_dirs(base: &Path, now_unix: f64) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(utc_dt) = DateTime::<Utc>::from_timestamp(now_unix as i64, 0) {
        let utc_today = utc_dt.date_naive();
        let candidates = [
            Some(utc_today),
            utc_today.checked_sub_days(Days::new(1)),
            Some(utc_dt.with_timezone(&Local).date_naive()),
            utc_dt
                .with_timezone(&Local)
                .date_naive()
                .checked_sub_days(Days::new(1)),
        ];
        for day in candidates.into_iter().flatten() {
            let rel = day.format("%Y/%m/%d").to_string();
            if seen.insert(rel.clone()) {
                let full = base.join(rel);
                if full.is_dir() {
                    dirs.push(full);
                }
            }
        }
    }
    dirs
}

fn extract_codex_thread_id(filename: &str) -> Option<String> {
    let stem = filename.strip_suffix(".jsonl")?;
    // Rollout filenames look like `rollout-2026-12-07T04-23-07-<uuid>`.
    // A UUID has 36 ASCII chars (8-4-4-4-12).
    if stem.len() >= 36 {
        let tail = &stem[stem.len() - 36..];
        let parts: Vec<&str> = tail.split('-').collect();
        if parts.len() == 5
            && parts[0].len() == 8
            && parts[1].len() == 4
            && parts[2].len() == 4
            && parts[3].len() == 4
            && parts[4].len() == 12
            && parts
                .iter()
                .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Some(tail.to_string());
        }
    }
    None
}

fn read_file_tail(path: &Path, max_bytes: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

struct CodexTailState {
    is_idle: bool,
    verb: &'static str,
}

fn inspect_codex_rollout_tail(tail: &str) -> CodexTailState {
    for line in tail.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<CodexRolloutLine>(trimmed) else {
            continue;
        };
        let kind = parsed.kind.as_deref().unwrap_or("");
        let payload_kind = parsed
            .payload
            .as_ref()
            .and_then(|p| p.kind.as_deref())
            .unwrap_or("");

        if kind == "event_msg" {
            match payload_kind {
                "task_complete" | "turn_aborted" | "session_end" => {
                    return CodexTailState {
                        is_idle: true,
                        verb: "运行中",
                    };
                }
                "agent_reasoning" | "reasoning" => {
                    return CodexTailState {
                        is_idle: false,
                        verb: "思考中",
                    };
                }
                _ => {
                    return CodexTailState {
                        is_idle: false,
                        verb: "运行中",
                    };
                }
            }
        }

        if kind == "response_item" {
            let verb = match payload_kind {
                "function_call" | "custom_tool_call" | "local_shell_call" => "执行工具中",
                "reasoning" => "思考中",
                _ => "运行中",
            };
            return CodexTailState {
                is_idle: false,
                verb,
            };
        }

        return CodexTailState {
            is_idle: false,
            verb: "运行中",
        };
    }

    CodexTailState {
        is_idle: false,
        verb: "运行中",
    }
}

fn current_unix_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_test_home(tag: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "dario_tigang_ai_watch_test_{}_{}_{}",
            std::process::id(),
            id,
            tag
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file_ensuring_parents(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn always_alive(_pid: u32) -> bool {
        true
    }

    fn always_dead(_pid: u32) -> bool {
        false
    }

    #[cfg(target_os = "macos")]
    fn alive_only_9999(pid: u32) -> bool {
        pid == 9999
    }

    #[test]
    fn provider_mapping_covers_claude_codex_gemini_and_model_fallback() {
        assert_eq!(map_provider("claude", None), Some(AiProvider::Claude));
        assert_eq!(
            map_provider("claude", Some("group/deepseek-flash")),
            Some(AiProvider::Claude)
        );
        assert_eq!(map_provider("codex", None), Some(AiProvider::OpenAI));
        assert_eq!(map_provider("openai", None), Some(AiProvider::OpenAI));
        assert_eq!(map_provider("gemini", None), Some(AiProvider::Gemini));
        assert_eq!(map_provider("antigravity", None), Some(AiProvider::Gemini));

        assert_eq!(
            map_provider("cursor", Some("claude-4-sonnet")),
            Some(AiProvider::Claude)
        );
        assert_eq!(
            map_provider("dsh", Some("gpt-5-codex")),
            Some(AiProvider::OpenAI)
        );
        assert_eq!(
            map_provider("ohmypi", Some("gemini-2.5-pro")),
            Some(AiProvider::Gemini)
        );
        assert_eq!(map_provider("dsh", Some("deepseek-r1")), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vibe_session_terminals_parsing_and_staleness_expiry() {
        let home = temp_test_home("vibe_sessions");
        let paths = WatchPaths::from_home(&home);

        write_file_ensuring_parents(
            &paths.vibe_lastrun,
            r#"{"pid": 9999, "cleanExit": false}"#,
        );

        let now_unix = 1_796_650_000.0;
        let fresh_cf = now_unix - CF_ABSOLUTE_TIME_EPOCH_OFFSET - 5.0;
        let stale_cf = now_unix - CF_ABSOLUTE_TIME_EPOCH_OFFSET - 300.0;

        let json = format!(
            r#"{{
                "sess-active-claude": {{
                    "source": "claude",
                    "status": "thinking",
                    "pid": 9999,
                    "lastActivityAt": {fresh_cf}
                }},
                "sess-idle-codex": {{
                    "source": "codex",
                    "status": "waiting_for_input",
                    "pid": 9999,
                    "lastActivityAt": {fresh_cf}
                }},
                "sess-stale-gemini": {{
                    "source": "gemini",
                    "status": "processing",
                    "pid": 9999,
                    "lastActivityAt": {stale_cf}
                }},
                "sess-dead-pid": {{
                    "source": "codex",
                    "status": "running_tool",
                    "pid": 12345,
                    "lastActivityAt": {fresh_cf}
                }}
            }}"#
        );
        write_file_ensuring_parents(&paths.vibe_sessions, &json);

        let mut watcher = AiWatcher::with_paths(paths, alive_only_9999, None);
        let act = watcher.poll_at(now_unix);
        assert!(act.active);
        assert_eq!(act.provider, Some(AiProvider::Claude));
        assert_eq!(act.active_count, 1);
        assert_eq!(act.status_text, "Claude 思考中");
        assert!(watcher.mode_label().contains("Vibe Island"));

        let expired = watcher.poll_at(now_unix + VIBE_STATE_STALE_SECS + 10.0);
        assert!(!expired.active);
        assert_eq!(expired.provider, None);
        assert_eq!(expired.active_count, 0);

        let _ = fs::remove_dir_all(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vibe_socket_log_active_to_stop_transition_and_overrides_stale_processing() {
        let home = temp_test_home("vibe_log_transitions");
        let paths = WatchPaths::from_home(&home);
        write_file_ensuring_parents(&paths.vibe_lastrun, r#"{"pid": 4242, "cleanExit": false}"#);

        let base_dt = DateTime::parse_from_rfc3339("2026-12-07T14:00:00Z").unwrap();
        let base_unix = base_dt.timestamp() as f64;
        let cf_t0 = base_unix - CF_ABSOLUTE_TIME_EPOCH_OFFSET;

        write_file_ensuring_parents(
            &paths.vibe_sessions,
            &format!(
                r#"{{
                    "sess-1": {{
                        "source": "codex",
                        "status": "processing",
                        "pid": 4242,
                        "lastActivityAt": {cf_t0}
                    }}
                }}"#
            ),
        );

        write_file_ensuring_parents(
            &paths.vibe_log,
            "{\"t\":\"2026-12-07T14:00:02.000Z\",\"m\":\"recv event=PreToolUse source=codex session=sess-1\",\"c\":\"socket\",\"l\":\"info\"}\n",
        );

        let mut watcher = AiWatcher::with_paths(paths.clone(), always_alive, None);
        let act1 = watcher.poll_at(base_unix + 5.0);
        assert!(act1.active);
        assert_eq!(act1.provider, Some(AiProvider::OpenAI));
        assert_eq!(act1.active_count, 1);
        assert_eq!(act1.status_text, "Codex 执行工具中");

        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(&paths.vibe_log)
            .unwrap();
        use std::io::Write;
        writeln!(
            f,
            "{{\"t\":\"2026-12-07T14:00:06.000Z\",\"m\":\"recv event=Stop source=codex session=sess-1\",\"c\":\"socket\",\"l\":\"info\"}}"
        )
        .unwrap();

        let act2 = watcher.poll_at(base_unix + 7.0);
        assert!(!act2.active);
        assert_eq!(act2.active_count, 0);

        writeln!(
            f,
            "{{\"t\":\"2026-12-07T14:00:10.000Z\",\"m\":\"recv event=BeforeAgent source=gemini session=gem-1\",\"c\":\"socket\",\"l\":\"info\"}}"
        )
        .unwrap();
        let act3 = watcher.poll_at(base_unix + 12.0);
        assert!(act3.active);
        assert_eq!(act3.provider, Some(AiProvider::Gemini));
        assert_eq!(act3.status_text, "Gemini 思考中");

        let act4 = watcher.poll_at(base_unix + 12.0 + VIBE_LOG_EVENT_STALE_SECS + 5.0);
        assert!(!act4.active);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn vibe_island_stopped_falls_back_to_native_claude_and_codex() {
        let home = temp_test_home("native_fallback");
        let paths = WatchPaths::from_home(&home);

        write_file_ensuring_parents(&paths.vibe_lastrun, r#"{"pid": 1111, "cleanExit": true}"#);

        let now_unix = current_unix_secs();
        let now_ms = (now_unix * 1000.0) as u64;

        write_file_ensuring_parents(
            &paths.claude_sessions_dir.join("7777.json"),
            &format!(
                r#"{{
                    "pid": 7777,
                    "sessionId": "abc-claude-1",
                    "cwd": "/tmp/demo-project",
                    "status": "busy",
                    "statusUpdatedAt": {now_ms}
                }}"#
            ),
        );

        let mut watcher = AiWatcher::with_paths(paths.clone(), always_alive, None);
        let act = watcher.poll_at(now_unix);
        assert!(act.active);
        assert_eq!(act.provider, Some(AiProvider::Claude));
        assert_eq!(act.active_count, 1);
        assert_eq!(act.status_text, "Claude 思考中");
        if cfg!(target_os = "macos") {
            assert!(watcher.mode_label().contains("未运行"));
        } else {
            assert_eq!(
                watcher.mode_label(),
                "本地会话监听（Claude / Codex / Gemini）"
            );
        }

        let mut dead_watcher = AiWatcher::with_paths(paths.clone(), always_dead, None);
        let dead_act = dead_watcher.poll_at(now_unix);
        assert!(!dead_act.active);

        let utc_today = DateTime::<Utc>::from_timestamp(now_unix as i64, 0)
            .unwrap()
            .format("%Y/%m/%d")
            .to_string();
        let codex_day = paths.codex_sessions_dir.join(utc_today);

        write_file_ensuring_parents(
            &codex_day.join("rollout-2026-12-07T04-23-07-11111111-2222-3333-4444-555555555555.jsonl"),
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n",
        );
        write_file_ensuring_parents(
            &codex_day.join("rollout-2026-12-07T04-25-00-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl"),
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\"}}\n",
        );

        let act2 = watcher.poll_at(now_unix + 1.0);
        assert!(act2.active);
        assert_eq!(act2.active_count, 2);
        assert!(act2.status_text.contains("2 个 AI"));

        write_file_ensuring_parents(
            &codex_day.join("rollout-2026-12-07T04-25-00-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl"),
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n",
        );
        let act3 = watcher.poll_at(now_unix + 2.0);
        assert!(act3.active);
        assert_eq!(act3.provider, Some(AiProvider::Claude));
        assert_eq!(act3.active_count, 1);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn codex_tail_and_thread_id_parsing() {
        assert_eq!(
            extract_codex_thread_id(
                "rollout-2026-12-07T04-23-07-019b1234-5678-7abc-9def-0123456789ab.jsonl"
            ),
            Some("019b1234-5678-7abc-9def-0123456789ab".to_string())
        );
        assert_eq!(extract_codex_thread_id("rollout-short.jsonl"), None);

        let idle = inspect_codex_rollout_tail(
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n",
        );
        assert!(idle.is_idle);

        let reasoning = inspect_codex_rollout_tail(
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"agent_reasoning\"}}\n",
        );
        assert!(!reasoning.is_idle);
        assert_eq!(reasoning.verb, "思考中");

        let tool = inspect_codex_rollout_tail(
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"local_shell_call\"}}\n",
        );
        assert!(!tool.is_idle);
        assert_eq!(tool.verb, "执行工具中");
    }

    #[test]
    fn demo_override_returns_immediate_provider_activity() {
        let home = temp_test_home("demo_override");
        let mut watcher = AiWatcher::with_paths(
            WatchPaths::from_home(&home),
            always_dead,
            Some(AiProvider::Gemini),
        );
        let act = watcher.poll();
        assert!(act.active);
        assert_eq!(act.provider, Some(AiProvider::Gemini));
        assert_eq!(act.active_count, 1);
        assert_eq!(act.status_text, "Gemini 思考中");
        assert_eq!(watcher.mode_label(), "演示模式");
        let _ = fs::remove_dir_all(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn deduplicates_same_session_across_vibe_island_and_native_claude() {
        let home = temp_test_home("dedup_session");
        let paths = WatchPaths::from_home(&home);
        write_file_ensuring_parents(&paths.vibe_lastrun, r#"{"pid": 5555, "cleanExit": false}"#);

        let now_unix = current_unix_secs();
        let cf_now = now_unix - CF_ABSOLUTE_TIME_EPOCH_OFFSET - 1.0;
        let now_ms = (now_unix * 1000.0) as u64;
        let shared_sid = "21643dd1-ca88-4bef-a444-79359a5a8aa0";

        write_file_ensuring_parents(
            &paths.vibe_sessions,
            &format!(
                r#"{{
                    "{shared_sid}": {{
                        "source": "claude",
                        "status": "running_tool",
                        "pid": 5555,
                        "lastActivityAt": {cf_now}
                    }}
                }}"#
            ),
        );
        write_file_ensuring_parents(
            &paths.claude_sessions_dir.join("5555.json"),
            &format!(
                r#"{{
                    "pid": 5555,
                    "sessionId": "{shared_sid}",
                    "cwd": "/tmp/ws",
                    "status": "busy",
                    "statusUpdatedAt": {now_ms}
                }}"#
            ),
        );

        let mut watcher = AiWatcher::with_paths(paths, always_alive, None);
        let act = watcher.poll_at(now_unix);
        assert!(act.active);
        assert_eq!(act.provider, Some(AiProvider::Claude));
        assert_eq!(act.active_count, 1);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn claude_jsonl_fallback_and_gemini_native_detection() {
        let home = temp_test_home("claude_jsonl_and_gemini");
        let paths = WatchPaths::from_home(&home);
        let now_unix = current_unix_secs();

        let cwd = "/tmp/my_demo.proj";
        let sid = "sess-jsonl-1";
        write_file_ensuring_parents(
            &paths.claude_sessions_dir.join("8888.json"),
            &format!(r#"{{"pid": 8888, "sessionId": "{sid}", "cwd": "{cwd}"}}"#),
        );
        let encoded = encode_claude_project_dir(cwd, true);
        write_file_ensuring_parents(
            &paths
                .claude_projects_dir
                .join(encoded)
                .join(format!("{sid}.jsonl")),
            "{\"type\":\"assistant\"}\n",
        );

        let mut watcher = AiWatcher::with_paths(paths.clone(), always_alive, None);
        let act = watcher.poll_at(now_unix);
        assert!(act.active);
        assert_eq!(act.provider, Some(AiProvider::Claude));
        assert_eq!(act.active_count, 1);

        let future_ms = ((now_unix + 2.0) * 1000.0) as u64;
        write_file_ensuring_parents(
            &paths.claude_sessions_dir.join("8888.json"),
            &format!(
                r#"{{"pid": 8888, "sessionId": "{sid}", "cwd": "{cwd}", "status": "idle", "statusUpdatedAt": {future_ms}}}"#
            ),
        );
        let act_idle = watcher.poll_at(now_unix + 2.0);
        assert!(!act_idle.active);

        write_file_ensuring_parents(
            &paths
                .gemini_tmp_dir
                .join("workspace-hash/chats/session-2026.json"),
            r#"{"messages":[]}"#,
        );
        let act_gem = watcher.poll_at(now_unix + 2.0);
        assert!(act_gem.active);
        assert_eq!(act_gem.provider, Some(AiProvider::Gemini));
        assert_eq!(act_gem.status_text, "Gemini 思考中");

        let _ = fs::remove_dir_all(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vibe_log_rotation_resets_offset_and_tracks_new_events() {
        let home = temp_test_home("vibe_log_rotate");
        let paths = WatchPaths::from_home(&home);
        write_file_ensuring_parents(&paths.vibe_lastrun, r#"{"pid": 4242, "cleanExit": false}"#);

        let base_unix = DateTime::parse_from_rfc3339("2026-12-07T15:00:00Z")
            .unwrap()
            .timestamp() as f64;
        let padding = "x".repeat(512);
        write_file_ensuring_parents(
            &paths.vibe_log,
            &format!(
                "{{\"t\":\"2026-12-07T15:00:00Z\",\"m\":\"{padding}\",\"c\":\"other\"}}\n\
                 {{\"t\":\"2026-12-07T15:00:01Z\",\"m\":\"recv event=UserPromptSubmit source=claude session=s1\",\"c\":\"socket\"}}\n"
            ),
        );

        let mut watcher = AiWatcher::with_paths(paths.clone(), always_alive, None);
        let act1 = watcher.poll_at(base_unix + 2.0);
        assert!(act1.active);
        assert_eq!(act1.provider, Some(AiProvider::Claude));

        write_file_ensuring_parents(
            &paths.vibe_log,
            "{\"t\":\"2026-12-07T15:00:05Z\",\"m\":\"recv event=UserPromptSubmit source=codex session=s2\",\"c\":\"socket\"}\n",
        );
        let act2 = watcher.poll_at(base_unix + 6.0);
        assert!(act2.active);
        assert_eq!(act2.provider, Some(AiProvider::OpenAI));
        assert_eq!(act2.active_count, 1);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn poll_throttle_caches_within_window() {
        let home = temp_test_home("poll_throttle");
        let paths = WatchPaths::from_home(&home);
        let mut watcher = AiWatcher::with_paths(paths.clone(), always_alive, None);

        let a1 = watcher.poll();
        assert!(!a1.active);

        write_file_ensuring_parents(
            &paths.gemini_tmp_dir.join("ws/chats/session.json"),
            "{}",
        );
        let a2 = watcher.poll();
        assert!(!a2.active);

        watcher.last_poll = Some(Instant::now() - POLL_THROTTLE - Duration::from_millis(10));
        let a3 = watcher.poll();
        assert!(a3.active);
        assert_eq!(a3.provider, Some(AiProvider::Gemini));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn encode_claude_project_dir_handles_unix_and_windows_paths() {
        assert_eq!(
            encode_claude_project_dir("/tmp/my_demo.proj", false),
            "-tmp-my_demo.proj"
        );
        assert_eq!(
            encode_claude_project_dir("/tmp/my_demo.proj", true),
            "-tmp-my-demo-proj"
        );
        assert_eq!(
            encode_claude_project_dir(r"C:\dev\my_app.v2", false),
            "C--dev-my_app.v2"
        );
        assert_eq!(
            encode_claude_project_dir(r"C:\dev\my_app.v2", true),
            "C--dev-my-app-v2"
        );
    }
}
