use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
    commands::{self, Command, Outcome},
    discord,
    discord_write::{self, Write, WriteMethod},
    host::{self, Platform},
    http,
    json::Value,
    log::{self, Level},
    settings::{self, Kind, Spec, SwitchSpec, Value as SettingValue},
    storage,
    ui::{self, Choice, Panel, PanelProgress, Place, UserPanel},
};

const PLUGIN_NAME: &str = "Mission Complete";
const PLUGIN_VERSION: &str = "1.0.5";
const GITHUB_URL: &str = "https://github.com/d4ruerk/Sunbird-Mission-Complete";
const DONATE_URL: &str = "https://ko-fi.com/d4ruerk";

const NITRO_3DAY_SKU_ID: &str = "1333912750274904064";
const NITRO_SKU_IDS: &[&str] = &[
    NITRO_3DAY_SKU_ID,
    "521847234246082599", // Nitro
    "521846918637420545", // Nitro Classic
    "978380684370378762", // Nitro Basic
];
const NITRO_3DAY_DEFAULT_ORB_PRICE: f64 = 1400.0;

const ONE_HOUR_MS: u64 = 60 * 60 * 1000;
const ONE_DAY_MS: u64 = 24 * ONE_HOUR_MS;
const NITRO_RENEW_THRESHOLD_MS: u64 = 12 * ONE_HOUR_MS;
const SCAN_INTERVAL_MIN_MS: u64 = 4 * 60 * 1000;
const SCAN_INTERVAL_MAX_MS: u64 = 7 * 60 * 1000;
const READY_SYNC_MIN_MS: u64 = 18_000;
const READY_SYNC_MAX_MS: u64 = 26_000;
const LOCAL_COMPLETE_GRACE_MS: u64 = 45_000;
const NITRO_INTERVAL_MIN_MS: u64 = 28 * 60 * 1000;
const NITRO_INTERVAL_MAX_MS: u64 = 37 * 60 * 1000;
const NITRO_REDEEM_COOLDOWN_MS: u64 = 60 * ONE_HOUR_MS;
const NITRO_ACTIVE_UNKNOWN_COOLDOWN_MS: u64 = 6 * ONE_HOUR_MS;
const NITRO_RETRY_COOLDOWN_MS: u64 = 15 * 60 * 1000;
const SKIPPED_TTL_MS: u64 = 6 * ONE_HOUR_MS;
// Avoid hammering Discord endpoints that already asked for a CAPTCHA.
const MANUAL_ACTION_TTL_MS: u64 = 12 * ONE_HOUR_MS;
const CIRCUIT_BREAKER_MS: u64 = 15 * 60 * 1000;
const VIDEO_MAX_STEP_SEC: f64 = 10.0;
const MAX_STALLED_UPDATES: u32 = 6;
const MAX_CONSECUTIVE_ERRORS: u32 = 4;
const PROGRESS_TICK_MS: u64 = 250;
const IDLE_TICK_MS: u64 = 1_000;
const SUSPEND_JUMP_THRESHOLD_MS: u64 = 15_000;

const NEXT_QUEST_DELAY_MIN_MS: u64 = 1_000;
const NEXT_QUEST_DELAY_MAX_MS: u64 = 8_000;

const PANEL_ROW_NBSP_WIDTH: f64 = 100.0;

const TAG_SCAN_LOOP: u32 = 1;
const TAG_NITRO_LOOP: u32 = 2;
const TAG_CMD_FINISH: u32 = 3;
const TAG_RUN_QUEST: u32 = 4;
const TAG_QUICK_SCAN: u32 = 7;
const TAG_READY_SYNC_LOOP: u32 = 8;

const VIDEO_TASKS_DESKTOP_SAFE: &[&str] = &["WATCH_VIDEO", "WATCH_VIDEO_ON_DESKTOP", "WATCH_VIDEO_ON_MOBILE"];
const VIDEO_TASKS_DESKTOP_ALL: &[&str] = &["WATCH_VIDEO", "WATCH_VIDEO_ON_DESKTOP", "WATCH_VIDEO_ON_MOBILE"];
const VIDEO_TASKS_MOBILE: &[&str] = &["WATCH_VIDEO_ON_MOBILE", "WATCH_VIDEO", "WATCH_VIDEO_ON_DESKTOP"];
const GAME_TASKS_DESKTOP_SAFE: &[&str] = &["PLAY_ON_DESKTOP", "PLAY_ON_DESKTOP_V2"];
const GAME_TASKS_DESKTOP_ALL: &[&str] = &["PLAY_ON_DESKTOP", "PLAY_ON_DESKTOP_V2", "PLAY_ACTIVITY"];
const UNSUPPORTED_REQUIRED_TASKS: &[&str] = &[
    "PLAY_ON_PLAYSTATION",
    "PLAY_ON_XBOX",
    "ACHIEVEMENT_IN_GAME",
    "ACHIEVEMENT_IN_ACTIVITY",
    "STREAM_ON_DESKTOP",
];

#[derive(Clone)]
struct TaskInfo {
    kind: &'static str, // "video" or "game"
    task_type: String,
    target: f64,
    current: f64,
    app_id: Option<String>,
}

#[derive(Clone)]
struct QuestJob {
    quest_id: String,
    title: String,
    task: TaskInfo,
    orb_reward: u64,
    is_orb: bool,
    enrolled: bool,
    traffic_metadata_sealed: Option<String>,
    claim_platform: u32,
    expires_at_ms: Option<u64>,
    starts_at_ms: Option<u64>,
    rewards_expire_at_ms: Option<u64>,
    manual: bool,
    stagger_ms: u64,
    epoch: u64,
}

#[derive(Clone)]
struct ActiveQuestView {
    quest_id: String,
    title: String,
    kind: &'static str,
    current: f64,
    target: f64,
    orb_reward: u64,
    started_at_ms: u64,
    last_rendered_sec: u64,
    last_rendered_pct: u32,
}

#[derive(Clone)]
struct ReadyQuestInfo {
    quest_id: String,
    title: String,
    kind: Option<&'static str>,
    orb_reward: u64,
    completed_at_ms: u64,
    needs_captcha: bool,
}

struct QuestCandidate {
    job: QuestJob,
    priority_tier: u8, // 0 = started with progress, 1 = enrolled, 2 = not started
    progress_ratio: f64,
    expires_sort: u64,
}

struct ClaimMeta {
    quest_id: String,
    title: String,
    traffic_metadata_sealed: Option<String>,
    claim_platform: u32,
    rewards_expire_at_ms: Option<u64>,
    orb_reward: u64,
    is_orb: bool,
}

struct PluginState {
    rng: u64,
    account_epoch: u64,
    scan_epoch: Option<u64>,
    rescan_requested: bool,
    next_job_id: u64,
    pending_jobs: HashMap<u64, QuestJob>,
    active_ids: HashSet<String>,
    active_videos: HashSet<String>,
    active_games: HashSet<String>,
    active_progress: HashMap<String, ActiveQuestView>,
    skipped: HashMap<String, u64>,
    manual_enroll: HashMap<String, u64>,
    manual_claim: HashMap<String, u64>,
    // Completed, NOT yet claimed, and reward not expired. Single source of truth for
    // `Accumulated: +Y (N)`, and the latest unclaimed quest button target.
    ready_to_claim: HashMap<String, ReadyQuestInfo>,
    // Recently completed locally so a slightly stale `/quests/@me` snapshot never wipes them.
    locally_completed_at: HashMap<String, u64>,
    // Quests blocked on enroll CAPTCHA: quest_id -> (title, flagged_at_ms).
    enroll_captcha_quests: HashMap<String, (String, u64)>,
    nitro_check_epoch: Option<u64>,
    nitro_captcha_pending: bool,
    ready_sync_scheduled: bool,
    total_orbs: Option<u64>,
    global_cooldown_until: u64,
    circuit_breaker_until: u64,
    consecutive_429: u32,
    enrollment_blocked_until: u64,
    picker_open: bool,
    finish_cmd: Option<Command>,
    user_panel: Option<UserPanel>,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            rng: 0x9E37_79B9_7F4A_7C15,
            account_epoch: 1,
            scan_epoch: None,
            rescan_requested: false,
            next_job_id: 1,
            pending_jobs: HashMap::new(),
            active_ids: HashSet::new(),
            active_videos: HashSet::new(),
            active_games: HashSet::new(),
            active_progress: HashMap::new(),
            skipped: HashMap::new(),
            manual_enroll: HashMap::new(),
            manual_claim: HashMap::new(),
            ready_to_claim: HashMap::new(),
            locally_completed_at: HashMap::new(),
            enroll_captcha_quests: HashMap::new(),
            nitro_check_epoch: None,
            nitro_captcha_pending: false,
            ready_sync_scheduled: false,
            total_orbs: None,
            global_cooldown_until: 0,
            circuit_breaker_until: 0,
            consecutive_429: 0,
            enrollment_blocked_until: 0,
            picker_open: false,
            finish_cmd: None,
            user_panel: None,
        }
    }
}

thread_local! {
    static STATE: RefCell<PluginState> = RefCell::new(PluginState::default());
}

fn log_info(msg: &str) {
    log::write(Level::Info, &format!("[{PLUGIN_NAME}] {msg}"));
}

fn log_warn(msg: &str) {
    log::write(Level::Warn, &format!("[{PLUGIN_NAME}] {msg}"));
}

fn now_ms() -> u64 {
    host::now()
}

fn is_mobile() -> bool {
    matches!(host::running_on(), Platform::Android | Platform::Ios)
}

fn quest_location() -> u32 {
    if is_mobile() { 12 } else { 11 }
}

fn current_epoch() -> u64 {
    STATE.with(|s| s.borrow().account_epoch)
}

fn is_epoch_active(epoch: u64) -> bool {
    STATE.with(|s| s.borrow().account_epoch == epoch)
}

fn is_circuit_breaker_open() -> bool {
    let now = now_ms();
    STATE.with(|s| s.borrow().circuit_breaker_until > now)
}

fn next_rand_u64() -> u64 {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let mut x = st.rng ^ now_ms().wrapping_mul(0xBF58_476D_1CE4_E5B9);
        if x == 0 {
            x = 0x94D0_49BB_1331_11EB;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        st.rng = x;
        x
    })
}

fn rand_f64() -> f64 {
    ((next_rand_u64() >> 11) as f64) / ((1u64 << 53) as f64)
}

fn rand_between(min: f64, max: f64) -> f64 {
    if max <= min {
        return min;
    }
    min + rand_f64() * (max - min)
}

/// Box-Muller Gaussian delay clamped to [min_ms, max_ms].
fn human_delay_ms(min_ms: u64, max_ms: u64) -> u64 {
    if max_ms <= min_ms {
        return min_ms;
    }
    let u1 = rand_f64().max(1e-7);
    let u2 = rand_f64();
    let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
    let mean = (min_ms as f64 + max_ms as f64) / 2.0;
    let std_dev = (max_ms as f64 - min_ms as f64) / 5.0;
    (mean + z * std_dev).clamp(min_ms as f64, max_ms as f64).round() as u64
}

