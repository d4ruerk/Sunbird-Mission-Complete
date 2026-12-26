// @description Automates Discord Quests with human-like pacing and Auto-Nitro via Orbs.
// @version 1.0.0
// @author d4ruerk
// @permissions discord http

"use strict";

(function () {
    // =========================================================================
    // 1. CONSTANTS & CONFIGURATION
    // =========================================================================

    const PLUGIN_NAME = "Mission Complete";
    const PLUGIN_VERSION = "1.0.0";
    const GITHUB_URL = "https://github.com/d4ruerk/Sunbird-Mission-Complete";
    const DONATE_URL = "https://ko-fi.com/d4ruerk";

    const NITRO_3DAY_SKU_ID = "1333912750274904064";
    const NITRO_3DAY_DEFAULT_ORB_PRICE = 1400;

    const ONE_HOUR_MS = 60 * 60 * 1000;
    const ONE_DAY_MS = 24 * ONE_HOUR_MS;
    const NITRO_RENEW_THRESHOLD_MS = ONE_DAY_MS;

    const SLEEP_SLICE_MS = 500;
    const MAX_PHOENIX_SLEEP_MS = 3500000; // Safely below Sunbird's 1h phoenix.sleep limit
    const SCAN_INTERVAL_MIN_MS = 8 * 60 * 1000;
    const SCAN_INTERVAL_MAX_MS = 13 * 60 * 1000;
    const AUTO_NITRO_INTERVAL_MIN_MS = 28 * 60 * 1000;
    const AUTO_NITRO_INTERVAL_MAX_MS = 37 * 60 * 1000;
    const NITRO_REDEEM_COOLDOWN_MS = ONE_HOUR_MS;
    const NITRO_RETRY_COOLDOWN_MS = 15 * 60 * 1000;
    const INITIAL_READY_WAIT_BASE_MS = 2000;
    const INITIAL_READY_MAX_ATTEMPTS = 8;

    const MAX_CONSECUTIVE_ERRORS = 4;
    const MAX_STALLED_UPDATES = 6;
    const MAX_SKIPPED_CACHE_SIZE = 200;
    const SKIPPED_TTL_MS = 6 * ONE_HOUR_MS;
    const MANUAL_ACTION_TTL_MS = 30 * 60 * 1000;

    // Unified human-like camouflaging profile (ALWAYS active regardless of Ban Prevention ON/OFF:
    // real-time <= 1.0x video with occasional pauses, natural heartbeats, and gaussian delays)
    const HUMAN_TIMING = {
        enrollDelay: [3000, 8000],
        launchDelay: [4500, 12000],
        claimDelay: [3000, 8000],
        betweenQuests: [15000, 45000],
        staggerDelay: [10000, 24000],
        heartbeat: [20000, 25500],
        videoStepSec: [7.8, 9.8],
        videoPauseChance: 0.12,
        videoPauseMs: [1200, 3500],
    };

    const VIDEO_MAX_STEP_ADVANCE_SEC = 10; // Discord server-side video leeway cap
    const RATE_LIMIT_CIRCUIT_BREAKER_MS = 15 * 60 * 1000;
    const CIRCUIT_BREAKER_429_THRESHOLD = 3;
    const CIRCUIT_BREAKER_RETRY_AFTER_SEC = 60;

    const VIDEO_TASKS = ["WATCH_VIDEO", "WATCH_VIDEO_ON_MOBILE"];
    const GAME_TASKS = ["PLAY_ON_DESKTOP", "PLAY_ON_DESKTOP_V2", "PLAY_ACTIVITY"];
    const SUPPORTED_TASK_SET = new Set([...VIDEO_TASKS, ...GAME_TASKS]);

    const REWARD_TYPE_VIRTUAL_CURRENCY = 4;
    const REWARD_PLATFORM_CROSS_PLATFORM = 0;

    const PLATFORM = typeof phoenix !== "undefined" && typeof phoenix.platform === "string"
        ? phoenix.platform
        : "unknown";
    const IS_MOBILE = PLATFORM === "android" || PLATFORM === "ios";
    const QUEST_LOCATION = IS_MOBILE ? 12 : 11;

    // Native Phoenix Mana drawables (addHeaderButton requires res:// icons, not raw SVG)
    const HEADER_ICON = IS_MOBILE ? "res://ic_mana_checkmark_large" : "res://ic_mana_trophy";

    const SETTINGS_DEFAULTS = {
        banPrevention: true,
        watchAndPlay: true,
        autoNitro: false,
        orbsOnly: false,
    };

    // =========================================================================
    // 2. INTERNAL STATE & LIFECYCLE
    // =========================================================================

    let isInitialized = false;
    let isUnloaded = false;
    let activeGeneration = 0;
    let currentAccountId = null;
    let sharedReadyPromise = null;
    let sharedReadyGen = -1;

    const activeQuestIds = new Set();
    const activeGameQuestIds = new Set();
    const activeVideoQuestIds = new Set();
    const manualQuestIds = new Set();
    const cancelledQuestIds = new Set();

    const activeProgressMap = new Map();

    // Maps questId -> timestamp (TTL-based so manual actions & transient skips recover cleanly)
    const manualEnrollNeededMap = new Map();
    const manualClaimNeededMap = new Map();
    const skippedQuestMap = new Map();

    let headerButtonHandle = null;
    let userPanelHandle = null;
    let commandRemover = null;
    let accountSwitchRemover = null;
    let isPickerOpen = false;
    let lastStatusUiRefresh = 0;

    let globalCooldownUntil = 0;
    let circuitBreakerUntil = 0;
    let consecutive429Count = 0;
    let enrollmentBlockedUntil = 0;

    let isScanning = false;
    let rescanRequested = false;
    let pendingScanToken = 0;
    let pendingScanTargetAt = 0;
    let isAutoNitroChecking = false;

    // =========================================================================
    // 3. SUNBIRD SETTINGS
    // =========================================================================

    const settings = phoenix.settings.define({
        banPrevention: {
            type: "switch",
            title: "Ban Prevention",
            description:
                "ON: waits 24h for newly released quests (older quests run immediately) and runs up to 1 video + 1 game simultaneously. OFF: no 24h wait and up to 1 video + 2 games simultaneously. Human-like activity camouflaging is always active in both modes.",
            default: SETTINGS_DEFAULTS.banPrevention,
            onChange: (enabled) => {
                if (!isInitialized || isUnloaded) return;
                const isOn = toBool(enabled, SETTINGS_DEFAULTS.banPrevention);
                phoenix.log.info(
                    `[${PLUGIN_NAME}] Ban Prevention: ${isOn ? "ON (24h wait for new quests, max 1 video + 1 game)" : "OFF (no 24h wait, max 1 video + 2 games)"}`
                );
                if (isOn) enforceConcurrencyLimits();
                else triggerScanSoon(humanDelayMs(1200, 3000));
                refreshStatusUi(true);
            },
        },
        watchAndPlay: {
            type: "switch",
            title: "Watch & Play",
            description:
                "Enables automatic video watching and game/activity session simulation to complete quests.",
            default: SETTINGS_DEFAULTS.watchAndPlay,
            onChange: (enabled) => {
                if (!isInitialized || isUnloaded) return;
                const isOn = toBool(enabled, SETTINGS_DEFAULTS.watchAndPlay);
                phoenix.log.info(`[${PLUGIN_NAME}] Watch & Play: ${isOn ? "ON" : "OFF"}`);
                if (isOn) triggerScanSoon(humanDelayMs(1000, 2500));
                refreshStatusUi(true);
            },
        },
        autoNitro: {
            type: "switch",
            title: "Auto-Nitro",
            description:
                "Checks real Nitro status (compatible with FakeNitro) and Orbs balance, then redeems 3-day Nitro automatically when Nitro is inactive or expiring within 24h.",
            default: SETTINGS_DEFAULTS.autoNitro,
            onChange: (enabled) => {
                if (!isInitialized || isUnloaded) return;
                const isOn = toBool(enabled, SETTINGS_DEFAULTS.autoNitro);
                phoenix.log.info(`[${PLUGIN_NAME}] Auto-Nitro: ${isOn ? "ON" : "OFF"}`);
                if (isOn) {
                    const gen = activeGeneration;
                    waitForDiscordReady(gen)
                        .then((ready) => {
                            if (ready && isAutoNitroEnabled()) return checkAndRedeemAutoNitro(gen);
                        })
                        .catch((err) =>
                            phoenix.log.error(`[${PLUGIN_NAME}] Auto-Nitro error:`, String(err))
                        );
                }
            },
        },
        orbsOnly: {
            type: "switch",
            title: "Orbs Only",
            description:
                "ON: automatically targets only quests that reward Discord Orbs. OFF: completes all supported quests.",
            default: SETTINGS_DEFAULTS.orbsOnly,
            onChange: (enabled) => {
                if (!isInitialized || isUnloaded) return;
                const isOn = toBool(enabled, SETTINGS_DEFAULTS.orbsOnly);
                phoenix.log.info(`[${PLUGIN_NAME}] Orbs Only: ${isOn ? "ON" : "OFF"}`);
                triggerScanSoon(humanDelayMs(1200, 2800));
            },
        },
        donationsButton: {
            type: "button",
            title: "Donations",
            description: "Open Ko-fi donation page in your browser",
            onPress: () => openExternalUrl(DONATE_URL),
        },
        githubButton: {
            type: "button",
            title: "GitHub",
            description: "Open Sunbird-Mission-Complete GitHub repository in your browser",
            onPress: () => openExternalUrl(GITHUB_URL),
        },
    });

    // =========================================================================
    // 4. SETTINGS READERS, HUMAN TIMING & ASYNC UTILITIES
    // =========================================================================

    function toBool(value, fallback) {
        if (typeof value === "boolean") return value;
        if (value === "true" || value === 1 || value === "1") return true;
        if (value === "false" || value === 0 || value === "0") return false;
        return fallback;
    }

    // Read directly from the live `settings` proxy returned by `phoenix.settings.define`
    function readSetting(key, fallback) {
        try {
            if (settings && typeof settings === "object" && key in settings) {
                const v = settings[key];
                if (v !== undefined && v !== null) return v;
            }
        } catch (err) {
            phoenix.log.debug(`[${PLUGIN_NAME}] readSetting(${key}) failed: ${String(err)}`);
        }
        return fallback;
    }

    function isBanPreventionEnabled() {
        return toBool(readSetting("banPrevention", SETTINGS_DEFAULTS.banPrevention), SETTINGS_DEFAULTS.banPrevention);
    }

    function isWatchAndPlayEnabled() {
        return toBool(readSetting("watchAndPlay", SETTINGS_DEFAULTS.watchAndPlay), SETTINGS_DEFAULTS.watchAndPlay);
    }

    function isAutoNitroEnabled() {
        return toBool(readSetting("autoNitro", SETTINGS_DEFAULTS.autoNitro), SETTINGS_DEFAULTS.autoNitro);
    }

    function isOrbsOnlyEnabled() {
        return toBool(readSetting("orbsOnly", SETTINGS_DEFAULTS.orbsOnly), SETTINGS_DEFAULTS.orbsOnly);
    }

    function getTimingProfile() {
        return HUMAN_TIMING;
    }

    function getConcurrencyLimits() {
        if (isBanPreventionEnabled()) {
            return { maxTotal: 2, maxGames: 1, maxVideos: 1 };
        }
        return { maxTotal: 3, maxGames: 2, maxVideos: 1 };
    }

    function countActiveInSet(set) {
        let count = 0;
        for (const id of set) {
            if (!cancelledQuestIds.has(id)) count++;
        }
        return count;
    }

    function enforceConcurrencyLimits() {
        const limits = getConcurrencyLimits();
        let changed = false;

        const activeGamesCount = countActiveInSet(activeGameQuestIds);
        if (activeGamesCount > limits.maxGames) {
            const autoGames = Array.from(activeGameQuestIds).filter(
                (id) => !manualQuestIds.has(id) && !cancelledQuestIds.has(id)
            );
            let excess = activeGamesCount - limits.maxGames;
            for (let i = autoGames.length - 1; i >= 0 && excess > 0; i--) {
                cancelledQuestIds.add(autoGames[i]);
                excess--;
                changed = true;
            }
        }

        const activeVideosCount = countActiveInSet(activeVideoQuestIds);
        if (activeVideosCount > limits.maxVideos) {
            const autoVideos = Array.from(activeVideoQuestIds).filter(
                (id) => !manualQuestIds.has(id) && !cancelledQuestIds.has(id)
            );
            let excess = activeVideosCount - limits.maxVideos;
            for (let i = autoVideos.length - 1; i >= 0 && excess > 0; i--) {
                cancelledQuestIds.add(autoVideos[i]);
                excess--;
                changed = true;
            }
        }

        const activePlayIds = new Set([...activeVideoQuestIds, ...activeGameQuestIds]);
        const remainingAuto = Array.from(activePlayIds).filter(
            (id) => !manualQuestIds.has(id) && !cancelledQuestIds.has(id)
        );
        const activeNonCancelled = countActiveInSet(activePlayIds);
        if (activeNonCancelled > limits.maxTotal) {
            let excess = activeNonCancelled - limits.maxTotal;
            for (let i = remainingAuto.length - 1; i >= 0 && excess > 0; i--) {
                cancelledQuestIds.add(remainingAuto[i]);
                excess--;
                changed = true;
            }
        }

        if (changed) refreshStatusUi(true);
    }

    // Abort an auto quest only when cancelled or incompatible with current toggle settings
    function shouldAbortAutoQuest(quest, isManual, isWatchOrGameStep) {
        if (cancelledQuestIds.has(quest.id)) return true;
        if (isManual) return false;
        if (isWatchOrGameStep && !isWatchAndPlayEnabled()) return true;
        if (isOrbsOnlyEnabled() && !isOrbQuest(quest)) return true;
        return false;
    }

    function clamp(value, min, max) {
        return Math.max(min, Math.min(max, value));
    }

    function randomBetween(min, max) {
        return min + Math.random() * (max - min);
    }

    function gaussianRandom(mean, stdDev) {
        let u = 0;
        let v = 0;
        while (u <= 1e-7) u = Math.random();
        while (v <= 1e-7) v = Math.random();
        return Math.sqrt(-2.0 * Math.log(u)) * Math.cos(2.0 * Math.PI * v) * stdDev + mean;
    }

    // Bell-curve human-like delay clamped to [minMs, maxMs]
    function humanDelayMs(minMs, maxMs) {
        const lo = Math.min(minMs, maxMs);
        const hi = Math.max(minMs, maxMs);
        if (hi <= lo) return Math.max(0, Math.round(lo));
        const mean = (lo + hi) / 2;
        const stdDev = (hi - lo) / 5;
        return Math.round(clamp(gaussianRandom(mean, stdDev), lo, hi));
    }

    function humanDelayRange(range) {
        return humanDelayMs(range[0], range[1]);
    }

    function generateUuidV4() {
        const hex = "0123456789abcdef";
        let out = "";
        for (let i = 0; i < 36; i++) {
            if (i === 8 || i === 13 || i === 18 || i === 23) out += "-";
            else if (i === 14) out += "4";
            else if (i === 19) out += hex[(Math.floor(Math.random() * 16) & 0x3) | 0x8];
            else out += hex[Math.floor(Math.random() * 16)];
        }
        return out;
    }

    function truncateText(text, maxLen) {
        const str = String(text || "").trim();
        const chars = Array.from(str);
        if (chars.length <= maxLen) return str;
        return `${chars.slice(0, Math.max(1, maxLen - 1)).join("").trimEnd()}…`;
    }

    function formatDuration(seconds) {
        const total = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
        const hours = Math.floor(total / 3600);
        const mins = Math.floor((total % 3600) / 60);
        const secs = total % 60;
        if (hours > 0) {
            return `${hours}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
        }
        return `${mins}:${String(secs).padStart(2, "0")}`;
    }

    function safeStorageGetNumber(key, fallback) {
        try {
            const val = phoenix.storage?.get?.(key);
            if (typeof val !== "number" || !Number.isFinite(val)) return fallback;
            // Guard against corrupted future timestamps (> 7 days ahead)
            if (val > Date.now() + 7 * ONE_DAY_MS) return fallback;
            return val;
        } catch (_) {
            return fallback;
        }
    }

    function safeStorageSet(key, value) {
        try {
            phoenix.storage?.set?.(key, value);
        } catch (err) {
            phoenix.log.debug(`[${PLUGIN_NAME}] storage.set(${key}) failed: ${String(err)}`);
        }
    }

    function openExternalUrl(url) {
        if (typeof url !== "string" || !/^https:\/\//i.test(url)) {
            phoenix.log.warn(`[${PLUGIN_NAME}] Blocked invalid external URL: ${String(url)}`);
            return false;
        }
        if (typeof phoenix.ui?.openUrl === "function") {
            try {
                phoenix.ui.openUrl(url);
                return true;
            } catch (err) {
                phoenix.log.warn(`[${PLUGIN_NAME}] phoenix.ui.openUrl failed for ${url}: ${String(err)}`);
            }
        } else {
            phoenix.log.warn(`[${PLUGIN_NAME}] phoenix.ui.openUrl is unavailable (ensure 'http' permission is granted).`);
        }
        phoenix.ui.toast?.(`Unable to open browser: ${url}`);
        return false;
    }

    function logRuntimeDiagnostics() {
        try {
            const checks = {
                platform: PLATFORM,
                "discord.get": typeof phoenix?.discord?.get,
                "discord.post": typeof phoenix?.discord?.post,
                "discord.request": typeof phoenix?.discord?.request,
                "discord.me": typeof phoenix?.discord?.me,
                "ui.addHeaderButton": typeof phoenix?.ui?.addHeaderButton,
                "ui.addUserPanel": typeof phoenix?.ui?.addUserPanel,
                "ui.choose": typeof phoenix?.ui?.choose,
                "ui.openUrl": typeof phoenix?.ui?.openUrl,
                "storage.get": typeof phoenix?.storage?.get,
                "sleep": typeof phoenix?.sleep,
            };
            const summary = Object.entries(checks).map(([k, v]) => `${k}=${v}`).join(", ");
            phoenix.log.info(`[${PLUGIN_NAME}] Runtime capabilities: ${summary}`);
        } catch (err) {
            phoenix.log.debug(`[${PLUGIN_NAME}] Diagnostics error: ${String(err)}`);
        }
    }

    function isActiveGen(gen) {
        return !isUnloaded && gen === activeGeneration;
    }

    function pruneTtlMap(map, ttlMs, maxSize) {
        const now = Date.now();
        for (const [key, ts] of map.entries()) {
            if (!Number.isFinite(ts) || now - ts >= ttlMs) {
                map.delete(key);
            }
        }
        if (typeof maxSize === "number" && map.size > maxSize) {
            const excess = map.size - maxSize;
            let removed = 0;
            for (const key of map.keys()) {
                map.delete(key);
                removed++;
                if (removed >= excess) break;
            }
        }
    }

    function isInTtlMap(map, key, ttlMs) {
        if (!map.has(key)) return false;
        const ts = map.get(key);
        if (!Number.isFinite(ts) || Date.now() - ts >= ttlMs) {
            map.delete(key);
            return false;
        }
        return true;
    }

    function markSkipped(questId) {
        pruneTtlMap(skippedQuestMap, SKIPPED_TTL_MS, MAX_SKIPPED_CACHE_SIZE - 1);
        skippedQuestMap.set(questId, Date.now());
    }

    async function cancellableSleep(totalMs, gen, shouldAbortFn) {
        const safeMs = Number.isFinite(totalMs) && totalMs > 0 ? totalMs : 0;
        const deadline = Date.now() + safeMs;

        while (Date.now() < deadline) {
            if (!isActiveGen(gen)) return false;
            if (typeof shouldAbortFn === "function" && shouldAbortFn()) return false;

            const remaining = deadline - Date.now();
            if (remaining <= 0) break;

            const slice = Math.min(SLEEP_SLICE_MS, MAX_PHOENIX_SLEEP_MS, Math.max(50, remaining));
            try {
                await phoenix.sleep(slice);
            } catch (err) {
                phoenix.log.debug(`[${PLUGIN_NAME}] phoenix.sleep interrupted: ${String(err)}`);
                return false;
            }
        }

        return isActiveGen(gen) && !(typeof shouldAbortFn === "function" && shouldAbortFn());
    }

    function triggerScanSoon(delayMs) {
        const gen = activeGeneration;
        if (!isActiveGen(gen)) return;

        const safeDelay = Number.isFinite(delayMs) && delayMs > 0 ? delayMs : 0;

        if (isScanning) {
            rescanRequested = true;
            return;
        }

        const targetAt = Date.now() + safeDelay;
        if (pendingScanToken !== 0 && pendingScanTargetAt > 0 && pendingScanTargetAt < targetAt) {
            return;
        }

        const myToken = ++pendingScanToken;
        pendingScanTargetAt = targetAt;

        const run = async () => {
            try {
                if (safeDelay > 0) {
                    const ok = await cancellableSleep(safeDelay, gen, () => pendingScanToken !== myToken);
                    if (!ok) return;
                }
                if (pendingScanToken !== myToken || !isActiveGen(gen)) return;

                pendingScanToken = 0;
                pendingScanTargetAt = 0;
                await runQuestScan(gen);
            } catch (err) {
                phoenix.log.error(`[${PLUGIN_NAME}] Scheduled quest scan error:`, String(err));
            } finally {
                if (pendingScanToken === myToken) {
                    pendingScanToken = 0;
                    pendingScanTargetAt = 0;
                }
            }
        };

        run();
    }

    // =========================================================================
    // 5. DISCORD HTTP WRAPPER (SUNBIRD-NATIVE, NO CAPTCHA SOLVING)
    // =========================================================================

    function normalizeDiscordResponse(res) {
        if (!res || typeof res !== "object") {
            return { ok: false, status: 0, data: null };
        }

        const status =
            typeof res.status === "number" ? res.status :
            typeof res.statusCode === "number" ? res.statusCode :
            res.ok === true ? 200 : 0;
        const ok = res.ok === true || (status >= 200 && status < 300);

        let data = null;
        if (status !== 204) {
            try {
                if (typeof res.text === "function") {
                    const raw = res.text();
                    if (typeof raw === "string") {
                        const trimmed = raw.trim();
                        if (trimmed.length > 0 && (trimmed[0] === "{" || trimmed[0] === "[")) {
                            data = JSON.parse(trimmed);
                        }
                    }
                } else if (typeof res.json === "function") {
                    data = res.json();
                } else if (typeof res.body === "string") {
                    const trimmed = res.body.trim();
                    if (trimmed.length > 0 && (trimmed[0] === "{" || trimmed[0] === "[")) {
                        data = JSON.parse(trimmed);
                    }
                } else if (res.data && typeof res.data === "object") {
                    data = res.data;
                }
            } catch (_) {
                data = null;
            }
        }

        return { ok, status, data };
    }

    function readRetryAfterSeconds(data) {
        const raw = typeof data?.retry_after === "string" ? Number(data.retry_after) : data?.retry_after;
        if (typeof raw === "number" && Number.isFinite(raw) && raw >= 0) {
            return clamp(raw, 1, 3600);
        }
        return null;
    }

    function isCaptchaChallenge(data) {
        return Boolean(
            data &&
            typeof data === "object" &&
            (data.captcha_key || data.captcha_sitekey || data.captcha_service)
        );
    }

    async function invokeDiscordMethod(upper, path, body) {
        const d = phoenix.discord;
        if (!d) throw new Error("phoenix.discord is unavailable (missing 'discord' permission)");

        if (upper === "GET") {
            if (typeof d.get === "function") return await d.get(path);
            if (typeof d.request === "function") return await d.request(path, { method: "GET" });
            throw new Error("phoenix.discord.get/request unavailable");
        }
        if (upper === "POST") {
            if (typeof d.post === "function") return await d.post(path, body);
            if (typeof d.request === "function") return await d.request(path, { method: "POST", body });
            throw new Error("phoenix.discord.post/request unavailable");
        }
        if (upper === "PATCH") {
            if (typeof d.patch === "function") return await d.patch(path, body);
            if (typeof d.request === "function") return await d.request(path, { method: "PATCH", body });
            throw new Error("phoenix.discord.patch/request unavailable");
        }
        if (upper === "PUT") {
            if (typeof d.put === "function") return await d.put(path, body);
            if (typeof d.request === "function") return await d.request(path, { method: "PUT", body });
            throw new Error("phoenix.discord.put/request unavailable");
        }
        if (upper === "DELETE") {
            if (typeof d.delete === "function") return await d.delete(path);
            if (typeof d.request === "function") return await d.request(path, { method: "DELETE" });
            throw new Error("phoenix.discord.delete/request unavailable");
        }

        if (typeof d.request === "function") {
            const init = body !== undefined && body !== null && upper !== "GET" && upper !== "DELETE"
                ? { method: upper, body }
                : { method: upper };
            return await d.request(path, init);
        }
        throw new Error(`phoenix.discord.request unavailable for ${upper}`);
    }

    async function discordRequest(method, path, body, gen, maxRetries) {
        const retries = typeof maxRetries === "number" ? maxRetries : 3;
        const upper = String(method || "GET").toUpperCase();
        let attempt = 0;

        while (attempt <= retries) {
            if (!isActiveGen(gen)) return { ok: false, status: 0, data: null, aborted: true };

            for (let waitPass = 0; waitPass < 3; waitPass++) {
                const now = Date.now();
                const targetUntil = Math.max(circuitBreakerUntil, globalCooldownUntil);
                if (targetUntil <= now) break;
                const isBreaker = circuitBreakerUntil >= globalCooldownUntil && circuitBreakerUntil > now;
                const waitMs = targetUntil - now + humanDelayMs(350, 1300);
                phoenix.log.warn(
                    `[${PLUGIN_NAME}] ${isBreaker ? "Circuit breaker active" : "Rate-limit cooldown"}, waiting ${Math.ceil(waitMs / 1000)}s...`
                );
                const ok = await cancellableSleep(waitMs, gen);
                if (!ok) return { ok: false, status: 0, data: null, aborted: true };
            }

            try {
                const res = await invokeDiscordMethod(upper, path, body);
                if (!isActiveGen(gen)) return { ok: false, status: 0, data: null, aborted: true };

                const { ok, status, data } = normalizeDiscordResponse(res);

                if (ok) {
                    consecutive429Count = 0;
                    return { ok: true, status: status || 200, data };
                }

                // CAPTCHA required: never attempt to solve automatically; notify user for manual action
                if (isCaptchaChallenge(data)) {
                    phoenix.log.info(`[${PLUGIN_NAME}] CAPTCHA required on ${upper} ${path}. Skipping auto-action; manual step needed.`);
                    return { ok: false, status, data, captchaRequired: true };
                }

                if (status === 429) {
                    consecutive429Count++;
                    const retryAfterSec = readRetryAfterSeconds(data) ?? Math.pow(2, attempt + 1) * 5;
                    const waitMs = Math.min(120000, Math.ceil(retryAfterSec * 1000) + humanDelayMs(1200, 3200));
                    globalCooldownUntil = Math.max(globalCooldownUntil, Date.now() + waitMs);

                    if (consecutive429Count >= CIRCUIT_BREAKER_429_THRESHOLD || retryAfterSec >= CIRCUIT_BREAKER_RETRY_AFTER_SEC) {
                        circuitBreakerUntil = Date.now() + RATE_LIMIT_CIRCUIT_BREAKER_MS + humanDelayMs(15000, 180000);
                        phoenix.log.warn(`[${PLUGIN_NAME}] Sustained rate limit (429 #${consecutive429Count}) on ${upper} ${path}. Circuit breaker tripped.`);
                        return { ok: false, status, data, rateLimited: true };
                    }

                    phoenix.log.warn(`[${PLUGIN_NAME}] Rate limited (429) on ${upper} ${path}. Waiting ${(waitMs / 1000).toFixed(1)}s...`);
                    attempt++;
                    if (attempt <= retries) {
                        const slept = await cancellableSleep(waitMs, gen);
                        if (!slept) return { ok: false, status, data, aborted: true };
                        continue;
                    }
                    return { ok: false, status, data, rateLimited: true };
                }

                if (status === 401 || status === 403) {
                    if (status === 401) {
                        sharedReadyPromise = null;
                        sharedReadyGen = -1;
                    }
                    phoenix.log.warn(`[${PLUGIN_NAME}] HTTP ${status} on ${upper} ${path}: ${data?.message ?? "Forbidden/Unauthorized"}`);
                    return {
                        ok: false,
                        status,
                        data,
                        unauthorized: status === 401,
                        forbidden: status === 403,
                    };
                }

                if (status >= 500 && attempt < retries) {
                    const backoffMs = Math.min(60000, Math.pow(2, attempt) * 3000 + humanDelayMs(600, 1800));
                    phoenix.log.warn(`[${PLUGIN_NAME}] Server error ${status} on ${upper} ${path}. Retrying in ${(backoffMs / 1000).toFixed(1)}s...`);
                    attempt++;
                    const slept = await cancellableSleep(backoffMs, gen);
                    if (!slept) return { ok: false, status, data, aborted: true };
                    continue;
                }

                return { ok: false, status, data };
            } catch (err) {
                const msg = String(err);
                if (!isActiveGen(gen)) return { ok: false, status: 0, data: null, aborted: true };

                if (/not a function|unavailable|missing 'discord'/.test(msg)) {
                    phoenix.log.error(`[${PLUGIN_NAME}] Discord API unavailable on ${upper} ${path}: ${msg}`);
                    return { ok: false, status: 0, data: null, error: msg };
                }

                if (attempt < retries) {
                    const backoffMs = Math.min(30000, Math.pow(2, attempt) * 2500 + humanDelayMs(400, 1400));
                    phoenix.log.warn(`[${PLUGIN_NAME}] Request error on ${upper} ${path} (${msg}). Retrying in ${(backoffMs / 1000).toFixed(1)}s...`);
                    attempt++;
                    const slept = await cancellableSleep(backoffMs, gen);
                    if (!slept) return { ok: false, status: 0, data: null, aborted: true };
                    continue;
                }

                phoenix.log.error(`[${PLUGIN_NAME}] Permanent failure on ${upper} ${path}:`, msg);
                return { ok: false, status: 0, data: null, error: msg };
            }
        }

        return { ok: false, status: 0, data: null };
    }

    // Deduplicated per-generation readiness check so background loops share one startup wait
    function waitForDiscordReady(gen) {
        if (sharedReadyPromise && sharedReadyGen === gen) {
            return sharedReadyPromise;
        }
        sharedReadyGen = gen;
        sharedReadyPromise = (async () => {
            for (let i = 0; i < INITIAL_READY_MAX_ATTEMPTS; i++) {
                if (!isActiveGen(gen)) return false;

                try {
                    if (typeof phoenix.discord?.me === "function") {
                        const me = await phoenix.discord.me();
                        if (me && me.id) {
                            currentAccountId = me.id;
                            return await cancellableSleep(humanDelayMs(2200, 4800), gen);
                        }
                    }
                } catch (_) {}

                const waitMs = Math.min(15000, Math.round(INITIAL_READY_WAIT_BASE_MS * Math.pow(1.5, i)));
                const slept = await cancellableSleep(waitMs, gen);
                if (!slept) return false;
            }
            return isActiveGen(gen);
        })();
        return sharedReadyPromise;
    }

    // =========================================================================
    // 6. QUEST PARSING, PROGRESS & ELIGIBILITY
    // =========================================================================

    function getQuestTitle(quest) {
        const candidates = [
            quest?.config?.messages?.quest_name,
            quest?.config?.messages?.game_title,
            quest?.config?.application?.name,
        ];
        for (const c of candidates) {
            if (typeof c === "string" && c.trim().length > 0) return c.trim();
        }
        return `Quest ${quest?.id ?? "?"}`;
    }

    function getQuestTaskConfig(quest) {
        const v2 = quest?.config?.task_config_v2;
        if (v2 && v2.tasks && Object.keys(v2.tasks).length > 0) return v2;
        return quest?.config?.task_config || v2 || null;
    }

    function getQuestTasksMap(quest) {
        return getQuestTaskConfig(quest)?.tasks || {};
    }

    function isOrbQuest(quest) {
        const rewards = quest?.config?.rewards_config?.rewards;
        if (!Array.isArray(rewards) || rewards.length === 0) return false;
        return rewards.some(
            (r) =>
                r &&
                (r.type === REWARD_TYPE_VIRTUAL_CURRENCY ||
                    String(r.type).toUpperCase() === "VIRTUAL_CURRENCY" ||
                    (typeof r.orb_quantity === "number" && r.orb_quantity > 0) ||
                    (typeof r.premium_orb_quantity === "number" && r.premium_orb_quantity > 0))
        );
    }

    function getOrbAmount(quest) {
        const rewards = quest?.config?.rewards_config?.rewards;
        if (!Array.isArray(rewards)) return 0;
        let total = 0;
        for (const r of rewards) {
            if (!r) continue;
            if (typeof r.orb_quantity === "number" && Number.isFinite(r.orb_quantity) && r.orb_quantity > 0) {
                total += r.orb_quantity;
            } else if (typeof r.premium_orb_quantity === "number" && Number.isFinite(r.premium_orb_quantity) && r.premium_orb_quantity > 0) {
                total += r.premium_orb_quantity;
            } else if (
                (r.type === REWARD_TYPE_VIRTUAL_CURRENCY || String(r.type).toUpperCase() === "VIRTUAL_CURRENCY") &&
                typeof r.quantity === "number" &&
                Number.isFinite(r.quantity) &&
                r.quantity > 0
            ) {
                total += r.quantity;
            }
        }
        return total;
    }

    function getRewardLabel(quest) {
        const orbs = getOrbAmount(quest);
        if (orbs > 0) return `${orbs} Orbs`;
        const first = quest?.config?.rewards_config?.rewards?.[0];
        return first?.messages?.name || first?.messages?.name_with_article || "Reward";
    }

    function getClaimPlatform(quest) {
        if (isOrbQuest(quest)) return REWARD_PLATFORM_CROSS_PLATFORM;
        const platforms = quest?.config?.rewards_config?.platforms;
        if (Array.isArray(platforms)) {
            const valid = platforms.find((p) => Number.isInteger(p) && p >= 0);
            if (valid !== undefined) return valid;
        }
        return REWARD_PLATFORM_CROSS_PLATFORM;
    }

    function parseProgressNumber(val) {
        if (typeof val === "number" && Number.isFinite(val)) return Math.max(0, val);
        if (typeof val === "string" && val.trim().length > 0) {
            const parsed = Number(val);
            if (Number.isFinite(parsed)) return Math.max(0, parsed);
        }
        return 0;
    }

    function getTaskProgressSeconds(quest, taskType) {
        const progress = quest?.user_status?.progress;
        if (!progress || typeof progress !== "object") return 0;
        const entry = progress[taskType];
        if (!entry) return 0;
        if (typeof entry === "number" || typeof entry === "string") return parseProgressNumber(entry);
        return parseProgressNumber(entry.value);
    }

    function isTaskEntryCompleted(quest, taskType, target) {
        const entry = quest?.user_status?.progress?.[taskType];
        if (!entry) return false;
        if (entry.completed_at) return true;
        return parseProgressNumber(entry.value) >= target;
    }

    function isQuestEnrolled(quest) {
        return Boolean(quest?.user_status?.enrolled_at);
    }

    function hasAnyPartialProgress(quest) {
        const progress = quest?.user_status?.progress;
        if (!progress || typeof progress !== "object") return false;
        for (const key of Object.keys(progress)) {
            const entry = progress[key];
            const val = entry && typeof entry === "object" ? parseProgressNumber(entry.value) : parseProgressNumber(entry);
            if (val > 0) return true;
        }
        return false;
    }

    function areAllRequiredTasksSupported(quest) {
        const joinOp = String(getQuestTaskConfig(quest)?.join_operator || "or").toLowerCase();
        if (joinOp !== "and") return true;

        const tasks = getQuestTasksMap(quest);
        for (const type of Object.keys(tasks)) {
            const task = tasks[type];
            if (!task || typeof task.target !== "number" || !Number.isFinite(task.target) || task.target <= 0) continue;
            if (isTaskEntryCompleted(quest, type, task.target)) continue;
            if (!SUPPORTED_TASK_SET.has(type)) return false;
        }
        return true;
    }

    function areAllRequiredTasksDone(quest) {
        const tasks = getQuestTasksMap(quest);
        const validTypes = Object.keys(tasks).filter((type) => {
            const t = tasks[type];
            return t && typeof t.target === "number" && Number.isFinite(t.target) && t.target > 0;
        });
        if (validTypes.length === 0) return false;
        const joinOp = String(getQuestTaskConfig(quest)?.join_operator || "or").toLowerCase();
        if (joinOp === "and") {
            return validTypes.every((type) => isTaskEntryCompleted(quest, type, tasks[type].target));
        }
        return validTypes.some((type) => isTaskEntryCompleted(quest, type, tasks[type].target));
    }

    function getSupportedTasks(quest) {
        const tasks = getQuestTasksMap(quest);
        const list = [];

        const orderedVideoTasks = IS_MOBILE
            ? ["WATCH_VIDEO_ON_MOBILE", "WATCH_VIDEO"]
            : ["WATCH_VIDEO", "WATCH_VIDEO_ON_MOBILE"];

        for (const type of orderedVideoTasks) {
            const task = tasks[type];
            if (task && typeof task.target === "number" && Number.isFinite(task.target) && task.target > 0) {
                const currentSec = getTaskProgressSeconds(quest, type);
                list.push({
                    kind: "video",
                    type,
                    task,
                    currentSec,
                    remainingSec: Math.max(0, task.target - currentSec),
                    done: isTaskEntryCompleted(quest, type, task.target),
                });
            }
        }

        for (const type of GAME_TASKS) {
            const task = tasks[type];
            if (task && typeof task.target === "number" && Number.isFinite(task.target) && task.target > 0) {
                const currentSec = getTaskProgressSeconds(quest, type);
                list.push({
                    kind: "game",
                    type,
                    task,
                    currentSec,
                    remainingSec: Math.max(0, task.target - currentSec),
                    done: isTaskEntryCompleted(quest, type, task.target),
                });
            }
        }

        return list;
    }

    function selectSupportedTask(quest) {
        if (!areAllRequiredTasksSupported(quest)) return null;
        const all = getSupportedTasks(quest);
        if (all.length === 0) return null;

        const joinOp = String(getQuestTaskConfig(quest)?.join_operator || "or").toLowerCase();
        if (joinOp !== "and") {
            const doneTask = all.find((t) => t.done);
            if (doneTask) return doneTask;
        }
        const candidates = joinOp === "and" ? all.filter((t) => !t.done) : all;
        const pool = candidates.length > 0 ? candidates : all;

        const inProgress = pool.filter((t) => t.currentSec > 0 && !t.done);
        if (inProgress.length > 0) {
            inProgress.sort((a, b) => a.remainingSec - b.remainingSec);
            const bestInProgress = inProgress[0];
            if (joinOp !== "and" && bestInProgress.kind === "game" && bestInProgress.currentSec < 30) {
                const videoOpt = pool.find((t) => t.kind === "video" && t.remainingSec < bestInProgress.remainingSec);
                if (videoOpt) return videoOpt;
            }
            return bestInProgress;
        }

        const videos = pool.filter((t) => t.kind === "video").sort((a, b) => a.remainingSec - b.remainingSec);
        if (videos.length > 0) return videos[0];

        const games = pool.filter((t) => t.kind === "game").sort((a, b) => a.remainingSec - b.remainingSec);
        if (games.length > 0) return games[0];

        return null;
    }

    function parseTimestampMs(value) {
        if (typeof value === "number" && Number.isFinite(value) && value > 0) return value;
        if (typeof value === "string" && value.trim().length > 0) {
            const ts = Date.parse(value);
            if (Number.isFinite(ts)) return ts;
        }
        return NaN;
    }

    function isTimestampPassed(value) {
        const ts = parseTimestampMs(value);
        return Number.isFinite(ts) && Date.now() >= ts;
    }

    function isQuestNotStarted(quest) {
        const ts = parseTimestampMs(quest?.config?.starts_at);
        return Number.isFinite(ts) && Date.now() < ts;
    }

    function isQuestExpired(quest) {
        return isTimestampPassed(quest?.config?.expires_at);
    }

    function isRewardExpired(quest) {
        return isTimestampPassed(quest?.config?.rewards_config?.rewards_expire_at);
    }

    function isQuestCompleted(quest) {
        return Boolean(quest?.user_status?.completed_at);
    }

    function isQuestClaimed(quest) {
        return Boolean(quest?.user_status?.claimed_at);
    }

    function getAntiBanRemainingWaitMs(quest) {
        const startMs = parseTimestampMs(quest?.config?.starts_at);
        if (!Number.isFinite(startMs)) return 0;
        return Math.max(0, startMs + ONE_DAY_MS - Date.now());
    }

    function isSkipped(questId) {
        return isInTtlMap(skippedQuestMap, questId, SKIPPED_TTL_MS);
    }

    function evaluateQuestEligibility(quest, options) {
        const isManual = Boolean(options?.manual);
        if (!quest || !quest.id || !quest.config) return { eligible: false, reason: "invalid" };
        if (quest.preview) return { eligible: false, reason: "preview" };

        if (isQuestClaimed(quest)) {
            manualClaimNeededMap.delete(quest.id);
            manualEnrollNeededMap.delete(quest.id);
            return { eligible: false, reason: "claimed" };
        }

        if (!isManual && isSkipped(quest.id)) return { eligible: false, reason: "skipped" };

        if (isQuestEnrolled(quest) && manualEnrollNeededMap.has(quest.id)) {
            manualEnrollNeededMap.delete(quest.id);
        }

        if (!isManual && isOrbsOnlyEnabled() && !isOrbQuest(quest)) {
            return { eligible: false, reason: "not_orbs" };
        }

        if (isQuestCompleted(quest)) {
            if (isRewardExpired(quest)) {
                manualClaimNeededMap.delete(quest.id);
                return { eligible: false, reason: "reward_expired" };
            }
            if (!isManual && isInTtlMap(manualClaimNeededMap, quest.id, MANUAL_ACTION_TTL_MS)) {
                return { eligible: false, reason: "manual_claim_needed" };
            }
            return { eligible: true, action: "claim_only", taskInfo: null, partial: false };
        }

        if (isQuestExpired(quest)) return { eligible: false, reason: "expired" };
        if (isQuestNotStarted(quest)) return { eligible: false, reason: "not_started" };

        if (!isManual && !isQuestEnrolled(quest) && isInTtlMap(manualEnrollNeededMap, quest.id, MANUAL_ACTION_TTL_MS)) {
            return { eligible: false, reason: "manual_enroll_needed" };
        }

        if (!isWatchAndPlayEnabled() && !isManual) {
            return { eligible: false, reason: "watch_and_play_disabled" };
        }

        const taskInfo = selectSupportedTask(quest);
        if (!taskInfo) return { eligible: false, reason: "unsupported_task" };

        const isPartiallyDone = isQuestEnrolled(quest) || hasAnyPartialProgress(quest);

        if (isBanPreventionEnabled() && !isManual && !isPartiallyDone) {
            const waitMs = getAntiBanRemainingWaitMs(quest);
            if (waitMs > 0) return { eligible: false, reason: "anti_ban_24h_wait", waitMs };
        }

        return { eligible: true, action: "complete_and_claim", taskInfo, partial: isPartiallyDone };
    }

    async function fetchQuests(gen) {
        const res = await discordRequest("GET", "/quests/@me", null, gen, 2);
        if (!res.ok) {
            const errMsg = res.data?.message ?? res.error ?? `HTTP ${res.status}`;
            phoenix.log.warn(`[${PLUGIN_NAME}] Failed to fetch /quests/@me: ${errMsg}`);
            return { ok: false, quests: [], error: errMsg };
        }

        const data = res.data;
        if (data?.quest_enrollment_blocked_until) {
            const blockedTs = Date.parse(data.quest_enrollment_blocked_until);
            if (Number.isFinite(blockedTs) && blockedTs > Date.now()) {
                enrollmentBlockedUntil = blockedTs;
                phoenix.log.warn(`[${PLUGIN_NAME}] Quest enrollment blocked by Discord until ${data.quest_enrollment_blocked_until}.`);
            } else {
                enrollmentBlockedUntil = 0;
            }
        } else if (enrollmentBlockedUntil > 0 && Date.now() >= enrollmentBlockedUntil) {
            enrollmentBlockedUntil = 0;
        }

        if (Array.isArray(data)) return { ok: true, quests: data, error: null };
        if (Array.isArray(data?.quests)) return { ok: true, quests: data.quests, error: null };
        phoenix.log.warn(`[${PLUGIN_NAME}] /quests/@me returned unexpected payload (no quests array).`);
        return { ok: false, quests: [], error: "Unexpected payload" };
    }

    // =========================================================================
    // 7. QUEST EXECUTION ENGINE (HUMAN-PACED IN ALL MODES)
    // =========================================================================

    // Deep-merge per-task progress monotonically so out-of-order responses never regress progress
    function mergeUserStatus(quest, data) {
        if (!quest || !data || typeof data !== "object") return;
        const src = data.user_status && typeof data.user_status === "object" ? data.user_status : data;
        const prev = quest.user_status && typeof quest.user_status === "object" ? quest.user_status : {};
        let mergedProgress;

        if (prev.progress || src.progress) {
            mergedProgress = {};
            const prevProg = prev.progress && typeof prev.progress === "object" ? prev.progress : {};
            const nextProg = src.progress && typeof src.progress === "object" ? src.progress : {};
            const keys = new Set([...Object.keys(prevProg), ...Object.keys(nextProg)]);
            for (const k of keys) {
                const a = prevProg[k];
                const b = nextProg[k];
                if (a && typeof a === "object" && b && typeof b === "object") {
                    const maxVal = Math.max(parseProgressNumber(a.value), parseProgressNumber(b.value));
                    mergedProgress[k] = Object.assign({}, a, b, {
                        value: maxVal,
                        completed_at: b.completed_at || a.completed_at || null,
                    });
                } else {
                    mergedProgress[k] = b !== undefined ? b : a;
                }
            }
        }

        quest.user_status = Object.assign({}, prev, src);
        if (mergedProgress) quest.user_status.progress = mergedProgress;
    }

    async function enrollInQuest(quest, gen, isManual) {
        if (isQuestEnrolled(quest)) return { ok: true, newlyEnrolled: false, userStatus: quest.user_status };
        if (shouldAbortAutoQuest(quest, isManual, true)) return { ok: false, aborted: true };

        if (enrollmentBlockedUntil > Date.now()) {
            phoenix.log.warn(`[${PLUGIN_NAME}] Enrollment skipped: account is in enrollment cooldown.`);
            return { ok: false, blocked: true };
        }

        const timing = getTimingProfile();
        const slept = await cancellableSleep(
            humanDelayRange(timing.enrollDelay),
            gen,
            () => shouldAbortAutoQuest(quest, isManual, true)
        );
        if (!slept) return { ok: false, aborted: true };

        if (isQuestExpired(quest) || isQuestNotStarted(quest)) {
            return { ok: false, aborted: true };
        }
        if (!isManual && isBanPreventionEnabled() && !hasAnyPartialProgress(quest) && getAntiBanRemainingWaitMs(quest) > 0) {
            return { ok: false, aborted: true };
        }

        const payload = {
            location: QUEST_LOCATION,
            is_targeted: false,
            metadata_raw: null,
            metadata_sealed: null,
            traffic_metadata_sealed: quest.traffic_metadata_sealed ?? null,
        };

        phoenix.log.info(`[${PLUGIN_NAME}] Enrolling in quest: ${getQuestTitle(quest)} (${quest.id})`);
        const res = await discordRequest("POST", `/quests/${quest.id}/enroll`, payload, gen, 2);

        if (res.captchaRequired) {
            manualEnrollNeededMap.set(quest.id, Date.now());
            phoenix.ui.notify?.({
                title: PLUGIN_NAME,
                body: `Accept "${truncateText(getQuestTitle(quest), 36)}" manually in Discord Quests (CAPTCHA required).`,
                durationMs: 7000,
            });
            return { ok: false, captchaRequired: true };
        }

        if (!res.ok) {
            const msg = String(res.data?.message || "").toLowerCase();
            if (res.status === 400 && msg.includes("already") && msg.includes("enroll")) {
                mergeUserStatus(quest, { enrolled_at: new Date().toISOString() });
                manualEnrollNeededMap.delete(quest.id);
                return { ok: true, newlyEnrolled: false, userStatus: quest.user_status };
            }
            if (res.status === 400 || res.status === 404 || res.unauthorized || res.forbidden) {
                markSkipped(quest.id);
            }
            phoenix.log.warn(`[${PLUGIN_NAME}] Enroll failed for ${quest.id} (HTTP ${res.status}): ${res.data?.message ?? ""}`);
            return { ok: false };
        }

        manualEnrollNeededMap.delete(quest.id);
        mergeUserStatus(quest, res.data);
        return { ok: true, newlyEnrolled: true, userStatus: quest.user_status };
    }

    async function runVideoQuest(quest, taskInfo, gen, isManual, newlyEnrolled) {
        const title = getQuestTitle(quest);
        const target = taskInfo.task.target;
        const timing = getTimingProfile();
        let currentSec = getTaskProgressSeconds(quest, taskInfo.type);
        let lastSentTimestamp = currentSec;
        let consecutiveFailures = 0;
        let stalledUpdates = 0;

        const shouldAbort = () => isQuestExpired(quest) || shouldAbortAutoQuest(quest, isManual, true);

        if (newlyEnrolled) {
            const ready = await cancellableSleep(humanDelayRange(timing.launchDelay), gen, shouldAbort);
            if (!ready) return false;
        }

        phoenix.log.info(
            `[${PLUGIN_NAME}] ${currentSec > 0 ? "Resuming" : "Starting"} video quest "${title}" (${Math.floor(currentSec)}/${target}s, real-time 1.0x)`
        );

        while (currentSec < target) {
            if (!isActiveGen(gen) || shouldAbort()) return false;

            const remaining = target - currentSec;
            const stepMin = Math.min(remaining, timing.videoStepSec[0]);
            const stepMax = Math.min(remaining, timing.videoStepSec[1]);
            const plannedSec = Math.min(remaining, VIDEO_MAX_STEP_ADVANCE_SEC, randomBetween(stepMin, stepMax));

            // Natural human playback: wait at least plannedSec (1.0x real-time) plus subtle jitter / occasional pause
            let extraPauseMs = humanDelayMs(250, 1100);
            if (remaining > 15 && Math.random() < timing.videoPauseChance) {
                extraPauseMs += humanDelayRange(timing.videoPauseMs);
            }
            const waitMs = Math.round(plannedSec * 1000) + extraPauseMs;

            setQuestProgress(
                quest.id,
                "video",
                title,
                target > 0 ? currentSec / target : 0,
                formatDuration(currentSec),
                formatDuration(target),
                false
            );

            const stepStartMs = Date.now();
            const slept = await cancellableSleep(waitMs, gen, shouldAbort);
            if (!slept || shouldAbort()) return false;

            // Never advance faster than 1.0x real elapsed wall-clock time (safe against clock jumps)
            const rawElapsedSec = (Date.now() - stepStartMs) / 1000;
            const elapsedSec = rawElapsedSec > 0 ? rawElapsedSec : plannedSec;
            const playbackRatio = remaining <= 1.0 ? 1.0 : randomBetween(0.95, 1.0);
            const safeDelta = Math.min(elapsedSec * playbackRatio, plannedSec, VIDEO_MAX_STEP_ADVANCE_SEC, remaining);
            const nextTimestamp = remaining <= 0.1
                ? target
                : Math.min(target, Number((currentSec + safeDelta).toFixed(3)));

            if (nextTimestamp <= currentSec) {
                stalledUpdates++;
                if (stalledUpdates >= MAX_STALLED_UPDATES) return false;
                continue;
            }

            const res = await discordRequest(
                "POST",
                `/quests/${quest.id}/video-progress`,
                { timestamp: nextTimestamp },
                gen,
                2
            );
            lastSentTimestamp = nextTimestamp;

            if (!res.ok) {
                consecutiveFailures++;
                if (res.unauthorized || res.forbidden || res.captchaRequired) {
                    markSkipped(quest.id);
                    return false;
                }
                if (consecutiveFailures >= MAX_CONSECUTIVE_ERRORS) {
                    phoenix.log.warn(`[${PLUGIN_NAME}] Too many consecutive errors on video "${title}". Aborting quest.`);
                    return false;
                }
                const recovered = await cancellableSleep(humanDelayMs(4500, 8500), gen, shouldAbort);
                if (!recovered) return false;
                continue;
            }

            consecutiveFailures = 0;
            const prevSec = currentSec;

            if (res.data) {
                mergeUserStatus(quest, res.data);
                const serverVal = getTaskProgressSeconds(quest, taskInfo.type);
                const hasProgressField = Boolean(res.data.progress || res.data.user_status?.progress);
                if (serverVal > currentSec) {
                    currentSec = serverVal;
                } else if (!hasProgressField) {
                    currentSec = nextTimestamp;
                }
                if (isQuestCompleted(quest) || isTaskEntryCompleted(quest, taskInfo.type, target) || currentSec >= target) {
                    currentSec = target;
                    break;
                }
            } else {
                currentSec = nextTimestamp;
            }

            if (currentSec <= prevSec) {
                stalledUpdates++;
                if (stalledUpdates >= MAX_STALLED_UPDATES) {
                    phoenix.log.warn(`[${PLUGIN_NAME}] Video progress stalled for "${title}". Aborting quest.`);
                    return false;
                }
            } else {
                stalledUpdates = 0;
            }

            phoenix.log.debug(`[${PLUGIN_NAME}] Video progress "${title}": ${Math.floor(currentSec)}/${target}s`);
        }

        if (!isQuestCompleted(quest) && lastSentTimestamp < target && isActiveGen(gen) && !shouldAbort()) {
            const pauseOk = await cancellableSleep(humanDelayMs(1200, 2600), gen, shouldAbort);
            if (pauseOk && !shouldAbort()) {
                const finalRes = await discordRequest(
                    "POST",
                    `/quests/${quest.id}/video-progress`,
                    { timestamp: target },
                    gen,
                    2
                );
                if (finalRes.ok && finalRes.data) mergeUserStatus(quest, finalRes.data);
            }
        }

        if (shouldAbort()) return false;
        setQuestProgress(quest.id, "video", title, 1, formatDuration(target), formatDuration(target), true);
        return isQuestCompleted(quest) || isTaskEntryCompleted(quest, taskInfo.type, target) || currentSec >= target;
    }

    function resolveGameAppId(quest, taskInfo) {
        const taskApp = Array.isArray(taskInfo.task.applications)
            ? taskInfo.task.applications.find((a) => a && typeof a.id === "string" && a.id.length > 0)?.id
            : null;
        return (
            taskApp ||
            quest?.config?.application?.id ||
            quest?.config?.application_id ||
            null
        );
    }

    function buildHeartbeatPayload(taskType, appId, terminal) {
        if (taskType === "PLAY_ACTIVITY") {
            const payload = { stream_key: "call:0:1", terminal: Boolean(terminal) };
            if (appId) payload.application_id = appId;
            return payload;
        }
        return { application_id: appId, terminal: Boolean(terminal) };
    }

    async function runGameQuest(quest, taskInfo, gen, isManual, newlyEnrolled) {
        const title = getQuestTitle(quest);
        const target = taskInfo.task.target;
        const appId = resolveGameAppId(quest, taskInfo);

        if (!appId && taskInfo.type !== "PLAY_ACTIVITY") {
            phoenix.log.warn(`[${PLUGIN_NAME}] Missing application_id for "${title}". Skipping.`);
            markSkipped(quest.id);
            return false;
        }

        const shouldAbort = () => isQuestExpired(quest) || shouldAbortAutoQuest(quest, isManual, true);
        const timing = getTimingProfile();

        // Simulate realistic human delay launching a game/activity after accepting the quest
        if (newlyEnrolled) {
            const ready = await cancellableSleep(humanDelayRange(timing.launchDelay), gen, shouldAbort);
            if (!ready) return false;
        }

        let currentSec = getTaskProgressSeconds(quest, taskInfo.type);
        let consecutiveFailures = 0;
        let stalledHeartbeats = 0;
        let sessionStarted = false;
        let rejectedByAuth = false;
        let lastHeartbeatMs = Date.now();

        phoenix.log.info(
            `[${PLUGIN_NAME}] ${currentSec > 0 ? "Resuming" : "Starting"} game/activity session "${title}" (${taskInfo.type}, ${Math.floor(currentSec)}/${target}s)`
        );

        try {
            let needsFinalizeBeat = currentSec >= target && !isQuestCompleted(quest);

            while (currentSec < target || needsFinalizeBeat) {
                if (!isActiveGen(gen) || shouldAbort()) return false;
                needsFinalizeBeat = false;

                setQuestProgress(
                    quest.id,
                    "game",
                    title,
                    target > 0 ? currentSec / target : 0,
                    formatDuration(currentSec),
                    formatDuration(target),
                    false
                );

                const res = await discordRequest(
                    "POST",
                    `/quests/${quest.id}/heartbeat`,
                    buildHeartbeatPayload(taskInfo.type, appId, false),
                    gen,
                    2
                );

                if (!res.ok) {
                    consecutiveFailures++;
                    if (res.unauthorized || res.forbidden || res.captchaRequired) {
                        rejectedByAuth = true;
                        phoenix.log.warn(
                            `[${PLUGIN_NAME}] Heartbeat rejected (HTTP ${res.status}) for "${title}". Skipping.`
                        );
                        markSkipped(quest.id);
                        return false;
                    }
                    if (consecutiveFailures >= MAX_CONSECUTIVE_ERRORS) {
                        phoenix.log.warn(`[${PLUGIN_NAME}] Too many consecutive errors on "${title}". Aborting quest.`);
                        return false;
                    }
                    const slept = await cancellableSleep(humanDelayMs(12000, 19000), gen, shouldAbort);
                    if (!slept) return false;
                    continue;
                }

                const wasAlreadyStarted = sessionStarted;
                sessionStarted = true;
                consecutiveFailures = 0;

                const prevSec = currentSec;
                const nowMs = Date.now();
                const elapsedSec = wasAlreadyStarted ? Math.max(0, (nowMs - lastHeartbeatMs) / 1000) : 0;
                let hasServerProgress = false;

                if (res.data) {
                    mergeUserStatus(quest, res.data);
                    const progObj = res.data.user_status?.progress || res.data.progress;
                    if (progObj && taskInfo.type in progObj) {
                        hasServerProgress = true;
                        const serverVal = getTaskProgressSeconds(quest, taskInfo.type);
                        currentSec = Math.max(currentSec, serverVal);
                    }
                    if (isQuestCompleted(quest) || isTaskEntryCompleted(quest, taskInfo.type, target)) {
                        currentSec = target;
                        break;
                    }
                }

                if (!hasServerProgress && elapsedSec > 0) {
                    currentSec = Math.min(target, currentSec + Math.min(elapsedSec, 30));
                }

                lastHeartbeatMs = nowMs;

                if (wasAlreadyStarted && currentSec <= prevSec) {
                    stalledHeartbeats++;
                    if (stalledHeartbeats >= MAX_STALLED_UPDATES) {
                        phoenix.log.warn(
                            `[${PLUGIN_NAME}] Game progress stalled for "${title}" after ${stalledHeartbeats} heartbeats. Aborting.`
                        );
                        return false;
                    }
                } else if (currentSec > prevSec) {
                    stalledHeartbeats = 0;
                }

                if (currentSec >= target) break;

                phoenix.log.debug(`[${PLUGIN_NAME}] Game heartbeat "${title}": ${Math.floor(currentSec)}/${target}s`);

                const slept = await cancellableSleep(humanDelayRange(timing.heartbeat), gen, shouldAbort);
                if (!slept) return false;
            }
        } finally {
            const inCooldown = Date.now() < circuitBreakerUntil || Date.now() < globalCooldownUntil;
            if (sessionStarted && !rejectedByAuth && !inCooldown && isActiveGen(gen)) {
                try {
                    await invokeDiscordMethod(
                        "POST",
                        `/quests/${quest.id}/heartbeat`,
                        buildHeartbeatPayload(taskInfo.type, appId, true)
                    );
                } catch (_) {}
            }
        }

        if (shouldAbort()) return false;
        setQuestProgress(quest.id, "game", title, 1, formatDuration(target), formatDuration(target), true);
        return isQuestCompleted(quest) || isTaskEntryCompleted(quest, taskInfo.type, target) || currentSec >= target;
    }

    async function claimQuestReward(quest, gen, isManual) {
        if (isQuestClaimed(quest)) return true;
        if (isRewardExpired(quest)) {
            phoenix.log.info(`[${PLUGIN_NAME}] Reward expired for "${getQuestTitle(quest)}".`);
            return false;
        }
        if (shouldAbortAutoQuest(quest, isManual, false)) return false;

        const title = getQuestTitle(quest);
        const timing = getTimingProfile();
        setQuestProgress(quest.id, "claim", title, 1, "100%", "100%", true);

        const slept = await cancellableSleep(
            humanDelayRange(timing.claimDelay),
            gen,
            () => shouldAbortAutoQuest(quest, isManual, false)
        );
        if (!slept || isRewardExpired(quest)) return false;

        const payload = {
            platform: getClaimPlatform(quest),
            location: QUEST_LOCATION,
            is_targeted: false,
            metadata_raw: null,
            metadata_sealed: null,
            traffic_metadata_sealed: quest.traffic_metadata_sealed ?? null,
        };

        phoenix.log.info(`[${PLUGIN_NAME}] Claiming reward for "${title}" (${getRewardLabel(quest)})...`);
        const res = await discordRequest("POST", `/quests/${quest.id}/claim-reward`, payload, gen, 2);

        if (res.captchaRequired) {
            manualClaimNeededMap.set(quest.id, Date.now());
            phoenix.ui.notify?.({
                title: PLUGIN_NAME,
                body: `Claim "${truncateText(title, 36)}" manually in Discord Quests (CAPTCHA required).`,
                durationMs: 7000,
            });
            refreshStatusUi(true);
            return false;
        }

        if (!res.ok) {
            const msg = String(res.data?.message || "").toLowerCase();
            if (res.status === 400 && msg.includes("already") && msg.includes("claim")) {
                mergeUserStatus(quest, { claimed_at: new Date().toISOString() });
                manualClaimNeededMap.delete(quest.id);
                phoenix.log.info(`[${PLUGIN_NAME}] Reward for "${title}" was already claimed.`);
                return true;
            }
            if (res.status === 400 || res.status === 403 || res.status === 404) {
                markSkipped(quest.id);
            }
            phoenix.log.warn(`[${PLUGIN_NAME}] Claim failed for "${title}" (HTTP ${res.status}): ${res.data?.message ?? ""}`);
            return false;
        }

        mergeUserStatus(quest, { claimed_at: res.data?.claimed_at || new Date().toISOString() });
        manualClaimNeededMap.delete(quest.id);
        phoenix.ui.toast?.(`Claimed: ${truncateText(title, 32)} (${getRewardLabel(quest)})`);
        phoenix.log.info(`[${PLUGIN_NAME}] Reward claimed successfully for "${title}".`);
        return true;
    }

    function setQuestLane(questId, kind) {
        activeGameQuestIds.delete(questId);
        activeVideoQuestIds.delete(questId);
        if (kind === "game") activeGameQuestIds.add(questId);
        if (kind === "video") activeVideoQuestIds.add(questId);
    }

    async function executeSingleQuest(quest, evalResult, gen, isManual, preReserved) {
        if (!isActiveGen(gen)) return false;
        if (!preReserved && activeQuestIds.has(quest.id)) return false;

        activeQuestIds.add(quest.id);
        if (isManual) manualQuestIds.add(quest.id);
        cancelledQuestIds.delete(quest.id);
        setQuestLane(quest.id, evalResult.taskInfo?.kind || "claim");
        refreshStatusUi(true);

        const title = getQuestTitle(quest);
        let success = false;

        try {
            if (evalResult.action === "claim_only") {
                success = await claimQuestReward(quest, gen, isManual);
            } else {
                const enrolled = await enrollInQuest(quest, gen, isManual);
                if (!enrolled.ok) return false;

                const joinOp = String(getQuestTaskConfig(quest)?.join_operator || "or").toLowerCase();
                let currentTask = selectSupportedTask(quest) || evalResult.taskInfo;
                const attemptedTypes = new Set();
                let lastTaskCompleted = false;
                let firstTask = true;

                while (currentTask && isActiveGen(gen)) {
                    if (shouldAbortAutoQuest(quest, isManual, true)) break;
                    if (attemptedTypes.has(currentTask.type)) break;
                    attemptedTypes.add(currentTask.type);
                    setQuestLane(quest.id, currentTask.kind);

                    const needsLaunchDelay = firstTask && enrolled.newlyEnrolled;
                    firstTask = false;

                    if (currentTask.kind === "video") {
                        lastTaskCompleted = await runVideoQuest(quest, currentTask, gen, isManual, needsLaunchDelay);
                    } else if (currentTask.kind === "game") {
                        lastTaskCompleted = await runGameQuest(quest, currentTask, gen, isManual, needsLaunchDelay);
                    }

                    if (!lastTaskCompleted || !isActiveGen(gen)) break;
                    if (isQuestCompleted(quest)) break;
                    if (joinOp !== "and") break;

                    const nextTask = selectSupportedTask(quest);
                    if (!nextTask || nextTask.done) break;
                    currentTask = nextTask;
                }

                const allDoneForAnd = joinOp !== "and" || areAllRequiredTasksDone(quest);
                const readyToClaim =
                    !shouldAbortAutoQuest(quest, isManual, false) &&
                    (isQuestCompleted(quest) || (lastTaskCompleted && allDoneForAnd));

                if (readyToClaim && isActiveGen(gen)) {
                    success = await claimQuestReward(quest, gen, isManual);
                }
            }

            if (success && isActiveGen(gen) && isOrbQuest(quest) && isAutoNitroEnabled()) {
                checkAndRedeemAutoNitro(gen).catch((err) =>
                    phoenix.log.error(`[${PLUGIN_NAME}] Post-quest Auto-Nitro check failed:`, String(err))
                );
            }
        } catch (err) {
            phoenix.log.error(`[${PLUGIN_NAME}] Unexpected error on "${title}":`, String(err));
        } finally {
            activeQuestIds.delete(quest.id);
            activeGameQuestIds.delete(quest.id);
            activeVideoQuestIds.delete(quest.id);
            manualQuestIds.delete(quest.id);
            cancelledQuestIds.delete(quest.id);
            activeProgressMap.delete(quest.id);
            refreshStatusUi(true);
        }

        if (isManual && success) {
            phoenix.ui.notify?.({
                title: PLUGIN_NAME,
                body: `"${truncateText(title, 36)}" completed and claimed.`,
                durationMs: 5000,
            });
        }
        return success;
    }

    // =========================================================================
    // 8. QUEST SCANNER & HUMAN-PACED SLOT SCHEDULER
    // =========================================================================

    function sortLaneItems(items) {
        items.sort((a, b) => {
            if (a.ev.partial !== b.ev.partial) return a.ev.partial ? -1 : 1;
            const remA = a.ev.taskInfo?.remainingSec ?? Number.MAX_SAFE_INTEGER;
            const remB = b.ev.taskInfo?.remainingSec ?? Number.MAX_SAFE_INTEGER;
            return remA - remB;
        });
    }

    function dispatchQuestInBackground(item, gen, staggerMs) {
        const questId = item.quest.id;
        if (!isActiveGen(gen) || activeQuestIds.has(questId)) return;

        // Reserve quest & lane synchronously before async stagger to prevent duplicate launches
        activeQuestIds.add(questId);
        setQuestLane(questId, item.ev.taskInfo?.kind || "claim");
        refreshStatusUi(true);

        const runner = async () => {
            let handedOff = false;
            try {
                if (staggerMs > 0) {
                    const ok = await cancellableSleep(
                        staggerMs,
                        gen,
                        () => shouldAbortAutoQuest(item.quest, false, true)
                    );
                    if (!ok) return;
                }

                const recheck = evaluateQuestEligibility(item.quest, { manual: false });
                if (!recheck.eligible || shouldAbortAutoQuest(item.quest, false, recheck.action !== "claim_only")) {
                    return;
                }

                if (recheck.action !== "claim_only") {
                    const limits = getConcurrencyLimits();
                    const activePlayCount = countActiveInSet(new Set([...activeVideoQuestIds, ...activeGameQuestIds]));
                    if (
                        activePlayCount > limits.maxTotal ||
                        countActiveInSet(activeVideoQuestIds) > limits.maxVideos ||
                        countActiveInSet(activeGameQuestIds) > limits.maxGames
                    ) {
                        return;
                    }
                }

                handedOff = true;
                await executeSingleQuest(item.quest, recheck, gen, false, true);
            } catch (err) {
                phoenix.log.error(
                    `[${PLUGIN_NAME}] Background quest dispatch error ("${getQuestTitle(item.quest)}"):`,
                    String(err)
                );
            } finally {
                if (!handedOff) {
                    activeQuestIds.delete(questId);
                    activeGameQuestIds.delete(questId);
                    activeVideoQuestIds.delete(questId);
                    cancelledQuestIds.delete(questId);
                    activeProgressMap.delete(questId);
                    refreshStatusUi(true);
                }
                if (isActiveGen(gen) && isWatchAndPlayEnabled()) {
                    triggerScanSoon(humanDelayRange(getTimingProfile().betweenQuests));
                }
            }
        };

        runner();
    }

    async function runQuestScan(gen) {
        if (!isActiveGen(gen)) return;
        if (isScanning) {
            rescanRequested = true;
            return;
        }
        isScanning = true;

        try {
            do {
                rescanRequested = false;
                pruneTtlMap(skippedQuestMap, SKIPPED_TTL_MS, MAX_SKIPPED_CACHE_SIZE);
                pruneTtlMap(manualEnrollNeededMap, MANUAL_ACTION_TTL_MS);
                pruneTtlMap(manualClaimNeededMap, MANUAL_ACTION_TTL_MS);

                phoenix.log.debug(`[${PLUGIN_NAME}] Scanning Discord quests...`);
                const fetchResult = await fetchQuests(gen);
                if (!isActiveGen(gen)) return;
                if (!fetchResult.ok) break;

                const quests = fetchResult.quests;
                const claimOnlyQueue = [];
                const videoQueue = [];
                const gameQueue = [];
                const skipSummary = {};

                for (const q of quests) {
                    if (activeQuestIds.has(q.id)) continue;
                    const ev = evaluateQuestEligibility(q, { manual: false });
                    if (ev.eligible) {
                        if (ev.action === "claim_only") claimOnlyQueue.push({ quest: q, ev });
                        else if (ev.taskInfo?.kind === "video") videoQueue.push({ quest: q, ev });
                        else if (ev.taskInfo?.kind === "game") gameQueue.push({ quest: q, ev });
                    } else {
                        skipSummary[ev.reason] = (skipSummary[ev.reason] || 0) + 1;
                    }
                }

                const skipDetails = Object.entries(skipSummary).map(([k, v]) => `${k}=${v}`).join(", ");
                phoenix.log.info(
                    `[${PLUGIN_NAME}] Scan result: ${quests.length} total | eligible: ${claimOnlyQueue.length} claim, ${videoQueue.length} video, ${gameQueue.length} game | active: ${activeVideoQuestIds.size} video, ${activeGameQuestIds.size} game` +
                    (skipDetails ? ` | skipped: ${skipDetails}` : "")
                );

                if (claimOnlyQueue.length > 0) {
                    for (let i = 0; i < claimOnlyQueue.length; i++) {
                        if (!isActiveGen(gen)) break;
                        const item = claimOnlyQueue[i];
                        if (isOrbsOnlyEnabled() && !isOrbQuest(item.quest)) continue;
                        try {
                            await executeSingleQuest(item.quest, item.ev, gen, false, false);
                        } catch (err) {
                            phoenix.log.warn(`[${PLUGIN_NAME}] Claim queue item failed: ${String(err)}`);
                        }
                        if (i + 1 < claimOnlyQueue.length) {
                            await cancellableSleep(humanDelayMs(2500, 5500), gen);
                        }
                    }
                }

                if (isActiveGen(gen) && isWatchAndPlayEnabled()) {
                    sortLaneItems(videoQueue);
                    sortLaneItems(gameQueue);

                    const limits = getConcurrencyLimits();
                    const timing = getTimingProfile();
                    const activeVideosNow = countActiveInSet(activeVideoQuestIds);
                    const activeGamesNow = countActiveInSet(activeGameQuestIds);
                    let remainingTotalSlots = Math.max(0, limits.maxTotal - (activeVideosNow + activeGamesNow));
                    let freeVideoSlots = Math.max(0, limits.maxVideos - activeVideosNow);
                    let freeGameSlots = Math.max(0, limits.maxGames - activeGamesNow);
                    let launchIndex = 0;

                    for (let i = 0; i < videoQueue.length && freeVideoSlots > 0 && remainingTotalSlots > 0; i++) {
                        const staggerMs = launchIndex === 0 ? 0 : humanDelayRange(timing.staggerDelay);
                        dispatchQuestInBackground(videoQueue[i], gen, staggerMs);
                        freeVideoSlots--;
                        remainingTotalSlots--;
                        launchIndex++;
                    }
                    for (let i = 0; i < gameQueue.length && freeGameSlots > 0 && remainingTotalSlots > 0; i++) {
                        const staggerMs = launchIndex === 0 ? 0 : humanDelayRange(timing.staggerDelay);
                        dispatchQuestInBackground(gameQueue[i], gen, staggerMs);
                        freeGameSlots--;
                        remainingTotalSlots--;
                        launchIndex++;
                    }
                }

                if (rescanRequested && isActiveGen(gen)) {
                    const ok = await cancellableSleep(humanDelayMs(2000, 4000), gen);
                    if (!ok) break;
                }
            } while (rescanRequested && isActiveGen(gen));
        } finally {
            isScanning = false;
            rescanRequested = false;
            refreshStatusUi(true);
        }
    }

    async function questScanLoop(gen) {
        if (!isActiveGen(gen)) return;

        const ready = await waitForDiscordReady(gen);
        if (!ready) return;

        while (isActiveGen(gen)) {
            await runQuestScan(gen);
            const nextScanMs = humanDelayMs(SCAN_INTERVAL_MIN_MS, SCAN_INTERVAL_MAX_MS);
            await cancellableSleep(nextScanMs, gen);
        }
    }

    // =========================================================================
    // 9. AUTO-NITRO VIA ORBS
    // =========================================================================

    function getNitroCooldownStorageKey(userId) {
        return userId ? `lastAutoNitroAttempt_${userId}` : "lastAutoNitroAttempt";
    }

    async function getNitroExpirationState(gen) {
        const meRes = await discordRequest("GET", "/users/@me", null, gen, 1);
        const userId = meRes.ok && meRes.data?.id ? meRes.data.id : currentAccountId;
        if (userId) currentAccountId = userId;
        const reportedPremiumType =
            meRes.ok && typeof meRes.data?.premium_type === "number" ? meRes.data.premium_type : 0;

        const [subRes, entRes] = await Promise.all([
            discordRequest("GET", "/users/@me/billing/subscriptions", null, gen, 1),
            discordRequest("GET", "/users/@me/entitlements?exclude_ended=true", null, gen, 1),
        ]);

        const subsList = Array.isArray(subRes.data)
            ? subRes.data
            : Array.isArray(subRes.data?.subscriptions)
                ? subRes.data.subscriptions
                : null;
        const entsList = Array.isArray(entRes.data)
            ? entRes.data
            : Array.isArray(entRes.data?.entitlements)
                ? entRes.data.entitlements
                : null;

        if (!subRes.ok || !subsList || !entRes.ok || !entsList) {
            phoenix.log.warn(
                `[${PLUGIN_NAME}] Auto-Nitro: could not verify billing/entitlements (sub=${subRes.status}, ent=${entRes.status}). Skipping.`
            );
            return { known: false, shouldRedeem: false, userId };
        }

        const now = Date.now();
        let latestEndsAtMs = 0;
        let hasIndefiniteActiveNitro = false;

        for (const s of subsList) {
            if (!s) continue;
            const isActiveStatus = s.status === 1 || s.status === 3;
            const isNitroSub = s.type === 1 || Boolean(s.plan_id);
            if (!isActiveStatus || !isNitroSub) continue;
            const endStr = s.current_period_end || s.trial_ends_at || null;
            const endTs = typeof endStr === "string" ? Date.parse(endStr) : NaN;
            if (!Number.isFinite(endTs)) hasIndefiniteActiveNitro = true;
            else if (endTs > now && endTs > latestEndsAtMs) latestEndsAtMs = endTs;
        }

        for (const e of entsList) {
            if (!e || e.deleted) continue;
            const isNitroEntitlement =
                e.sku_id === NITRO_3DAY_SKU_ID ||
                Boolean(e.subscription_id && !e.consumed);
            if (!isNitroEntitlement) continue;
            if (!e.ends_at) {
                hasIndefiniteActiveNitro = true;
                continue;
            }
            const endsTs = typeof e.ends_at === "string" ? Date.parse(e.ends_at) : NaN;
            if (Number.isFinite(endsTs) && endsTs > now && endsTs > latestEndsAtMs) {
                latestEndsAtMs = endsTs;
            }
        }

        if (hasIndefiniteActiveNitro) {
            return { known: true, shouldRedeem: false, remainingMs: Infinity, reason: "active_indefinite", userId };
        }

        if (latestEndsAtMs > now) {
            const remainingMs = latestEndsAtMs - now;
            const expiringSoon = remainingMs <= NITRO_RENEW_THRESHOLD_MS;
            return {
                known: true,
                shouldRedeem: expiringSoon,
                remainingMs,
                reason: expiringSoon ? "expiring_within_24h" : "active_more_than_24h",
                userId,
            };
        }

        if (reportedPremiumType > 0) {
            phoenix.log.info(
                `[${PLUGIN_NAME}] Auto-Nitro: /users/@me reports premium_type=${reportedPremiumType} (e.g. FakeNitro), but no real active Nitro subscription found. Treating as inactive.`
            );
        }

        return { known: true, shouldRedeem: true, remainingMs: 0, reason: "inactive", userId };
    }

    async function getOrbsBalance(gen) {
        const res = await discordRequest("GET", "/users/@me/virtual-currency/balance", null, gen, 1);
        if (!res.ok || !res.data || typeof res.data !== "object") return null;
        const raw = res.data.balance ?? res.data.virtual_currency_balance ?? res.data.orbs ?? res.data.amount;
        const val = typeof raw === "string" ? Number(raw) : raw;
        return typeof val === "number" && Number.isFinite(val) && val >= 0 ? val : null;
    }

    async function getNitro3DayOrbPrice(gen) {
        const res = await discordRequest("GET", `/store/published-listings/skus/${NITRO_3DAY_SKU_ID}`, null, gen, 1);
        const amount = res.ok ? (res.data?.sku?.price?.amount ?? res.data?.price?.amount ?? null) : null;
        return typeof amount === "number" && Number.isFinite(amount) && amount > 0
            ? amount
            : NITRO_3DAY_DEFAULT_ORB_PRICE;
    }

    async function checkAndRedeemAutoNitro(gen) {
        if (!isActiveGen(gen) || !isAutoNitroEnabled() || isAutoNitroChecking) return;
        if (Date.now() < circuitBreakerUntil || Date.now() < globalCooldownUntil) return;

        // Check stored cooldown before making any billing API calls
        const preCooldownKey = getNitroCooldownStorageKey(currentAccountId);
        if (Date.now() < safeStorageGetNumber(preCooldownKey, 0)) {
            phoenix.log.debug(`[${PLUGIN_NAME}] Auto-Nitro: waiting for redeem cooldown.`);
            return;
        }

        isAutoNitroChecking = true;

        try {
            const nitroState = await getNitroExpirationState(gen);
            if (!isActiveGen(gen) || !isAutoNitroEnabled() || !nitroState.known) return;

            if (!nitroState.shouldRedeem) {
                const hoursLeft = Number.isFinite(nitroState.remainingMs)
                    ? `${(nitroState.remainingMs / ONE_HOUR_MS).toFixed(1)}h`
                    : "indefinite";
                phoenix.log.debug(`[${PLUGIN_NAME}] Auto-Nitro: skipped (${nitroState.reason}, remaining=${hoursLeft}).`);
                return;
            }

            const cooldownKey = getNitroCooldownStorageKey(nitroState.userId);
            if (Date.now() < safeStorageGetNumber(cooldownKey, 0)) {
                phoenix.log.debug(`[${PLUGIN_NAME}] Auto-Nitro: waiting for redeem cooldown.`);
                return;
            }

            const balance = await getOrbsBalance(gen);
            if (!isActiveGen(gen) || !isAutoNitroEnabled() || balance === null) {
                if (balance === null && isAutoNitroEnabled()) {
                    phoenix.log.warn(`[${PLUGIN_NAME}] Auto-Nitro: unable to read Orbs balance.`);
                }
                return;
            }

            const requiredOrbs = await getNitro3DayOrbPrice(gen);
            if (!isActiveGen(gen) || !isAutoNitroEnabled() || requiredOrbs <= 0) return;

            const remainingLabel = nitroState.remainingMs > 0
                ? `${(nitroState.remainingMs / ONE_HOUR_MS).toFixed(1)}h left`
                : "inactive";

            phoenix.log.info(
                `[${PLUGIN_NAME}] Auto-Nitro: eligible (${remainingLabel}). Orbs: ${balance} / Required: ${requiredOrbs}.`
            );

            if (balance < requiredOrbs) return;

            const pauseOk = await cancellableSleep(humanDelayMs(2000, 4500), gen);
            if (!pauseOk || !isAutoNitroEnabled()) return;

            const redeemRes = await discordRequest(
                "POST",
                `/virtual-currency/skus/${NITRO_3DAY_SKU_ID}/redeem`,
                { checkout_session_id: generateUuidV4() },
                gen,
                1
            );

            if (redeemRes.ok) {
                safeStorageSet(cooldownKey, Date.now() + NITRO_REDEEM_COOLDOWN_MS);
                phoenix.log.info(`[${PLUGIN_NAME}] Auto-Nitro: redeemed 3-day Nitro credit.`);
                phoenix.ui.notify?.({
                    title: PLUGIN_NAME,
                    body: `Redeemed 3-day Nitro for ${requiredOrbs} Orbs.`,
                    durationMs: 8000,
                });
            } else if (redeemRes.captchaRequired) {
                safeStorageSet(cooldownKey, Date.now() + NITRO_RETRY_COOLDOWN_MS);
                phoenix.ui.notify?.({
                    title: PLUGIN_NAME,
                    body: "Redeem 3-day Nitro manually in Discord Shop (CAPTCHA required).",
                    durationMs: 7000,
                });
            } else {
                safeStorageSet(cooldownKey, Date.now() + NITRO_RETRY_COOLDOWN_MS);
                phoenix.log.warn(
                    `[${PLUGIN_NAME}] Auto-Nitro: redeem failed (HTTP ${redeemRes.status}): ${redeemRes.data?.message ?? "unknown error"}`
                );
            }
        } finally {
            isAutoNitroChecking = false;
        }
    }

    async function autoNitroLoop(gen) {
        if (!isActiveGen(gen)) return;

        const ready = await waitForDiscordReady(gen);
        if (!ready) return;

        const delayed = await cancellableSleep(humanDelayMs(5000, 12000), gen);
        if (!delayed) return;

        while (isActiveGen(gen)) {
            if (isAutoNitroEnabled()) {
                await checkAndRedeemAutoNitro(gen);
            }
            const nextCheckMs = humanDelayMs(AUTO_NITRO_INTERVAL_MIN_MS, AUTO_NITRO_INTERVAL_MAX_MS);
            await cancellableSleep(nextCheckMs, gen);
        }
    }

    // =========================================================================
    // 10. PHOENIX NATIVE UI (HEADER BUTTON, USER PANEL & MANUAL PICKER)
    // =========================================================================

    function setQuestProgress(questId, kind, title, ratio, startLabel, endLabel, force) {
        const clamped = clamp(Number.isFinite(ratio) ? ratio : 0, 0, 1);
        activeProgressMap.set(questId, {
            kind,
            title,
            ratio: clamped,
            start: startLabel || "0:00",
            end: endLabel || "100%",
            updatedAt: Date.now(),
        });

        const now = Date.now();
        if (!force && clamped < 1 && now - lastStatusUiRefresh < 250) return;
        lastStatusUiRefresh = now;
        refreshStatusUi(Boolean(force));
    }

    function updateNativeUserPanel() {
        if (IS_MOBILE || typeof phoenix.ui?.addUserPanel !== "function") return;

        if (activeProgressMap.size === 0) {
            if (userPanelHandle) {
                if (typeof userPanelHandle.update === "function") {
                    try { userPanelHandle.update(null); } catch (_) {}
                } else {
                    invokeRemover(userPanelHandle);
                    userPanelHandle = null;
                }
            }
            return;
        }

        let primaryEntry = null;
        for (const entry of activeProgressMap.values()) {
            if (
                !primaryEntry ||
                entry.ratio > primaryEntry.ratio ||
                (entry.ratio === primaryEntry.ratio && (entry.updatedAt || 0) > (primaryEntry.updatedAt || 0))
            ) {
                primaryEntry = entry;
            }
        }
        if (!primaryEntry) return;

        const countLabel = activeProgressMap.size > 1 ? ` (+${activeProgressMap.size - 1})` : "";
        const kindTag = primaryEntry.kind === "video" ? "Video" : primaryEntry.kind === "game" ? "Game" : "Claiming";
        const panelData = {
            title: `${PLUGIN_NAME}${countLabel}`,
            subtitle: `${kindTag}: ${truncateText(primaryEntry.title, 28)}`,
            progress: {
                value: primaryEntry.ratio,
                start: primaryEntry.start,
                end: primaryEntry.end,
            },
            buttons: [
                {
                    label: "Quests",
                    onPress: () => openManualFinishPicker(),
                },
            ],
        };

        try {
            if (!userPanelHandle) {
                userPanelHandle = phoenix.ui.addUserPanel(panelData);
            } else if (typeof userPanelHandle.update === "function") {
                userPanelHandle.update(panelData);
            } else {
                invokeRemover(userPanelHandle);
                userPanelHandle = phoenix.ui.addUserPanel(panelData);
            }
        } catch (err) {
            phoenix.log.debug(`[${PLUGIN_NAME}] UserPanel update skipped: ${String(err)}`);
        }
    }

    function refreshStatusUi(force) {
        if (isUnloaded) return;
        if (force) lastStatusUiRefresh = Date.now();

        updateNativeUserPanel();

        if (!headerButtonHandle && typeof phoenix.ui?.addHeaderButton === "function") {
            try {
                headerButtonHandle = phoenix.ui.addHeaderButton({
                    icon: HEADER_ICON,
                    label: `${PLUGIN_NAME} — Quests`,
                    onPress: () => openManualFinishPicker(),
                });
            } catch (err) {
                phoenix.log.debug(`[${PLUGIN_NAME}] Header button init skipped:`, String(err));
            }
        }
    }

    async function openManualFinishPicker() {
        if (isUnloaded || isPickerOpen) return;
        if (typeof phoenix.ui?.choose !== "function") {
            phoenix.ui.toast?.("Manual picker is unavailable on this client.");
            return;
        }

        isPickerOpen = true;
        const gen = activeGeneration;

        try {
            phoenix.ui.toast?.("Loading available quests...");
            const fetchResult = await fetchQuests(gen);
            if (!isActiveGen(gen)) return;

            if (!fetchResult.ok) {
                phoenix.ui.toast?.(`Failed to load quests: ${fetchResult.error}`);
                return;
            }

            const quests = fetchResult.quests;
            if (quests.length === 0) {
                phoenix.ui.toast?.("No quests found on your account.");
                return;
            }

            const selectable = [];
            for (const q of quests) {
                if (activeQuestIds.has(q.id)) continue;
                const ev = evaluateQuestEligibility(q, { manual: true });
                if (ev.eligible) selectable.push({ quest: q, ev });
            }

            if (selectable.length === 0) {
                const activeMsg = activeQuestIds.size > 0
                    ? `${activeQuestIds.size} quest(s) already running; no other quests available.`
                    : "All supported quests are already completed or unavailable.";
                phoenix.ui.toast?.(activeMsg);
                return;
            }

            selectable.sort((a, b) => {
                const rank = (x) => (x.ev.action === "claim_only" ? 0 : x.ev.partial ? 1 : 2);
                const rDiff = rank(a) - rank(b);
                if (rDiff !== 0) return rDiff;
                return (a.ev.taskInfo?.remainingSec ?? 0) - (b.ev.taskInfo?.remainingSec ?? 0);
            });

            const options = selectable.map(({ quest, ev }) => {
                const shortTitle = truncateText(getQuestTitle(quest), 36);
                if (ev.action === "claim_only") {
                    const captchaTag = isInTtlMap(manualClaimNeededMap, quest.id, MANUAL_ACTION_TTL_MS)
                        ? " [Manual CAPTCHA]"
                        : "";
                    return `Claim: ${shortTitle} (${getRewardLabel(quest)})${captchaTag}`;
                }
                const tag = ev.taskInfo.kind === "video" ? "Video" : "Game";
                const progressTag = ev.taskInfo.currentSec > 0
                    ? ` • ${formatDuration(ev.taskInfo.currentSec)}/${formatDuration(ev.taskInfo.task.target)}`
                    : "";
                const waitMs = isBanPreventionEnabled() && !ev.partial ? getAntiBanRemainingWaitMs(quest) : 0;
                const warn = waitMs > 0 ? " [<24h]" : "";
                const verb = ev.partial ? "Resume" : "Start";
                return `${verb}: ${shortTitle} (${tag}${progressTag} • ${getRewardLabel(quest)})${warn}`;
            });

            // Omit `message` so Sunbird displays a scrollable list sheet instead of a 3-button dialog
            const pickedIndex = await phoenix.ui.choose({
                title: `${PLUGIN_NAME} — Select Quest`,
                options,
            });

            if (!isActiveGen(gen)) return;
            if (!Number.isInteger(pickedIndex) || pickedIndex < 0 || pickedIndex >= selectable.length) {
                return;
            }

            const chosen = selectable[pickedIndex];
            if (activeQuestIds.has(chosen.quest.id)) {
                phoenix.ui.toast?.(`Already running: ${truncateText(getQuestTitle(chosen.quest), 32)}`);
                return;
            }
            skippedQuestMap.delete(chosen.quest.id);
            manualEnrollNeededMap.delete(chosen.quest.id);
            manualClaimNeededMap.delete(chosen.quest.id);

            const actionLabel = chosen.ev.action === "claim_only"
                ? "Claiming"
                : chosen.ev.partial
                    ? "Resuming"
                    : "Starting";
            phoenix.ui.toast?.(`${actionLabel}: ${truncateText(getQuestTitle(chosen.quest), 32)}`);
            executeSingleQuest(chosen.quest, chosen.ev, gen, true, false).catch((err) =>
                phoenix.log.error(`[${PLUGIN_NAME}] Manual quest error:`, String(err))
            );
        } finally {
            if (isActiveGen(gen)) isPickerOpen = false;
        }
    }

    // =========================================================================
    // 11. SLASH COMMAND, ACCOUNT SWITCH & LIFECYCLE STARTUP
    // =========================================================================

    if (typeof phoenix.commands?.register === "function") {
        commandRemover = phoenix.commands.register({
            name: "finish",
            description: "Open the manual picker to claim, resume, or start a Discord Quest",
            execute: (_args, ctx) => {
                if (isUnloaded) return;
                if (isPickerOpen) {
                    if (typeof ctx?.reply === "function") ctx.reply("Quest picker is already open.");
                    else phoenix.ui.toast?.("Quest picker is already open.");
                    return;
                }
                openManualFinishPicker();
                if (typeof ctx?.reply === "function") ctx.reply("Quest picker opened.");
            },
        });
    }

    function resetTransientState() {
        sharedReadyPromise = null;
        sharedReadyGen = -1;
        isScanning = false;
        rescanRequested = false;
        pendingScanToken = 0;
        pendingScanTargetAt = 0;
        isAutoNitroChecking = false;
        isPickerOpen = false;
        lastStatusUiRefresh = 0;
        activeQuestIds.clear();
        activeGameQuestIds.clear();
        activeVideoQuestIds.clear();
        manualQuestIds.clear();
        cancelledQuestIds.clear();
        activeProgressMap.clear();
        manualEnrollNeededMap.clear();
        manualClaimNeededMap.clear();
        skippedQuestMap.clear();
        globalCooldownUntil = 0;
        circuitBreakerUntil = 0;
        consecutive429Count = 0;
        enrollmentBlockedUntil = 0;
    }

    function invokeRemover(handle) {
        if (!handle) return;
        try {
            if (typeof handle === "function") handle();
            else if (typeof handle.remove === "function") handle.remove();
            else if (typeof handle.dispose === "function") handle.dispose();
        } catch (_) {}
    }

    if (typeof phoenix.onAccountSwitch === "function") {
        accountSwitchRemover = phoenix.onAccountSwitch((accountInfo) => {
            if (isUnloaded) return;
            const newUserId = typeof accountInfo === "string"
                ? accountInfo
                : accountInfo?.id || accountInfo?.userId || null;
            phoenix.log.info(`[${PLUGIN_NAME}] Account switched (${newUserId || "unknown"}). Resetting background loops.`);
            activeGeneration++;
            currentAccountId = newUserId;
            resetTransientState();
            refreshStatusUi(true);
            startBackgroundLoops(activeGeneration);
        });
    }

    function startBackgroundLoops(gen) {
        if (!isActiveGen(gen)) return;
        questScanLoop(gen).catch((err) =>
            phoenix.log.error(`[${PLUGIN_NAME}] Fatal questScanLoop error:`, String(err))
        );
        autoNitroLoop(gen).catch((err) =>
            phoenix.log.error(`[${PLUGIN_NAME}] Fatal autoNitroLoop error:`, String(err))
        );
    }

    phoenix.onUnload(() => {
        isUnloaded = true;
        activeGeneration++;
        resetTransientState();

        pendingScanToken++;
        invokeRemover(userPanelHandle);
        userPanelHandle = null;
        invokeRemover(headerButtonHandle);
        headerButtonHandle = null;
        invokeRemover(commandRemover);
        commandRemover = null;
        invokeRemover(accountSwitchRemover);
        accountSwitchRemover = null;

        phoenix.log.info(`[${PLUGIN_NAME}] Plugin unloaded and resources cleaned up.`);
    });

    // --- Startup ---
    isInitialized = true;
    logRuntimeDiagnostics();
    phoenix.log.info(
        `[${PLUGIN_NAME}] v${PLUGIN_VERSION} loaded on "${PLATFORM}". ` +
        `BanPrevention=${isBanPreventionEnabled()}, WatchAndPlay=${isWatchAndPlayEnabled()}, ` +
        `OrbsOnly=${isOrbsOnlyEnabled()}, AutoNitro=${isAutoNitroEnabled()}, CAPTCHA=manual-only.`
    );
    refreshStatusUi(true);
    activeGeneration++;
    startBackgroundLoops(activeGeneration);
})();
