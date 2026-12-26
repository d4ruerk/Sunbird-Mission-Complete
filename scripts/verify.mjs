import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const pluginPath = path.resolve("Mission Complete.js");
const source = fs.readFileSync(pluginPath, "utf8");

function assert(cond, msg) {
    if (!cond) {
        console.error(`FAIL: ${msg}`);
        process.exit(1);
    }
}

// 1. Verify Sunbird manifest headers, version 1.0.0, GitHub URL, permissions, and ~10-word description
const descMatch = source.match(/^\/\/ @description (.+)$/m);
assert(Boolean(descMatch), "Missing // @description header");
const descWords = descMatch[1].trim().split(/\s+/).length;
assert(descWords >= 7 && descWords <= 13, `Expected ~10-word description, got ${descWords} words`);
assert(/^\/\/ @version 1\.0\.0\s*$/m.test(source), "Expected // @version 1.0.0");
assert(/^\/\/ @author .+/m.test(source), "Missing // @author header");
assert(/^\/\/ @permissions discord http\s*$/m.test(source), "Expected // @permissions discord http for off-Discord phoenix.ui.openUrl");
assert(!/\bphoenix\.fetch\b/.test(source), "Plugin must not call phoenix.fetch (http permission is solely for openUrl)");
assert(
    source.includes("https://github.com/d4ruerk/Sunbird-Mission-Complete"),
    "Expected project GitHub URL https://github.com/d4ruerk/Sunbird-Mission-Complete"
);

// 2. Verify zero working-hours restrictions (no 08:30 / 23:30 / isWithinHumanWorkingHours)
for (const pat of [/08:30/, /23:30/, /isWithinHumanWorkingHours/]) {
    assert(!pat.test(source), `Unexpected working-hours restriction found: ${pat}`);
}

// 3. Verify zero automatic CAPTCHA solver logic / external solver endpoints
const forbiddenPatterns = [
    /nopecha/i,
    /capsolver/i,
    /2captcha/i,
    /anti-captcha/i,
    /anticaptcha/i,
    /X-Captcha-Key/i,
    /solveCaptcha/i,
    /captchaApiKey/i,
];
for (const pat of forbiddenPatterns) {
    assert(!pat.test(source), `Forbidden CAPTCHA solver reference found: ${pat}`);
}

// 4. Verify zero browser DOM globals (QuickJS is not a browser)
const forbiddenDom = [
    /\bdocument\./,
    /\bMutationObserver\b/,
    /\bHTMLElement\b/,
    /\bsetInterval\b/,
    /\bsetTimeout\b/,
    /\bURLSearchParams\b/,
];
for (const pat of forbiddenDom) {
    assert(!pat.test(source), `Forbidden browser DOM/timer API found: ${pat}`);
}

function mkRes(status, obj) {
    return {
        status,
        ok: status >= 200 && status < 300,
        text: () => (obj === null ? "" : JSON.stringify(obj)),
        json: () => obj,
    };
}

function makeVideoQuest(id, startsAt, target = 20, current = 15, enrolled = true) {
    return {
        id,
        config: {
            starts_at: startsAt,
            expires_at: "2099-01-01T00:00:00.000Z",
            messages: { quest_name: `Video ${id}` },
            task_config_v2: { join_operator: "or", tasks: { WATCH_VIDEO: { target } } },
            rewards_config: { rewards: [{ type: 4, orb_quantity: 500 }], platforms: [0] },
        },
        user_status: enrolled
            ? { enrolled_at: "2026-01-01T00:00:00.000Z", progress: { WATCH_VIDEO: { value: current } } }
            : null,
    };
}

function makeGameQuest(id, startsAt, target = 600, current = 0, enrolled = false) {
    return {
        id,
        config: {
            starts_at: startsAt,
            expires_at: "2099-01-01T00:00:00.000Z",
            application: { id: `app_${id}`, name: `Game ${id}` },
            messages: { quest_name: `Game ${id}` },
            task_config_v2: { join_operator: "or", tasks: { PLAY_ON_DESKTOP: { target } } },
            rewards_config: { rewards: [{ type: 4, orb_quantity: 500 }], platforms: [0] },
        },
        user_status: enrolled
            ? { enrolled_at: "2026-01-01T00:00:00.000Z", progress: { PLAY_ON_DESKTOP: { value: current } } }
            : null,
    };
}