fn generate_uuid_v4() -> String {
    let mut b = [0u8; 16];
    let r1 = next_rand_u64().to_le_bytes();
    let r2 = next_rand_u64().to_le_bytes();
    b[..8].copy_from_slice(&r1);
    b[8..].copy_from_slice(&r2);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn setting_bool(key: &str, default: bool) -> bool {
    match settings::get(key) {
        SettingValue::Switch(v) => v,
        _ => default,
    }
}

fn ban_prevention_enabled() -> bool {
    setting_bool("banPrevention", true)
}

fn watch_and_play_enabled() -> bool {
    setting_bool("watchAndPlay", true)
}

fn auto_nitro_enabled() -> bool {
    setting_bool("autoNitro", false)
}

fn orbs_only_enabled() -> bool {
    setting_bool("orbsOnly", true)
}

fn concurrency_limits() -> (usize, usize, usize) {
    // (max_total, max_videos, max_games)
    if ban_prevention_enabled() {
        (2, 1, 1)
    } else {
        (3, 1, 2)
    }
}

fn json_field(value: &Value, path: &[&str]) -> Option<Value> {
    let (first, rest) = path.split_first()?;
    let next = value.get(first)?;
    if rest.is_empty() {
        Some(next)
    } else {
        json_field(&next, rest)
    }
}

fn json_text(value: &Value, path: &[&str]) -> Option<String> {
    json_field(value, path)?
        .text()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn json_f64(value: &Value, path: &[&str]) -> Option<f64> {
    let v = json_field(value, path)?;
    v.number()
        .or_else(|| v.text().and_then(|s| s.parse::<f64>().ok()))
        .filter(|n| n.is_finite())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Parses ISO-8601 UTC timestamps (YYYY-MM-DDTHH:MM:SS[.fff][Z|+HH:MM|-HH:MM]) to epoch ms.
fn parse_iso_ms(s: &str) -> Option<u64> {
    let bytes = s.trim().as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let parse_i64 = |range: std::ops::Range<usize>| -> Option<i64> {
        let slice = bytes.get(range)?;
        if !slice.iter().all(|b| b.is_ascii_digit()) {
            return None;
        }
        std::str::from_utf8(slice).ok()?.parse::<i64>().ok()
    };
    let year = parse_i64(0..4)?;
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let month = parse_i64(5..7)?;
    let day = parse_i64(8..10)?;
    let hour = parse_i64(11..13)?;
    let min = parse_i64(14..16)?;
    let sec = parse_i64(17..19)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=60).contains(&sec)
    {
        return None;
    }

    // Howard Hinnant civil-from-days inverse
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = month;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    let mut total_ms = ((days * 86_400) + hour * 3_600 + min * 60 + sec.min(59)) * 1_000;

    let mut idx = 19;
    if idx < bytes.len() && bytes[idx] == b'.' {
        idx += 1;
        let start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        let frac = std::str::from_utf8(&bytes[start..idx]).unwrap_or("");
        let mut ms = 0i64;
        for (i, ch) in frac.chars().take(3).enumerate() {
            ms += (ch as i64 - '0' as i64) * 10i64.pow(2 - i as u32);
        }
        total_ms += ms;
    }

    if idx < bytes.len() && (bytes[idx] == b'+' || bytes[idx] == b'-') {
        let sign = if bytes[idx] == b'+' { 1i64 } else { -1i64 };
        idx += 1;
        if idx + 2 <= bytes.len() {
            let tz_h = parse_i64(idx..idx + 2).unwrap_or(0).clamp(0, 23);
            idx += 2;
            if idx < bytes.len() && bytes[idx] == b':' {
                idx += 1;
            }
            let tz_m = if idx + 2 <= bytes.len() {
                parse_i64(idx..idx + 2).unwrap_or(0).clamp(0, 59)
            } else {
                0
            };
            total_ms -= sign * (tz_h * 3_600 + tz_m * 60) * 1_000;
        }
    }

    if total_ms >= 0 {
        Some(total_ms as u64)
    } else {
        None
    }
}

fn sanitize_single_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let clean = sanitize_single_line(s);
    if max_chars == 0 {
        return String::new();
    }
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let mut out: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('…');
    out
}

fn target_display_sec(target: f64) -> u64 {
    target.max(0.0).round() as u64
}

fn progress_display_sec(current: f64, target: f64) -> u64 {
    let end_sec = target_display_sec(target);
    if end_sec == 0 {
        return 0;
    }
    if current >= target - 0.05 {
        return end_sec;
    }
    (current.max(0.0).floor() as u64).min(end_sec)
}

fn progress_display_pct(current: f64, target: f64) -> u32 {
    if target <= 0.0 {
        return 0;
    }
    if current >= target - 0.05 {
        return 100;
    }
    let ratio = (current / target).clamp(0.0, 1.0);
    ((ratio * 100.0).floor() as u32).min(99)
}

fn format_seconds(total: u64) -> String {
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

fn open_external_url(url: &str) {
    if !url.starts_with("https://") {
        log_warn(&format!("Blocked invalid external URL: {url}"));
        return;
    }
    if http::open_url(url).is_ok() {
        return;
    }
    if ui::open_url(url).is_ok() {
        return;
    }
    log_warn(&format!("Failed to open URL: {url}"));
    ui::toast(&format!("Could not open link: {url}"));
}

/// Opens a Discord route directly inside the native Discord desktop client via `discord://-/`
/// without launching an external browser, falling back to the web URL only if unavailable.

fn latest_unclaimed_quest(st: &PluginState) -> Option<&ReadyQuestInfo> {
    st.ready_to_claim.values().max_by(|a, b| {
        a.completed_at_ms
            .cmp(&b.completed_at_ms)
            .then_with(|| a.quest_id.cmp(&b.quest_id))
    })
}

fn latest_enroll_captcha_quest(st: &PluginState) -> Option<(&String, &String)> {
    st.enroll_captcha_quests
        .iter()
        .max_by(|(id_a, (_, ts_a)), (id_b, (_, ts_b))| ts_a.cmp(ts_b).then_with(|| id_a.cmp(id_b)))
        .map(|(id, (title, _))| (id, title))
}

fn quest_kind_icon(kind: Option<&'static str>) -> &'static str {
    match kind {
        Some("video") => "🎬",
        Some("game") => "🎮",
        _ => "🎁",
    }
}

fn char_width_nbsp(c: char) -> f64 {
    if matches!(c, '\u{200B}'..='\u{200D}' | '\u{FE0E}' | '\u{FE0F}' | '\u{FEFF}') {
        0.0
    } else if c == ' ' || c == '\u{00A0}' {
        1.0
    } else if matches!(c, 'i' | 'l' | 'j' | 'I' | '|' | '!' | '.' | ',' | ';' | ':' | '\'' | '`' | '\u{2018}' | '\u{2019}') {
        1.25
    } else if matches!(c, 'r' | 't' | 'f' | '(' | ')' | '-' | '/' | '"' | '\u{201C}' | '\u{201D}') {
        1.70
    } else if c == '…' {
        2.40
    } else if matches!(c, '\u{2013}' | '\u{2014}') {
        2.50
    } else if matches!(c, 'w' | 'm' | 'W' | 'M' | '@') {
        3.45
    } else if matches!(c, 'Q' | 'G' | 'O' | 'D' | 'H' | 'N' | 'U' | '%' | '#' | '&') {
        3.05
    } else if c.is_ascii_uppercase() {
        2.75
    } else if c.is_ascii_digit() {
        2.40
    } else if c.is_ascii() {
        2.35
    } else if (c as u32) >= 0x2600 {
        5.60
    } else {
        2.35
    }
}

fn visual_width_nbsp(s: &str) -> f64 {
    s.chars().map(char_width_nbsp).sum()
}

fn truncate_to_nbsp_width(text: &str, max_width: f64) -> String {
    if visual_width_nbsp(text) <= max_width {
        return text.to_owned();
    }
    let ellipsis_w = 2.4;
    let limit = (max_width - ellipsis_w).max(8.0);
    let mut out = String::new();
    let mut w = 0.0;
    for ch in text.chars() {
        let cw = char_width_nbsp(ch);
        if w + cw > limit {
            break;
        }
        out.push(ch);
        w += cw;
    }
    format!("{}…", out.trim_end())
}

fn format_panel_row(icon: &str, title: &str, right_badge: &str) -> String {
    let clean_title = sanitize_single_line(title);
    let icon_prefix = format!("{icon} ");
    let icon_w = visual_width_nbsp(&icon_prefix);
    let right_w = visual_width_nbsp(right_badge);
    let max_title_w = (PANEL_ROW_NBSP_WIDTH - icon_w - right_w - 2.0).max(12.0);
    let short_title = truncate_to_nbsp_width(&clean_title, max_title_w);
    let left = format!("{icon_prefix}{short_title}");
    let left_w = visual_width_nbsp(&left);
    let pad = ((PANEL_ROW_NBSP_WIDTH - left_w - right_w).round() as isize).max(2) as usize;
    let spacer: String = std::iter::repeat('\u{00A0}').take(pad).collect();
    format!("{left}{spacer}{right_badge}")
}

fn format_orbs_subtitle(obtainable_orbs: Option<u64>, pending_orbs: u64, ready_count: usize) -> String {
    match obtainable_orbs {
        Some(orbs) => format!("Obtainable: +{orbs} - Accumulated: +{pending_orbs} ({ready_count})"),
        None => format!("Obtainable: ? - Accumulated: +{pending_orbs} ({ready_count})"),
    }
}

fn sorted_active_quests(st: &PluginState) -> Vec<ActiveQuestView> {
    let mut list: Vec<ActiveQuestView> = st.active_progress.values().cloned().collect();
    list.sort_by(|a, b| {
        let a_video = a.kind == "video";
        let b_video = b.kind == "video";
        match b_video.cmp(&a_video) {
            Ordering::Equal => {
                let a_ratio = if a.target > 0.0 { a.current / a.target } else { 0.0 };
                let b_ratio = if b.target > 0.0 { b.current / b.target } else { 0.0 };
                b_ratio
                    .partial_cmp(&a_ratio)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| a.started_at_ms.cmp(&b.started_at_ms))
                    .then_with(|| a.quest_id.cmp(&b.quest_id))
            }
            other => other,
        }
    });
    list
}

fn build_user_panel(st: &PluginState) -> Option<Panel> {
    let ready_count = st.ready_to_claim.len();
    // Orbs accumulated from completed-but-unclaimed quests; updates dynamically on claim.
    let pending_orbs: u64 = st.ready_to_claim.values().map(|q| q.orb_reward).sum();
    let latest_unclaimed = latest_unclaimed_quest(st);
    let has_claim_captcha = st.ready_to_claim.values().any(|q| q.needs_captcha);
    let latest_enroll_captcha = latest_enroll_captcha_quest(st);

    let active_list = sorted_active_quests(st);
    if let Some(primary) = active_list.first() {
        let progress = if active_list.len() == 1 {
            let ratio = if primary.target > 0.0 {
                (primary.current / primary.target).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cur_sec = progress_display_sec(primary.current, primary.target);
            let end_sec = target_display_sec(primary.target);
            Some(PanelProgress {
                value: ratio as f32,
                start: format_seconds(cur_sec),
                end: format_seconds(end_sec),
            })
        } else {
            None
        };

        let title = active_list
            .iter()
            .map(|q| {
                let pct = progress_display_pct(q.current, q.target);
                format_panel_row(quest_kind_icon(Some(q.kind)), &q.title, &format!("{pct}%"))
            })
            .collect::<Vec<_>>()
            .join("\n");

        let obtainable_sum: u64 = active_list.iter().map(|q| q.orb_reward).sum();
        let obtainable_orbs = if obtainable_sum > 0 { Some(obtainable_sum) } else { None };
        let subtitle = format_orbs_subtitle(obtainable_orbs, pending_orbs, ready_count);

        let buttons = Vec::new();

        return Some(Panel {
            image: None,
            title,
            subtitle,
            progress,
            buttons,
        });
    }

    if let Some(latest) = latest_unclaimed {
        let obtainable_orbs = if latest.orb_reward > 0 { Some(0) } else { None };
        let subtitle = format_orbs_subtitle(obtainable_orbs, pending_orbs, ready_count);
        let icon = quest_kind_icon(latest.kind);
        if latest.needs_captcha || has_claim_captcha {
            return Some(Panel {
                image: None,
                title: format_panel_row(icon, &latest.title, "CAPTCHA"),
                subtitle,
                progress: None,
                buttons: Vec::new(),
            });
        }
        return Some(Panel {
            image: None,
            title: format_panel_row(icon, &latest.title, "100%"),
            subtitle,
            progress: None,
            buttons: Vec::new(),
        });
    }

    if let Some((_, enroll_title)) = latest_enroll_captcha {
        return Some(Panel {
            image: None,
            title: format_panel_row("🔒", enroll_title, "CAPTCHA"),
            subtitle: "Manual enrollment required".to_owned(),
            progress: None,
            buttons: Vec::new(),
        });
    }

    if st.nitro_captcha_pending {
        let subtitle = match st.total_orbs {
            Some(total) => format!("Orbs: {total} - Manual claim"),
            None => "Manual claim required".to_owned(),
        };
        return Some(Panel {
            image: None,
            title: format_panel_row("✨", "Auto-Nitro", "CAPTCHA"),
            subtitle,
            progress: None,
            buttons: Vec::new(),
        });
    }

    None
}

fn refresh_user_panel() {
    STATE.with(|s| {
        let st = s.borrow();
        let Some(panel_handle) = &st.user_panel else {
            return;
        };
        let snapshot = build_user_panel(&st);
        panel_handle.update(snapshot.as_ref());
    });
}

fn ensure_ready_sync_loop(epoch: u64) {
    let should_start = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != epoch || st.ready_sync_scheduled {
            return false;
        }
        if st.ready_to_claim.is_empty() && st.enroll_captcha_quests.is_empty() {
            return false;
        }
        st.ready_sync_scheduled = true;
        true
    });
    if should_start {
        host::defer(TAG_READY_SYNC_LOOP, epoch);
    }
}

struct ApiResult {
    ok: bool,
    status: u16,
    data: Option<Value>,
    captcha_required: bool,
    unauthorized: bool,
    forbidden: bool,
}

fn is_captcha_payload(data: &Option<Value>) -> bool {
    let Some(v) = data else {
        return false;
    };
    v.get("captcha_key").is_some()
        || v.get("captcha_sitekey").is_some()
        || v.get("captcha_service").is_some()
}

fn read_retry_after_ms(data: &Option<Value>, attempt: u32) -> u64 {
    if let Some(v) = data {
        if let Some(sec) = json_f64(v, &["retry_after"]) {
            let clamped = sec.clamp(1.0, 3600.0);
            return (clamped * 1000.0) as u64 + human_delay_ms(1200, 3200);
        }
    }
    let exp = (attempt + 1).min(5);
    ((1u64 << exp) * 5_000).min(120_000) + human_delay_ms(1200, 3200)
}

/// Wall-clock resilient sleep that handles OS suspend/minimize without double-sleeping
/// or spinning if the clock steps backward.
async fn sleep_ms(ms: u64) {
    if ms == 0 {
        return;
    }
    let started = now_ms();
    let deadline = started.saturating_add(ms);
    let mut fallback_remaining = ms;
    loop {
        let now = now_ms();
        if now >= deadline || fallback_remaining == 0 {
            break;
        }
        let by_clock = deadline.saturating_sub(now);
        let remaining = by_clock.min(fallback_remaining);
        let slice = remaining.min(30_000);
        host::sleep(slice as u32).await;
        fallback_remaining = fallback_remaining.saturating_sub(slice);
    }
}

/// Sleeps smoothly while monotonically updating the active quest progress displayed
/// in the User Panel (redrawing only when the integer second or percentage changes).
/// Uses 1s ticks during idle startup waits and 250ms ticks during active interpolation,
/// aborts promptly on disable/account switch, and adds a settle delay after OS suspend.
async fn sleep_quest_tick(
    quest_id: &str,
    total_ms: u64,
    start_val: f64,
    end_val: f64,
    target: f64,
    manual: bool,
    epoch: u64,
) -> bool {
    if total_ms == 0 {
        return true;
    }
    let started = now_ms();
    let deadline = started.saturating_add(total_ms);
    let tick_cap = if end_val > start_val {
        PROGRESS_TICK_MS
    } else {
        IDLE_TICK_MS
    };
    let mut wake_jump_detected = false;

    loop {
        if !is_epoch_active(epoch) || (!manual && !watch_and_play_enabled()) {
            return false;
        }
        let before = now_ms();
        if before >= deadline {
            break;
        }
        let step = (deadline - before).min(tick_cap);
        host::sleep(step as u32).await;

        if !is_epoch_active(epoch) || (!manual && !watch_and_play_enabled()) {
            return false;
        }
        let after = now_ms();
        if after.saturating_sub(before) > SUSPEND_JUMP_THRESHOLD_MS {
            wake_jump_detected = true;
        }

        if end_val > start_val {
            let elapsed_frac =
                ((after.saturating_sub(started)) as f64 / total_ms as f64).clamp(0.0, 1.0);
            let smooth = (start_val + (end_val - start_val) * elapsed_frac)
                .max(0.0)
                .min(target);
            update_active_progress(quest_id, smooth);
        }
    }

    if wake_jump_detected {
        // Give Discord's network stack / gateway a brief moment to settle after OS resume.
        let settle = human_delay_ms(2000, 4000);
        sleep_ms(settle).await;
        if !is_epoch_active(epoch) || (!manual && !watch_and_play_enabled()) {
            return false;
        }
    }
    true
}

fn update_active_progress(quest_id: &str, current: f64) {
    let should_refresh = STATE.with(|s| {
        let mut st = s.borrow_mut();
        let multi_active = st.active_progress.len() > 1;
        let Some(entry) = st.active_progress.get_mut(quest_id) else {
            return false;
        };
        // Never allow the displayed progress to move backward or panic if target <= current.
        let next = current.max(entry.current).min(entry.target).max(0.0);
        entry.current = next;

        let new_sec = progress_display_sec(next, entry.target);
        let new_pct = progress_display_pct(next, entry.target);
        let changed = if multi_active {
            new_pct != entry.last_rendered_pct
        } else {
            new_sec != entry.last_rendered_sec || new_pct != entry.last_rendered_pct
        };
        if changed {
            entry.last_rendered_sec = new_sec;
            entry.last_rendered_pct = new_pct;
            return true;
        }
        false
    });
    if should_refresh {
        refresh_user_panel();
    }
}

async fn discord_request(method: Option<WriteMethod>, path: &str, body: Option<String>, retries: u32) -> ApiResult {
    for attempt in 0..=retries {
        let (breaker_open, cooldown_wait) = STATE.with(|s| {
            let st = s.borrow();
            let now = now_ms();
            let breaker = st.circuit_breaker_until > now;
            let wait = if !breaker && st.global_cooldown_until > now {
                st.global_cooldown_until - now + 500
            } else {
                0
            };
            (breaker, wait)
        });
        if breaker_open {
            return ApiResult {
                ok: false,
                status: 429,
                data: None,
                captcha_required: false,
                unauthorized: false,
                forbidden: false,
            };
        }
        if cooldown_wait > 0 {
            sleep_ms(cooldown_wait.min(65_000)).await;
            if is_circuit_breaker_open() {
                return ApiResult {
                    ok: false,
                    status: 429,
                    data: None,
                    captcha_required: false,
                    unauthorized: false,
                    forbidden: false,
                };
            }
        }

        let res = match method {
            None => discord::get(path.to_owned()).await,
            Some(m) => {
                discord_write::send(Write {
                    method: m,
                    path: path.to_owned(),
                    body: body.clone(),
                })
                .await
            }
        };

        let Ok(resp) = res else {
            if attempt < retries {
                let exp = attempt.min(4);
                let backoff = ((1u64 << exp) * 2_500).min(30_000) + human_delay_ms(400, 1400);
                sleep_ms(backoff).await;
                continue;
            }
            return ApiResult {
                ok: false,
                status: 0,
                data: None,
                captcha_required: false,
                unauthorized: false,
                forbidden: false,
            };
        };

        let status = resp.status;
        let data = if status == 204 {
            None
        } else {
            let txt = resp.body.trim();
            if txt.starts_with('{') || txt.starts_with('[') {
                Value::parse(txt)
            } else {
                None
            }
        };

        if (200..300).contains(&status) {
            STATE.with(|s| s.borrow_mut().consecutive_429 = 0);
            return ApiResult {
                ok: true,
                status,
                data,
                captcha_required: false,
                unauthorized: false,
                forbidden: false,
            };
        }

        if is_captcha_payload(&data) {
            return ApiResult {
                ok: false,
                status,
                data,
                captcha_required: true,
                unauthorized: false,
                forbidden: false,
            };
        }

        if status == 429 {
            let wait = read_retry_after_ms(&data, attempt);
            let breaker_jitter = human_delay_ms(15_000, 180_000);
            let trip_breaker = STATE.with(|s| {
                let mut st = s.borrow_mut();
                st.consecutive_429 += 1;
                let now = now_ms();
                st.global_cooldown_until = st.global_cooldown_until.max(now + wait);
                if st.consecutive_429 >= 3 || wait >= 60_000 {
                    st.circuit_breaker_until = now + CIRCUIT_BREAKER_MS + breaker_jitter;
                    st.consecutive_429 = 0;
                    true
                } else {
                    false
                }
            });
            if trip_breaker {
                log_warn("Sustained rate limit (429). Circuit breaker tripped.");
                return ApiResult {
                    ok: false,
                    status,
                    data,
                    captcha_required: false,
                    unauthorized: false,
                    forbidden: false,
                };
            }
            if attempt < retries {
                sleep_ms(wait.min(65_000)).await;
                continue;
            }
        }

        if status == 401 || status == 403 {
            return ApiResult {
                ok: false,
                status,
                data,
                captcha_required: false,
                unauthorized: status == 401,
                forbidden: status == 403,
            };
        }

        if status >= 500 && attempt < retries {
            let exp = attempt.min(4);
            let backoff = ((1u64 << exp) * 3_000).min(60_000) + human_delay_ms(600, 1800);
            sleep_ms(backoff).await;
            continue;
        }

        return ApiResult {
            ok: false,
            status,
            data,
            captcha_required: false,
            unauthorized: false,
            forbidden: false,
        };
    }

    ApiResult {
        ok: false,
        status: 0,
        data: None,
        captcha_required: false,
        unauthorized: false,
        forbidden: false,
    }
}

fn quest_title(quest: &Value) -> String {
    json_text(quest, &["config", "messages", "quest_name"])
        .or_else(|| json_text(quest, &["config", "messages", "game_title"]))
        .or_else(|| json_text(quest, &["config", "application", "name"]))
        .unwrap_or_else(|| {
            let id = json_text(quest, &["id"]).unwrap_or_else(|| "?".to_owned());
            format!("Quest {id}")
        })
}

fn quest_orb_reward(quest: &Value) -> u64 {
    let Some(rewards) = json_field(quest, &["config", "rewards_config", "rewards"]) else {
        return 0;
    };
    let mut total = 0.0f64;
    for r in rewards.items() {
        let is_vc_type = r.get("type").and_then(|t| t.integer()) == Some(4)
            || json_text(&r, &["type"]).is_some_and(|t| t.eq_ignore_ascii_case("VIRTUAL_CURRENCY"));
        let qty = json_f64(&r, &["orb_quantity"])
            .or_else(|| json_f64(&r, &["premium_orb_quantity"]))
            .or_else(|| if is_vc_type { json_f64(&r, &["quantity"]) } else { None })
            .unwrap_or(0.0);
        if qty > 0.0 {
            total += qty;
        }
    }
    total.round().max(0.0) as u64
}

fn is_orb_quest(quest: &Value) -> bool {
    if quest_orb_reward(quest) > 0 {
        return true;
    }
    let Some(rewards) = json_field(quest, &["config", "rewards_config", "rewards"]) else {
        return false;
    };
    rewards.items().iter().any(|r| {
        r.get("type").and_then(|t| t.integer()) == Some(4)
            || json_text(r, &["type"]).is_some_and(|t| t.eq_ignore_ascii_case("VIRTUAL_CURRENCY"))
    })
}

fn claim_platform(quest: &Value) -> u32 {
    if is_orb_quest(quest) {
        return 0;
    }
    if let Some(platforms) = json_field(quest, &["config", "rewards_config", "platforms"]) {
        for p in platforms.items() {
            if let Some(n) = p.integer() {
                if n >= 0 {
                    return n as u32;
                }
            }
        }
    }
    0
}

fn extract_progress_value(root: &Value, task_type: &str) -> Option<f64> {
    json_f64(root, &["progress", task_type, "value"])
        .or_else(|| json_f64(root, &["progress", task_type]))
        .map(|v| v.max(0.0))
}

fn extract_video_progress_value(root: &Value, task_type: &str) -> Option<f64> {
    if let Some(v) = extract_progress_value(root, task_type) {
        return Some(v);
    }
    for &fallback in VIDEO_TASKS_DESKTOP_ALL {
        if fallback != task_type {
            if let Some(v) = extract_progress_value(root, fallback) {
                return Some(v);
            }
        }
    }
    None
}

fn is_video_completed_in_status(root: &Value, task_type: &str) -> bool {
    if json_text(root, &["completed_at"]).is_some()
        || json_text(root, &["progress", task_type, "completed_at"]).is_some()
    {
        return true;
    }
    VIDEO_TASKS_DESKTOP_ALL
        .iter()
        .any(|&t| t != task_type && json_text(root, &["progress", t, "completed_at"]).is_some())
}

fn extract_game_progress_value(root: &Value, task_type: &str) -> Option<f64> {
    if let Some(v) = extract_progress_value(root, task_type) {
        return Some(v);
    }
    for &fallback in GAME_TASKS_DESKTOP_ALL {
        if fallback != task_type {
            if let Some(v) = extract_progress_value(root, fallback) {
                return Some(v);
            }
        }
    }
    None
}

fn is_game_completed_in_status(root: &Value, task_type: &str) -> bool {
    if json_text(root, &["completed_at"]).is_some()
        || json_text(root, &["progress", task_type, "completed_at"]).is_some()
    {
        return true;
    }
    GAME_TASKS_DESKTOP_ALL
        .iter()
        .any(|&t| t != task_type && json_text(root, &["progress", t, "completed_at"]).is_some())
}

fn task_progress(quest: &Value, task_type: &str) -> f64 {
    json_field(quest, &["user_status"])
        .and_then(|us| extract_progress_value(&us, task_type))
        .unwrap_or(0.0)
}

fn is_task_done(quest: &Value, task_type: &str, target: f64) -> bool {
    if json_text(quest, &["user_status", "progress", task_type, "completed_at"]).is_some() {
        return true;
    }
    task_progress(quest, task_type) >= target
}

fn quest_primary_kind(quest: &Value) -> Option<&'static str> {
    let tasks = json_field(quest, &["config", "task_config_v2", "tasks"])
        .or_else(|| json_field(quest, &["config", "task_config", "tasks"]))?;
    for &t in VIDEO_TASKS_DESKTOP_ALL {
        if json_f64(&tasks, &[t, "target"]).is_some_and(|n| n > 0.0) {
            return Some("video");
        }
    }
    for &t in GAME_TASKS_DESKTOP_ALL {
        if json_f64(&tasks, &[t, "target"]).is_some_and(|n| n > 0.0) {
            return Some("game");
        }
    }
    None
}

