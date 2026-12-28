# Mission Complete

Sunbird plugin for **Discord Phoenix** (compiled to WebAssembly `.wasm`) that automates Discord Quests 24/7 with always-on human-like pacing, configurable Ban Prevention, a native User Panel status widget above the profile bar, and optional Auto-Nitro via Orbs.

## Compatibility

Discord Phoenix with Sunbird supports all three major desktop platforms, and `mission-complete.wasm` runs natively inside Sunbird's cross-platform WebAssembly runtime:

| Platform | Architectures | Status |
| --- | --- | --- |
| **Linux** | x86_64, arm64 | Supported |
| **Windows 11** | x86_64, arm64 | Supported |
| **macOS** | Apple Silicon, Intel | Supported |

Compatible with other Sunbird plugins and themes (including `desktop-themes`, `call-timer`, `clear-urls`, `disable-call-idle`, `fakenitro`, `member-count`, `no-f1`, `no-telemetry`, and `server-details`) by using only Sunbird's native `UserPanel` API without custom CSS injection, view patches, or overlapping hooks.

## Features

- **Native Profile-Bar Status Panel (No Notification Spam)**: Replaces intrusive notifications with a compact panel above the profile bar showing the active quest title, completion percentage, smooth monotonic progress bar, current/total video or session duration, quest Orbs vs. pending Orbs from completed-but-unclaimed quests (`+200 (800)`), ready-to-claim count (automatically excluding claimed quests), and a one-click button pointing to the latest completed unclaimed quest in your browser.
- **Smart Priority for Already-Started Quests**: Automatically prioritizes quests that are already in progress (highest progress first) or already enrolled before enrolling and starting new quests.
- **24/7 Ban Prevention & True Concurrency**: No fixed daytime restrictions. When **ON**, newly released quests wait 24 hours after `starts_at` (older and already-enrolled quests start immediately), platform-mismatched mobile/activity tasks are skipped, and up to **1 video + 1 game** run concurrently. When **OFF**, quests run immediately with up to **1 video + 2 games**.
- **Always-On Human-Like Pacing**: Active in both modes — real-time `<= 1.0x` video progression with occasional pauses, Gaussian heartbeats (~20–25.5s), and randomized enroll, launch, claim, and stagger delays.
- **Auto-Nitro via Orbs (Optional)**: Automatically checks your Orbs balance and redeems eligible 3-day Nitro rewards when enabled, surfacing manual CAPTCHA prompts in the profile-bar panel instead of system notifications.
- **Manual Quest Picker (`/finish`)**: Pick and complete or claim a specific quest on demand, with protection against duplicate runs and future (`not_started`) quests.
- **Multi-Account Safe**: Cleanly resets quest state and refreshes Orbs when switching accounts on Desktop Phoenix.

## Requirements

- **Discord Phoenix** with **Sunbird** installed ([sunbird.tools](https://sunbird.tools/)).
- Plugin grants: `discord_write` (quest progress and claiming) and `http` (used solely to open external links in your browser).

## Installation

### 1. Install Discord Phoenix & Sunbird

- **Linux (`x86_64` / `arm64`)**: Make sure `brotli` or `node` is installed, then run:
```bash
curl -fsSL https://assets.sunbird.tools/plugins/install-discord.sh | sh
```
- **Windows 11 (`x86_64` / `arm64`)**: Download Discord Phoenix and the Sunbird launcher for your CPU from [sunbird.tools](https://sunbird.tools/) and run it. Sunbird installs to `%LOCALAPPDATA%\Sunbird` and creates Start Menu and Desktop shortcuts.
- **macOS (Apple Silicon & Intel)**: Quit Discord Phoenix and Sunbird, make sure `brotli` or `node` is installed, then run in Terminal and keep **"Install Sunbird for it"** selected (installs to `~/Applications/Discord Phoenix`):
```bash
curl -fsSL https://assets.sunbird.tools/plugins/install-discord.sh | sh
```

### 2. Install Mission Complete (Linux, Windows 11 & macOS)

1. Download `mission-complete.wasm` from the [Latest Release](https://github.com/d4ruerk/Sunbird-Mission-Complete/releases/latest).
2. Open Discord Phoenix and navigate to **Settings → Sunbird → Plugins**.
3. Click **+ File** (*Install from file*) and select `mission-complete.wasm`.
4. Enable **Mission Complete** and adjust **Ban Prevention** or **Auto-Nitro** from the plugin settings page.

## Disclaimer

Client modifications violate Discord's Terms of Service. Use at your own risk.
