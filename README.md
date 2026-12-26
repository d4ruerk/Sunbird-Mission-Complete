# Mission Complete — Sunbird Plugin for Discord Phoenix

A pure JavaScript plugin (native QuickJS runtime, zero external dependencies) for **Discord Phoenix** via **Sunbird** that automatically enrolls in, completes, and claims Discord Quests with continuous human-like activity pacing and optional **Auto-Nitro via Orbs**.

> Independent open-source project, not affiliated with Discord, Phoenix, Sunbird, or third-party platforms.

## Requirements

- **Discord Phoenix Desktop** (Windows / macOS / Linux) with **Sunbird** installed.
- **Discord Phoenix Mobile** (Android / iOS) with **Sunbird** installed (`WATCH_VIDEO_ON_MOBILE`, native Mana `res://` icons, and scrollable `phoenix.ui.choose()` picker).
- **Declared permissions**: `// @permissions discord http`
  - `discord`: accesses Discord Quests, billing/entitlements, and Orbs API endpoints using your active session.
  - `http`: required by Sunbird solely to open external links (**Donations** and **GitHub**) in your browser via `phoenix.ui.openUrl()`. Zero `phoenix.fetch` calls and zero external telemetry.

## How It Works

1. **Quest Automation (`Watch & Play`)** — Scans `/quests/@me`, enrolls in eligible quests (`/enroll`), advances video quests (`/video-progress`), sends game/activity heartbeats (`/heartbeat`), and claims completed rewards (`/claim-reward`).
2. **Ban Prevention & Human-Like Pacing** — Runs 24/7 with no fixed daytime windows:
   - **Ban Prevention ON**: waits **24 hours** after a quest release (older quests run immediately) and runs up to **1 video + 1 game** simultaneously.
   - **Ban Prevention OFF**: skips the 24-hour wait and runs up to **1 video + 2 games** simultaneously.
   - **Always-on camouflaging (ON & OFF)**: real-time `<= 1.0x` video progress with occasional pauses, Gaussian game heartbeats (~20–25.5s), and randomized human delays for enroll, launch, claim, and parallel quest starts.
3. **Auto-Nitro via Orbs (`autoNitro`, off by default)** — Checks real Nitro subscriptions/entitlements (compatible with FakeNitro) and Orbs balance, redeeming 3-day Nitro when Nitro is inactive or expiring within 24 hours.
4. **Manual Picker & Native UI (`/finish` + header button)** — Manually start, resume, or claim any supported quest, monitor progress in the native desktop `UserPanel`, receive notifications for manual CAPTCHA checks, and open **Donations** / **GitHub** directly in your browser.

No automatic CAPTCHA solvers and no external servers.

## Installation

Repository: https://github.com/d4ruerk/Sunbird-Mission-Complete

1. Open Discord Phoenix and go to **Settings → Sunbird → Plugins**.
2. Click **+ URL** and paste:
```text
https://raw.githubusercontent.com/d4ruerk/Sunbird-Mission-Complete/main/Mission%20Complete.js
```
   *(Or download `Mission Complete.js` from Releases and install via **+ File**.)*
3. Configure **Ban Prevention**, **Watch & Play**, **Auto-Nitro**, and **Orbs Only** in plugin settings.

## Local Verification

```bash
node --check "Mission Complete.js"
node scripts/verify.mjs
```