/// Selects the best incomplete task for a quest while avoiding impossible
/// client-platform mismatches (e.g. mobile-only video tasks on Desktop or
/// desktop-only game tasks on Mobile, and spoofed `PLAY_ACTIVITY` when Ban Prevention is ON).
/// Returns true when a quest cannot be completed on PC without a linked console
/// (e.g. console-only `PLAY_ON_PLAYSTATION` / `PLAY_ON_XBOX` quests showing "Collega console")
/// or when `join_operator == "and"` mandates an incomplete console/unsupported task.
fn is_console_only_or_unsupported_quest(quest: &Value) -> bool {
    let Some(tasks) = json_field(quest, &["config", "task_config_v2", "tasks"])
        .or_else(|| json_field(quest, &["config", "task_config", "tasks"]))
    else {
        return true;
    };

    let has_pc_task = VIDEO_TASKS_DESKTOP_ALL
        .iter()
        .chain(GAME_TASKS_DESKTOP_ALL.iter())
        .any(|&t| json_f64(&tasks, &[t, "target"]).is_some_and(|n| n > 0.0));

    if !has_pc_task {
        return true;
    }

    let join_op = json_text(quest, &["config", "task_config_v2", "join_operator"])
        .or_else(|| json_text(quest, &["config", "task_config", "join_operator"]))
        .unwrap_or_default();
    if join_op.eq_ignore_ascii_case("and") {
        let requires_unsupported = UNSUPPORTED_REQUIRED_TASKS.iter().any(|&t| {
            json_f64(&tasks, &[t, "target"])
                .filter(|n| *n > 0.0)
                .is_some_and(|target| !is_task_done(quest, t, target))
        });
        if requires_unsupported {
            return true;
        }
    }

    false
}

fn select_task(quest: &Value, strict_platform_safety: bool) -> Option<TaskInfo> {
    if is_console_only_or_unsupported_quest(quest) {
        return None;
    }
    let tasks = json_field(quest, &["config", "task_config_v2", "tasks"])
        .or_else(|| json_field(quest, &["config", "task_config", "tasks"]))?;
    let mobile = is_mobile();
    let video_order: &[&str] = if mobile {
        VIDEO_TASKS_MOBILE
    } else if strict_platform_safety {
        VIDEO_TASKS_DESKTOP_SAFE
    } else {
        VIDEO_TASKS_DESKTOP_ALL
    };
    let game_order: &[&str] = if mobile {
        &[]
    } else if strict_platform_safety {
        GAME_TASKS_DESKTOP_SAFE
    } else {
        GAME_TASKS_DESKTOP_ALL
    };

    let join_op = json_text(quest, &["config", "task_config_v2", "join_operator"])
        .or_else(|| json_text(quest, &["config", "task_config", "join_operator"]))
        .unwrap_or_default();
    if join_op.eq_ignore_ascii_case("and") {
        // If `AND` requires an incomplete task outside our allowed platform/safety set, skip it.
        let all_known = VIDEO_TASKS_DESKTOP_ALL.iter().chain(GAME_TASKS_DESKTOP_ALL.iter());
        for &t in all_known {
            if let Some(target) = json_f64(&tasks, &[t, "target"]).filter(|n| *n > 0.0) {
                let allowed = video_order.contains(&t) || game_order.contains(&t);
                if !allowed && !is_task_done(quest, t, target) {
                    return None;
                }
            }
        }
    }

    let mut videos = Vec::new();
    let mut games = Vec::new();

    for &t in video_order {
        if let Some(target) = json_f64(&tasks, &[t, "target"]).filter(|n| *n > 0.0) {
            let current = task_progress(quest, t);
            if !is_task_done(quest, t, target) {
                videos.push(TaskInfo {
                    kind: "video",
                    task_type: t.to_owned(),
                    target,
                    current,
                    app_id: None,
                });
            }
        }
    }

    for &t in game_order {
        if let Some(target) = json_f64(&tasks, &[t, "target"]).filter(|n| *n > 0.0) {
            let current = task_progress(quest, t);
            let app_id = json_field(&tasks, &[t, "applications"])
                .and_then(|arr| arr.items().into_iter().find_map(|a| json_text(&a, &["id"])))
                .or_else(|| json_text(quest, &["config", "application", "id"]))
                .or_else(|| json_text(quest, &["config", "application_id"]));
            if t != "PLAY_ACTIVITY" && app_id.is_none() {
                continue;
            }
            if !is_task_done(quest, t, target) {
                games.push(TaskInfo {
                    kind: "game",
                    task_type: t.to_owned(),
                    target,
                    current,
                    app_id,
                });
            }
        }
    }

    let mut all = Vec::with_capacity(videos.len() + games.len());
    all.extend(videos);
    all.extend(games);

    if let Some(started) = all
        .iter()
        .filter(|t| t.current > 0.0)
        .max_by(|a, b| {
            let ra = a.current / a.target;
            let rb = b.current / b.target;
            ra.partial_cmp(&rb).unwrap_or(Ordering::Equal)
        })
        .cloned()
    {
        return Some(started);
    }

    all.into_iter().next()
}

