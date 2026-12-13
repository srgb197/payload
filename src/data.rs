use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike, Utc};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRecord {
    pub id: String,
    pub is_main: bool,
    pub display_name: String,
    pub handle: String,
    pub initials: String,
    pub avatar_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMeta {
    pub id: String,
    pub is_main: bool,
    pub display_name: String,
    pub handle: String,
    pub initials: String,
    pub avatar_data_url: Option<String>,
    pub chat_count: usize,
}

fn default_theme_id() -> String {
    "emerald".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStore {
    pub active_profile_id: String,
    pub profiles: Vec<ProfileRecord>,
    pub assignments: HashMap<String, String>,
    #[serde(default)]
    pub wide_mode: bool,
    #[serde(default = "default_theme_id")]
    pub theme: String,
    #[serde(default)]
    pub watched_projects: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenEvent {
    pub step_index: usize,
    pub created_at: String,
    pub date_key: Option<String>,
    pub hour: Option<u32>,
    pub model: Option<String>,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone)]
pub struct SessionDayAgg {
    pub date_key: String,
    pub total_tokens: u64,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub steps: usize,
}

#[derive(Debug, Clone)]
pub struct SessionModelAgg {
    pub family: String,
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub turns: usize,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HourAgg {
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub steps: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AgentSource {
    #[default]
    Antigravity,
    Claude,
    Codex,
}

impl AgentSource {
    pub fn label(self) -> &'static str {
        match self {
            AgentSource::Antigravity => "Antigravity",
            AgentSource::Claude => "Claude",
            AgentSource::Codex => "Codex",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedTranscript {
    pub mtime_ms: u128,
    pub size: u64,
    pub last_at: String,
    pub first_at: String,
    pub first_user_prompt: String,
    pub detected_workspace: String,
    pub primary_model: Option<String>,
    pub step_count: usize,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub estimated_cost_usd: f64,
    pub daily_aggs: Vec<SessionDayAgg>,
    pub hourly_aggs: [HourAgg; 24],
    pub model_aggs: Vec<SessionModelAgg>,
}

#[derive(Debug, Clone)]
pub struct ConversationMeta {
    pub title: String,
    pub workspace: String,
    pub is_subagent: bool,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RawSession {
    pub id: String,
    pub root_id: String,
    pub source: AgentSource,
    pub file_path: String,
    pub title: String,
    pub workspace: String,
    pub primary_model: Option<String>,
    pub is_subagent: bool,
    pub mtime_ms: u128,
    pub last_at: String,
    pub first_at: String,
    pub step_count: usize,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub estimated_cost_usd: f64,
    pub daily_aggs: Vec<SessionDayAgg>,
    pub hourly_aggs: [HourAgg; 24],
    pub model_aggs: Vec<SessionModelAgg>,
}

#[derive(Debug, Clone, Default)]
pub struct RawScan {
    pub meta_map: HashMap<String, ConversationMeta>,
    pub raw_sessions: Vec<RawSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub lifetime_tokens: u64,
    pub peak_tokens: u64,
    pub peak_date: Option<String>,
    pub output_peak_tokens: u64,
    pub output_peak_date: Option<String>,
    pub longest_streak: usize,
    pub current_streak: usize,
    pub today_tokens: u64,
    pub this_week_tokens: u64,
    pub this_month_tokens: u64,
    pub this_year_tokens: u64,
    pub output_today_tokens: u64,
    pub output_this_week_tokens: u64,
    pub output_this_month_tokens: u64,
    pub output_this_year_tokens: u64,
    pub total_sessions: usize,
    pub total_steps: usize,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub cache_hit_rate: f64,
    pub peak_hour: u32,
    pub estimated_cost_usd: f64,
    pub first_active_date: Option<String>,
    pub last_active_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyCell {
    pub date: String,
    pub day_of_week: u32,
    pub week_index: usize,
    pub month: u32,
    pub year: i32,
    pub is_future: bool,
    pub total_tokens: u64,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub steps: usize,
    pub sessions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeeklyPoint {
    pub week_index: usize,
    pub week_start: String,
    pub week_end: String,
    pub total_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthlyPoint {
    pub month_key: String,
    pub short_label: String,
    pub label: String,
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub active_days: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CumulativePoint {
    pub date: String,
    pub daily_tokens: u64,
    pub cumulative_tokens: u64,
    pub daily_output_tokens: u64,
    pub cumulative_output_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlyPoint {
    pub hour: u32,
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub steps: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUsage {
    pub model: String,
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub turns: usize,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectUsage {
    pub workspace: String,
    pub total_tokens: u64,
    pub output_tokens: u64,
    pub sessions: usize,
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub last_active_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionItem {
    pub id: String,
    pub root_id: String,
    #[serde(default)]
    pub source: AgentSource,
    pub profile_id: String,
    pub title: String,
    pub workspace: String,
    pub primary_model: Option<String>,
    pub is_subagent: bool,
    pub subagent_count: usize,
    pub last_active_at: String,
    pub first_at: String,
    pub is_live: bool,
    pub step_count: usize,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatsPayload {
    pub generated_at: String,
    pub active_profile_id: String,
    pub profile: ProfileRecord,
    pub profiles: Vec<ProfileMeta>,
    pub summary: Summary,
    pub daily: Vec<DailyCell>,
    pub weekly: Vec<WeeklyPoint>,
    pub monthly: Vec<MonthlyPoint>,
    pub cumulative: Vec<CumulativePoint>,
    pub hourly: Vec<HourlyPoint>,
    pub models: Vec<ModelUsage>,
    #[serde(default)]
    pub projects: Vec<ProjectUsage>,
    pub sessions: Vec<SessionItem>,
}

#[derive(Debug, Clone)]
pub struct SessionDetail {
    pub id: String,
    #[allow(dead_code)]
    pub root_id: String,
    pub profile_id: String,
    pub title: String,
    pub workspace: String,
    pub primary_model: Option<String>,
    pub is_subagent: bool,
    pub step_count: usize,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub events: Vec<TokenEvent>,
}

#[derive(Debug, Clone)]
pub struct CompareSide {
    pub profile: ProfileRecord,
    pub summary: Summary,
}

#[derive(Debug, Clone)]
pub struct CompareResult {
    pub a: CompareSide,
    pub b: CompareSide,
}

pub fn antigravity_root() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".gemini")
        .join("antigravity")
}

pub fn brain_dir() -> PathBuf {
    antigravity_root().join("brain")
}

pub fn claude_projects_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
        .join("projects")
}

pub fn codex_sessions_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".codex")
        .join("sessions")
}

pub fn summaries_db_path() -> PathBuf {
    antigravity_root().join("conversation_summaries.db")
}

pub fn profiles_store_path() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Payload").join("profiles.json")
}

pub fn snapshot_cache_path() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Payload").join("snapshot_v1.json")
}

pub fn save_snapshot_cache(payload: &StatsPayload) {
    let path = snapshot_cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Strip heavy base64 avatar data URLs from snapshot (already stored in profiles.json)
    let mut slim = payload.clone();
    slim.profile.avatar_data_url = None;
    for p in &mut slim.profiles {
        p.avatar_data_url = None;
    }
    if let Ok(bytes) = serde_json::to_vec(&slim) {
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, &bytes).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &bytes);
                let _ = fs::remove_file(&tmp);
            }
        } else {
            let _ = fs::write(&path, &bytes);
        }
    }
}

pub fn load_snapshot_cache(store: &ProfileStore) -> Option<StatsPayload> {
    let path = snapshot_cache_path();
    let bytes = fs::read(&path).ok()?;
    let mut payload: StatsPayload = serde_json::from_slice(&bytes).ok()?;
    if payload.active_profile_id != store.active_profile_id {
        return None;
    }
    // Merge up-to-date profile identity + avatars from ProfileStore
    if let Some(active) = store
        .profiles
        .iter()
        .find(|p| p.id == store.active_profile_id)
    {
        payload.profile = active.clone();
    }
    let count_map: HashMap<String, usize> = payload
        .profiles
        .iter()
        .map(|p| (p.id.clone(), p.chat_count))
        .collect();
    payload.profiles = store
        .profiles
        .iter()
        .map(|p| ProfileMeta {
            id: p.id.clone(),
            is_main: p.is_main,
            display_name: p.display_name.clone(),
            handle: p.handle.clone(),
            initials: p.initials.clone(),
            avatar_data_url: p.avatar_data_url.clone(),
            chat_count: count_map.get(&p.id).copied().unwrap_or(0),
        })
        .collect();
    Some(payload)
}

fn find_legacy_profiles_in_dir(dir: &Path) -> Option<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("payload") && entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            let p1 = entry.path().join("profiles.json");
            if p1.exists() {
                return Some(p1);
            }
            let p2 = entry.path().join("profile.json");
            if p2.exists() {
                return Some(p2);
            }
        }
    }
    None
}

fn legacy_pwa_profiles_path() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let direct_candidates = [
        home.join("OneDrive").join("Desktop").join("AntigravityTokenDashboard").join("profiles.json"),
        home.join("Desktop").join("AntigravityTokenDashboard").join("profiles.json"),
        home.join("OneDrive").join("Desktop").join("AntigravityTokenDashboard").join("profile.json"),
        home.join("Desktop").join("AntigravityTokenDashboard").join("profile.json"),
    ];
    for c in direct_candidates {
        if c.exists() {
            return Some(c);
        }
    }
    for dir in [
        PathBuf::from("D:\\"),
        home.join("OneDrive").join("Documentos"),
        home.join("OneDrive").join("Documents"),
        home.join("Documents"),
    ] {
        if let Some(found) = find_legacy_profiles_in_dir(&dir) {
            return Some(found);
        }
    }
    None
}

pub fn compute_initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().filter(|s| !s.is_empty()).collect();
    if parts.len() >= 2 {
        let a = parts[0].chars().next().unwrap_or('A');
        let b = parts[1].chars().next().unwrap_or('G');
        return format!("{a}{b}").to_uppercase();
    }
    let chars: String = name.trim().chars().take(2).collect();
    if chars.is_empty() {
        "AG".to_string()
    } else {
        chars.to_uppercase()
    }
}