async function runScenario({ initialIso, banPrevention, quests, stopWhen, nestedUserStatus = false, testButtons = false }) {
    let nowMs = Date.parse(initialIso);
    class MockDate extends Date {
        constructor(...args) {
            if (args.length === 0) super(nowMs);
            else super(...args);
        }
        static now() {
            return nowMs;
        }
    }

    const calls = [];
    const notifications = [];
    const openedUrls = [];
    const copiedTexts = [];
    let unloadFn = null;
    let headerButtonRegistered = false;
    let userPanelUpdates = 0;
    let capturedSchema = null;

    const settingsState = {
        banPrevention,
        watchAndPlay: true,
        autoNitro: false,
        orbsOnly: false,
    };

    const mockPhoenix = {
        platform: "windows",
        settings: {
            define(schema) {
                capturedSchema = schema;
                const proxy = {};
                for (const key of Object.keys(schema)) {
                    if (schema[key].type === "button") continue;
                    Object.defineProperty(proxy, key, {
                        enumerable: true,
                        get: () => settingsState[key],
                        set: (v) => { settingsState[key] = v; },
                    });
                }
                return proxy;
            },
        },
        storage: {
            _map: new Map(),
            get(k) { return this._map.get(k); },
            set(k, v) { this._map.set(k, v); },
            delete(k) { this._map.delete(k); },
            keys() { return Array.from(this._map.keys()); },
        },
        log: {
            debug() {},
            info() {},
            warn() {},
            error(...args) { console.error("PLUGIN ERROR:", ...args); },
        },
        ui: {
            addHeaderButton(opts) {
                assert(opts.icon.startsWith("res://"), `addHeaderButton must use res:// icon, got: ${opts.icon}`);
                headerButtonRegistered = true;
                return () => {};
            },
            addUserPanel() {
                userPanelUpdates++;
                return Object.assign(() => {}, { update() { userPanelUpdates++; } });
            },
            choose: async () => -1,
            notify(opts) { notifications.push(opts); return () => {}; },
            toast() {},
            copy(txt) { copiedTexts.push(txt); },
            openUrl(url) { openedUrls.push(url); },
        },
        commands: {
            register() { return () => {}; },
            list() { return []; },
        },
        onAccountSwitch() { return () => {}; },
        onUnload(fn) { unloadFn = fn; },
        sleep: (ms) =>
            new Promise((resolve) => {
                nowMs += Math.max(1, ms);
                setImmediate(resolve);
            }),
        discord: {
            me: async () => ({ id: "1234567890" }),
            get: async (p) => {
                calls.push(["GET", p]);
                if (p === "/quests/@me") return mkRes(200, { quests: JSON.parse(JSON.stringify(quests)) });
                return mkRes(200, {});
            },
            post: async (p, body) => {
                calls.push(["POST", p, body]);
                if (p.endsWith("/enroll")) {
                    const statusObj = { enrolled_at: new MockDate().toISOString(), progress: {} };
                    return mkRes(200, nestedUserStatus ? { user_status: statusObj } : statusObj);
                }
                if (p.endsWith("/video-progress")) {
                    const statusObj = {
                        progress: { WATCH_VIDEO: { value: body.timestamp, completed_at: body.timestamp >= 20 ? new MockDate().toISOString() : null } },
                        completed_at: body.timestamp >= 20 ? new MockDate().toISOString() : null,
                    };
                    return mkRes(200, nestedUserStatus ? { user_status: statusObj } : statusObj);
                }
                if (p.endsWith("/heartbeat")) {
                    const statusObj = { progress: { PLAY_ON_DESKTOP: { value: 25 } } };
                    return mkRes(200, nestedUserStatus ? { user_status: statusObj } : statusObj);
                }
                if (p === "/quests/quest_captcha_2/claim-reward") {
                    return mkRes(400, { captcha_key: ["captcha-required"], captcha_sitekey: "fake-sitekey" });
                }
                if (p.endsWith("/claim-reward")) {
                    assert(body.platform === 0, `Expected platform 0 for cross-platform/Orbs reward, got ${body.platform}`);
                    return mkRes(200, { claimed_at: new MockDate().toISOString() });
                }
                return mkRes(200, {});
            },
            request: async (p, init) => {
                calls.push([init?.method || "GET", p, init?.body]);
                return mkRes(200, {});
            },
        },
    };

    const sandbox = {
        phoenix: mockPhoenix,
        Date: MockDate,
        Math,
        Number,
        String,
        Boolean,
        Array,
        Object,
        Set,
        Map,
        JSON,
        Error,
        Promise,
        console,
    };

    vm.runInNewContext(source, sandbox, { filename: "Mission Complete.js" });

    if (testButtons && capturedSchema) {
        capturedSchema.donationsButton.onPress();
        capturedSchema.githubButton.onPress();
    }

    for (let i = 0; i < 160; i++) {
        await new Promise((r) => setImmediate(r));
        if (stopWhen({ calls, notifications })) break;
    }

    if (typeof unloadFn === "function") unloadFn();
    return { calls, notifications, openedUrls, copiedTexts, headerButtonRegistered, userPanelUpdates };
}