fn is_skipped(quest_id: &str) -> bool {
    let now = now_ms();
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.skipped.retain(|_, ts| now.saturating_sub(*ts) < SKIPPED_TTL_MS);
        st.skipped.contains_key(quest_id)
    })
}

fn mark_skipped(quest_id: &str) {
    let now = now_ms();
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.skipped.retain(|_, ts| now.saturating_sub(*ts) < SKIPPED_TTL_MS);
        if st.skipped.len() >= 200 {
            if let Some(oldest_key) = st
                .skipped
                .iter()
                .min_by_key(|(_, ts)| **ts)
                .map(|(k, _)| k.clone())
            {
                st.skipped.remove(&oldest_key);
            }
        }
        st.skipped.insert(quest_id.to_owned(), now);
    });
}

fn is_in_ttl(map_kind: &str, quest_id: &str) -> bool {
    let now = now_ms();
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let map = match map_kind {
            "enroll" => &mut st.manual_enroll,
            _ => &mut st.manual_claim,
        };
        map.retain(|_, ts| now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS);
        map.contains_key(quest_id)
    })
}

fn set_in_ttl(map_kind: &str, quest_id: &str) {
    let now = now_ms();
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let map = match map_kind {
            "enroll" => &mut st.manual_enroll,
            _ => &mut st.manual_claim,
        };
        map.retain(|_, ts| now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS);
        map.insert(quest_id.to_owned(), now);
    });
}

fn quest_expires_ms(quest: &Value) -> Option<u64> {
    json_text(quest, &["config", "expires_at"]).and_then(|s| parse_iso_ms(&s))
}

fn quest_starts_ms(quest: &Value) -> Option<u64> {
    json_text(quest, &["config", "starts_at"]).and_then(|s| parse_iso_ms(&s))
}

fn reward_expires_ms(quest: &Value) -> Option<u64> {
    json_text(quest, &["config", "rewards_config", "rewards_expire_at"]).and_then(|s| parse_iso_ms(&s))
}

fn is_ts_expired(ts: Option<u64>) -> bool {
    ts.is_some_and(|t| now_ms() >= t)
}

fn is_ts_not_started(ts: Option<u64>) -> bool {
    ts.is_some_and(|t| now_ms() < t)
}

fn anti_ban_wait_from_start(start_ms: Option<u64>) -> u64 {
    let Some(start) = start_ms else {
        return 0;
    };
    start.saturating_add(ONE_DAY_MS).saturating_sub(now_ms())
}

fn extract_claim_meta(quest: &Value, quest_id: &str, title: &str) -> ClaimMeta {
    ClaimMeta {
        quest_id: quest_id.to_owned(),
        title: title.to_owned(),
        traffic_metadata_sealed: json_text(quest, &["traffic_metadata_sealed"]),
        claim_platform: claim_platform(quest),
        rewards_expire_at_ms: reward_expires_ms(quest),
        orb_reward: quest_orb_reward(quest),
        is_orb: is_orb_quest(quest),
    }
}

async fn refresh_orbs_balance(epoch: u64) -> Option<u64> {
    let bal_res = discord_request(None, "/users/@me/virtual-currency/balance", None, 1).await;
    if !bal_res.ok {
        return None;
    }
    let bal_data = bal_res.data?;
    let balance = json_f64(&bal_data, &["balance"])
        .or_else(|| json_f64(&bal_data, &["virtual_currency_balance"]))
        .or_else(|| json_f64(&bal_data, &["orbs"]))
        .or_else(|| json_f64(&bal_data, &["amount"]))?;
    let orbs = balance.round().max(0.0) as u64;
    let changed = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != epoch {
            return false;
        }
        let prev = st.total_orbs;
        st.total_orbs = Some(orbs);
        prev != Some(orbs)
    });
    if changed {
        refresh_user_panel();
    }
    Some(orbs)
}

async fn enroll_quest(job: &QuestJob) -> bool {
    if job.enrolled {
        return true;
    }
    if !is_epoch_active(job.epoch) || is_circuit_breaker_open() {
        return false;
    }
    let blocked = STATE.with(|s| s.borrow().enrollment_blocked_until > now_ms());
    if blocked {
        return false;
    }
    if ban_prevention_enabled() {
        sleep_ms(human_delay_ms(250, 650)).await;
    }
    if !is_epoch_active(job.epoch)
        || is_circuit_breaker_open()
        || is_ts_expired(job.expires_at_ms)
        || is_ts_not_started(job.starts_at_ms)
    {
        return false;
    }
    if !job.manual && ban_prevention_enabled() && anti_ban_wait_from_start(job.starts_at_ms) > 0 {
        return false;
    }

    let traffic = job
        .traffic_metadata_sealed
        .as_deref()
        .map(json_escape)
        .unwrap_or_else(|| "null".to_owned());
    let body = format!(
        "{{\"location\":{},\"is_targeted\":false,\"metadata_raw\":null,\"metadata_sealed\":null,\"traffic_metadata_sealed\":{traffic}}}",
        quest_location()
    );
    let res = discord_request(
        Some(WriteMethod::Post),
        &format!("/quests/{}/enroll", job.quest_id),
        Some(body),
        2,
    )
    .await;
    if res.captcha_required {
        set_in_ttl("enroll", &job.quest_id);
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == job.epoch {
                st.enroll_captcha_quests
                    .insert(job.quest_id.clone(), (job.title.clone(), now_ms()));
            }
        });
        refresh_user_panel();
        ensure_ready_sync_loop(job.epoch);
        log_warn(&format!("CAPTCHA required to enroll in \"{}\".", job.title));
        return false;
    }
    if !res.ok {
        let msg = res
            .data
            .as_ref()
            .and_then(|d| json_text(d, &["message"]))
            .unwrap_or_default()
            .to_lowercase();
        if res.status == 400 && msg.contains("already") && msg.contains("enroll") {
            return true;
        }
        if matches!(res.status, 400 | 403 | 404) {
            if msg.contains("console")
                || msg.contains("playstation")
                || msg.contains("xbox")
                || msg.contains("platform")
                || msg.contains("eligible")
            {
                log_info(&format!(
                    "Ignoring console-only/ineligible quest \"{}\".",
                    job.title
                ));
            }
            mark_skipped(&job.quest_id);
        }
        return false;
    }
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch == job.epoch {
            st.enroll_captcha_quests.remove(&job.quest_id);
        }
    });
    true
}

async fn fetch_single_quest_status(quest_id: &str, epoch: u64) -> Option<Value> {
    if !is_epoch_active(epoch) || is_circuit_breaker_open() {
        return None;
    }
    let res = discord_request(None, "/quests/@me", None, 1).await;
    if !res.ok || !is_epoch_active(epoch) {
        return None;
    }
    let data = res.data?;
    let quests = data.get("quests").map(|q| q.items()).unwrap_or_else(|| data.items());
    quests
        .into_iter()
        .find(|q| json_text(q, &["id"]).as_deref() == Some(quest_id))
}

async fn run_video_quest(job: &QuestJob) -> bool {
    let quest_id = &job.quest_id;
    let title = &job.title;
    let task = &job.task;
    let mut current = task.current;
    let target = task.target;
    let mut failures = 0u32;
    let mut stalled = 0u32;
    let mut recheck_attempts = 0u32;
    let mut server_confirmed_complete = false;

    let initial_delay = if ban_prevention_enabled() {
        job.stagger_ms
    } else {
        0
    };
    if initial_delay > 0
        && !sleep_quest_tick(
            quest_id,
            initial_delay,
            current,
            current,
            target,
            job.manual,
            job.epoch,
        )
        .await
    {
        return false;
    }

    log_info(&format!(
        "Starting video quest \"{title}\" ({:.0}/{target:.0}s, task={}, real-time <= 1.0x)",
        current, task.task_type
    ));

    while current < target {
        if !is_epoch_active(job.epoch)
            || (!job.manual && !watch_and_play_enabled())
            || is_ts_expired(job.expires_at_ms)
            || is_circuit_breaker_open()
        {
            return false;
        }
        let remaining = target - current;
        let step_min = remaining.min(5.2);
        let step_max = remaining.min(7.8);
        let planned = remaining.min(VIDEO_MAX_STEP_SEC).min(rand_between(step_min, step_max));

        let mut extra_ms = if ban_prevention_enabled() {
            human_delay_ms(250, 850)
        } else {
            human_delay_ms(120, 400)
        };
        if ban_prevention_enabled() && remaining > 20.0 && rand_f64() < 0.10 {
            extra_ms += human_delay_ms(1000, 2600);
        }
        let wait_ms = (planned * 1000.0).round() as u64 + extra_ms;
        // Interpolate conservatively up to the 0.95x floor so the bar never outruns the server.
        let preview_delta = if remaining <= 1.0 { planned } else { planned * 0.95 };
        let preview_end = (current + preview_delta).min(target);
        let step_start = now_ms();

        if !sleep_quest_tick(quest_id, wait_ms, current, preview_end, target, job.manual, job.epoch).await {
            return false;
        }

        let raw_elapsed = (now_ms().saturating_sub(step_start)) as f64 / 1000.0;
        if raw_elapsed < 0.5 && remaining > 1.0 {
            // Clock stepped backward (e.g., NTP adjustment): wait safely instead of sending a speed jump.
            stalled += 1;
            if stalled >= MAX_STALLED_UPDATES {
                return false;
            }
            sleep_ms(human_delay_ms(1500, 2800)).await;
            continue;
        }
        let ratio = if remaining <= 1.0 { 1.0 } else { rand_between(0.95, 1.0) };
        let delta = (raw_elapsed * ratio)
            .min(planned)
            .min(VIDEO_MAX_STEP_SEC)
            .min(remaining);
        let next_ts = if remaining <= 0.25 || (current + delta) >= target - 0.15 {
            target
        } else {
            ((current + delta) * 1000.0).round() / 1000.0
        }
        .min(target);

        if next_ts <= current {
            stalled += 1;
            if stalled >= MAX_STALLED_UPDATES {
                return false;
            }
            continue;
        }

        let body = format!("{{\"timestamp\":{next_ts:.3}}}");
        let res = discord_request(
            Some(WriteMethod::Post),
            &format!("/quests/{quest_id}/video-progress"),
            Some(body),
            2,
        )
        .await;

        if !res.ok {
            failures += 1;
            let err_msg = res
                .data
                .as_ref()
                .and_then(|d| json_text(d, &["message"]))
                .unwrap_or_default()
                .to_lowercase();
            let expired_400 = res.status == 400 && err_msg.contains("expired");
            let recoverable_enroll_err = res.forbidden
                || (res.status == 400 && (err_msg.contains("not enroll") || err_msg.contains("invalid")));

            // Discord occasionally returns a transient 403/400 on video-progress right after
            // enrollment or mid-playback. Verify real state via `/quests/@me` before skipping.
            if recoverable_enroll_err && !res.captcha_required && recheck_attempts < 2 && !is_circuit_breaker_open() {
                recheck_attempts += 1;
                if let Some(fresh_q) = fetch_single_quest_status(quest_id, job.epoch).await {
                    if let Some(us) = json_field(&fresh_q, &["user_status"]) {
                        if is_video_completed_in_status(&us, &task.task_type) {
                            update_active_progress(quest_id, target);
                            return true;
                        }
                        if json_text(&us, &["enrolled_at"]).is_some() {
                            if let Some(sv) = extract_video_progress_value(&us, &task.task_type) {
                                if sv > current {
                                    current = sv.min(target);
                                    update_active_progress(quest_id, current);
                                }
                            }
                            failures = 0;
                            sleep_ms(human_delay_ms(1800, 3200)).await;
                            continue;
                        }
                    }
                    let mut retry_job = job.clone();
                    retry_job.enrolled = false;
                    if enroll_quest(&retry_job).await {
                        failures = 0;
                        sleep_ms(human_delay_ms(1200, 2200)).await;
                        continue;
                    }
                }
            }

            if res.unauthorized
                || res.forbidden
                || res.captcha_required
                || res.status == 404
                || expired_400
                || recoverable_enroll_err
                || is_circuit_breaker_open()
                || failures >= MAX_CONSECUTIVE_ERRORS
            {
                if res.captcha_required {
                    set_in_ttl("enroll", quest_id);
                    STATE.with(|s| {
                        let mut st = s.borrow_mut();
                        if st.account_epoch == job.epoch {
                            st.enroll_captcha_quests
                                .insert(quest_id.clone(), (title.clone(), now_ms()));
                        }
                    });
                    refresh_user_panel();
                    ensure_ready_sync_loop(job.epoch);
                }
                if res.forbidden
                    || res.captcha_required
                    || res.status == 404
                    || expired_400
                    || recoverable_enroll_err
                {
                    mark_skipped(quest_id);
                }
                return false;
            }
            sleep_ms(human_delay_ms(3000, 6000)).await;
            continue;
        }

        failures = 0;
        let prev = current;
        if let Some(ref data) = res.data {
            let nested = data.get("user_status");
            let root = nested.as_ref().unwrap_or(data);
            if is_video_completed_in_status(root, &task.task_type) {
                server_confirmed_complete = true;
                current = target;
                update_active_progress(quest_id, target);
                break;
            }
            if let Some(server_val) = extract_video_progress_value(root, &task.task_type) {
                if server_val >= target - 0.05 {
                    current = target;
                } else if server_val > current {
                    current = server_val;
                } else if (next_ts - server_val).abs() <= 2.0 && next_ts > current {
                    // Handle integer-second server truncation without prematurely claiming target.
                    let cap = if target > 1.0 { target - 0.25 } else { (target - 0.05).max(0.0) };
                    current = next_ts.min(cap).max(current);
                }
            } else {
                current = next_ts;
            }
            update_active_progress(quest_id, current);
        } else {
            current = next_ts;
            update_active_progress(quest_id, current);
        }

        if current >= target {
            break;
        }
        if current <= prev {
            stalled += 1;
            if stalled >= MAX_STALLED_UPDATES {
                return false;
            }
        } else {
            stalled = 0;
        }
    }

    if !server_confirmed_complete && is_epoch_active(job.epoch) && !is_circuit_breaker_open() {
        for attempt in 0..3u32 {
            let settle_ms = if ban_prevention_enabled() {
                human_delay_ms(1000, 1800)
            } else {
                450 + u64::from(attempt) * 350
            };
            sleep_ms(settle_ms).await;
            if !is_epoch_active(job.epoch) || is_circuit_breaker_open() {
                return false;
            }
            let body = format!("{{\"timestamp\":{target:.3}}}");
            let final_res = discord_request(
                Some(WriteMethod::Post),
                &format!("/quests/{quest_id}/video-progress"),
                Some(body),
                2,
            )
            .await;
            if !final_res.ok {
                if attempt == 2 {
                    return false;
                }
                continue;
            }
            if let Some(ref data) = final_res.data {
                let nested = data.get("user_status");
                let root = nested.as_ref().unwrap_or(data);
                if is_video_completed_in_status(root, &task.task_type)
                    || extract_video_progress_value(root, &task.task_type)
                        .is_some_and(|v| v >= target - 0.05)
                {
                    server_confirmed_complete = true;
                    break;
                }
            } else {
                server_confirmed_complete = true;
                break;
            }
        }
        if !server_confirmed_complete {
            if let Some(fresh_q) = fetch_single_quest_status(quest_id, job.epoch).await {
                if let Some(us) = json_field(&fresh_q, &["user_status"]) {
                    if is_video_completed_in_status(&us, &task.task_type) {
                        server_confirmed_complete = true;
                    }
                }
            }
        }
        if !server_confirmed_complete {
            return false;
        }
    }

    update_active_progress(quest_id, target);
    true
}

