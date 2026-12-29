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

- **Native Profile-Bar Status Panel (v1.0.4)**: Compact panel above the profile bar showing every active quest on its own row with game/video icons (`🎮` / `🎬`) and calibrated right-aligned completion percentages, dynamic `Obtainable: +X - Accumulated: +Y (N)` counter, and a smooth monotonic progress bar shown only when a single quest is active (hidden when 2+ quests run simultaneously).
- **Orbs Only Default & Automatic Post-Claim Sync**: Targets Orbs-rewarding quests by default on install (toggleable in Settings) and polls in the background so the accumulated Orbs and ready count update automatically after you claim rewards in Discord.
- **Fast Desktop Platform Selection & Queue Chaining**: Quickly enrolls and starts Desktop tasks (`PLAY_ON_DESKTOP`, `PLAY_ON_DESKTOP_V2`, `WATCH_VIDEO`) when platform choice prompts appear, and immediately picks up the next queued quest after a completion.
- **Smart Priority for Already-Started Quests**: Automatically prioritizes quests that are already in progress (highest progress first) or already enrolled before enrolling and starting new quests.
- **24/7 Ban Prevention & True Concurrency**: No fixed daytime restrictions. When **ON**, newly released quests wait 24 hours after `starts_at`, each new quest starts **1–8 seconds** after the previous one finishes, activity spoofing is skipped, and up to **1 video + 1 game** run concurrently. When **OFF**, quests start immediately (**0s** delay between quests) with up to **1 video + 2 games**.
- **Always-On Human-Like Pacing**: Active in both modes — real-time `<= 1.0x` video progression with occasional pauses, Gaussian heartbeats (~20–25.5s), and randomized enroll, launch, claim, and stagger delays.
- **Accurate Auto-Nitro via Orbs (< 12h Threshold)**: Accurately inspects active Discord subscriptions and fractional/Nitro entitlements (`FRACTIONAL_REDEMPTION`, `PREMIUM_SUBSCRIPTION`, Nitro SKUs) and redeems 3-day Nitro via Orbs only when Nitro is inactive or has less than **12 hours** remaining.
- **Manual Quest Picker (`/finish`)**: Pick and complete or claim a specific quest on demand, with protection against duplicate runs and future (`not_started`) quests.
- **Multi-Account Safe**: Cleanly resets quest state and refreshes Orbs when switching accounts on Desktop Phoenix.

## Requirements

- **Discord Phoenix** with **Sunbird** installed ([sunbird.tools](https://sunbird.tools/)).
- Plugin grants: `discord_write` (quest progress and claiming) and `http` (used for external Settings links and fallback URL opening).

## Installation

1. Download `mission-complete.wasm` from the [Latest Release](https://github.com/d4ruerk/Sunbird-Mission-Complete/releases/latest).
2. Open Discord Phoenix and navigate to **Settings → Sunbird → Plugins**.
3. Click **+ File** (*Install from file*) and select `mission-complete.wasm`.
4. Enable **Mission Complete** and adjust **Ban Prevention** or **Auto-Nitro** from the plugin settings page.

## Disclaimer

Client modifications violate Discord's Terms of Service. Use at your own risk.
