use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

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
    ui::{self, Choice, Place},
};

const PLUGIN_NAME: &str = "Mission Complete";
const GITHUB_URL: &str = "https://github.com/d4ruerk/Sunbird-Mission-Complete";
const DONATE_URL: &str = "https://ko-fi.com/d4ruerk";

const NITRO_3DAY_SKU_ID: &str = "1333912750274904064";
const NITRO_3DAY_DEFAULT_ORB_PRICE: f64 = 1400.0;

const ONE_HOUR_MS: u64 = 60 * 60 * 1000;
const ONE_DAY_MS: u64 = 24 * ONE_HOUR_MS;
const SCAN_INTERVAL_MIN_MS: u64 = 8 * 60 * 1000;
const SCAN_INTERVAL_MAX_MS: u64 = 13 * 60 * 1000;
const NITRO_INTERVAL_MIN_MS: u64 = 28 * 60 * 1000;
const NITRO_INTERVAL_MAX_MS: u64 = 37 * 60 * 1000;
const NITRO_REDEEM_COOLDOWN_MS: u64 = ONE_HOUR_MS;
const NITRO_RETRY_COOLDOWN_MS: u64 = 15 * 60 * 1000;
const SKIPPED_TTL_MS: u64 = 6 * ONE_HOUR_MS;
const MANUAL_ACTION_TTL_MS: u64 = 30 * 60 * 1000;
const CIRCUIT_BREAKER_MS: u64 = 15 * 60 * 1000;
const VIDEO_MAX_STEP_SEC: f64 = 10.0;
const MAX_STALLED_UPDATES: u32 = 6;
const MAX_CONSECUTIVE_ERRORS: u32 = 4;

const TAG_SCAN_LOOP: u32 = 1;
const TAG_NITRO_LOOP: u32 = 2;
const TAG_CMD_FINISH: u32 = 3;

const VIDEO_TASKS: &[&str] = &["WATCH_VIDEO", "WATCH_VIDEO_ON_MOBILE"];
const GAME_TASKS: &[&str] = &["PLAY_ON_DESKTOP", "PLAY_ON_DESKTOP_V2", "PLAY_ACTIVITY"];

struct PluginState {
    rng: u64,
    active_ids: HashSet<String>,
    active_videos: HashSet<String>,
    active_games: HashSet<String>,
    skipped: HashMap<String, u64>,
    manual_enroll: HashMap<String, u64>,
    manual_claim: HashMap<String, u64>,
    global_cooldown_until: u64,
    circuit_breaker_until: u64,
    consecutive_429: u32,
    enrollment_blocked_until: u64,
    picker_open: bool,
    finish_cmd: Option<Command>,
}