fn heartbeat_body(task_type: &str, app_id: Option<&str>, terminal: bool) -> String {
    if task_type == "PLAY_ACTIVITY" {
        if let Some(id) = app_id {
            format!(
                "{{\"stream_key\":\"call:0:1\",\"application_id\":{},\"terminal\":{terminal}}}",
                json_escape(id)
            )
        } else {
            format!("{{\"stream_key\":\"call:0:1\",\"terminal\":{terminal}}}")
        }
    } else {
        let id = app_id.unwrap_or("");
        format!("{{\"application_id\":{},\"terminal\":{terminal}}}", json_escape(id))
    }
}

async fn run_game_quest(job: &QuestJob) -> bool {
    let quest_id = &job.quest_id;
    let title = &job.title;
    let task = &job.task;

    if task.task_type != "PLAY_ACTIVITY" && task.app_id.is_none() {
        mark_skipped(quest_id);
        return false;
    }

    let mut current = task.current;
    let target = task.target;
    let initial_delay = if ban_prevention_enabled() {
        job.stagger_ms
    } else {
        0
    };
    if initial_delay > 0
        && !sleep_quest_tick(
            quest_id,
            initial_delay,
            current,
            current,
            target,
            job.manual,
            job.epoch,
        )
        .await
    {
        return false;
    }

    let mut failures = 0u32;
    let mut stalled = 0u32;
    let mut recheck_attempts = 0u32;
    let mut started = false;
    let mut skip_terminal = false;
    let mut server_confirmed_complete = false;
    let mut last_beat = now_ms();

    log_info(&format!(
        "Starting game/activity session \"{title}\" ({:.0}/{target:.0}s)",
        current
    ));

    while current < target {
        if !is_epoch_active(job.epoch)
            || (!job.manual && !watch_and_play_enabled())
            || is_ts_expired(job.expires_at_ms)
            || is_circuit_breaker_open()
        {
            break;
        }
        let body = heartbeat_body(&task.task_type, task.app_id.as_deref(), false);
        let res = discord_request(
            Some(WriteMethod::Post),
            &format!("/quests/{quest_id}/heartbeat"),
            Some(body),
            2,
        )
        .await;
        if !res.ok {
            failures += 1;
            let err_msg = res
                .data
                .as_ref()
                .and_then(|d| json_text(d, &["message"]))
                .unwrap_or_default()
                .to_lowercase();
            let expired_400 = res.status == 400 && err_msg.contains("expired");
            let recoverable_enroll_err = res.forbidden
                || (res.status == 400 && (err_msg.contains("not enroll") || err_msg.contains("invalid")));

            if recoverable_enroll_err && !res.captcha_required && recheck_attempts < 2 && !is_circuit_breaker_open() {
                recheck_attempts += 1;
                if let Some(fresh_q) = fetch_single_quest_status(quest_id, job.epoch).await {
                    if let Some(us) = json_field(&fresh_q, &["user_status"]) {
                        if is_game_completed_in_status(&us, &task.task_type) {
                            server_confirmed_complete = true;
                            current = target;
                            update_active_progress(quest_id, target);
                            break;
                        }
                        if json_text(&us, &["enrolled_at"]).is_some() {
                            if let Some(sv) = extract_game_progress_value(&us, &task.task_type) {
                                if sv > current {
                                    current = sv.min(target);
                                    update_active_progress(quest_id, current);
                                }
                            }
                            failures = 0;
                            sleep_ms(human_delay_ms(1800, 3200)).await;
                            continue;
                        }
                    }
                    let mut retry_job = job.clone();
                    retry_job.enrolled = false;
                    if enroll_quest(&retry_job).await {
                        failures = 0;
                        sleep_ms(human_delay_ms(1200, 2200)).await;
                        continue;
                    }
                }
            }

            if res.unauthorized
                || res.forbidden
                || res.captcha_required
                || res.status == 404
                || expired_400
                || recoverable_enroll_err
                || is_circuit_breaker_open()
                || failures >= MAX_CONSECUTIVE_ERRORS
            {
                if res.captcha_required {
                    set_in_ttl("enroll", quest_id);
                    STATE.with(|s| {
                        let mut st = s.borrow_mut();
                        if st.account_epoch == job.epoch {
                            st.enroll_captcha_quests
                                .insert(quest_id.clone(), (title.clone(), now_ms()));
                        }
                    });
                    refresh_user_panel();
                    ensure_ready_sync_loop(job.epoch);
                }
                if res.forbidden
                    || res.captcha_required
                    || res.status == 404
                    || expired_400
                    || recoverable_enroll_err
                {
                    mark_skipped(quest_id);
                    skip_terminal = true;
                }
                break;
            }
            sleep_ms(human_delay_ms(12_000, 19_000)).await;
            continue;
        }

        let was_started = started;
        started = true;
        failures = 0;
        let prev = current;
        let now = now_ms();
        let elapsed = if was_started {
            (now.saturating_sub(last_beat)) as f64 / 1000.0
        } else {
            0.0
        };
        last_beat = now;

        let mut has_server_prog = false;
        if let Some(ref data) = res.data {
            let nested = data.get("user_status");
            let root = nested.as_ref().unwrap_or(data);
            if let Some(server_val) = extract_game_progress_value(root, &task.task_type) {
                has_server_prog = true;
                current = current.max(server_val);
            }
            if is_game_completed_in_status(root, &task.task_type)
                || (has_server_prog && current >= target - 0.05)
            {
                server_confirmed_complete = true;
                current = target;
                update_active_progress(quest_id, target);
                break;
            }
        }
        if !has_server_prog && elapsed > 0.0 {
            current = (current + elapsed.min(30.0)).min(target);
        }
        update_active_progress(quest_id, current);

        if was_started && current <= prev {
            stalled += 1;
            if stalled >= MAX_STALLED_UPDATES {
                break;
            }
        } else if current > prev {
            stalled = 0;
        }

        if current >= target {
            break;
        }
        let rem_ms = (((target - current).max(1.0)) * 1000.0).round() as u64;
        let wait_ms = human_delay_ms(20_000, 25_500).min(rem_ms.saturating_add(1200).max(2500));
        let display_base = STATE.with(|s| {
            s.borrow()
                .active_progress
                .get(quest_id)
                .map(|v| v.current)
                .unwrap_or(current)
        });
        let preview_end = (current + (wait_ms as f64 / 1000.0)).min(target).max(display_base);
        if !sleep_quest_tick(quest_id, wait_ms, display_base, preview_end, target, job.manual, job.epoch).await {
            break;
        }
    }

    let in_cooldown = STATE.with(|s| {
        let st = s.borrow();
        let now = now_ms();
        now < st.circuit_breaker_until || now < st.global_cooldown_until
    });
    if started && !skip_terminal && !in_cooldown && is_epoch_active(job.epoch) {
        if ban_prevention_enabled() {
            sleep_ms(human_delay_ms(300, 800)).await;
        }
        if is_epoch_active(job.epoch) && !is_circuit_breaker_open() {
            let term = heartbeat_body(&task.task_type, task.app_id.as_deref(), true);
            if let Ok(resp) = discord_write::send(Write {
                method: WriteMethod::Post,
                path: format!("/quests/{quest_id}/heartbeat"),
                body: Some(term),
            })
            .await
            {
                if (200..300).contains(&resp.status) {
                    let txt = resp.body.trim();
                    if txt.starts_with('{') || txt.starts_with('[') {
                        if let Some(data) = Value::parse(txt) {
                            let nested = data.get("user_status");
                            let root = nested.as_ref().unwrap_or(&data);
                            if is_game_completed_in_status(root, &task.task_type)
                                || extract_game_progress_value(root, &task.task_type)
                                    .is_some_and(|v| v >= target - 0.05)
                            {
                                server_confirmed_complete = true;
                            }
                        }
                    }
                }
            }
        }
    }

    if current >= target && !server_confirmed_complete && is_epoch_active(job.epoch) && !is_circuit_breaker_open() {
        if let Some(fresh_q) = fetch_single_quest_status(quest_id, job.epoch).await {
            if let Some(us) = json_field(&fresh_q, &["user_status"]) {
                if is_game_completed_in_status(&us, &task.task_type)
                    || extract_game_progress_value(&us, &task.task_type)
                        .is_some_and(|v| v >= target - 0.05)
                {
                    server_confirmed_complete = true;
                }
            }
        }
    }

    if server_confirmed_complete {
        update_active_progress(quest_id, target);
    }
    server_confirmed_complete
}

enum ClaimOutcome {
    Claimed,
    CaptchaRequired,
    Failed,
}

async fn claim_reward(meta: &ClaimMeta, epoch: u64) -> ClaimOutcome {
    if is_ts_expired(meta.rewards_expire_at_ms) {
        mark_quest_claimed(&meta.quest_id, epoch);
        return ClaimOutcome::Failed;
    }
    if !is_epoch_active(epoch) || is_circuit_breaker_open() {
        return ClaimOutcome::Failed;
    }
    if ban_prevention_enabled() {
        sleep_ms(human_delay_ms(900, 1800)).await;
    }
    if !is_epoch_active(epoch) || is_ts_expired(meta.rewards_expire_at_ms) || is_circuit_breaker_open() {
        return ClaimOutcome::Failed;
    }

    let traffic = meta
        .traffic_metadata_sealed
        .as_deref()
        .map(json_escape)
        .unwrap_or_else(|| "null".to_owned());
    let body = format!(
        "{{\"platform\":{},\"location\":{},\"is_targeted\":false,\"metadata_raw\":null,\"metadata_sealed\":null,\"traffic_metadata_sealed\":{traffic}}}",
        meta.claim_platform,
        quest_location()
    );
    let res = discord_request(
        Some(WriteMethod::Post),
        &format!("/quests/{}/claim-reward", meta.quest_id),
        Some(body),
        2,
    )
    .await;

    if res.captcha_required {
        set_in_ttl("claim", &meta.quest_id);
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == epoch {
                let (completed_at_ms, prev_kind) = st
                    .ready_to_claim
                    .get(&meta.quest_id)
                    .map(|q| (q.completed_at_ms, q.kind))
                    .unwrap_or_else(|| (now_ms(), None));
                st.ready_to_claim.insert(
                    meta.quest_id.clone(),
                    ReadyQuestInfo {
                        quest_id: meta.quest_id.clone(),
                        title: meta.title.clone(),
                        kind: prev_kind,
                        orb_reward: meta.orb_reward,
                        completed_at_ms,
                        needs_captcha: true,
                    },
                );
            }
        });
        refresh_user_panel();
        ensure_ready_sync_loop(epoch);
        log_warn(&format!("CAPTCHA required to claim \"{}\".", meta.title));
        return ClaimOutcome::CaptchaRequired;
    }
    if !res.ok {
        let msg = res
            .data
            .as_ref()
            .and_then(|d| json_text(d, &["message"]))
            .unwrap_or_default()
            .to_lowercase();
        if res.status == 400 && msg.contains("already") && msg.contains("claim") {
            mark_quest_claimed(&meta.quest_id, epoch);
            return ClaimOutcome::Claimed;
        }
        if matches!(res.status, 400 | 403 | 404) {
            mark_skipped(&meta.quest_id);
        }
        return ClaimOutcome::Failed;
    }

    mark_quest_claimed(&meta.quest_id, epoch);
    if meta.is_orb && auto_nitro_enabled() {
        let _ = refresh_orbs_balance(epoch).await;
    }
    log_info(&format!("Claimed reward for \"{}\".", meta.title));
    ClaimOutcome::Claimed
}