// Scenario A: Core flow + manual CAPTCHA + Donations/GitHub browser open + nested user_status unwrap at 03:00 AM
const captchaQuest = {
    id: "quest_captcha_2",
    config: {
        starts_at: "2025-01-01T00:00:00.000Z",
        expires_at: "2099-01-01T00:00:00.000Z",
        messages: { quest_name: "Captcha Claim Quest" },
        task_config_v2: { join_operator: "or", tasks: { WATCH_VIDEO: { target: 10 } } },
        rewards_config: { rewards: [{ type: 4, orb_quantity: 200 }], platforms: [0] },
    },
    user_status: {
        enrolled_at: "2026-01-01T00:00:00.000Z",
        completed_at: "2026-01-01T00:01:00.000Z",
    },
};

const resA = await runScenario({
    initialIso: "2026-06-15T03:00:00.000Z",
    banPrevention: true,
    nestedUserStatus: true,
    testButtons: true,
    quests: [makeVideoQuest("quest_video_1", "2025-01-01T00:00:00.000Z"), captchaQuest],
    stopWhen: ({ calls, notifications }) =>
        calls.some(([m, p]) => m === "POST" && p === "/quests/quest_video_1/claim-reward") &&
        notifications.some((n) => /CAPTCHA/i.test(n.body || "")),
});

assert(resA.headerButtonRegistered, "Header button was not registered");
assert(resA.openedUrls.includes("https://ko-fi.com/d4ruerk"), "Donations button did not open browser URL via phoenix.ui.openUrl");
assert(
    resA.openedUrls.includes("https://github.com/d4ruerk/Sunbird-Mission-Complete"),
    "GitHub button did not open browser URL via phoenix.ui.openUrl"
);
assert(resA.copiedTexts.length === 0, "Donations/GitHub buttons must open browser, not copy to clipboard");
assert(resA.calls.some(([m, p]) => m === "GET" && p === "/quests/@me"), "Did not fetch /quests/@me at 03:00 AM");
assert(resA.calls.some(([m, p]) => m === "POST" && p === "/quests/quest_video_1/video-progress"), "Did not advance video quest");
assert(resA.calls.some(([m, p]) => m === "POST" && p === "/quests/quest_video_1/claim-reward"), "Did not claim completed quest with nested user_status");
assert(resA.notifications.some((n) => /CAPTCHA/i.test(n.body || "")), "Did not notify user for manual CAPTCHA claim");
assert(resA.userPanelUpdates > 0, "Did not update native UserPanel");

