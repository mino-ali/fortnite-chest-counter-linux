use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PARSER_VERSION: i32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Settings {
    pub demos_folder: Option<String>,
    pub wine_prefix: Option<String>,
    pub count_from: Option<String>,
    #[serde(default = "default_pos")]
    pub left: f64,
    #[serde(default = "default_pos")]
    pub top: f64,
    #[serde(default = "default_one")]
    pub scale: f64,
    #[serde(default = "default_one")]
    pub opacity: f64,
    #[serde(default = "default_true")]
    pub show_details: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "default_poll")]
    pub poll_seconds: u64,
    #[serde(default = "default_timeout")]
    pub replay_read_timeout_seconds: f64,
    #[serde(default = "default_live_reparse")]
    pub live_reparse_seconds: u64,
}

fn default_pos() -> f64 { 24.0 }
fn default_one() -> f64 { 1.0 }
fn default_true() -> bool { true }
fn default_poll() -> u64 { 5 }
fn default_timeout() -> f64 { 30.0 }
fn default_live_reparse() -> u64 { 10 }

impl Default for Settings {
    fn default() -> Self {
        Self {
            demos_folder: None,
            wine_prefix: None,
            count_from: Some("2026-11-01T00:00:00-04:00".to_string()),
            left: 24.0,
            top: 24.0,
            scale: 1.0,
            opacity: 1.0,
            show_details: true,
            hidden: false,
            poll_seconds: 5,
            replay_read_timeout_seconds: 30.0,
            live_reparse_seconds: 10,
        }
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("FORTNITE_CHEST_COUNTER_DATA") {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".local/share/FortniteChestCounter")
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn cache_file() -> PathBuf {
    data_dir().join("replay-cache.json")
}

pub fn backend_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("fortnite-chest-counter");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join("Games/FortniteChestCounter/bin/fortnite-chest-counter")
}

impl Settings {
    pub fn load() -> Self {
        if let Ok(raw) = fs::read_to_string(settings_file()) {
            if let Ok(s) = serde_json::from_str::<Settings>(&raw) {
                return s;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let _ = fs::create_dir_all(data_dir());
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(settings_file(), json);
        }
    }

    pub fn count_from_utc(&self) -> Option<DateTime<Utc>> {
        let raw = self.count_from.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        DateTime::parse_from_rfc3339(raw)
            .map(|dt| dt.with_timezone(&Utc))
            .ok()
    }
}

fn has_replay_files(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    rd.flatten().any(|e| {
        e.path()
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("replay"))
            .unwrap_or(false)
    })
}

pub fn resolve_wine_prefix_demos(prefix_opt: Option<&str>) -> Option<PathBuf> {
    let raw = prefix_opt?.trim();
    if raw.is_empty() {
        return None;
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let expanded = if let Some(rest) = raw.strip_prefix("~/") {
        PathBuf::from(&home).join(rest)
    } else if raw == "~" {
        PathBuf::from(&home)
    } else {
        PathBuf::from(raw)
    };

    let pfx_drive_c = expanded.join("pfx/drive_c");
    let drive_c = if pfx_drive_c.is_dir() {
        pfx_drive_c
    } else {
        expanded.join("drive_c")
    };

    let users_dir = drive_c.join("users");
    let mut non_public_users: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(&users_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.eq_ignore_ascii_case("public")
                || name.eq_ignore_ascii_case("default")
                || name.eq_ignore_ascii_case("default user")
                || name.eq_ignore_ascii_case("all users")
            {
                continue;
            }
            non_public_users.push(p);
        }
    }

    // Sort so steamuser is checked first, then all other non-public user folders
    non_public_users.sort_by_key(|p| {
        let is_steam = p
            .file_name()
            .map(|n| n.to_string_lossy().eq_ignore_ascii_case("steamuser"))
            .unwrap_or(false);
        !is_steam
    });

    // 1. Prefer a user folder whose Demos directory actually contains .replay files
    for u in &non_public_users {
        let cand = u.join("AppData/Local/FortniteGame/Saved/Demos");
        if cand.is_dir() && has_replay_files(&cand) {
            return Some(cand);
        }
    }

    // 2. Otherwise, any user folder where the Demos directory exists
    for u in &non_public_users {
        let cand = u.join("AppData/Local/FortniteGame/Saved/Demos");
        if cand.is_dir() {
            return Some(cand);
        }
    }

    // 3. Otherwise, fail cleanly with the first non-public user (or steamuser)
    if let Some(first_user) = non_public_users.first() {
        return Some(first_user.join("AppData/Local/FortniteGame/Saved/Demos"));
    }

    Some(drive_c.join("users/steamuser/AppData/Local/FortniteGame/Saved/Demos"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CacheEntry {
    pub file_name: String,
    pub size: u64,
    pub last_write_utc: DateTime<Utc>,
    pub parsed_at_utc: DateTime<Utc>,
    pub parser_version: i32,
    pub replay_guid: Option<String>,
    pub match_start_utc: Option<DateTime<Utc>>,
    pub length_ms: u64,
    pub is_live: bool,
    pub complete: bool,
    pub error: Option<String>,
    pub chests: i32,
    #[serde(default)]
    pub chests_by_type: HashMap<String, i32>,
}

impl CacheEntry {
    pub fn start_utc(&self) -> DateTime<Utc> {
        self.match_start_utc.unwrap_or(self.last_write_utc)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ChestOpen {
    #[serde(rename = "ChestClass")]
    chest_class: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MatchResult {
    replay_guid: Option<String>,
    match_start_utc: Option<DateTime<Utc>>,
    length_ms: u64,
    is_live: bool,
    complete: bool,
    error: Option<String>,
    recorder_found: bool,
    #[serde(default)]
    my_chests: Vec<ChestOpen>,
}

#[derive(Debug, Clone, Default)]
pub struct CounterSnapshot {
    pub total: i32,
    pub today: i32,
    pub last_match: i32,
    pub best_match: i32,
    pub in_match: bool,
    pub matches: usize,
    pub pending: usize,
    pub problem: Option<String>,
}

pub fn load_cache() -> HashMap<String, CacheEntry> {
    let mut map = HashMap::new();
    if let Ok(raw) = fs::read_to_string(cache_file()) {
        if let Ok(list) = serde_json::from_str::<Vec<CacheEntry>>(&raw) {
            for e in list {
                map.insert(e.file_name.to_lowercase(), e);
            }
        }
    }
    map
}

pub fn save_cache(entries: &HashMap<String, CacheEntry>) {
    let _ = fs::create_dir_all(data_dir());
    let mut list: Vec<&CacheEntry> = entries.values().collect();
    list.sort_by(|a, b| a.start_utc().cmp(&b.start_utc()));
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = fs::write(cache_file(), json);
    }
}

pub fn compute_snapshot(
    entries: &HashMap<String, CacheEntry>,
    settings: &Settings,
    pending: usize,
    problem: Option<String>,
) -> CounterSnapshot {
    let count_from = settings.count_from_utc();
    let today_local = Local::now().date_naive();

    // Deduplicate by ReplayGuid if present, keeping the entry with most chests/newest parse
    let mut dedup: HashMap<String, &CacheEntry> = HashMap::new();
    for e in entries.values() {
        if let Some(cf) = count_from {
            if e.start_utc() < cf {
                continue;
            }
        }
        let key = e
            .replay_guid
            .as_ref()
            .filter(|g| !g.is_empty())
            .map(|g| format!("guid:{}", g.to_lowercase()))
            .unwrap_or_else(|| format!("file:{}", e.file_name.to_lowercase()));
        dedup
            .entry(key)
            .and_modify(|cur| {
                if e.chests > cur.chests || (e.chests == cur.chests && e.parsed_at_utc > cur.parsed_at_utc) {
                    *cur = e;
                }
            })
            .or_insert(e);
    }

    let mut ordered: Vec<&CacheEntry> = dedup.into_values().collect();
    ordered.sort_by(|a, b| a.start_utc().cmp(&b.start_utc()));

    let mut total = 0;
    let mut today = 0;
    let mut best_match = 0;
    let mut last_match = 0;
    let mut in_match = false;
    let mut matches = 0;

    for e in &ordered {
        if e.is_live {
            in_match = true;
            continue;
        }
        if e.error.is_some() && !e.complete && e.chests == 0 {
            continue;
        }
        matches += 1;
        total += e.chests;
        if e.start_utc().with_timezone(&Local).date_naive() == today_local {
            today += e.chests;
        }
        if e.chests > best_match {
            best_match = e.chests;
        }
        last_match = e.chests;
    }

    CounterSnapshot {
        total,
        today,
        last_match,
        best_match,
        in_match,
        matches,
        pending,
        problem,
    }
}

pub fn scan_once<F: Fn(&HashMap<String, CacheEntry>, usize, Option<String>)>(
    entries: &mut HashMap<String, CacheEntry>,
    settings: &Settings,
    force_rescan: bool,
    on_progress: F,
) -> (usize, Option<String>) {
    let Some(demos_dir) = resolve_wine_prefix_demos(settings.wine_prefix.as_deref()) else {
        return (0, Some("Set Wine prefix in Settings".to_string()));
    };

    if !demos_dir.is_dir() {
        return (0, Some(format!("Demos not found: {}", demos_dir.display())));
    }

    let Ok(read_dir) = fs::read_dir(&demos_dir) else {
        return (0, Some(format!("Cannot read: {}", demos_dir.display())));
    };

    let mut files: Vec<(PathBuf, u64, DateTime<Utc>)> = Vec::new();
    for item in read_dir.flatten() {
        let p = item.path();
        if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("replay")).unwrap_or(false) {
            if let Ok(meta) = item.metadata() {
                let mtime: DateTime<Utc> = meta.modified().map(DateTime::<Utc>::from).unwrap_or_else(|_| Utc::now());
                files.push((p, meta.len(), mtime));
            }
        }
    }
    files.sort_by(|a, b| b.2.cmp(&a.2));

    let todo: Vec<_> = files
        .into_iter()
        .filter(|(p, size, mtime)| {
            if force_rescan {
                return true;
            }
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            match entries.get(&name) {
                None => true,
                Some(e) => {
                    if e.is_live || !e.complete || e.error.is_some() {
                        if e.size != *size || e.last_write_utc != *mtime {
                            if e.is_live {
                                let elapsed = (Utc::now() - e.parsed_at_utc).num_seconds();
                                return elapsed >= settings.live_reparse_seconds as i64;
                            }
                            return true;
                        }
                    }
                    false
                }
            }
        })
        .collect();

    let total_todo = todo.len();
    let mut remaining = total_todo;
    if remaining > 0 {
        on_progress(entries, remaining, None);
    }
    let mut changed = false;
    let bin = backend_bin();

    for (path, size, mtime) in todo {
        let fname = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        if size < 1024 {
            // Replay file was just created (0 bytes / header not flushed yet) -> treat as live match
            let entry = CacheEntry {
                file_name: fname.clone(),
                size,
                last_write_utc: mtime,
                parsed_at_utc: Utc::now(),
                parser_version: PARSER_VERSION,
                replay_guid: None,
                match_start_utc: Some(mtime),
                length_ms: 0,
                is_live: true,
                complete: false,
                error: None,
                chests: 0,
                chests_by_type: HashMap::new(),
            };
            entries.insert(fname.to_lowercase(), entry);
            changed = true;
            remaining = remaining.saturating_sub(1);
            on_progress(entries, remaining, None);
            continue;
        }
        let out = Command::new(&bin)
            .arg("--read-replay")
            .arg(&path)
            .output();

        let entry = match out {
            Ok(o) if o.status.success() => {
                match serde_json::from_slice::<MatchResult>(&o.stdout) {
                    Ok(mr) => {
                        let mut by_type = HashMap::new();
                        for c in &mr.my_chests {
                            *by_type.entry(c.chest_class.clone()).or_insert(0) += 1;
                        }
                        let err = if mr.error.is_none() && !mr.recorder_found && !mr.is_live {
                            Some("Recorder player not found".to_string())
                        } else {
                            mr.error
                        };
                        CacheEntry {
                            file_name: fname.clone(),
                            size,
                            last_write_utc: mtime,
                            parsed_at_utc: Utc::now(),
                            parser_version: PARSER_VERSION,
                            replay_guid: mr.replay_guid,
                            match_start_utc: mr.match_start_utc,
                            length_ms: mr.length_ms,
                            is_live: mr.is_live,
                            complete: mr.complete,
                            error: err,
                            chests: mr.my_chests.len() as i32,
                            chests_by_type: by_type,
                        }
                    }
                    Err(e) => CacheEntry {
                        file_name: fname.clone(),
                        size,
                        last_write_utc: mtime,
                        parsed_at_utc: Utc::now(),
                        parser_version: PARSER_VERSION,
                        replay_guid: None,
                        match_start_utc: None,
                        length_ms: 0,
                        is_live: false,
                        complete: false,
                        error: Some(format!("JSON parse error: {e}")),
                        chests: 0,
                        chests_by_type: HashMap::new(),
                    },
                }
            }
            Ok(o) => CacheEntry {
                file_name: fname.clone(),
                size,
                last_write_utc: mtime,
                parsed_at_utc: Utc::now(),
                parser_version: PARSER_VERSION,
                replay_guid: None,
                match_start_utc: None,
                length_ms: 0,
                is_live: false,
                complete: false,
                error: Some(format!("Reader exit {}", o.status)),
                chests: 0,
                chests_by_type: HashMap::new(),
            },
            Err(e) => CacheEntry {
                file_name: fname.clone(),
                size,
                last_write_utc: mtime,
                parsed_at_utc: Utc::now(),
                parser_version: PARSER_VERSION,
                replay_guid: None,
                match_start_utc: None,
                length_ms: 0,
                is_live: false,
                complete: false,
                error: Some(format!("Failed to run reader: {e}")),
                chests: 0,
                chests_by_type: HashMap::new(),
            },
        };

        entries.insert(fname.to_lowercase(), entry);
        changed = true;
        remaining = remaining.saturating_sub(1);
        on_progress(entries, remaining, None);
    }

    if changed {
        save_cache(entries);
    }

    (0, None)
}