fn mark_quest_claimed(quest_id: &str, epoch: u64) {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != epoch {
            return;
        }
        st.ready_to_claim.remove(quest_id);
        st.locally_completed_at.remove(quest_id);
        st.manual_claim.remove(quest_id);
        st.enroll_captcha_quests.remove(quest_id);
    });
    refresh_user_panel();
}

fn enqueue_quest_job(job: QuestJob) -> bool {
    let job_id = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != job.epoch || st.active_ids.contains(&job.quest_id) {
            return None;
        }
        let id = st.next_job_id;
        st.next_job_id = st.next_job_id.wrapping_add(1).max(1);

        let initial_sec = progress_display_sec(job.task.current, job.task.target);
        let initial_pct = progress_display_pct(job.task.current, job.task.target);

        st.active_ids.insert(job.quest_id.clone());
        if job.task.kind == "video" {
            st.active_videos.insert(job.quest_id.clone());
        } else {
            st.active_games.insert(job.quest_id.clone());
        }
        st.active_progress.insert(
            job.quest_id.clone(),
            ActiveQuestView {
                quest_id: job.quest_id.clone(),
                title: job.title.clone(),
                kind: job.task.kind,
                current: job.task.current,
                target: job.task.target,
                orb_reward: job.orb_reward,
                started_at_ms: now_ms(),
                last_rendered_sec: initial_sec,
                last_rendered_pct: initial_pct,
            },
        );
        st.pending_jobs.insert(id, job);
        Some(id)
    });

    if let Some(id) = job_id {
        refresh_user_panel();
        host::defer(TAG_RUN_QUEST, id);
        true
    } else {
        false
    }
}

async fn execute_quest_job(job_id: u64) {
    let Some(job) = STATE.with(|s| s.borrow_mut().pending_jobs.remove(&job_id)) else {
        return;
    };

    let mut completed_now = false;
    let mut pending_claim: Option<ClaimMeta> = None;
    if is_epoch_active(job.epoch) && enroll_quest(&job).await {
        let done = if job.task.kind == "video" {
            run_video_quest(&job).await
        } else {
            run_game_quest(&job).await
        };
        if done && is_epoch_active(job.epoch) {
            completed_now = true;
            let now = now_ms();
            // Free the active slot immediately when moving to `ready_to_claim` so the next
            // quest can start right away without waiting for reward claiming.
            STATE.with(|s| {
                let mut st = s.borrow_mut();
                if st.account_epoch == job.epoch {
                    st.active_ids.remove(&job.quest_id);
                    st.active_videos.remove(&job.quest_id);
                    st.active_games.remove(&job.quest_id);
                    st.active_progress.remove(&job.quest_id);
                    st.locally_completed_at.insert(job.quest_id.clone(), now);
                    st.ready_to_claim.insert(
                        job.quest_id.clone(),
                        ReadyQuestInfo {
                            quest_id: job.quest_id.clone(),
                            title: job.title.clone(),
                            kind: Some(job.task.kind),
                            orb_reward: job.orb_reward,
                            completed_at_ms: now,
                            needs_captcha: false,
                        },
                    );
                }
            });
            refresh_user_panel();
            ensure_ready_sync_loop(job.epoch);

            pending_claim = Some(ClaimMeta {
                quest_id: job.quest_id.clone(),
                title: job.title.clone(),
                traffic_metadata_sealed: job.traffic_metadata_sealed.clone(),
                claim_platform: job.claim_platform,
                rewards_expire_at_ms: job.rewards_expire_at_ms,
                orb_reward: job.orb_reward,
                is_orb: job.is_orb,
            });
        }
    }

    if !completed_now {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == job.epoch {
                st.active_ids.remove(&job.quest_id);
                st.active_videos.remove(&job.quest_id);
                st.active_games.remove(&job.quest_id);
                st.active_progress.remove(&job.quest_id);
            }
        });
        refresh_user_panel();
    }

    if (completed_now || is_skipped(&job.quest_id) || is_in_ttl("enroll", &job.quest_id))
        && is_epoch_active(job.epoch)
        && watch_and_play_enabled()
        && !is_circuit_breaker_open()
    {
        host::defer(TAG_QUICK_SCAN, job.epoch);
    }

    if let Some(claim_meta) = pending_claim {
        if !is_in_ttl("claim", &claim_meta.quest_id) {
            let _ = claim_reward(&claim_meta, job.epoch).await;
        }
    }
}

/// Lightweight read-only sync after the user clicks the CAPTCHA button so manually
/// claimed quests are promptly removed from pending Orbs and ready count.
fn apply_ready_quests_snapshot(quests: &[Value], epoch: u64) -> usize {
    let now = now_ms();
    let mut fresh_ready: HashMap<String, ReadyQuestInfo> = HashMap::new();
    let mut enrolled_or_claimed: HashSet<String> = HashSet::new();
    let mut claimed_ids: HashSet<String> = HashSet::new();

    for quest in quests {
        let Some(quest_id) = json_text(quest, &["id"]) else {
            continue;
        };
        if json_text(quest, &["user_status", "claimed_at"]).is_some() {
            enrolled_or_claimed.insert(quest_id.clone());
            claimed_ids.insert(quest_id);
            continue;
        }
        if json_text(quest, &["user_status", "enrolled_at"]).is_some() {
            enrolled_or_claimed.insert(quest_id.clone());
        }
        let r_exp = reward_expires_ms(quest);
        if let Some(completed_str) = json_text(quest, &["user_status", "completed_at"]) {
            if !is_ts_expired(r_exp) {
                let completed_at_ms = parse_iso_ms(&completed_str).unwrap_or(now);
                fresh_ready.insert(
                    quest_id.clone(),
                    ReadyQuestInfo {
                        quest_id,
                        title: quest_title(quest),
                        kind: quest_primary_kind(quest),
                        orb_reward: quest_orb_reward(quest),
                        completed_at_ms,
                        needs_captcha: false,
                    },
                );
            }
        }
    }

    let remaining_ready = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != epoch {
            return 0;
        }
        st.manual_enroll.retain(|_, ts| now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS);
        st.manual_claim.retain(|qid, ts| {
            !claimed_ids.contains(qid) && now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS
        });
        st.locally_completed_at.retain(|qid, ts| {
            !claimed_ids.contains(qid) && now.saturating_sub(*ts) < LOCAL_COMPLETE_GRACE_MS
        });
        let st = &mut *st;
        let manual_enroll = &st.manual_enroll;
        st.enroll_captcha_quests.retain(|qid, (_, ts)| {
            !enrolled_or_claimed.contains(qid)
                && manual_enroll.contains_key(qid)
                && now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS
        });

        for (qid, info) in fresh_ready.iter_mut() {
            let prev = st.ready_to_claim.get(qid);
            let had_captcha = prev.is_some_and(|p| p.needs_captcha)
                || st.manual_claim.contains_key(qid);
            info.needs_captcha = had_captcha;
            if info.kind.is_none() {
                info.kind = prev.and_then(|p| p.kind);
            }
        }
        for (qid, prev) in &st.ready_to_claim {
            if !fresh_ready.contains_key(qid)
                && !claimed_ids.contains(qid)
                && st.locally_completed_at.contains_key(qid)
            {
                fresh_ready.insert(qid.clone(), prev.clone());
            }
        }
        st.ready_to_claim = fresh_ready;
        st.ready_to_claim.len()
    });
    refresh_user_panel();
    if remaining_ready > 0 {
        ensure_ready_sync_loop(epoch);
    }
    remaining_ready
}

async fn sync_ready_quests_only(epoch: u64) -> Option<usize> {
    if !is_epoch_active(epoch) || is_circuit_breaker_open() {
        return None;
    }
    let res = discord_request(None, "/quests/@me", None, 1).await;
    if !res.ok || !is_epoch_active(epoch) {
        return None;
    }
    let data = res.data?;
    let quests = data.get("quests").map(|q| q.items()).unwrap_or_else(|| data.items());
    Some(apply_ready_quests_snapshot(&quests, epoch))
}

async fn run_quest_scan() {
    let epoch = current_epoch();
    if is_circuit_breaker_open() {
        return;
    }

    // Skip pointless API polling when Watch & Play is OFF and nothing is pending,
    // or when all concurrency slots are already full and no quests are waiting to be claimed.
    let should_skip_poll = STATE.with(|s| {
        let st = s.borrow();
        if !watch_and_play_enabled() {
            return st.ready_to_claim.is_empty()
                && st.enroll_captcha_quests.is_empty()
                && st.active_progress.is_empty();
        }
        let (max_total, _, _) = concurrency_limits();
        let active_total = st.active_videos.len() + st.active_games.len();
        active_total >= max_total
            && st.ready_to_claim.is_empty()
            && st.enroll_captcha_quests.is_empty()
    });
    if should_skip_poll {
        return;
    }

    let already_scanning = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.scan_epoch == Some(epoch) {
            st.rescan_requested = true;
            true
        } else {
            st.scan_epoch = Some(epoch);
            st.rescan_requested = false;
            false
        }
    });
    if already_scanning {
        return;
    }

    loop {
        run_quest_scan_inner(epoch).await;
        let run_again = STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == epoch && st.rescan_requested && watch_and_play_enabled() {
                st.rescan_requested = false;
                true
            } else {
                if st.scan_epoch == Some(epoch) {
                    st.scan_epoch = None;
                }
                st.rescan_requested = false;
                false
            }
        });
        if !run_again || is_circuit_breaker_open() {
            STATE.with(|s| {
                let mut st = s.borrow_mut();
                if st.scan_epoch == Some(epoch) {
                    st.scan_epoch = None;
                }
                st.rescan_requested = false;
            });
            break;
        }
    }
    refresh_user_panel();
}

async fn run_quest_scan_inner(epoch: u64) {
    if !is_epoch_active(epoch) || is_circuit_breaker_open() {
        return;
    }

    let res = discord_request(None, "/quests/@me", None, 2).await;
    if !res.ok || !is_epoch_active(epoch) {
        return;
    }
    let Some(data) = res.data else {
        return;
    };
    let blocked_until = json_text(&data, &["quest_enrollment_blocked_until"])
        .and_then(|s| parse_iso_ms(&s))
        .unwrap_or(0);
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch == epoch {
            st.enrollment_blocked_until = blocked_until;
        }
    });
    let enrollment_blocked = blocked_until > now_ms();

    let quests = data.get("quests").map(|q| q.items()).unwrap_or_else(|| data.items());
    let strict_safety = ban_prevention_enabled();
    let now = now_ms();

    let mut claim_queue: Vec<ClaimMeta> = Vec::new();
    let mut fresh_ready: HashMap<String, ReadyQuestInfo> = HashMap::new();
    let mut enrolled_or_claimed: HashSet<String> = HashSet::new();
    let mut claimed_ids: HashSet<String> = HashSet::new();
    let mut candidates: Vec<QuestCandidate> = Vec::new();

    for quest in quests {
        let Some(quest_id) = json_text(&quest, &["id"]) else {
            continue;
        };
        let title = quest_title(&quest);
        let orb_reward = quest_orb_reward(&quest);

        // Claimed quests are NEVER counted in `Accumulated: +Y (N)`.
        if json_text(&quest, &["user_status", "claimed_at"]).is_some() {
            enrolled_or_claimed.insert(quest_id.clone());
            claimed_ids.insert(quest_id);
            continue;
        }

        let r_exp = reward_expires_ms(&quest);
        if let Some(completed_str) = json_text(&quest, &["user_status", "completed_at"]) {
            enrolled_or_claimed.insert(quest_id.clone());
            if !is_ts_expired(r_exp) {
                let completed_at_ms = parse_iso_ms(&completed_str).unwrap_or(now);
                fresh_ready.insert(
                    quest_id.clone(),
                    ReadyQuestInfo {
                        quest_id: quest_id.clone(),
                        title: title.clone(),
                        kind: quest_primary_kind(&quest),
                        orb_reward,
                        completed_at_ms,
                        needs_captcha: false,
                    },
                );
                if watch_and_play_enabled()
                    && !is_skipped(&quest_id)
                    && (!orbs_only_enabled() || is_orb_quest(&quest))
                    && !is_in_ttl("claim", &quest_id)
                {
                    claim_queue.push(extract_claim_meta(&quest, &quest_id, &title));
                }
            }
            continue;
        }

        let enrolled = json_text(&quest, &["user_status", "enrolled_at"]).is_some();
        if enrolled {
            enrolled_or_claimed.insert(quest_id.clone());
        }

        if !watch_and_play_enabled() {
            continue;
        }
        if is_skipped(&quest_id) {
            continue;
        }
        if orbs_only_enabled() && !is_orb_quest(&quest) {
            continue;
        }

        let exp = quest_expires_ms(&quest);
        let starts = quest_starts_ms(&quest);
        if is_ts_expired(exp) || is_ts_not_started(starts) {
            continue;
        }

        if !enrolled && (enrollment_blocked || is_in_ttl("enroll", &quest_id)) {
            continue;
        }
        if strict_safety && !enrolled && anti_ban_wait_from_start(starts) > 0 {
            continue;
        }

        if is_console_only_or_unsupported_quest(&quest) {
            mark_skipped(&quest_id);
            continue;
        }

        let Some(task) = select_task(&quest, strict_safety) else {
            continue;
        };

        let already_active_or_recent_done = STATE.with(|s| {
            let st = s.borrow();
            st.active_ids.contains(&quest_id)
                || st
                    .locally_completed_at
                    .get(&quest_id)
                    .is_some_and(|ts| now.saturating_sub(*ts) < LOCAL_COMPLETE_GRACE_MS)
        });
        if already_active_or_recent_done {
            continue;
        }

        let priority_tier = if task.current > 0.0 {
            0
        } else if enrolled {
            1
        } else {
            2
        };
        let progress_ratio = if task.target > 0.0 {
            (task.current / task.target).clamp(0.0, 1.0)
        } else {
            0.0
        };

        candidates.push(QuestCandidate {
            job: QuestJob {
                quest_id,
                title,
                task,
                orb_reward,
                is_orb: is_orb_quest(&quest),
                enrolled,
                traffic_metadata_sealed: json_text(&quest, &["traffic_metadata_sealed"]),
                claim_platform: claim_platform(&quest),
                expires_at_ms: exp,
                starts_at_ms: starts,
                rewards_expire_at_ms: r_exp,
                manual: false,
                stagger_ms: 0,
                epoch,
            },
            priority_tier,
            progress_ratio,
            expires_sort: exp.unwrap_or(u64::MAX),
        });
    }

    // Atomically sync completed-unclaimed quests, prune claimed/expired quests,
    // and dynamically recalculate `Accumulated: +Y (N)` and the button target.
    let has_ready_after = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != epoch {
            return false;
        }
        st.manual_enroll.retain(|_, ts| now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS);
        st.manual_claim.retain(|qid, ts| {
            !claimed_ids.contains(qid) && now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS
        });
        st.locally_completed_at.retain(|qid, ts| {
            !claimed_ids.contains(qid) && now.saturating_sub(*ts) < LOCAL_COMPLETE_GRACE_MS
        });
        let st = &mut *st;
        let manual_enroll = &st.manual_enroll;
        st.enroll_captcha_quests.retain(|qid, (_, ts)| {
            !enrolled_or_claimed.contains(qid)
                && manual_enroll.contains_key(qid)
                && now.saturating_sub(*ts) < MANUAL_ACTION_TTL_MS
        });

        for (qid, info) in fresh_ready.iter_mut() {
            let prev = st.ready_to_claim.get(qid);
            let had_captcha = prev.is_some_and(|p| p.needs_captcha)
                || st.manual_claim.contains_key(qid);
            info.needs_captcha = had_captcha;
            if info.kind.is_none() {
                info.kind = prev.and_then(|p| p.kind);
            }
        }
        for (qid, prev) in &st.ready_to_claim {
            if !fresh_ready.contains_key(qid)
                && !claimed_ids.contains(qid)
                && st.locally_completed_at.contains_key(qid)
            {
                fresh_ready.insert(qid.clone(), prev.clone());
            }
        }
        st.ready_to_claim = fresh_ready;
        !st.ready_to_claim.is_empty() || !st.enroll_captcha_quests.is_empty()
    });
    refresh_user_panel();
    if has_ready_after {
        ensure_ready_sync_loop(epoch);
    }

    if watch_and_play_enabled() && is_epoch_active(epoch) && !is_circuit_breaker_open() {
        // Launch eligible quests into free slots BEFORE attempting reward claims so unclaimed
        // rewards, CAPTCHAs, or claim rate limits never delay or block starting the next quest.
        // Priority order per slot: already-started (tier 0) and already-enrolled (tier 1)
        // always run before new quests (tier 2), without blocking free video/game slots.
        candidates.sort_by(|a, b| {
            a.priority_tier
                .cmp(&b.priority_tier)
                .then_with(|| {
                    b.progress_ratio
                        .partial_cmp(&a.progress_ratio)
                        .unwrap_or(Ordering::Equal)
                })
                .then_with(|| a.expires_sort.cmp(&b.expires_sort))
        });

        let (max_total, max_videos, max_games) = concurrency_limits();
        let (mut video_count, mut game_count) = STATE.with(|s| {
            let st = s.borrow();
            (st.active_videos.len(), st.active_games.len())
        });

        let mut launched_now: u64 = 0;
        for mut cand in candidates {
            let is_video = cand.job.task.kind == "video";
            let can_launch = (video_count + game_count) < max_total
                && ((is_video && video_count < max_videos) || (!is_video && game_count < max_games));
            if !can_launch {
                continue;
            }
            if launched_now > 0 && ban_prevention_enabled() {
                cand.job.stagger_ms = launched_now.saturating_mul(human_delay_ms(900, 2000));
            }
            if enqueue_quest_job(cand.job) {
                launched_now += 1;
                if is_video {
                    video_count += 1;
                } else {
                    game_count += 1;
                }
            }
        }
    }

    // Attempt to claim already-completed quests after new quests are enqueued. Stop claiming
    // further quests in this pass if Discord asks for a CAPTCHA.
    for meta in claim_queue {
        if !is_epoch_active(epoch) || is_circuit_breaker_open() {
            return;
        }
        if matches!(claim_reward(&meta, epoch).await, ClaimOutcome::CaptchaRequired) {
            break;
        }
    }
}