// Scenario B: Ban Prevention ON -> waits 24h for newly released quest, runs old quests immediately, max 1 video + 1 game
const resB = await runScenario({
    initialIso: "2026-06-15T03:00:00.000Z",
    banPrevention: true,
    quests: [
        makeVideoQuest("old_video", "2026-06-10T00:00:00.000Z", 600, 0, false),
        makeGameQuest("old_game_1", "2026-06-10T00:00:00.000Z", 600, 0, false),
        makeGameQuest("old_game_2", "2026-06-10T00:00:00.000Z", 600, 0, false),
        makeGameQuest("new_game_recent", "2026-06-15T01:00:00.000Z", 600, 0, false),
    ],
    stopWhen: ({ calls }) =>
        calls.some(([m, p]) => m === "POST" && p === "/quests/old_video/video-progress") &&
        calls.some(([m, p]) => m === "POST" && p === "/quests/old_game_1/heartbeat"),
});

assert(resB.calls.some(([m, p]) => m === "POST" && p === "/quests/old_video/enroll"), "Ban Prevention ON should start 1 old video");
assert(resB.calls.some(([m, p]) => m === "POST" && p === "/quests/old_game_1/enroll"), "Ban Prevention ON should start 1 old game alongside 1 video");
assert(!resB.calls.some(([m, p]) => m === "POST" && p === "/quests/old_game_2/enroll"), "Ban Prevention ON must NOT start a 2nd simultaneous game");
assert(!resB.calls.some(([m, p]) => m === "POST" && p === "/quests/new_game_recent/enroll"), "Ban Prevention ON must wait 24h for newly released quests");

// Scenario C: Ban Prevention OFF -> no 24h wait, max 1 video + 2 games simultaneously, skips future not_started quests
const resC = await runScenario({
    initialIso: "2026-06-15T03:00:00.000Z",
    banPrevention: false,
    quests: [
        makeVideoQuest("future_video", "2026-06-16T00:00:00.000Z", 600, 0, false),
        makeVideoQuest("new_video_1", "2026-06-15T02:00:00.000Z", 600, 0, false),
        makeVideoQuest("new_video_2", "2026-06-15T02:00:00.000Z", 600, 0, false),
        makeGameQuest("new_game_1", "2026-06-15T02:00:00.000Z", 600, 0, false),
        makeGameQuest("new_game_2", "2026-06-15T02:00:00.000Z", 600, 0, false),
        makeGameQuest("new_game_3", "2026-06-15T02:00:00.000Z", 600, 0, false),
    ],
    stopWhen: ({ calls }) =>
        calls.some(([m, p]) => m === "POST" && p === "/quests/new_video_1/video-progress") &&
        calls.some(([m, p]) => m === "POST" && p === "/quests/new_game_1/heartbeat") &&
        calls.some(([m, p]) => m === "POST" && p === "/quests/new_game_2/heartbeat"),
});

assert(!resC.calls.some(([m, p]) => m === "POST" && p === "/quests/future_video/enroll"), "Must NOT enroll in future (not_started) quest");
assert(resC.calls.some(([m, p]) => m === "POST" && p === "/quests/new_video_1/enroll"), "Ban Prevention OFF should start newly released video immediately");
assert(!resC.calls.some(([m, p]) => m === "POST" && p === "/quests/new_video_2/enroll"), "Ban Prevention OFF must limit videos to 1");
assert(resC.calls.some(([m, p]) => m === "POST" && p === "/quests/new_game_1/enroll"), "Ban Prevention OFF should start 1st newly released game immediately");
assert(resC.calls.some(([m, p]) => m === "POST" && p === "/quests/new_game_2/enroll"), "Ban Prevention OFF should start 2nd simultaneous game");
assert(!resC.calls.some(([m, p]) => m === "POST" && p === "/quests/new_game_3/enroll"), "Ban Prevention OFF must NOT start a 3rd simultaneous game");

console.log(`PASS: Mission Complete.js v1.0.0 verified (${descWords}-word description, openUrl browser links, 24/7 no working hours, Ban Prevention ON=24h+1v+1g, OFF=0h+1v+2g, nested user_status, future quest guard, human-paced & manual-CAPTCHA flow).`);
process.exit(0);