impl Default for PluginState {
    fn default() -> Self {
        Self {
            rng: 0x9E37_79B9_7F4A_7C15,
            active_ids: HashSet::new(),
            active_videos: HashSet::new(),
            active_games: HashSet::new(),
            skipped: HashMap::new(),
            manual_enroll: HashMap::new(),
            manual_claim: HashMap::new(),
            global_cooldown_until: 0,
            circuit_breaker_until: 0,
            consecutive_429: 0,
            enrollment_blocked_until: 0,
            picker_open: false,
            finish_cmd: None,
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
    setting_bool("orbsOnly", false)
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
    let parse_u64 = |range: std::ops::Range<usize>| -> Option<i64> {
        std::str::from_utf8(bytes.get(range)?).ok()?.parse::<i64>().ok()
    };
    let year = parse_u64(0..4)?;
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    let month = parse_u64(5..7)?;
    let day = parse_u64(8..10)?;
    let hour = parse_u64(11..13)?;
    let min = parse_u64(14..16)?;
    let sec = parse_u64(17..19)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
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

    let mut total_ms = ((days * 86_400) + hour * 3_600 + min * 60 + sec) * 1_000;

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
            let tz_h = parse_u64(idx..idx + 2).unwrap_or(0);
            idx += 2;
            if idx < bytes.len() && bytes[idx] == b':' {
                idx += 1;
            }
            let tz_m = if idx + 2 <= bytes.len() {
                parse_u64(idx..idx + 2).unwrap_or(0)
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

fn truncate_text(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn open_external_url(url: &str) {
    if !url.starts_with("https://") {
        log_warn(&format!("Blocked invalid external URL: {url}"));
        return;
    }
    if let Err(err) = http::open_url(url) {
        log_warn(&format!("http::open_url failed for {url}: {err:?}"));
        ui::toast(&format!("Unable to open browser: {url}"));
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
    ((2u64.pow(attempt + 1) * 5) * 1000).min(120_000) + human_delay_ms(1200, 3200)
}

async fn sleep_ms(ms: u64) {
    let mut remaining = ms;
    while remaining > 0 {
        let slice = remaining.min(30_000);
        host::sleep(slice as u32).await;
        remaining -= slice;
    }
}

async fn discord_request(method: Option<WriteMethod>, path: &str, body: Option<String>, retries: u32) -> ApiResult {
    for attempt in 0..=retries {
        // Wait for any active circuit breaker / global cooldown
        let wait_ms = STATE.with(|s| {
            let st = s.borrow();
            let now = now_ms();
            let until = st.circuit_breaker_until.max(st.global_cooldown_until);
            if until > now { until - now + 500 } else { 0 }
        });
        if wait_ms > 0 {
            sleep_ms(wait_ms.min(120_000)).await;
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
                let backoff = (2u64.pow(attempt) * 2500).min(30_000) + human_delay_ms(400, 1400);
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
            let trip_breaker = STATE.with(|s| {
                let mut st = s.borrow_mut();
                st.consecutive_429 += 1;
                let now = now_ms();
                st.global_cooldown_until = st.global_cooldown_until.max(now + wait);
                if st.consecutive_429 >= 3 || wait >= 60_000 {
                    st.circuit_breaker_until = now + CIRCUIT_BREAKER_MS + human_delay_ms(15_000, 180_000);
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
                sleep_ms(wait).await;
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
            let backoff = (2u64.pow(attempt) * 3000).min(60_000) + human_delay_ms(600, 1800);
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

#[derive(Clone)]
struct TaskInfo {
    kind: &'static str, // "video" or "game"
    task_type: String,
    target: f64,
    current: f64,
    app_id: Option<String>,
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

fn is_orb_quest(quest: &Value) -> bool {
    let Some(rewards) = json_field(quest, &["config", "rewards_config", "rewards"]) else {
        return false;
    };
    rewards.items().iter().any(|r| {
        let is_vc_type = r.get("type").and_then(|t| t.integer()) == Some(4)
            || json_text(r, &["type"]).is_some_and(|t| t.eq_ignore_ascii_case("VIRTUAL_CURRENCY"));
        let has_orbs = json_f64(r, &["orb_quantity"]).is_some_and(|n| n > 0.0)
            || json_f64(r, &["premium_orb_quantity"]).is_some_and(|n| n > 0.0);
        is_vc_type || has_orbs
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

fn task_progress(quest: &Value, task_type: &str) -> f64 {
    json_f64(quest, &["user_status", "progress", task_type, "value"])
        .or_else(|| json_f64(quest, &["user_status", "progress", task_type]))
        .unwrap_or(0.0)
        .max(0.0)
}

fn is_task_done(quest: &Value, task_type: &str, target: f64) -> bool {
    if json_text(quest, &["user_status", "progress", task_type, "completed_at"]).is_some() {
        return true;
    }
    task_progress(quest, task_type) >= target
}

fn select_task(quest: &Value) -> Option<TaskInfo> {
    let tasks = json_field(quest, &["config", "task_config_v2", "tasks"])
        .or_else(|| json_field(quest, &["config", "task_config", "tasks"]))?;
    let video_order: &[&str] = if is_mobile() {
        &["WATCH_VIDEO_ON_MOBILE", "WATCH_VIDEO"]
    } else {
        VIDEO_TASKS
    };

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

    for &t in GAME_TASKS {
        if let Some(target) = json_f64(&tasks, &[t, "target"]).filter(|n| *n > 0.0) {
            let current = task_progress(quest, t);
            let app_id = json_field(&tasks, &[t, "applications"])
                .and_then(|arr| arr.items().into_iter().find_map(|a| json_text(&a, &["id"])))
                .or_else(|| json_text(quest, &["config", "application", "id"]))
                .or_else(|| json_text(quest, &["config", "application_id"]));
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

    if let Some(v) = videos.into_iter().next() {
        return Some(v);
    }
    games.into_iter().next()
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
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.skipped.len() >= 200 {
            st.skipped.clear();
        }
        st.skipped.insert(quest_id.to_owned(), now_ms());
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
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        let map = match map_kind {
            "enroll" => &mut st.manual_enroll,
            _ => &mut st.manual_claim,
        };
        map.insert(quest_id.to_owned(), now_ms());
    });
}

fn is_quest_expired(quest: &Value) -> bool {
    json_text(quest, &["config", "expires_at"])
        .and_then(|s| parse_iso_ms(&s))
        .is_some_and(|ts| now_ms() >= ts)
}

fn is_quest_not_started(quest: &Value) -> bool {
    json_text(quest, &["config", "starts_at"])
        .and_then(|s| parse_iso_ms(&s))
        .is_some_and(|ts| now_ms() < ts)
}

fn is_reward_expired(quest: &Value) -> bool {
    json_text(quest, &["config", "rewards_config", "rewards_expire_at"])
        .and_then(|s| parse_iso_ms(&s))
        .is_some_and(|ts| now_ms() >= ts)
}

fn anti_ban_wait_ms(quest: &Value) -> u64 {
    let Some(start_ms) = json_text(quest, &["config", "starts_at"]).and_then(|s| parse_iso_ms(&s)) else {
        return 0;
    };
    let unlock = start_ms.saturating_add(ONE_DAY_MS);
    unlock.saturating_sub(now_ms())
}

async fn enroll_quest(quest: &Value, quest_id: &str, title: &str, manual: bool) -> bool {
    if json_text(quest, &["user_status", "enrolled_at"]).is_some() {
        return true;
    }
    let blocked = STATE.with(|s| s.borrow().enrollment_blocked_until > now_ms());
    if blocked {
        return false;
    }
    sleep_ms(human_delay_ms(3000, 8000)).await;
    if is_quest_expired(quest) || is_quest_not_started(quest) {
        return false;
    }
    if !manual && ban_prevention_enabled() && anti_ban_wait_ms(quest) > 0 {
        return false;
    }

    let traffic = json_text(quest, &["traffic_metadata_sealed"])
        .map(|t| json_escape(&t))
        .unwrap_or_else(|| "null".to_owned());
    let body = format!(
        "{{\"location\":{},\"is_targeted\":false,\"metadata_raw\":null,\"metadata_sealed\":null,\"traffic_metadata_sealed\":{traffic}}}",
        quest_location()
    );
    let res = discord_request(Some(WriteMethod::Post), &format!("/quests/{quest_id}/enroll"), Some(body), 2).await;
    if res.captcha_required {
        set_in_ttl("enroll", quest_id);
        ui::notify(
            PLUGIN_NAME,
            Some(&format!("Accept \"{}\" manually in Discord Quests (CAPTCHA required).", truncate_text(title, 36))),
            false,
        );
        return false;
    }
    if !res.ok {
        let msg = res.data.as_ref().and_then(|d| json_text(d, &["message"])).unwrap_or_default().to_lowercase();
        if res.status == 400 && msg.contains("already") && msg.contains("enroll") {
            return true;
        }
        if matches!(res.status, 400 | 401 | 403 | 404) {
            mark_skipped(quest_id);
        }
        return false;
    }
    true
}

async fn run_video_quest(quest_id: &str, title: &str, task: &TaskInfo, manual: bool) -> bool {
    let mut current = task.current;
    let target = task.target;
    let mut last_sent = current;
    let mut failures = 0u32;
    let mut stalled = 0u32;

    sleep_ms(human_delay_ms(4500, 12_000)).await;
    log_info(&format!("Starting video quest \"{title}\" ({:.0}/{target:.0}s, real-time <= 1.0x)", current));

    while current < target {
        if !manual && !watch_and_play_enabled() {
            return false;
        }
        let remaining = target - current;
        let step_min = remaining.min(7.8);
        let step_max = remaining.min(9.8);
        let planned = remaining.min(VIDEO_MAX_STEP_SEC).min(rand_between(step_min, step_max));

        let mut extra_ms = human_delay_ms(250, 1100);
        if remaining > 15.0 && rand_f64() < 0.12 {
            extra_ms += human_delay_ms(1200, 3500);
        }
        let wait_ms = (planned * 1000.0).round() as u64 + extra_ms;
        let step_start = now_ms();
        sleep_ms(wait_ms).await;

        let raw_elapsed = (now_ms().saturating_sub(step_start)) as f64 / 1000.0;
        let elapsed = if raw_elapsed > 0.0 { raw_elapsed } else { planned };
        let ratio = if remaining <= 1.0 { 1.0 } else { rand_between(0.95, 1.0) };
        let delta = (elapsed * ratio).min(planned).min(VIDEO_MAX_STEP_SEC).min(remaining);
        let next_ts = if remaining <= 0.1 {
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
        let res = discord_request(Some(WriteMethod::Post), &format!("/quests/{quest_id}/video-progress"), Some(body), 2).await;
        last_sent = next_ts;

        if !res.ok {
            failures += 1;
            if res.unauthorized || res.forbidden || res.captcha_required || failures >= MAX_CONSECUTIVE_ERRORS {
                if res.unauthorized || res.forbidden || res.captcha_required {
                    mark_skipped(quest_id);
                }
                return false;
            }
            sleep_ms(human_delay_ms(4500, 8500)).await;
            continue;
        }

        failures = 0;
        let prev = current;
        if let Some(ref data) = res.data {
            let nested = data.get("user_status");
            let root = nested.as_ref().unwrap_or(data);
            if let Some(server_val) = json_f64(root, &["progress", &task.task_type, "value"]) {
                if server_val > current {
                    current = server_val;
                }
            } else {
                current = next_ts;
            }
            if json_text(root, &["completed_at"]).is_some()
                || json_text(root, &["progress", &task.task_type, "completed_at"]).is_some()
                || current >= target
            {
                return true;
            }
        } else {
            current = next_ts;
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

    if last_sent < target {
        sleep_ms(human_delay_ms(1200, 2600)).await;
        let body = format!("{{\"timestamp\":{target:.3}}}");
        let _ = discord_request(Some(WriteMethod::Post), &format!("/quests/{quest_id}/video-progress"), Some(body), 2).await;
    }
    true
}

fn heartbeat_body(task_type: &str, app_id: Option<&str>, terminal: bool) -> String {
    if task_type == "PLAY_ACTIVITY" {
        if let Some(id) = app_id {
            format!("{{\"stream_key\":\"call:0:1\",\"application_id\":{},\"terminal\":{terminal}}}", json_escape(id))
        } else {
            format!("{{\"stream_key\":\"call:0:1\",\"terminal\":{terminal}}}")
        }
    } else {
        let id = app_id.unwrap_or("");
        format!("{{\"application_id\":{},\"terminal\":{terminal}}}", json_escape(id))
    }
}

async fn run_game_quest(quest_id: &str, title: &str, task: &TaskInfo, manual: bool) -> bool {
    if task.task_type != "PLAY_ACTIVITY" && task.app_id.is_none() {
        mark_skipped(quest_id);
        return false;
    }

    sleep_ms(human_delay_ms(4500, 12_000)).await;
    let mut current = task.current;
    let target = task.target;
    let mut failures = 0u32;
    let mut stalled = 0u32;
    let mut started = false;
    let mut last_beat = now_ms();

    log_info(&format!("Starting game/activity session \"{title}\" ({:.0}/{target:.0}s)", current));

    while current < target {
        if !manual && !watch_and_play_enabled() {
            break;
        }
        let body = heartbeat_body(&task.task_type, task.app_id.as_deref(), false);
        let res = discord_request(Some(WriteMethod::Post), &format!("/quests/{quest_id}/heartbeat"), Some(body), 2).await;
        if !res.ok {
            failures += 1;
            if res.unauthorized || res.forbidden || res.captcha_required || failures >= MAX_CONSECUTIVE_ERRORS {
                if res.unauthorized || res.forbidden || res.captcha_required {
                    mark_skipped(quest_id);
                }
                return false;
            }
            sleep_ms(human_delay_ms(12_000, 19_000)).await;
            continue;
        }

        let was_started = started;
        started = true;
        failures = 0;
        let prev = current;
        let now = now_ms();
        let elapsed = if was_started { (now.saturating_sub(last_beat)) as f64 / 1000.0 } else { 0.0 };
        last_beat = now;

        let mut has_server_prog = false;
        if let Some(ref data) = res.data {
            let nested = data.get("user_status");
            let root = nested.as_ref().unwrap_or(data);
            if let Some(server_val) = json_f64(root, &["progress", &task.task_type, "value"]) {
                has_server_prog = true;
                current = current.max(server_val);
            }
            if json_text(root, &["completed_at"]).is_some()
                || json_text(root, &["progress", &task.task_type, "completed_at"]).is_some()
                || current >= target
            {
                current = target;
                break;
            }
        }
        if !has_server_prog && elapsed > 0.0 {
            current = (current + elapsed.min(30.0)).min(target);
        }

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
        sleep_ms(human_delay_ms(20_000, 25_500)).await;
    }

    let in_cooldown = STATE.with(|s| {
        let st = s.borrow();
        let now = now_ms();
        now < st.circuit_breaker_until || now < st.global_cooldown_until
    });
    if started && !in_cooldown {
        let term = heartbeat_body(&task.task_type, task.app_id.as_deref(), true);
        let _ = discord_write::send(Write {
            method: WriteMethod::Post,
            path: format!("/quests/{quest_id}/heartbeat"),
            body: Some(term),
        })
        .await;
    }

    current >= target
}

async fn claim_reward(quest: &Value, quest_id: &str, title: &str) -> bool {
    if is_reward_expired(quest) {
        return false;
    }
    sleep_ms(human_delay_ms(3000, 8000)).await;
    if is_reward_expired(quest) {
        return false;
    }

    let traffic = json_text(quest, &["traffic_metadata_sealed"])
        .map(|t| json_escape(&t))
        .unwrap_or_else(|| "null".to_owned());
    let body = format!(
        "{{\"platform\":{},\"location\":{},\"is_targeted\":false,\"metadata_raw\":null,\"metadata_sealed\":null,\"traffic_metadata_sealed\":{traffic}}}",
        claim_platform(quest),
        quest_location()
    );
    let res = discord_request(Some(WriteMethod::Post), &format!("/quests/{quest_id}/claim-reward"), Some(body), 2).await;

    if res.captcha_required {
        set_in_ttl("claim", quest_id);
        ui::notify(
            PLUGIN_NAME,
            Some(&format!("Claim \"{}\" manually in Discord Quests (CAPTCHA required).", truncate_text(title, 36))),
            false,
        );
        return false;
    }
    if !res.ok {
        let msg = res.data.as_ref().and_then(|d| json_text(d, &["message"])).unwrap_or_default().to_lowercase();
        if res.status == 400 && msg.contains("already") && msg.contains("claim") {
            return true;
        }
        if matches!(res.status, 400 | 403 | 404) {
            mark_skipped(quest_id);
        }
        return false;
    }
    ui::toast(&format!("Claimed: {}", truncate_text(title, 32)));
    true
}

async fn run_quest_scan() {
    if !watch_and_play_enabled() {
        return;
    }
    let res = discord_request(None, "/quests/@me", None, 2).await;
    if !res.ok {
        return;
    }
    let Some(data) = res.data else {
        return;
    };
    if let Some(blocked_str) = json_text(&data, &["quest_enrollment_blocked_until"]) {
        if let Some(ts) = parse_iso_ms(&blocked_str) {
            STATE.with(|s| s.borrow_mut().enrollment_blocked_until = ts);
        }
    }
    let quests = data.get("quests").map(|q| q.items()).unwrap_or_else(|| data.items());

    let (max_total, max_videos, max_games) = concurrency_limits();
    let mut video_count = STATE.with(|s| s.borrow().active_videos.len());
    let mut game_count = STATE.with(|s| s.borrow().active_games.len());

    for quest in quests {
        let Some(quest_id) = json_text(&quest, &["id"]) else {
            continue;
        };
        let title = quest_title(&quest);

        if json_text(&quest, &["user_status", "claimed_at"]).is_some() {
            continue;
        }
        if is_skipped(&quest_id) {
            continue;
        }
        if orbs_only_enabled() && !is_orb_quest(&quest) {
            continue;
        }

        // Claim-only quests
        if json_text(&quest, &["user_status", "completed_at"]).is_some() {
            if !is_in_ttl("claim", &quest_id) && !is_reward_expired(&quest) {
                let _ = claim_reward(&quest, &quest_id, &title).await;
            }
            continue;
        }

        if is_quest_expired(&quest) || is_quest_not_started(&quest) {
            continue;
        }
        if json_text(&quest, &["user_status", "enrolled_at"]).is_none() && is_in_ttl("enroll", &quest_id) {
            continue;
        }
        if ban_prevention_enabled() && json_text(&quest, &["user_status", "enrolled_at"]).is_none() && anti_ban_wait_ms(&quest) > 0 {
            continue;
        }

        let Some(task) = select_task(&quest) else {
            continue;
        };

        let already_active = STATE.with(|s| s.borrow().active_ids.contains(&quest_id));
        if already_active {
            continue;
        }

        let can_launch = (video_count + game_count) < max_total
            && ((task.kind == "video" && video_count < max_videos)
                || (task.kind == "game" && game_count < max_games));
        if !can_launch {
            continue;
        }

        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.active_ids.insert(quest_id.clone());
            if task.kind == "video" {
                st.active_videos.insert(quest_id.clone());
            } else {
                st.active_games.insert(quest_id.clone());
            }
        });
        if task.kind == "video" {
            video_count += 1;
        } else {
            game_count += 1;
        }

        if enroll_quest(&quest, &quest_id, &title, false).await {
            let done = if task.kind == "video" {
                run_video_quest(&quest_id, &title, &task, false).await
            } else {
                run_game_quest(&quest_id, &title, &task, false).await
            };
            if done {
                let _ = claim_reward(&quest, &quest_id, &title).await;
            }
        }

        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.active_ids.remove(&quest_id);
            st.active_videos.remove(&quest_id);
            st.active_games.remove(&quest_id);
        });
        if task.kind == "video" {
            video_count = video_count.saturating_sub(1);
        } else {
            game_count = game_count.saturating_sub(1);
        }
    }
}

async fn check_and_redeem_auto_nitro() {
    if !auto_nitro_enabled() {
        return;
    }
    let user_id = host::current_user().map(|u| u.to_string()).unwrap_or_default();
    let cooldown_key = if user_id.is_empty() {
        "lastAutoNitroAttempt".to_owned()
    } else {
        format!("lastAutoNitroAttempt_{user_id}")
    };
    if let Some(raw) = storage::get(&cooldown_key) {
        if let Ok(ts) = raw.trim().parse::<u64>() {
            if now_ms() < ts && ts < now_ms().saturating_add(7 * ONE_DAY_MS) {
                return;
            }
        }
    }

    let sub_res = discord_request(None, "/users/@me/billing/subscriptions", None, 1).await;
    let ent_res = discord_request(None, "/users/@me/entitlements?exclude_ended=true", None, 1).await;
    if !sub_res.ok || !ent_res.ok {
        return;
    }
    let now = now_ms();
    let mut latest_end = 0u64;
    let mut indefinite = false;

    if let Some(ref sd) = sub_res.data {
        let list = sd.get("subscriptions").map(|v| v.items()).unwrap_or_else(|| sd.items());
        for s in list {
            let status = s.get("status").and_then(|v| v.integer()).unwrap_or(0);
            let is_nitro = s.get("type").and_then(|v| v.integer()) == Some(1) || s.get("plan_id").is_some();
            if (status == 1 || status == 3) && is_nitro {
                if let Some(end_str) = json_text(&s, &["current_period_end"]).or_else(|| json_text(&s, &["trial_ends_at"])) {
                    if let Some(ts) = parse_iso_ms(&end_str) {
                        if ts > now && ts > latest_end {
                            latest_end = ts;
                        }
                    }
                } else {
                    indefinite = true;
                }
            }
        }
    }

    if let Some(ref ed) = ent_res.data {
        let list = ed.get("entitlements").map(|v| v.items()).unwrap_or_else(|| ed.items());
        for e in list {
            if e.get("deleted").and_then(|v| v.boolean()) == Some(true) {
                continue;
            }
            let is_nitro = json_text(&e, &["sku_id"]).as_deref() == Some(NITRO_3DAY_SKU_ID)
                || (e.get("subscription_id").is_some() && e.get("consumed").and_then(|v| v.boolean()) != Some(true));
            if !is_nitro {
                continue;
            }
            if let Some(end_str) = json_text(&e, &["ends_at"]) {
                if let Some(ts) = parse_iso_ms(&end_str) {
                    if ts > now && ts > latest_end {
                        latest_end = ts;
                    }
                }
            } else {
                indefinite = true;
            }
        }
    }

    if indefinite || (latest_end > now && latest_end - now > ONE_DAY_MS) {
        return;
    }

    let bal_res = discord_request(None, "/users/@me/virtual-currency/balance", None, 1).await;
    let Some(bal_data) = bal_res.data else {
        return;
    };
    let balance = json_f64(&bal_data, &["balance"])
        .or_else(|| json_f64(&bal_data, &["virtual_currency_balance"]))
        .or_else(|| json_f64(&bal_data, &["orbs"]))
        .or_else(|| json_f64(&bal_data, &["amount"]))
        .unwrap_or(0.0);

    let price_res = discord_request(None, &format!("/store/published-listings/skus/{NITRO_3DAY_SKU_ID}"), None, 1).await;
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
    let redeem_body = format!("{{\"checkout_session_id\":{}}}", json_escape(&generate_uuid_v4()));
    let redeem_res = discord_request(
        Some(WriteMethod::Post),
        &format!("/virtual-currency/skus/{NITRO_3DAY_SKU_ID}/redeem"),
        Some(redeem_body),
        1,
    )
    .await;

    if redeem_res.ok {
        let _ = storage::set(&cooldown_key, &(now_ms() + NITRO_REDEEM_COOLDOWN_MS).to_string());
        ui::notify(PLUGIN_NAME, Some(&format!("Redeemed 3-day Nitro for {required:.0} Orbs.")), false);
    } else if redeem_res.captcha_required {
        let _ = storage::set(&cooldown_key, &(now_ms() + NITRO_RETRY_COOLDOWN_MS).to_string());
        ui::notify(PLUGIN_NAME, Some("Redeem 3-day Nitro manually in Discord Shop (CAPTCHA required)."), false);
    } else {
        let _ = storage::set(&cooldown_key, &(now_ms() + NITRO_RETRY_COOLDOWN_MS).to_string());
    }
}

async fn open_manual_picker() {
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
    if let Some(data) = res.data {
        let quests = data.get("quests").map(|q| q.items()).unwrap_or_else(|| data.items());
        let mut selectable = Vec::new();
        let mut choices = Vec::new();
        for q in quests {
            if json_text(&q, &["user_status", "claimed_at"]).is_some() {
                continue;
            }
            let Some(qid) = json_text(&q, &["id"]) else {
                continue;
            };
            let title = quest_title(&q);
            let completed = json_text(&q, &["user_status", "completed_at"]).is_some();
            if completed && !is_reward_expired(&q) {
                choices.push(Choice {
                    label: format!("Claim: {}", truncate_text(&title, 36)),
                    icon: None,
                    danger: false,
                });
                selectable.push((q, qid, title, None, true));
            } else if !is_quest_expired(&q) && !is_quest_not_started(&q) {
                if let Some(task) = select_task(&q) {
                    let kind_label = if task.kind == "video" { "Video" } else { "Game" };
                    choices.push(Choice {
                        label: format!("Start: {} ({kind_label})", truncate_text(&title, 36)),
                        icon: None,
                        danger: false,
                    });
                    selectable.push((q, qid, title, Some(task), false));
                }
            }
        }

        if choices.is_empty() {
            ui::toast("No eligible quests available.");
        } else if let Some(idx) = ui::choose(Some("Mission Complete — Select Quest".to_owned()), None, choices).await {
            if let Some((q, qid, title, task_opt, claim_only)) = selectable.get(idx as usize) {
                if *claim_only {
                    let _ = claim_reward(q, qid, title).await;
                } else if let Some(task) = task_opt {
                    if enroll_quest(q, qid, title, true).await {
                        let done = if task.kind == "video" {
                            run_video_quest(qid, title, task, true).await
                        } else {
                            run_game_quest(qid, title, task, true).await
                        };
                        if done {
                            let _ = claim_reward(q, qid, title).await;
                        }
                    }
                }
            }
        }
    } else {
        ui::toast("Failed to load quests.");
    }

    STATE.with(|s| s.borrow_mut().picker_open = false);
}

fn define_plugin_settings() {
    settings::define(&[
        Spec {
            key: "banPrevention".to_owned(),
            title: "Ban Prevention".to_owned(),
            description: Some(
                "ON: waits 24h for newly released quests (older quests run immediately) and runs up to 1 video + 1 game. OFF: no 24h wait and up to 1 video + 2 games. Human-like pacing is always active.".to_owned(),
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
            description: Some("Checks real Nitro status and Orbs balance, then redeems 3-day Nitro when inactive or expiring within 24h.".to_owned()),
            kind: Kind::Switch(SwitchSpec { default: false, holds: None }),
        },
        Spec {
            key: "orbsOnly".to_owned(),
            title: "Orbs Only".to_owned(),
            description: Some("ON: targets only quests rewarding Discord Orbs. OFF: completes all supported quests.".to_owned()),
            kind: Kind::Switch(SwitchSpec { default: false, holds: None }),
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
    description: "Automates Discord Quests with human-like pacing and Auto-Nitro via Orbs.",
    version: "1.0.0",
    author: "d4ruerk",
)]
impl Plugin for MissionComplete {
    async fn init() -> Result<(), String> {
        define_plugin_settings();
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
        log_info("Rust/Wasm plugin initialized (24/7 human-like pacing, browser openUrl enabled).");
        Ok(())
    }

    async fn deferred(tag: u32, _id: u64) {
        match tag {
            TAG_SCAN_LOOP => {
                sleep_ms(human_delay_ms(2200, 4800)).await;
                run_quest_scan().await;
                sleep_ms(human_delay_ms(SCAN_INTERVAL_MIN_MS, SCAN_INTERVAL_MAX_MS)).await;
                host::defer(TAG_SCAN_LOOP, 0);
            }
            TAG_NITRO_LOOP => {
                sleep_ms(human_delay_ms(5000, 12_000)).await;
                check_and_redeem_auto_nitro().await;
                sleep_ms(human_delay_ms(NITRO_INTERVAL_MIN_MS, NITRO_INTERVAL_MAX_MS)).await;
                host::defer(TAG_NITRO_LOOP, 0);
            }
            _ => {}
        }
    }

    async fn setting_pressed(key: String) {
        match key.as_str() {
            "donationsButton" => open_external_url(DONATE_URL),
            "githubButton" => open_external_url(GITHUB_URL),
            _ => {}
        }
    }

    async fn command(tag: u32, _args: String, _place: Place) -> Outcome {
        if tag == TAG_CMD_FINISH {
            open_manual_picker().await;
            return Outcome::Reply("Quest picker opened.".to_owned());
        }
        Outcome::None
    }
}