fn nitro_cooldown_active(cooldown_key: &str) -> bool {
    let now = now_ms();
    if let Some(raw) = storage::get(cooldown_key) {
        if let Ok(ts) = raw.trim().parse::<u64>() {
            if now < ts && ts < now.saturating_add(7 * ONE_DAY_MS) {
                return true;
            }
        }
    }
    false
}

fn inspect_nitro_entitlements(list: &[Value], now: u64, latest_end: &mut u64, indefinite: &mut bool) {
    for e in list {
        if e.get("deleted").and_then(|v| v.boolean()) == Some(true) {
            continue;
        }
        let consumed = e.get("consumed").and_then(|v| v.boolean()) == Some(true);
        let ent_type = e.get("type").and_then(|v| v.integer());
        let sku_id = json_text(e, &["sku_id"]);
        let product_line = json_field(e, &["sku", "product_line"]).and_then(|v| v.integer());
        // SKU product lines: 1 = PREMIUM (Nitro), 11 = FRACTIONAL_PREMIUM (3-day Orbs/Quest Nitro)
        let sku_is_nitro = sku_id
            .as_deref()
            .is_some_and(|id| NITRO_SKU_IDS.contains(&id))
            || matches!(product_line, Some(1) | Some(11));
        let has_sub_id = json_text(e, &["subscription_id"]).is_some();
        // Entitlement types: 2 = PREMIUM_SUBSCRIPTION, 11 = FRACTIONAL_REDEMPTION,
        // 12 = VIRTUAL_CURRENCY_REDEMPTION (only when SKU is Nitro).
        let is_nitro = matches!(ent_type, Some(2) | Some(11))
            || (ent_type == Some(12) && sku_is_nitro)
            || sku_is_nitro
            || has_sub_id;
        if !is_nitro {
            continue;
        }
        // Fractional / virtual-currency Nitro entitlements may be marked `consumed: true`
        // once activated while still granting Nitro until `ends_at`, so never skip future `ends_at`.
        if let Some(end_str) = json_text(e, &["ends_at"]) {
            if let Some(ts) = parse_iso_ms(&end_str) {
                if ts > now && ts > *latest_end {
                    *latest_end = ts;
                }
            }
        } else if !consumed && (ent_type == Some(2) || has_sub_id) {
            *indefinite = true;
        }
    }
}

async fn check_and_redeem_auto_nitro() {
    if !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }
    let epoch = current_epoch();
    let acquired = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch != epoch || st.nitro_check_epoch == Some(epoch) {
            false
        } else {
            st.nitro_check_epoch = Some(epoch);
            true
        }
    });
    if !acquired {
        return;
    }
    check_and_redeem_auto_nitro_inner(epoch).await;
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.nitro_check_epoch == Some(epoch) {
            st.nitro_check_epoch = None;
        }
    });
}

async fn check_and_redeem_auto_nitro_inner(epoch: u64) {
    if !auto_nitro_enabled() || !is_epoch_active(epoch) || is_circuit_breaker_open() {
        return;
    }
    let mut user_id = host::current_user().map(|u| u.to_string()).unwrap_or_default();
    let mut cooldown_key = if user_id.is_empty() {
        "lastAutoNitroAttempt".to_owned()
    } else {
        format!("lastAutoNitroAttempt_{user_id}")
    };
    if nitro_cooldown_active(&cooldown_key) {
        return;
    }

    // 1. Check `/users/@me` first as the authoritative active-Nitro fail-safe.
    let me_res = discord_request(None, "/users/@me", None, 1).await;
    if !me_res.ok || !is_epoch_active(epoch) || !auto_nitro_enabled() {
        return;
    }
    let Some(ref me_data) = me_res.data else {
        return;
    };
    if user_id.is_empty() {
        if let Some(id) = json_text(me_data, &["id"]) {
            user_id = id;
            cooldown_key = format!("lastAutoNitroAttempt_{user_id}");
            if nitro_cooldown_active(&cooldown_key) {
                return;
            }
        }
    }
    let premium_type = me_data.get("premium_type").and_then(|v| v.integer()).unwrap_or(0);
    let premium_source = json_field(me_data, &["premium_state", "premium_source"])
        .and_then(|v| v.integer())
        .unwrap_or(0);
    let user_has_active_premium = premium_type > 0 || premium_source > 0;

    sleep_ms(human_delay_ms(400, 1000)).await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }

    // 2. Check billing subscriptions.
    let sub_res = discord_request(None, "/users/@me/billing/subscriptions", None, 1).await;
    if !sub_res.ok || !is_epoch_active(epoch) || !auto_nitro_enabled() {
        return;
    }
    sleep_ms(human_delay_ms(400, 1000)).await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }

    // 3. Check both general active entitlements AND explicit FRACTIONAL_REDEMPTION (type 11) entitlements.
    let ent_res = discord_request(
        None,
        "/users/@me/entitlements?exclude_ended=true&with_sku=true",
        None,
        1,
    )
    .await;
    if !ent_res.ok || !is_epoch_active(epoch) || !auto_nitro_enabled() {
        return;
    }
    sleep_ms(human_delay_ms(400, 1000)).await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }
    let frac_res = discord_request(
        None,
        "/users/@me/entitlements?exclude_ended=true&entitlement_type=11&with_sku=true",
        None,
        1,
    )
    .await;
    if !frac_res.ok || !is_epoch_active(epoch) || !auto_nitro_enabled() {
        return;
    }

    let now = now_ms();
    let mut latest_end = 0u64;
    let mut indefinite = false;

    if let Some(ref sd) = sub_res.data {
        let list = sd.get("subscriptions").map(|v| v.items()).unwrap_or_else(|| sd.items());
        for s in list {
            let status = s.get("status").and_then(|v| v.integer()).unwrap_or(0);
            let has_plan_item = s
                .get("items")
                .map(|items| items.items().iter().any(|it| json_text(it, &["plan_id"]).is_some()))
                .unwrap_or(false);
            let is_nitro = s.get("type").and_then(|v| v.integer()) == Some(1)
                || json_text(&s, &["plan_id"]).is_some()
                || has_plan_item;
            // 1 = ACTIVE, 2 = PAST_DUE, 3 = CANCELED, 7 = BILLING_RETRY, 9 = PAUSE_PENDING
            if matches!(status, 1 | 2 | 3 | 7 | 9) && is_nitro {
                if let Some(end_str) = json_text(&s, &["current_period_end"])
                    .or_else(|| json_text(&s, &["trial_ends_at"]))
                {
                    if let Some(ts) = parse_iso_ms(&end_str) {
                        if ts > now && ts > latest_end {
                            latest_end = ts;
                        }
                    }
                } else if status == 1 {
                    indefinite = true;
                }
                if let Some(sub_ents) = s.get("entitlements") {
                    let sub_ent_list = sub_ents.items();
                    inspect_nitro_entitlements(&sub_ent_list, now, &mut latest_end, &mut indefinite);
                }
            }
        }
    }

    if let Some(ref ed) = ent_res.data {
        let list = ed.get("entitlements").map(|v| v.items()).unwrap_or_else(|| ed.items());
        inspect_nitro_entitlements(&list, now, &mut latest_end, &mut indefinite);
    }

    if let Some(ref fd) = frac_res.data {
        let list = fd.get("entitlements").map(|v| v.items()).unwrap_or_else(|| fd.items());
        inspect_nitro_entitlements(&list, now, &mut latest_end, &mut indefinite);
    }

    if indefinite || (latest_end > now && latest_end.saturating_sub(now) >= NITRO_RENEW_THRESHOLD_MS) {
        let cleared = STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == epoch && st.nitro_captcha_pending {
                st.nitro_captcha_pending = false;
                true
            } else {
                false
            }
        });
        if cleared {
            refresh_user_panel();
        }
        return;
    }

    // Fail-safe: if Discord reports active Nitro on `/users/@me` (`premium_type > 0`)
    // but we could not verify a concrete expiry timestamp < 12h, NEVER blindly redeem.
    if user_has_active_premium && latest_end <= now {
        let _ = storage::set(
            &cooldown_key,
            &(now.saturating_add(NITRO_ACTIVE_UNKNOWN_COOLDOWN_MS)).to_string(),
        );
        log_warn(&format!(
            "Active Nitro detected (premium_type={premium_type}, premium_source={premium_source}) with unknown expiry; skipping Auto-Nitro redemption."
        ));
        return;
    }

    sleep_ms(human_delay_ms(600, 1500)).await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }
    let Some(orbs_balance) = refresh_orbs_balance(epoch).await else {
        return;
    };
    if orbs_balance == 0 {
        return;
    }
    let balance = orbs_balance as f64;

    sleep_ms(human_delay_ms(600, 1500)).await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }
    let price_res = discord_request(
        None,
        &format!("/store/published-listings/skus/{NITRO_3DAY_SKU_ID}"),
        None,
        1,
    )
    .await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() {
        return;
    }
    let required = price_res
        .data
        .as_ref()
        .and_then(|d| json_f64(d, &["sku", "price", "amount"]).or_else(|| json_f64(d, &["price", "amount"])))
        .filter(|n| *n > 0.0)
        .unwrap_or(NITRO_3DAY_DEFAULT_ORB_PRICE);

    if balance < required {
        return;
    }

    sleep_ms(human_delay_ms(2000, 4500)).await;
    if !is_epoch_active(epoch) || !auto_nitro_enabled() || is_circuit_breaker_open() {
        return;
    }
    let redeem_body = format!("{{\"checkout_session_id\":{}}}", json_escape(&generate_uuid_v4()));
    let redeem_res = discord_request(
        Some(WriteMethod::Post),
        &format!("/virtual-currency/skus/{NITRO_3DAY_SKU_ID}/redeem"),
        Some(redeem_body),
        1,
    )
    .await;

    if redeem_res.ok {
        let redeemed_now = now_ms();
        let mut cooldown_until = redeemed_now.saturating_add(NITRO_REDEEM_COOLDOWN_MS);
        if let Some(ref rd) = redeem_res.data {
            let mut redeem_end = 0u64;
            let mut dummy_indef = false;
            if let Some(end_str) = json_text(rd, &["ends_at"]) {
                if let Some(ts) = parse_iso_ms(&end_str) {
                    redeem_end = ts;
                }
            } else {
                let list = rd.get("entitlements").map(|v| v.items()).unwrap_or_else(|| rd.items());
                inspect_nitro_entitlements(&list, redeemed_now, &mut redeem_end, &mut dummy_indef);
            }
            if redeem_end > redeemed_now.saturating_add(NITRO_RENEW_THRESHOLD_MS) {
                cooldown_until = redeem_end
                    .saturating_sub(NITRO_RENEW_THRESHOLD_MS)
                    .max(redeemed_now.saturating_add(12 * ONE_HOUR_MS))
                    .min(redeemed_now.saturating_add(6 * ONE_DAY_MS));
            }
        }
        let _ = storage::set(&cooldown_key, &cooldown_until.to_string());
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == epoch {
                st.nitro_captcha_pending = false;
            }
        });
        let _ = refresh_orbs_balance(epoch).await;
        refresh_user_panel();
        log_info(&format!("Redeemed 3-day Nitro for {required:.0} Orbs."));
    } else if redeem_res.captcha_required {
        let _ = storage::set(&cooldown_key, &(now_ms().saturating_add(NITRO_RETRY_COOLDOWN_MS)).to_string());
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.account_epoch == epoch {
                st.nitro_captcha_pending = true;
            }
        });
        refresh_user_panel();
        log_warn("CAPTCHA required to redeem 3-day Nitro in Discord Shop.");
    } else {
        let _ = storage::set(&cooldown_key, &(now_ms().saturating_add(NITRO_RETRY_COOLDOWN_MS)).to_string());
    }
}