pub fn normalize_handle(handle_input: Option<&str>, fallback_name: &str) -> String {
    let trimmed = handle_input.unwrap_or("").trim();
    if trimmed.is_empty() {
        let clean: String = fallback_name
            .to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-')
            .collect();
        let clean = if clean.is_empty() {
            "antigravity".to_string()
        } else {
            clean
        };
        format!("@{clean}")
    } else if trimmed.starts_with('@') {
        trimmed.to_string()
    } else {
        format!("@{trimmed}")
    }
}

fn default_display_name() -> String {
    static CACHED_NAME: OnceLock<String> = OnceLock::new();
    CACHED_NAME
        .get_or_init(|| {
            let mut cmd = Command::new("git");
            cmd.args(["config", "user.name"]);
            #[cfg(windows)]
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !name.is_empty() {
                        return name;
                    }
                }
            }
            std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "Antigravity User".to_string())
        })
        .clone()
}

pub fn default_main_profile() -> ProfileRecord {
    let display_name = default_display_name();
    let handle = normalize_handle(None, &display_name);
    let initials = compute_initials(&display_name);
    ProfileRecord {
        id: "main".to_string(),
        is_main: true,
        display_name,
        handle,
        initials,
        avatar_data_url: None,
    }
}

fn normalize_profile_record(mut p: ProfileRecord, force_main: bool) -> ProfileRecord {
    let display_name = if p.display_name.trim().is_empty() {
        default_display_name()
    } else {
        p.display_name.trim().to_string()
    };
    let handle = normalize_handle(Some(&p.handle), &display_name);
    let initials = compute_initials(&display_name);
    let avatar_data_url = p
        .avatar_data_url
        .take()
        .filter(|s| s.starts_with("data:image/"));
    let is_main = p.is_main || force_main || p.id == "main";
    ProfileRecord {
        id: if p.id.is_empty() && force_main {
            "main".to_string()
        } else {
            p.id
        },
        is_main,
        display_name,
        handle,
        initials,
        avatar_data_url,
    }
}

pub fn load_store() -> ProfileStore {
    let path = profiles_store_path();
    if path.exists() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<ProfileStore>(&raw) {
                parsed.profiles = parsed
                    .profiles
                    .into_iter()
                    .filter(|p| !p.id.is_empty())
                    .map(|p| {
                        let is_m = p.id == "main";
                        normalize_profile_record(p, is_m)
                    })
                    .collect();
                if !parsed.profiles.iter().any(|p| p.id == "main") {
                    parsed.profiles.insert(0, default_main_profile());
                }
                if !parsed
                    .profiles
                    .iter()
                    .any(|p| p.id == parsed.active_profile_id)
                {
                    parsed.active_profile_id = "main".to_string();
                }
                // If store is still untouched default, sync once from installed PWA profiles.json if available
                let is_untouched_default = parsed.profiles.len() == 1
                    && parsed.profiles[0].avatar_data_url.is_none()
                    && parsed.assignments.is_empty();
                if is_untouched_default {
                    if let Some(legacy_path) = legacy_pwa_profiles_path() {
                        if legacy_path.file_name().and_then(|n| n.to_str()) == Some("profiles.json") {
                            if let Ok(lraw) = fs::read_to_string(&legacy_path) {
                                if let Ok(mut lstore) = serde_json::from_str::<ProfileStore>(&lraw) {
                                    let has_custom = lstore.profiles.len() > 1
                                        || lstore.profiles.iter().any(|p| p.avatar_data_url.is_some())
                                        || !lstore.assignments.is_empty();
                                    if has_custom {
                                        lstore.profiles = lstore
                                            .profiles
                                            .into_iter()
                                            .filter(|p| !p.id.is_empty())
                                            .map(|p| {
                                                let is_m = p.id == "main";
                                                normalize_profile_record(p, is_m)
                                            })
                                            .collect();
                                        if !lstore.profiles.iter().any(|p| p.id == "main") {
                                            lstore.profiles.insert(0, default_main_profile());
                                        }
                                        let _ = save_store(&lstore);
                                        return lstore;
                                    }
                                }
                            }
                        }
                    }
                }
                return parsed;
            }
        }
    }

    if let Some(legacy_path) = legacy_pwa_profiles_path() {
        if let Ok(raw) = fs::read_to_string(&legacy_path) {
            if legacy_path.file_name().and_then(|n| n.to_str()) == Some("profiles.json") {
                if let Ok(mut store) = serde_json::from_str::<ProfileStore>(&raw) {
                    store.profiles = store
                        .profiles
                        .into_iter()
                        .filter(|p| !p.id.is_empty())
                        .map(|p| {
                            let is_m = p.id == "main";
                            normalize_profile_record(p, is_m)
                        })
                        .collect();
                    if !store.profiles.iter().any(|p| p.id == "main") {
                        store.profiles.insert(0, default_main_profile());
                    }
                    let _ = save_store(&store);
                    return store;
                }
            } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let mut main = default_main_profile();
                if let Some(dn) = val.get("displayName").and_then(|v| v.as_str()) {
                    if !dn.trim().is_empty() {
                        main.display_name = dn.trim().to_string();
                    }
                }
                if let Some(h) = val.get("handle").and_then(|v| v.as_str()) {
                    main.handle = normalize_handle(Some(h), &main.display_name);
                }
                main.initials = compute_initials(&main.display_name);
                main.avatar_data_url = val
                    .get("avatarDataUrl")
                    .and_then(|v| v.as_str())
                    .filter(|s| s.starts_with("data:image/"))
                    .map(|s| s.to_string());
                let store = ProfileStore {
                    active_profile_id: "main".to_string(),
                    profiles: vec![main],
                    assignments: HashMap::new(),
                    wide_mode: false,
                    theme: default_theme_id(),
                    watched_projects: Vec::new(),
                };
                let _ = save_store(&store);
                return store;
            }
        }
    }

    let store = ProfileStore {
        active_profile_id: "main".to_string(),
        profiles: vec![default_main_profile()],
        assignments: HashMap::new(),
        wide_mode: false,
        theme: default_theme_id(),
        watched_projects: Vec::new(),
    };
    let _ = save_store(&store);
    store
}

