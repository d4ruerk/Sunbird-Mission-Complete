# Mission Complete

Sunbird plugin for **Discord Phoenix** (compiled to WebAssembly `.wasm`) that automates Discord Quests 24/7 with always-on human-like pacing, configurable Ban Prevention, and optional Auto-Nitro via Orbs.

## Compatibility

Discord Phoenix with Sunbird supports all three major desktop platforms, and `mission-complete.wasm` runs natively inside Sunbird's cross-platform WebAssembly runtime:

| Platform | Architectures | Status |
| --- | --- | --- |
| **Linux** | x86_64, arm64 | Supported |
| **Windows 11** | x86_64, arm64 | Supported |
| **macOS** | Apple Silicon, Intel | Supported |

## Features

- **24/7 Ban Prevention**: No fixed daytime restrictions. When **ON**, newly released quests wait 24 hours after `starts_at` (older quests start immediately) with a limit of **1 video + 1 game** at a time. When **OFF**, quests run immediately with up to **1 video + 2 games**.
- **Always-On Human-Like Pacing**: Active in both modes — real-time `<= 1.0x` video progression with occasional pauses, Gaussian heartbeats (~20–25.5s), and randomized enroll, launch, claim, and stagger delays.
- **Auto-Nitro via Orbs (Optional)**: Automatically checks your Orbs balance and redeems eligible Nitro rewards when enabled, sending a notification if Discord requires manual CAPTCHA verification.
- **Manual Quest Picker (`/finish`)**: Pick and complete a specific quest on demand, with protection against future (`not_started`) quests.
- **Direct Browser Links**: Donations and GitHub buttons open directly in your system browser.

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