enum PickerItem {
    Claim(ClaimMeta),
    Start(QuestJob),
}

async fn open_manual_picker() {
    let epoch = current_epoch();
    let already_open = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.picker_open {
            true
        } else {
            st.picker_open = true;
            false
        }
    });
    if already_open {
        return;
    }

    let res = discord_request(None, "/quests/@me", None, 2).await;
    let mut picked: Option<PickerItem> = None;

    if res.ok {
        if let Some(data) = res.data {
            let quests = data.get("quests").map(|q| q.items()).unwrap_or_else(|| data.items());
            apply_ready_quests_snapshot(&quests, epoch);
            let mut entries: Vec<(u8, f64, Choice, PickerItem)> = Vec::new();

            for q in quests {
                if json_text(&q, &["user_status", "claimed_at"]).is_some() {
                    continue;
                }
                let Some(qid) = json_text(&q, &["id"]) else {
                    continue;
                };
                let title = quest_title(&q);
                let completed = json_text(&q, &["user_status", "completed_at"]).is_some();
                let r_exp = reward_expires_ms(&q);

                if completed && !is_ts_expired(r_exp) {
                    entries.push((
                        0,
                        1.0,
                        Choice {
                            label: format!("Claim: {}", truncate_text(&title, 36)),
                            icon: None,
                            danger: false,
                        },
                        PickerItem::Claim(extract_claim_meta(&q, &qid, &title)),
                    ));
                    continue;
                }

                let exp = quest_expires_ms(&q);
                let starts = quest_starts_ms(&q);
                if is_ts_expired(exp) || is_ts_not_started(starts) {
                    continue;
                }
                let now_pick = now_ms();
                if STATE.with(|s| {
                    let st = s.borrow();
                    st.active_ids.contains(&qid)
                        || st
                            .locally_completed_at
                            .get(&qid)
                            .is_some_and(|ts| now_pick.saturating_sub(*ts) < LOCAL_COMPLETE_GRACE_MS)
                }) {
                    continue;
                }
                if let Some(task) = select_task(&q, false) {
                    let enrolled = json_text(&q, &["user_status", "enrolled_at"]).is_some();
                    let kind_label = if task.kind == "video" { "Video" } else { "Game" };
                    let ratio = if task.target > 0.0 {
                        (task.current / task.target).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (tier, prefix) = if task.current > 0.0 {
                        (1, "Resume")
                    } else if enrolled {
                        (2, "Resume")
                    } else {
                        (3, "Start")
                    };
                    let label = format!("{prefix}: {} ({kind_label})", truncate_text(&title, 34));
                    entries.push((
                        tier,
                        ratio,
                        Choice {
                            label,
                            icon: None,
                            danger: false,
                        },
                        PickerItem::Start(QuestJob {
                            quest_id: qid,
                            title,
                            task,
                            orb_reward: quest_orb_reward(&q),
                            is_orb: is_orb_quest(&q),
                            enrolled,
                            traffic_metadata_sealed: json_text(&q, &["traffic_metadata_sealed"]),
                            claim_platform: claim_platform(&q),
                            expires_at_ms: exp,
                            starts_at_ms: starts,
                            rewards_expire_at_ms: r_exp,
                            manual: true,
                            stagger_ms: 0,
                            epoch,
                        }),
                    ));
                }
            }

            entries.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal))
            });

            let mut choices = Vec::with_capacity(entries.len());
            let mut items = Vec::with_capacity(entries.len());
            for (_, _, choice, item) in entries {
                choices.push(choice);
                items.push(item);
            }

            if choices.is_empty() {
                ui::toast("No eligible quests available.");
            } else if let Some(idx) = ui::choose(Some(format!("{PLUGIN_NAME} — Select Quest")), None, choices).await {
                let idx = idx as usize;
                if idx < items.len() {
                    picked = Some(items.swap_remove(idx));
                }
            }
        } else {
            ui::toast("Failed to load quests.");
        }
    } else {
        ui::toast("Failed to load quests.");
    }

    // Release picker lock immediately after dialog closes, before running any quest.
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.account_epoch == epoch {
            st.picker_open = false;
        }
    });

    match picked {
        Some(PickerItem::Claim(meta)) => {
            let _ = claim_reward(&meta, epoch).await;
        }
        Some(PickerItem::Start(job)) => {
            if !enqueue_quest_job(job) {
                ui::toast("Quest already running or account changed.");
            }
        }
        None => {}
    }
}

fn define_plugin_settings() {
    settings::define(&[
        Spec {
            key: "banPrevention".to_owned(),
            title: "Ban Prevention".to_owned(),
            description: Some(
                "ON: waits 24h for newly released quests, waits 1–8s before starting the next quest, avoids activity spoofing, and runs up to 1 video + 1 game. OFF: no 24h wait, starts the next quest immediately (0s delay), and runs up to 1 video + 2 games.".to_owned(),
            ),
            kind: Kind::Switch(SwitchSpec { default: true, holds: None }),
        },
        Spec {
            key: "watchAndPlay".to_owned(),
            title: "Watch & Play".to_owned(),
            description: Some("Enables automatic video watching and game/activity session simulation for quests.".to_owned()),
            kind: Kind::Switch(SwitchSpec { default: true, holds: None }),
        },
        Spec {
            key: "autoNitro".to_owned(),
            title: "Auto-Nitro".to_owned(),
            description: Some("Checks real Nitro status and Orbs balance, then redeems 3-day Nitro when inactive or expiring within 12h.".to_owned()),
            kind: Kind::Switch(SwitchSpec { default: false, holds: None }),
        },
        Spec {
            key: "orbsOnly".to_owned(),
            title: "Orbs Only".to_owned(),
            description: Some("ON: targets only quests rewarding Discord Orbs. OFF: completes all supported quests.".to_owned()),
            kind: Kind::Switch(SwitchSpec { default: true, holds: None }),
        },
        Spec {
            key: "donationsButton".to_owned(),
            title: "Donations".to_owned(),
            description: Some("Open Ko-fi donation page in your browser".to_owned()),
            kind: Kind::Button(None),
        },
        Spec {
            key: "githubButton".to_owned(),
            title: "GitHub".to_owned(),
            description: Some("Open Sunbird-Mission-Complete GitHub repository in your browser".to_owned()),
            kind: Kind::Button(None),
        },
    ]);
}

struct MissionComplete;

#[sunbird_sdk::plugin(
    grants: [discord_write, http],
    description: "Automates Discord Quests with human-like pacing, profile-bar progress panel, and Auto-Nitro via Orbs.",
    version: "1.0.5",
    author: "d4ruerk",
)]
impl Plugin for MissionComplete {
    async fn init() -> Result<(), String> {
        define_plugin_settings();
        if let Ok(panel) = ui::add_user_panel(None) {
            STATE.with(|s| s.borrow_mut().user_panel = Some(panel));
        }
        if let Ok(cmd) = commands::register(
            TAG_CMD_FINISH,
            "finish",
            "Open the manual picker to claim, resume, or start a Discord Quest",
            None,
        ) {
            STATE.with(|s| s.borrow_mut().finish_cmd = Some(cmd));
        }
        host::defer(TAG_SCAN_LOOP, 0);
        host::defer(TAG_NITRO_LOOP, 0);
        log_info(&format!(
            "v{PLUGIN_VERSION} initialized (dynamic unclaimed Orbs/count, smooth progress, anti-ban & background hardening)."
        ));
        Ok(())
    }

    async fn deferred(tag: u32, id: u64) {
        match tag {
            TAG_SCAN_LOOP => {
                if id == 0 {
                    sleep_ms(human_delay_ms(500, 1100)).await;
                }
                run_quest_scan().await;
                sleep_ms(human_delay_ms(SCAN_INTERVAL_MIN_MS, SCAN_INTERVAL_MAX_MS)).await;
                host::defer(TAG_SCAN_LOOP, 1);
            }
            TAG_NITRO_LOOP => {
                sleep_ms(human_delay_ms(5000, 12_000)).await;
                check_and_redeem_auto_nitro().await;
                sleep_ms(human_delay_ms(NITRO_INTERVAL_MIN_MS, NITRO_INTERVAL_MAX_MS)).await;
                host::defer(TAG_NITRO_LOOP, 0);
            }
            TAG_RUN_QUEST => {
                execute_quest_job(id).await;
            }
            TAG_QUICK_SCAN => {
                if ban_prevention_enabled() {
                    sleep_ms(human_delay_ms(NEXT_QUEST_DELAY_MIN_MS, NEXT_QUEST_DELAY_MAX_MS)).await;
                }
                if is_epoch_active(id) && watch_and_play_enabled() {
                    run_quest_scan().await;
                }
            }
            TAG_READY_SYNC_LOOP => {
                sleep_ms(human_delay_ms(READY_SYNC_MIN_MS, READY_SYNC_MAX_MS)).await;
                if !is_epoch_active(id) {
                    return;
                }
                let has_pending = STATE.with(|s| {
                    let st = s.borrow();
                    !st.ready_to_claim.is_empty() || !st.enroll_captcha_quests.is_empty()
                });
                if !has_pending {
                    STATE.with(|s| {
                        let mut st = s.borrow_mut();
                        if st.account_epoch == id {
                            st.ready_sync_scheduled = false;
                        }
                    });
                    return;
                }
                let before = STATE.with(|s| s.borrow().ready_to_claim.len());
                if let Some(after) = sync_ready_quests_only(id).await {
                    if after < before {
                        let _ = refresh_orbs_balance(id).await;
                    }
                }
                let still_pending = STATE.with(|s| {
                    let mut st = s.borrow_mut();
                    if st.account_epoch != id {
                        return false;
                    }
                    let pending = !st.ready_to_claim.is_empty() || !st.enroll_captcha_quests.is_empty();
                    if !pending {
                        st.ready_sync_scheduled = false;
                    }
                    pending
                });
                if still_pending {
                    host::defer(TAG_READY_SYNC_LOOP, id);
                }
            }
            _ => {}
        }
    }

    async fn setting_changed(key: String, value: SettingValue) {
        if key == "watchAndPlay" || key == "orbsOnly" || key == "banPrevention" {
            refresh_user_panel();
        }
        if key == "autoNitro" {
            match value {
                SettingValue::Switch(true) => {
                    check_and_redeem_auto_nitro().await;
                }
                SettingValue::Switch(false) => {
                    STATE.with(|s| s.borrow_mut().nitro_captcha_pending = false);
                    refresh_user_panel();
                }
                _ => {}
            }
            return;
        }
        let trigger_scan = match (key.as_str(), value) {
            ("watchAndPlay", SettingValue::Switch(true)) => true,
            ("orbsOnly" | "banPrevention", SettingValue::Switch(false)) => watch_and_play_enabled(),
            _ => false,
        };
        if trigger_scan {
            run_quest_scan().await;
        }
    }

    async fn setting_pressed(key: String) {
        match key.as_str() {
            "donationsButton" => open_external_url(DONATE_URL),
            "githubButton" => open_external_url(GITHUB_URL),
            _ => {}
        }
    }

    async fn ui_event(_tag: u32, _event: UiEvent, _place: Place) {}

    async fn account_switched(_user: u64) {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.account_epoch = st.account_epoch.wrapping_add(1).max(1);
            st.scan_epoch = None;
            st.rescan_requested = false;
            st.pending_jobs.clear();
            st.active_ids.clear();
            st.active_videos.clear();
            st.active_games.clear();
            st.active_progress.clear();
            st.skipped.clear();
            st.manual_enroll.clear();
            st.manual_claim.clear();
            st.ready_to_claim.clear();
            st.locally_completed_at.clear();
            st.enroll_captcha_quests.clear();
            st.nitro_check_epoch = None;
            st.nitro_captcha_pending = false;
            st.ready_sync_scheduled = false;
            st.total_orbs = None;
            st.global_cooldown_until = 0;
            st.circuit_breaker_until = 0;
            st.consecutive_429 = 0;
            st.enrollment_blocked_until = 0;
            st.picker_open = false;
        });
        refresh_user_panel();
        run_quest_scan().await;
    }

    async fn command(tag: u32, _args: String, _place: Place) -> Outcome {
        if tag == TAG_CMD_FINISH {
            open_manual_picker().await;
            return Outcome::Reply("Quest picker opened.".to_owned());
        }
        Outcome::None
    }
}