pub fn save_store(store: &ProfileStore) -> Result<(), String> {
    let path = profiles_store_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn system_time_to_millis(st: SystemTime) -> u128 {
    st.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}

fn system_time_to_iso(st: SystemTime) -> String {
    let dt: DateTime<Utc> = st.into();
    dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn to_local_date_key_and_hour(iso: &str) -> (Option<String>, Option<u32>) {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return (None, None);
    };
    let local = dt.with_timezone(&Local);
    (Some(local.format("%Y-%m-%d").to_string()), Some(local.hour()))
}

fn decode_uri_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn extract_workspace_name(raw_uris: &str) -> String {
    let trimmed = raw_uris.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let first_uri = if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<String>>(trimmed)
            .ok()
            .and_then(|arr| arr.into_iter().next())
            .unwrap_or_else(|| {
                trimmed
                    .trim_matches(|c| c == '[' || c == ']' || c == '"' || c == ' ')
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
    } else {
        trimmed
            .split(',')
            .next()
            .unwrap_or("")
            .trim_matches(|c| c == '"' || c == ' ')
            .to_string()
    };

    let mut decoded = decode_uri_component(&first_uri);
    if let Some(rest) = decoded.strip_prefix("file:///") {
        decoded = rest.to_string();
    } else if let Some(rest) = decoded.strip_prefix("file://") {
        decoded = rest.to_string();
    }
    let cleaned = decoded.trim_end_matches(['/', '\\']);
    cleaned.rsplit(['/', '\\']).next().unwrap_or("").to_string()
}

pub fn read_conversation_metadata() -> HashMap<String, ConversationMeta> {
    let mut map = HashMap::new();
    let db_path = summaries_db_path();
    if !db_path.exists() {
        return map;
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(conn) = Connection::open_with_flags(&db_path, flags) else {
        return map;
    };

    if let Ok(mut stmt) = conn.prepare(
        "SELECT conversation_id, title, workspace_uris, parent_conversation_id FROM conversation_summaries",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| {
            let cid: String = row.get(0)?;
            let title: String = row.get::<_, Option<String>>(1)?.unwrap_or_default();
            let uris: String = row.get::<_, Option<String>>(2)?.unwrap_or_default();
            let parent: Option<String> = row.get(3)?;
            Ok((cid, title, uris, parent))
        }) {
            for row in rows.flatten() {
                let (cid, title, uris, parent) = row;
                let parent_id = parent.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
                map.insert(
                    cid,
                    ConversationMeta {
                        title: title.trim().to_string(),
                        workspace: extract_workspace_name(&uris),
                        is_subagent: parent_id.is_some(),
                        parent_id,
                    },
                );
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare("SELECT conversation_id, parent_id FROM conversation_parents") {
        if let Ok(rows) = stmt.query_map([], |row| {
            let cid: String = row.get(0)?;
            let pid: String = row.get(1)?;
            Ok((cid, pid))
        }) {
            for row in rows.flatten() {
                let (cid, pid) = row;
                let pid_clean = pid.trim().to_string();
                if pid_clean.is_empty() {
                    continue;
                }
                if let Some(existing) = map.get_mut(&cid) {
                    if existing.parent_id.is_none() {
                        existing.parent_id = Some(pid_clean);
                        existing.is_subagent = true;
                    }
                } else {
                    map.insert(
                        cid,
                        ConversationMeta {
                            title: String::new(),
                            workspace: String::new(),
                            is_subagent: true,
                            parent_id: Some(pid_clean),
                        },
                    );
                }
            }
        }
    }

    map
}

pub fn normalize_model_family(model_name: Option<&str>) -> String {
    let Some(raw) = model_name else {
        return "Legacy".to_string();
    };
    let m = raw.trim().to_lowercase();
    if m.is_empty() {
        return "Legacy".to_string();
    }
    if m.contains("neon") {
        return "Gemini 4 Neon".to_string();
    }
    if m.contains("hydrogen") {
        return "Gemini 4 Hydrogen".to_string();
    }
    if m.contains("3.8-flash") {
        return "Gemini 3.8 Flash".to_string();
    }
    if m.contains("flash-worker") {
        return "Gemini Flash Worker".to_string();
    }
    let stripped = m
        .replace("-tiered", "")
        .replace("-orchestrator", "")
        .trim_end_matches("-agy")
        .to_string();
    let stripped = stripped
        .strip_suffix("-extra-high")
        .or_else(|| stripped.strip_suffix("-xhigh"))
        .or_else(|| stripped.strip_suffix("-high"))
        .or_else(|| stripped.strip_suffix("-medium"))
        .or_else(|| stripped.strip_suffix("-low"))
        .unwrap_or(&stripped);
    stripped
        .split(['-', '_', ' '])
        .filter(|s| !s.is_empty())
        .map(|p| {
            if p.chars().all(|c| c.is_ascii_digit() || c == '.') {
                p.to_string()
            } else {
                let mut ch = p.chars();
                match ch.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn short_model_label(model_name: &str) -> String {
    let raw = model_name.trim();
    if raw.to_lowercase().starts_with("legacy") {
        return "Legacy".to_string();
    }
    let cleaned = raw.replace("-tiered-", "-").replace("-TIRED-", "-");
    let cleaned = cleaned.strip_suffix("-agy").unwrap_or(&cleaned);
    cleaned
        .split(['-', '_', ' '])
        .filter(|s| !s.is_empty())
        .map(|p| {
            if p.chars().all(|c| c.is_ascii_digit() || c == '.') {
                p.to_string()
            } else {
                let mut ch = p.chars();
                match ch.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn estimate_turn_cost_usd(
    model_name: Option<&str>,
    input_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
) -> f64 {
    let m = model_name.unwrap_or("").to_lowercase();
    let (in_rate, cache_rate, out_rate) = if m.contains("opus") {
        (15.0, 1.50, 75.0)
    } else if m.contains("sonnet") {
        (3.0, 0.30, 15.0)
    } else if m.contains("haiku") {
        (0.80, 0.08, 4.0)
    } else if m.contains("o3-mini") || m.contains("o4-mini") || m.contains("gpt-5-mini") {
        (1.10, 0.275, 4.40)
    } else if m.contains("gpt-5") || m.contains("codex") || m.contains("o3") {
        (1.25, 0.125, 10.0)
    } else if m.contains("gpt-4o") {
        (2.50, 1.25, 10.0)
    } else if m.contains("flash") || m.contains("worker") {
        (0.15, 0.0375, 0.60)
    } else if m.contains("neon") || m.contains("orchestrator") {
        (2.50, 0.625, 15.0)
    } else {
        (1.25, 0.3125, 10.0)
    };
    (input_tokens as f64 * in_rate
        + cache_read_tokens as f64 * cache_rate
        + output_tokens as f64 * out_rate)
        / 1_000_000.0
}

#[derive(Deserialize)]
struct TranscriptLine<'a> {
    #[serde(default, borrow)]
    created_at: Option<&'a str>,
    #[serde(rename = "type", default, borrow)]
    kind: Option<&'a str>,
    #[serde(default)]
    content: Option<serde_json::Value>,
    #[serde(default, borrow)]
    model: Option<&'a str>,
    #[serde(default)]
    step_index: Option<u64>,
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
}

struct TranscriptAccum {
    model_counts: HashMap<String, usize>,
    daily_map: HashMap<String, SessionDayAgg>,
    model_map: HashMap<String, SessionModelAgg>,
    hourly_aggs: [HourAgg; 24],
    input_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
    estimated_cost_usd: f64,
    first_user_prompt: String,
    detected_workspace: String,
    first_at: Option<String>,
    last_at: Option<String>,
    step_count: usize,
    mtime_iso: String,
    mtime_date_key: Option<String>,
    mtime_hour: Option<u32>,
}

impl TranscriptAccum {
    fn new(mtime_st: SystemTime) -> Self {
        let mtime_iso = system_time_to_iso(mtime_st);
        let (mtime_date_key, mtime_hour) = to_local_date_key_and_hour(&mtime_iso);
        Self {
            model_counts: HashMap::new(),
            daily_map: HashMap::new(),
            model_map: HashMap::new(),
            hourly_aggs: [HourAgg::default(); 24],
            input_tokens: 0,
            cache_read_tokens: 0,
            output_tokens: 0,
            estimated_cost_usd: 0.0,
            first_user_prompt: String::new(),
            detected_workspace: String::new(),
            first_at: None,
            last_at: None,
            step_count: 0,
            mtime_iso,
            mtime_date_key,
            mtime_hour,
        }
    }

    fn record_timestamp(&mut self, ts: Option<&str>) {
        if let Some(ca) = ts {
            if self.first_at.as_deref().map_or(true, |f| ca < f) {
                self.first_at = Some(ca.to_string());
            }
            if self.last_at.as_deref().map_or(true, |l| ca > l) {
                self.last_at = Some(ca.to_string());
            }
        }
    }

    fn record_prompt_text(&mut self, text: &str) {
        if !self.first_user_prompt.is_empty() {
            return;
        }
        let cleaned: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !cleaned.is_empty() {
            let mut chars = cleaned.chars();
            let truncated: String = chars.by_ref().take(72).collect();
            self.first_user_prompt = if chars.next().is_some() {
                format!("{truncated}…")
            } else {
                truncated
            };
        }
    }

    fn record_turn(
        &mut self,
        ts: Option<&str>,
        model: Option<&str>,
        in_tok: u64,
        cache_tok: u64,
        out_tok: u64,
    ) {
        let total_tok = in_tok + cache_tok + out_tok;
        if total_tok == 0 {
            return;
        }
        self.input_tokens += in_tok;
        self.cache_read_tokens += cache_tok;
        self.output_tokens += out_tok;

        let model_opt = model.map(str::trim).filter(|s| !s.is_empty());
        if let Some(m) = model_opt {
            *self.model_counts.entry(m.to_string()).or_insert(0) += 1;
        }

        let turn_cost = estimate_turn_cost_usd(model_opt, in_tok, cache_tok, out_tok);
        self.estimated_cost_usd += turn_cost;

        let family = normalize_model_family(model_opt);
        let m_entry = self
            .model_map
            .entry(family.clone())
            .or_insert(SessionModelAgg {
                family,
                total_tokens: 0,
                output_tokens: 0,
                input_tokens: 0,
                cache_read_tokens: 0,
                turns: 0,
                estimated_cost_usd: 0.0,
            });
        m_entry.total_tokens += total_tok;
        m_entry.output_tokens += out_tok;
        m_entry.input_tokens += in_tok;
        m_entry.cache_read_tokens += cache_tok;
        m_entry.turns += 1;
        m_entry.estimated_cost_usd += turn_cost;

        let ca_str = ts.unwrap_or(&self.mtime_iso);
        let (dk, hr) = to_local_date_key_and_hour(ca_str);
        if let Some(h) = hr.or(self.mtime_hour) {
            if let Some(slot) = self.hourly_aggs.get_mut(h as usize) {
                slot.total_tokens += total_tok;
                slot.output_tokens += out_tok;
                slot.steps += 1;
            }
        }
        if let Some(date_key) = dk.or_else(|| self.mtime_date_key.clone()) {
            let d_entry = self
                .daily_map
                .entry(date_key.clone())
                .or_insert(SessionDayAgg {
                    date_key,
                    total_tokens: 0,
                    input_tokens: 0,
                    cache_read_tokens: 0,
                    output_tokens: 0,
                    steps: 0,
                });
            d_entry.total_tokens += total_tok;
            d_entry.input_tokens += in_tok;
            d_entry.cache_read_tokens += cache_tok;
            d_entry.output_tokens += out_tok;
            d_entry.steps += 1;
        }
    }

    fn finish(self, meta: &fs::Metadata, mtime_ms: u128, size: u64) -> ParsedTranscript {
        let primary_model = self
            .model_counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(m, _)| m);
        let first_at_final = self.first_at.unwrap_or_else(|| {
            meta.created()
                .map(system_time_to_iso)
                .unwrap_or_else(|_| self.mtime_iso.clone())
        });
        let last_at_final = self.last_at.unwrap_or(self.mtime_iso);

        ParsedTranscript {
            mtime_ms,
            size,
            last_at: last_at_final,
            first_at: first_at_final,
            first_user_prompt: self.first_user_prompt,
            detected_workspace: self.detected_workspace,
            primary_model,
            step_count: self.step_count,
            input_tokens: self.input_tokens,
            cache_read_tokens: self.cache_read_tokens,
            output_tokens: self.output_tokens,
            total_tokens: self.input_tokens + self.cache_read_tokens + self.output_tokens,
            estimated_cost_usd: self.estimated_cost_usd,
            daily_aggs: self.daily_map.into_values().collect(),
            hourly_aggs: self.hourly_aggs,
            model_aggs: self.model_map.into_values().collect(),
        }
    }
}

fn workspace_basename(raw_path: &str) -> String {
    let trimmed = raw_path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return String::new();
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| trimmed.to_string())
}

fn extract_text_from_value(val: &serde_json::Value) -> String {
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                if !t.trim().is_empty() {
                    return t.to_string();
                }
            }
        }
    }
    String::new()
}

fn parse_transcript_file(
    session_id: &str,
    file_path: &Path,
    cache: &mut HashMap<String, ParsedTranscript>,
) -> Option<ParsedTranscript> {
    let meta = fs::metadata(file_path).ok()?;
    let mtime_st = meta.modified().unwrap_or(UNIX_EPOCH);
    let mtime_ms = system_time_to_millis(mtime_st);
    let size = meta.len();

    if let Some(cached) = cache.get(session_id) {
        if cached.mtime_ms == mtime_ms && cached.size == size {
            return Some(cached.clone());
        }
    }

    let file = File::open(file_path).ok()?;
    let mut reader = BufReader::with_capacity(16 * 1024, file);
    let mut line_buf = String::with_capacity(1024);
    let mut acc = TranscriptAccum::new(mtime_st);

    loop {
        line_buf.clear();
        let Ok(n) = reader.read_line(&mut line_buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(obj) = serde_json::from_str::<TranscriptLine>(trimmed) else {
            continue;
        };
        acc.step_count += 1;
        acc.record_timestamp(obj.created_at);

        if obj.kind == Some("USER_INPUT") {
            if let Some(content) = obj.content.as_ref().and_then(|v| v.as_str()) {
                acc.record_prompt_text(content);
            }
        }

        acc.record_turn(
            obj.created_at,
            obj.model,
            obj.input_tokens.unwrap_or(0),
            obj.cache_read_tokens.unwrap_or(0),
            obj.output_tokens.unwrap_or(0),
        );
    }

    let parsed = acc.finish(&meta, mtime_ms, size);
    cache.insert(session_id.to_string(), parsed.clone());
    Some(parsed)
}

fn parse_claude_session_file(
    cache_key: &str,
    file_path: &Path,
    fallback_workspace: &str,
    cache: &mut HashMap<String, ParsedTranscript>,
) -> Option<ParsedTranscript> {
    let meta = fs::metadata(file_path).ok()?;
    let mtime_st = meta.modified().unwrap_or(UNIX_EPOCH);
    let mtime_ms = system_time_to_millis(mtime_st);
    let size = meta.len();

    if let Some(cached) = cache.get(cache_key) {
        if cached.mtime_ms == mtime_ms && cached.size == size {
            return Some(cached.clone());
        }
    }

    let file = File::open(file_path).ok()?;
    let mut reader = BufReader::with_capacity(16 * 1024, file);
    let mut line_buf = String::with_capacity(1024);
    let mut acc = TranscriptAccum::new(mtime_st);
    acc.detected_workspace = fallback_workspace.to_string();

    loop {
        line_buf.clear();
        let Ok(n) = reader.read_line(&mut line_buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let ts = val.get("timestamp").and_then(|v| v.as_str());
        acc.record_timestamp(ts);

        if let Some(cwd) = val.get("cwd").and_then(|v| v.as_str()) {
            let b = workspace_basename(cwd);
            if !b.is_empty() {
                acc.detected_workspace = b;
            }
        }

        if kind == "user" {
            acc.step_count += 1;
            if let Some(content) = val.get("message").and_then(|m| m.get("content")) {
                let txt = extract_text_from_value(content);
                acc.record_prompt_text(&txt);
            }
        } else if kind == "assistant" {
            acc.step_count += 1;
            if let Some(msg) = val.get("message") {
                let model = msg.get("model").and_then(|v| v.as_str());
                if let Some(usage) = msg.get("usage") {
                    let in_tok = usage
                        .get("input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0)
                        + usage
                            .get("cache_creation_input_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                    let cache_tok = usage
                        .get("cache_read_input_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let out_tok = usage
                        .get("output_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    acc.record_turn(ts, model, in_tok, cache_tok, out_tok);
                }
            }
        }
    }

    if acc.step_count == 0 && acc.input_tokens + acc.cache_read_tokens + acc.output_tokens == 0 {
        return None;
    }
    let parsed = acc.finish(&meta, mtime_ms, size);
    cache.insert(cache_key.to_string(), parsed.clone());
    Some(parsed)
}

fn parse_codex_session_file(
    cache_key: &str,
    file_path: &Path,
    cache: &mut HashMap<String, ParsedTranscript>,
) -> Option<ParsedTranscript> {
    let meta = fs::metadata(file_path).ok()?;
    let mtime_st = meta.modified().unwrap_or(UNIX_EPOCH);
    let mtime_ms = system_time_to_millis(mtime_st);
    let size = meta.len();

    if let Some(cached) = cache.get(cache_key) {
        if cached.mtime_ms == mtime_ms && cached.size == size {
            return Some(cached.clone());
        }
    }

    let file = File::open(file_path).ok()?;
    let mut reader = BufReader::with_capacity(16 * 1024, file);
    let mut line_buf = String::with_capacity(1024);
    let mut acc = TranscriptAccum::new(mtime_st);
    let mut current_model: Option<String> = None;
    let mut prev_total_in = 0u64;
    let mut prev_total_cache = 0u64;
    let mut prev_total_out = 0u64;

    loop {
        line_buf.clear();
        let Ok(n) = reader.read_line(&mut line_buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let ts = val.get("timestamp").and_then(|v| v.as_str());
        acc.record_timestamp(ts);
        let payload = val.get("payload");

        if kind == "session_meta" || kind == "turn_context" {
            if let Some(p) = payload {
                if acc.detected_workspace.is_empty() {
                    if let Some(cwd) = p.get("cwd").and_then(|v| v.as_str()) {
                        acc.detected_workspace = workspace_basename(cwd);
                    }
                }
                if let Some(m) = p.get("model").and_then(|v| v.as_str()) {
                    if !m.trim().is_empty() {
                        current_model = Some(m.trim().to_string());
                    }
                }
            }
        } else if kind == "response_item" {
            if let Some(p) = payload {
                if p.get("role").and_then(|v| v.as_str()) == Some("user") {
                    acc.step_count += 1;
                    if let Some(content) = p.get("content") {
                        acc.record_prompt_text(&extract_text_from_value(content));
                    }
                }
            }
        } else if kind == "event_msg" {
            if let Some(p) = payload {
                let ptype = p.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if ptype == "user_message" {
                    acc.step_count += 1;
                    if let Some(msg) = p.get("message").and_then(|v| v.as_str()) {
                        acc.record_prompt_text(msg);
                    }
                } else if ptype == "token_count" {
                    acc.step_count += 1;
                    if let Some(info) = p.get("info") {
                        let (in_tok, cache_tok, out_tok) = if let Some(last) =
                            info.get("last_token_usage")
                        {
                            let raw_in = last
                                .get("input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            let cached = last
                                .get("cached_input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            let out = last
                                .get("output_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            (raw_in.saturating_sub(cached), cached, out)
                        } else if let Some(tot) = info.get("total_token_usage") {
                            let raw_in = tot
                                .get("input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            let cached = tot
                                .get("cached_input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            let out = tot
                                .get("output_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            let fresh = raw_in.saturating_sub(cached);
                            let d_in = fresh.saturating_sub(prev_total_in);
                            let d_cache = cached.saturating_sub(prev_total_cache);
                            let d_out = out.saturating_sub(prev_total_out);
                            prev_total_in = fresh;
                            prev_total_cache = cached;
                            prev_total_out = out;
                            (d_in, d_cache, d_out)
                        } else {
                            (0, 0, 0)
                        };
                        acc.record_turn(ts, current_model.as_deref(), in_tok, cache_tok, out_tok);
                    }
                }
            }
        }
    }

    if acc.step_count == 0 && acc.input_tokens + acc.cache_read_tokens + acc.output_tokens == 0 {
        return None;
    }
    let parsed = acc.finish(&meta, mtime_ms, size);
    cache.insert(cache_key.to_string(), parsed.clone());
    Some(parsed)
}

fn load_session_events_from_disk(session: &RawSession) -> Vec<TokenEvent> {
    let file_path = if !session.file_path.is_empty() {
        PathBuf::from(&session.file_path)
    } else {
        brain_dir()
            .join(&session.id)
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl")
    };
    let Ok(meta) = fs::metadata(&file_path) else {
        return Vec::new();
    };
    let mtime_iso = system_time_to_iso(meta.modified().unwrap_or(UNIX_EPOCH));
    let (mtime_date_key, mtime_hour) = to_local_date_key_and_hour(&mtime_iso);
    let Ok(file) = File::open(&file_path) else {
        return Vec::new();
    };
    let mut reader = BufReader::with_capacity(16 * 1024, file);
    let mut line_buf = String::with_capacity(1024);
    let mut events = Vec::new();
    let mut idx = 0usize;
    let mut codex_model: Option<String> = None;

    loop {
        line_buf.clear();
        let Ok(n) = reader.read_line(&mut line_buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line_buf.trim();
        if trimmed.is_empty() {
            idx += 1;
            continue;
        }
        match session.source {
            AgentSource::Antigravity => {
                if let Ok(obj) = serde_json::from_str::<TranscriptLine>(trimmed) {
                    let in_tok = obj.input_tokens.unwrap_or(0);
                    let cache_tok = obj.cache_read_tokens.unwrap_or(0);
                    let out_tok = obj.output_tokens.unwrap_or(0);
                    let total_tok = in_tok + cache_tok + out_tok;
                    if total_tok > 0 {
                        let ca_str = obj
                            .created_at
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| mtime_iso.clone());
                        let (dk, hr) = to_local_date_key_and_hour(&ca_str);
                        events.push(TokenEvent {
                            step_index: obj.step_index.map(|v| v as usize).unwrap_or(idx),
                            created_at: ca_str,
                            date_key: dk.or_else(|| mtime_date_key.clone()),
                            hour: hr.or(mtime_hour),
                            model: obj
                                .model
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string()),
                            input_tokens: in_tok,
                            cache_read_tokens: cache_tok,
                            output_tokens: out_tok,
                            total_tokens: total_tok,
                        });
                    }
                }
            }
            AgentSource::Claude => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                    if val.get("type").and_then(|v| v.as_str()) == Some("assistant") {
                        if let Some(msg) = val.get("message") {
                            if let Some(usage) = msg.get("usage") {
                                let in_tok = usage
                                    .get("input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0)
                                    + usage
                                        .get("cache_creation_input_tokens")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0);
                                let cache_tok = usage
                                    .get("cache_read_input_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let out_tok = usage
                                    .get("output_tokens")
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let total_tok = in_tok + cache_tok + out_tok;
                                if total_tok > 0 {
                                    let ca_str = val
                                        .get("timestamp")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| mtime_iso.clone());
                                    let (dk, hr) = to_local_date_key_and_hour(&ca_str);
                                    events.push(TokenEvent {
                                        step_index: idx,
                                        created_at: ca_str,
                                        date_key: dk.or_else(|| mtime_date_key.clone()),
                                        hour: hr.or(mtime_hour),
                                        model: msg
                                            .get("model")
                                            .and_then(|v| v.as_str())
                                            .map(|s| s.to_string()),
                                        input_tokens: in_tok,
                                        cache_read_tokens: cache_tok,
                                        output_tokens: out_tok,
                                        total_tokens: total_tok,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            AgentSource::Codex => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                    let kind = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if (kind == "session_meta" || kind == "turn_context")
                        && val
                            .get("payload")
                            .and_then(|p| p.get("model"))
                            .and_then(|v| v.as_str())
                            .is_some()
                    {
                        codex_model = val
                            .get("payload")
                            .and_then(|p| p.get("model"))
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                    } else if kind == "event_msg" {
                        if let Some(p) = val.get("payload") {
                            if p.get("type").and_then(|v| v.as_str()) == Some("token_count") {
                                if let Some(last) = p.get("info").and_then(|i| i.get("last_token_usage")) {
                                    let raw_in = last.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                                    let cache_tok = last.get("cached_input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                                    let in_tok = raw_in.saturating_sub(cache_tok);
                                    let out_tok = last.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                                    let total_tok = in_tok + cache_tok + out_tok;
                                    if total_tok > 0 {
                                        let ca_str = val
                                            .get("timestamp")
                                            .and_then(|v| v.as_str())
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| mtime_iso.clone());
                                        let (dk, hr) = to_local_date_key_and_hour(&ca_str);
                                        events.push(TokenEvent {
                                            step_index: idx,
                                            created_at: ca_str,
                                            date_key: dk.or_else(|| mtime_date_key.clone()),
                                            hour: hr.or(mtime_hour),
                                            model: codex_model.clone(),
                                            input_tokens: in_tok,
                                            cache_read_tokens: cache_tok,
                                            output_tokens: out_tok,
                                            total_tokens: total_tok,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        idx += 1;
    }
    events
}

pub fn resolve_root_session_id(
    session_id: &str,
    meta_map: &HashMap<String, ConversationMeta>,
) -> String {
    let mut current = session_id.to_string();
    let mut visited = HashSet::new();
    while !current.is_empty() && visited.insert(current.clone()) {
        let Some(meta) = meta_map.get(&current) else {
            break;
        };
        let Some(ref parent) = meta.parent_id else {
            break;
        };
        current = parent.clone();
    }
    if current.is_empty() {
        session_id.to_string()
    } else {
        current
    }
}

pub fn get_effective_profile_id(
    session_id: &str,
    meta_map: &HashMap<String, ConversationMeta>,
    store: &ProfileStore,
) -> String {
    let root_id = resolve_root_session_id(session_id, meta_map);
    let assigned = store
        .assignments
        .get(&root_id)
        .or_else(|| store.assignments.get(session_id));
    if let Some(pid) = assigned {
        if store.profiles.iter().any(|p| &p.id == pid) {
            return pid.clone();
        }
    }
    "main".to_string()
}

fn collect_jsonl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let p = entry.path();
        if ft.is_dir() {
            collect_jsonl_files(&p, out);
        } else if ft.is_file() && p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(p);
        }
    }
}

pub fn scan_raw_sessions(cache: &mut HashMap<String, ParsedTranscript>) -> RawScan {
    let meta_map = read_conversation_metadata();
    let mut raw_sessions = Vec::new();
    let mut seen_ids = HashSet::new();
    let bdir = brain_dir();

    if let Ok(entries) = fs::read_dir(&bdir) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let session_id = entry.file_name().to_string_lossy().to_string();
            let transcript_path = entry
                .path()
                .join(".system_generated")
                .join("logs")
                .join("transcript.jsonl");
            if !transcript_path.exists() {
                continue;
            }
            seen_ids.insert(session_id.clone());
            let Some(parsed) = parse_transcript_file(&session_id, &transcript_path, cache) else {
                continue;
            };

            let meta = meta_map.get(&session_id);
            let title = meta
                .map(|m| m.title.clone())
                .filter(|t| !t.is_empty())
                .or_else(|| {
                    if parsed.first_user_prompt.is_empty() {
                        None
                    } else {
                        Some(parsed.first_user_prompt.clone())
                    }
                })
                .unwrap_or_else(|| {
                    let short: String = session_id.chars().take(8).collect();
                    format!("Session {short}")
                });
            let root_id = resolve_root_session_id(&session_id, &meta_map);

            raw_sessions.push(RawSession {
                id: session_id,
                root_id,
                source: AgentSource::Antigravity,
                file_path: transcript_path.to_string_lossy().to_string(),
                title,
                workspace: meta.map(|m| m.workspace.clone()).unwrap_or_default(),
                primary_model: parsed.primary_model,
                is_subagent: meta.map(|m| m.is_subagent).unwrap_or(false),
                mtime_ms: parsed.mtime_ms,
                last_at: parsed.last_at,
                first_at: parsed.first_at,
                step_count: parsed.step_count,
                input_tokens: parsed.input_tokens,
                cache_read_tokens: parsed.cache_read_tokens,
                output_tokens: parsed.output_tokens,
                total_tokens: parsed.total_tokens,
                estimated_cost_usd: parsed.estimated_cost_usd,
                daily_aggs: parsed.daily_aggs,
                hourly_aggs: parsed.hourly_aggs,
                model_aggs: parsed.model_aggs,
            });
        }
    }

    // Scan Claude Code sessions (~/.claude/projects/<proj>/*.jsonl)
    let cdir = claude_projects_dir();
    if cdir.exists() {
        let mut claude_files = Vec::new();
        collect_jsonl_files(&cdir, &mut claude_files);
        for fpath in claude_files {
            let stem = fpath
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("session");
            let proj_folder = fpath
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("");
            let fallback_ws = proj_folder
                .rsplit('-')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(proj_folder)
                .to_string();
            let sid = format!("claude:{stem}");
            if !seen_ids.insert(sid.clone()) {
                continue;
            }
            let Some(parsed) = parse_claude_session_file(&sid, &fpath, &fallback_ws, cache) else {
                continue;
            };
            let title = if !parsed.first_user_prompt.is_empty() {
                parsed.first_user_prompt.clone()
            } else {
                let short: String = stem.chars().take(8).collect();
                format!("Claude {short}")
            };
            let ws = if parsed.detected_workspace.is_empty() {
                fallback_ws
            } else {
                parsed.detected_workspace.clone()
            };
            raw_sessions.push(RawSession {
                id: sid.clone(),
                root_id: sid,
                source: AgentSource::Claude,
                file_path: fpath.to_string_lossy().to_string(),
                title,
                workspace: ws,
                primary_model: parsed.primary_model,
                is_subagent: false,
                mtime_ms: parsed.mtime_ms,
                last_at: parsed.last_at,
                first_at: parsed.first_at,
                step_count: parsed.step_count,
                input_tokens: parsed.input_tokens,
                cache_read_tokens: parsed.cache_read_tokens,
                output_tokens: parsed.output_tokens,
                total_tokens: parsed.total_tokens,
                estimated_cost_usd: parsed.estimated_cost_usd,
                daily_aggs: parsed.daily_aggs,
                hourly_aggs: parsed.hourly_aggs,
                model_aggs: parsed.model_aggs,
            });
        }
    }

    // Scan OpenAI Codex CLI sessions (~/.codex/sessions/YYYY/MM/DD/*.jsonl)
    let xdir = codex_sessions_dir();
    if xdir.exists() {
        let mut codex_files = Vec::new();
        collect_jsonl_files(&xdir, &mut codex_files);
        for fpath in codex_files {
            let stem = fpath
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("session");
            let sid = format!("codex:{stem}");
            if !seen_ids.insert(sid.clone()) {
                continue;
            }
            let Some(parsed) = parse_codex_session_file(&sid, &fpath, cache) else {
                continue;
            };
            let title = if !parsed.first_user_prompt.is_empty() {
                parsed.first_user_prompt.clone()
            } else {
                let short: String = stem.chars().take(8).collect();
                format!("Codex {short}")
            };
            raw_sessions.push(RawSession {
                id: sid.clone(),
                root_id: sid,
                source: AgentSource::Codex,
                file_path: fpath.to_string_lossy().to_string(),
                title,
                workspace: parsed.detected_workspace.clone(),
                primary_model: parsed.primary_model,
                is_subagent: false,
                mtime_ms: parsed.mtime_ms,
                last_at: parsed.last_at,
                first_at: parsed.first_at,
                step_count: parsed.step_count,
                input_tokens: parsed.input_tokens,
                cache_read_tokens: parsed.cache_read_tokens,
                output_tokens: parsed.output_tokens,
                total_tokens: parsed.total_tokens,
                estimated_cost_usd: parsed.estimated_cost_usd,
                daily_aggs: parsed.daily_aggs,
                hourly_aggs: parsed.hourly_aggs,
                model_aggs: parsed.model_aggs,
            });
        }
    }

    cache.retain(|k, _| seen_ids.contains(k));
    RawScan {
        meta_map,
        raw_sessions,
    }
}

struct DayBucket {
    total_tokens: u64,
    input_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
    steps: usize,
    session_ids: HashSet<String>,
}

fn compute_streaks(daily_map: &HashMap<String, DayBucket>, today: NaiveDate) -> (usize, usize) {
    let mut active_dates: Vec<String> = daily_map
        .iter()
        .filter(|(_, v)| v.total_tokens > 0)
        .map(|(k, _)| k.clone())
        .collect();
    active_dates.sort();

    if active_dates.is_empty() {
        return (0, 0);
    }

    let mut longest = 1usize;
    let mut running = 1usize;
    for i in 1..active_dates.len() {
        let prev = NaiveDate::parse_from_str(&active_dates[i - 1], "%Y-%m-%d");
        let curr = NaiveDate::parse_from_str(&active_dates[i], "%Y-%m-%d");
        if let (Ok(p), Ok(c)) = (prev, curr) {
            if (c - p).num_days() == 1 {
                running += 1;
                if running > longest {
                    longest = running;
                }
            } else {
                running = 1;
            }
        }
    }

    let active_set: HashSet<String> = active_dates.into_iter().collect();
    let today_key = today.format("%Y-%m-%d").to_string();
    let yesterday = today - Duration::days(1);
    let yesterday_key = yesterday.format("%Y-%m-%d").to_string();

    let mut current_streak = 0usize;
    let mut cursor = if active_set.contains(&today_key) {
        Some(today)
    } else if active_set.contains(&yesterday_key) {
        Some(yesterday)
    } else {
        None
    };

    while let Some(d) = cursor {
        let key = d.format("%Y-%m-%d").to_string();
        if active_set.contains(&key) {
            current_streak += 1;
            cursor = Some(d - Duration::days(1));
        } else {
            break;
        }
    }

    (longest, current_streak)
}

fn build_daily_grid(daily_map: &HashMap<String, DayBucket>, today: NaiveDate) -> Vec<DailyCell> {
    let dow = today.weekday().num_days_from_sunday() as i64;
    let end_week_saturday = today + Duration::days(6 - dow);
    let grid_start = end_week_saturday - Duration::days(53 * 7 - 1);

    let total_days = 53 * 7;
    let mut cells = Vec::with_capacity(total_days);

    for i in 0..total_days {
        let d = grid_start + Duration::days(i as i64);
        let key = d.format("%Y-%m-%d").to_string();
        let is_future = d > today;
        let bucket = daily_map.get(&key);
        cells.push(DailyCell {
            date: key,
            day_of_week: d.weekday().num_days_from_sunday(),
            week_index: i / 7,
            month: d.month0(),
            year: d.year(),
            is_future,
            total_tokens: bucket.map_or(0, |b| b.total_tokens),
            input_tokens: bucket.map_or(0, |b| b.input_tokens),
            cache_read_tokens: bucket.map_or(0, |b| b.cache_read_tokens),
            output_tokens: bucket.map_or(0, |b| b.output_tokens),
            steps: bucket.map_or(0, |b| b.steps),
            sessions: bucket.map_or(0, |b| b.session_ids.len()),
        });
    }
    cells
}

fn build_weekly_series(daily_cells: &[DailyCell]) -> Vec<WeeklyPoint> {
    let mut weeks = Vec::new();
    for w in 0..53 {
        let slice: Vec<&DailyCell> = daily_cells
            .iter()
            .filter(|c| c.week_index == w && !c.is_future)
            .collect();
        if slice.is_empty() {
            continue;
        }
        weeks.push(WeeklyPoint {
            week_index: w,
            week_start: slice[0].date.clone(),
            week_end: slice[slice.len() - 1].date.clone(),
            total_tokens: slice.iter().map(|c| c.total_tokens).sum(),
            output_tokens: slice.iter().map(|c| c.output_tokens).sum(),
        });
    }
    weeks
}

fn build_monthly_series(
    daily_map: &HashMap<String, DayBucket>,
    today: NaiveDate,
) -> Vec<MonthlyPoint> {
    const SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let cur_year = today.year();
    let cur_month0 = today.month0() as i32;
    let mut months = Vec::with_capacity(12);

    for offset in (0..12).rev() {
        let total_months = cur_year * 12 + cur_month0 - offset;
        let y = total_months.div_euclid(12);
        let m0 = total_months.rem_euclid(12) as usize;
        let month_key = format!("{y:04}-{:02}", m0 + 1);
        months.push(MonthlyPoint {
            month_key,
            short_label: SHORT[m0].to_string(),
            label: format!("{} {y}", SHORT[m0]),
            total_tokens: 0,
            output_tokens: 0,
            active_days: 0,
        });
    }

    let mut idx_by_key: HashMap<String, usize> = HashMap::new();
    for (i, m) in months.iter().enumerate() {
        idx_by_key.insert(m.month_key.clone(), i);
    }

    for (date_key, val) in daily_map {
        if date_key.len() < 7 {
            continue;
        }
        let mkey = &date_key[..7];
        if let Some(&idx) = idx_by_key.get(mkey) {
            let m = &mut months[idx];
            m.total_tokens += val.total_tokens;
            m.output_tokens += val.output_tokens;
            if val.total_tokens > 0 {
                m.active_days += 1;
            }
        }
    }

    months
}

fn build_cumulative_series(
    daily_map: &HashMap<String, DayBucket>,
    daily_cells: &[DailyCell],
) -> Vec<CumulativePoint> {
    let grid_start_key = daily_cells.first().map(|c| c.date.as_str());
    let mut baseline = 0u64;
    let mut output_baseline = 0u64;

    if let Some(start_k) = grid_start_key {
        for (date_key, val) in daily_map {
            if date_key.as_str() < start_k {
                baseline += val.total_tokens;
                output_baseline += val.output_tokens;
            }
        }
    }

    let mut points = Vec::new();
    let mut running = baseline;
    let mut running_output = output_baseline;
    for cell in daily_cells {
        if cell.is_future {
            continue;
        }
        running += cell.total_tokens;
        running_output += cell.output_tokens;
        points.push(CumulativePoint {
            date: cell.date.clone(),
            daily_tokens: cell.total_tokens,
            cumulative_tokens: running,
            daily_output_tokens: cell.output_tokens,
            cumulative_output_tokens: running_output,
        });
    }
    points
}

pub fn build_stats_for_profile(
    requested_profile_id: Option<&str>,
    raw_scan: &RawScan,
    store: &ProfileStore,
) -> StatsPayload {
    let active_id = requested_profile_id
        .filter(|id| store.profiles.iter().any(|p| p.id == *id))
        .unwrap_or(&store.active_profile_id);
    let active_profile = store
        .profiles
        .iter()
        .find(|p| p.id == active_id)
        .cloned()
        .unwrap_or_else(|| store.profiles[0].clone());

    let mut profile_chat_counts: HashMap<String, usize> =
        store.profiles.iter().map(|p| (p.id.clone(), 0)).collect();
    let mut subagent_counts_by_root: HashMap<String, usize> = HashMap::new();
    for s in &raw_scan.raw_sessions {
        if s.is_subagent && !s.root_id.is_empty() && s.root_id != s.id {
            *subagent_counts_by_root.entry(s.root_id.clone()).or_insert(0) += 1;
        }
    }

    let mut daily_map: HashMap<String, DayBucket> = HashMap::new();
    let mut model_map: HashMap<String, ModelUsage> = HashMap::new();
    let mut project_map: HashMap<String, ProjectUsage> = HashMap::new();
    let mut hourly: Vec<HourlyPoint> = (0..24)
        .map(|hour| HourlyPoint {
            hour,
            total_tokens: 0,
            output_tokens: 0,
            steps: 0,
        })
        .collect();
    let mut sessions = Vec::new();
    let mut lifetime_tokens = 0u64;
    let mut input_tokens = 0u64;
    let mut cache_read_tokens = 0u64;
    let mut output_tokens = 0u64;
    let mut total_steps = 0usize;
    let mut estimated_cost_usd = 0.0f64;
    let now_ms = now_millis();

    for s in &raw_scan.raw_sessions {
        let owner_id = get_effective_profile_id(&s.id, &raw_scan.meta_map, store);
        *profile_chat_counts.entry(owner_id.clone()).or_insert(0) += 1;
        if owner_id != active_profile.id {
            continue;
        }

        lifetime_tokens += s.total_tokens;
        input_tokens += s.input_tokens;
        cache_read_tokens += s.cache_read_tokens;
        output_tokens += s.output_tokens;
        total_steps += s.step_count;
        estimated_cost_usd += s.estimated_cost_usd;

        let proj_key = if s.workspace.trim().is_empty() {
            "Unassigned".to_string()
        } else {
            s.workspace.trim().to_string()
        };
        let p_bucket = project_map.entry(proj_key.clone()).or_insert(ProjectUsage {
            workspace: proj_key,
            total_tokens: 0,
            output_tokens: 0,
            sessions: 0,
            estimated_cost_usd: 0.0,
            last_active_at: String::new(),
        });
        p_bucket.total_tokens += s.total_tokens;
        p_bucket.output_tokens += s.output_tokens;
        p_bucket.sessions += 1;
        p_bucket.estimated_cost_usd += s.estimated_cost_usd;
        if s.last_at > p_bucket.last_active_at {
            p_bucket.last_active_at = s.last_at.clone();
        }

        for m in &s.model_aggs {
            let m_bucket = model_map.entry(m.family.clone()).or_insert(ModelUsage {
                model: m.family.clone(),
                total_tokens: 0,
                output_tokens: 0,
                input_tokens: 0,
                cache_read_tokens: 0,
                turns: 0,
                estimated_cost_usd: 0.0,
            });
            m_bucket.total_tokens += m.total_tokens;
            m_bucket.output_tokens += m.output_tokens;
            m_bucket.input_tokens += m.input_tokens;
            m_bucket.cache_read_tokens += m.cache_read_tokens;
            m_bucket.turns += m.turns;
            m_bucket.estimated_cost_usd += m.estimated_cost_usd;
        }

        for (hr, h_agg) in s.hourly_aggs.iter().enumerate() {
            if h_agg.total_tokens > 0 || h_agg.steps > 0 {
                hourly[hr].total_tokens += h_agg.total_tokens;
                hourly[hr].output_tokens += h_agg.output_tokens;
                hourly[hr].steps += h_agg.steps;
            }
        }

        for d in &s.daily_aggs {
            let bucket = daily_map.entry(d.date_key.clone()).or_insert_with(|| DayBucket {
                total_tokens: 0,
                input_tokens: 0,
                cache_read_tokens: 0,
                output_tokens: 0,
                steps: 0,
                session_ids: HashSet::new(),
            });
            bucket.total_tokens += d.total_tokens;
            bucket.input_tokens += d.input_tokens;
            bucket.cache_read_tokens += d.cache_read_tokens;
            bucket.output_tokens += d.output_tokens;
            bucket.steps += d.steps;
            bucket.session_ids.insert(s.id.clone());
        }

        let is_live = now_ms.saturating_sub(s.mtime_ms) < 5 * 60 * 1000;
        sessions.push(SessionItem {
            id: s.id.clone(),
            root_id: s.root_id.clone(),
            source: s.source,
            profile_id: owner_id,
            title: s.title.clone(),
            workspace: s.workspace.clone(),
            primary_model: s.primary_model.clone(),
            is_subagent: s.is_subagent,
            subagent_count: *subagent_counts_by_root.get(&s.id).unwrap_or(&0),
            last_active_at: s.last_at.clone(),
            first_at: s.first_at.clone(),
            is_live,
            step_count: s.step_count,
            input_tokens: s.input_tokens,
            cache_read_tokens: s.cache_read_tokens,
            output_tokens: s.output_tokens,
            total_tokens: s.total_tokens,
        });
    }

    sessions.sort_by(|a, b| b.last_active_at.cmp(&a.last_active_at));

    let mut peak_tokens = 0u64;
    let mut peak_date: Option<String> = None;
    let mut output_peak_tokens = 0u64;
    let mut output_peak_date: Option<String> = None;
    for (dk, val) in &daily_map {
        if val.total_tokens > peak_tokens {
            peak_tokens = val.total_tokens;
            peak_date = Some(dk.clone());
        }
        if val.output_tokens > output_peak_tokens {
            output_peak_tokens = val.output_tokens;
            output_peak_date = Some(dk.clone());
        }
    }

    let today = Local::now().date_naive();
    let today_key = today.format("%Y-%m-%d").to_string();
    let dow = today.weekday().num_days_from_sunday() as i64;
    let week_start_key = (today - Duration::days(dow)).format("%Y-%m-%d").to_string();
    let month_prefix = &today_key[..7];
    let year_prefix = &today_key[..4];

    let mut today_tokens = 0u64;
    let mut this_week_tokens = 0u64;
    let mut this_month_tokens = 0u64;
    let mut this_year_tokens = 0u64;
    let mut output_today_tokens = 0u64;
    let mut output_this_week_tokens = 0u64;
    let mut output_this_month_tokens = 0u64;
    let mut output_this_year_tokens = 0u64;

    for (dk, val) in &daily_map {
        if dk == &today_key {
            today_tokens += val.total_tokens;
            output_today_tokens += val.output_tokens;
        }
        if dk.as_str() >= week_start_key.as_str() && dk.as_str() <= today_key.as_str() {
            this_week_tokens += val.total_tokens;
            output_this_week_tokens += val.output_tokens;
        }
        if dk.starts_with(month_prefix) {
            this_month_tokens += val.total_tokens;
            output_this_month_tokens += val.output_tokens;
        }
        if dk.starts_with(year_prefix) {
            this_year_tokens += val.total_tokens;
            output_this_year_tokens += val.output_tokens;
        }
    }

    let (longest_streak, current_streak) = compute_streaks(&daily_map, today);
    let daily = build_daily_grid(&daily_map, today);
    let weekly = build_weekly_series(&daily);
    let monthly = build_monthly_series(&daily_map, today);
    let cumulative = build_cumulative_series(&daily_map, &daily);

    let mut projects: Vec<ProjectUsage> = project_map
        .into_values()
        .map(|mut p| {
            p.estimated_cost_usd = (p.estimated_cost_usd * 100.0).round() / 100.0;
            p
        })
        .collect();
    projects.sort_by(|a, b| {
        b.estimated_cost_usd
            .partial_cmp(&a.estimated_cost_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.total_tokens.cmp(&a.total_tokens))
    });

    let mut models: Vec<ModelUsage> = model_map
        .into_values()
        .map(|mut m| {
            m.estimated_cost_usd = (m.estimated_cost_usd * 100.0).round() / 100.0;
            m
        })
        .collect();
    models.sort_by(|a, b| {
        b.estimated_cost_usd
            .partial_cmp(&a.estimated_cost_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut peak_hour = 0u32;
    let mut peak_hour_tokens = 0u64;
    for h in &hourly {
        if h.total_tokens > peak_hour_tokens {
            peak_hour_tokens = h.total_tokens;
            peak_hour = h.hour;
        }
    }
    let total_in_cache = input_tokens + cache_read_tokens;
    let cache_hit_rate = if total_in_cache > 0 {
        ((cache_read_tokens as f64 / total_in_cache as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let mut active_keys: Vec<&String> = daily_map.keys().collect();
    active_keys.sort();
    let first_active_date = active_keys.first().map(|s| (*s).clone());
    let last_active_date = active_keys.last().map(|s| (*s).clone());

    let profiles_meta = store
        .profiles
        .iter()
        .map(|p| ProfileMeta {
            id: p.id.clone(),
            is_main: p.is_main,
            display_name: p.display_name.clone(),
            handle: p.handle.clone(),
            initials: p.initials.clone(),
            avatar_data_url: p.avatar_data_url.clone(),
            chat_count: *profile_chat_counts.get(&p.id).unwrap_or(&0),
        })
        .collect();

    StatsPayload {
        generated_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        active_profile_id: active_profile.id.clone(),
        profile: active_profile,
        profiles: profiles_meta,
        summary: Summary {
            lifetime_tokens,
            peak_tokens,
            peak_date,
            output_peak_tokens,
            output_peak_date,
            longest_streak,
            current_streak,
            today_tokens,
            this_week_tokens,
            this_month_tokens,
            this_year_tokens,
            output_today_tokens,
            output_this_week_tokens,
            output_this_month_tokens,
            output_this_year_tokens,
            total_sessions: sessions.len(),
            total_steps,
            input_tokens,
            cache_read_tokens,
            output_tokens,
            cache_hit_rate,
            peak_hour,
            estimated_cost_usd: (estimated_cost_usd * 100.0).round() / 100.0,
            first_active_date,
            last_active_date,
        },
        daily,
        weekly,
        monthly,
        cumulative,
        hourly,
        models,
        projects,
        sessions,
    }
}

pub fn get_session_detail(session_id: &str, scan: &RawScan, store: &ProfileStore) -> Option<SessionDetail> {
    let s = scan.raw_sessions.iter().find(|item| item.id == session_id)?;
    let profile_id = get_effective_profile_id(&s.id, &scan.meta_map, store);
    Some(SessionDetail {
        id: s.id.clone(),
        root_id: s.root_id.clone(),
        profile_id,
        title: s.title.clone(),
        workspace: s.workspace.clone(),
        primary_model: s.primary_model.clone(),
        is_subagent: s.is_subagent,
        step_count: s.step_count,
        input_tokens: s.input_tokens,
        cache_read_tokens: s.cache_read_tokens,
        output_tokens: s.output_tokens,
        total_tokens: s.total_tokens,
        events: load_session_events_from_disk(s),
    })
}

pub fn build_compare_result(a: &str, b: &str, scan: &RawScan, store: &ProfileStore) -> CompareResult {
    let stats_a = build_stats_for_profile(Some(a), scan, store);
    let stats_b = build_stats_for_profile(Some(b), scan, store);
    CompareResult {
        a: CompareSide {
            profile: stats_a.profile,
            summary: stats_a.summary,
        },
        b: CompareSide {
            profile: stats_b.profile,
            summary: stats_b.summary,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_antigravity_sessions() {
        let mut cache = HashMap::new();
        let scan = scan_raw_sessions(&mut cache);
        let store = load_store();
        let stats = build_stats_for_profile(Some("main"), &scan, &store);
        assert!(stats.summary.total_sessions > 0);
        assert!(stats.summary.lifetime_tokens > 0);
        assert_eq!(stats.daily.len(), 53 * 7);
        assert_eq!(stats.monthly.len(), 12);
        assert_eq!(stats.hourly.len(), 24);
        assert!(!stats.models.is_empty());
        assert!(!stats.projects.is_empty());
        for w in stats.models.windows(2) {
            assert!(w[0].estimated_cost_usd >= w[1].estimated_cost_usd);
        }
        for w in stats.projects.windows(2) {
            assert!(w[0].estimated_cost_usd >= w[1].estimated_cost_usd);
        }
    }

    #[test]
    fn parses_claude_and_codex_sample_logs() {
        let tmp = std::env::temp_dir().join(format!("payload_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);

        let claude_file = tmp.join("claude_sample.jsonl");
        fs::write(
            &claude_file,
            concat!(
                "{\"type\":\"user\",\"timestamp\":\"2026-12-10T10:00:00Z\",\"cwd\":\"C:\\\\dev\\\\MyApp\",\"message\":{\"role\":\"user\",\"content\":\"Fix bug\"}}\n",
                "{\"type\":\"assistant\",\"timestamp\":\"2026-12-10T10:00:05Z\",\"cwd\":\"C:\\\\dev\\\\MyApp\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-sonnet-4-5\",\"usage\":{\"input_tokens\":1000,\"cache_read_input_tokens\":5000,\"cache_creation_input_tokens\":200,\"output_tokens\":400}}}\n"
            ),
        )
        .unwrap();
        let mut cache = HashMap::new();
        let claude = parse_claude_session_file("c1", &claude_file, "fallback", &mut cache).unwrap();
        assert_eq!(claude.detected_workspace, "MyApp");
        assert_eq!(claude.first_user_prompt, "Fix bug");
        assert_eq!(claude.input_tokens, 1200);
        assert_eq!(claude.cache_read_tokens, 5000);
        assert_eq!(claude.output_tokens, 400);
        assert!(claude.estimated_cost_usd > 0.0);

        let codex_file = tmp.join("codex_sample.jsonl");
        fs::write(
            &codex_file,
            concat!(
                "{\"timestamp\":\"2026-12-10T11:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"cwd\":\"C:\\\\dev\\\\CodexProj\",\"model\":\"gpt-5-codex\"}}\n",
                "{\"timestamp\":\"2026-12-10T11:00:01Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Refactor parser\"}}\n",
                "{\"timestamp\":\"2026-12-10T11:00:08Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"input_tokens\":10000,\"cached_input_tokens\":8000,\"output_tokens\":500}}}}\n"
            ),
        )
        .unwrap();
        let codex = parse_codex_session_file("x1", &codex_file, &mut cache).unwrap();
        assert_eq!(codex.detected_workspace, "CodexProj");
        assert_eq!(codex.first_user_prompt, "Refactor parser");
        assert_eq!(codex.input_tokens, 2000);
        assert_eq!(codex.cache_read_tokens, 8000);
        assert_eq!(codex.output_tokens, 500);
        assert!(codex.estimated_cost_usd > 0.0);

        let _ = fs::remove_dir_all(&tmp);
    }
}
