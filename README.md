<div align="center">

# Mission Complete

**Automated Discord Quests plugin for Discord Phoenix ([Sunbird](https://sunbird.tools/))**

[![Version](https://img.shields.io/badge/version-1.0.5-5865F2?style=flat-square)](https://github.com/d4ruerk/Sunbird-Mission-Complete/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-2b2d31?style=flat-square)](#compatibility)
[![Runtime](https://img.shields.io/badge/runtime-WebAssembly%20(.wasm)-654FF0?style=flat-square)](#installation)
[![License](https://img.shields.io/badge/license-GPL--3.0-green?style=flat-square)](LICENSE)

*24/7 Discord Quest automation with human-like pacing, Ban Prevention, native profile-bar status panel, and free Orbs-only Auto-Nitro.*

</div>

---

## Features

- **Native Status Panel** — Displays active quests (`🎮` / `🎬`), completion percentages, and dynamic `Obtainable` / `Accumulated` Orbs counters above the profile bar using Sunbird's native `UserPanel` API (no custom CSS injection).
- **Ban Prevention Mode** — **ON** (default): waits 24h on newly released quests, staggers quest chaining (`1–8s`), avoids activity spoofing, and runs up to `1 video + 1 game`. **OFF**: instant chaining (`0s`) with up to `1 video + 2 games`.
- **Smart Queue & Orbs Focus** — Targets Orbs quests by default (`Orbs Only`), prioritizes already-started quests, skips console-only / unsupported `AND` quests, and syncs claimed rewards in the background.
- **Free Orbs-Only Auto-Nitro** — Optionally redeems **3-day Nitro exclusively via Discord Orbs** (`/virtual-currency/skus/.../redeem`) when Nitro is inactive or has **< 12h** left, with `/users/@me` + fractional entitlement verification and a 60h post-redeem cooldown.
- **Manual Picker (`/finish`)** — Start, resume, or claim any eligible quest on demand; safe across multi-account switches.

## Compatibility

Compiled to WebAssembly (`.wasm`) for **Discord Phoenix + Sunbird**:

| OS | Architectures | Support |
| --- | --- | --- |
| **Linux** | `x86_64`, `arm64` | Supported |
| **Windows 11** | `x86_64`, `arm64` | Supported |
| **macOS** | Apple Silicon, Intel | Supported |

Required Sunbird grants: `discord_write` (quest progress & claiming) and `http` (external settings links).

## Installation

1. Download `mission-complete.wasm` from the [Latest Release](https://github.com/d4ruerk/Sunbird-Mission-Complete/releases/latest).
2. In **Discord Phoenix**, go to **Settings → Sunbird → Plugins**.
3. Click **+ File** (*Install from file*) and select `mission-complete.wasm`.
4. Enable **Mission Complete** and configure **Ban Prevention**, **Orbs Only**, or **Auto-Nitro** in plugin settings.

## Disclaimers

> [!CAUTION]
> **Discord Terms of Service & Account Risk**
> Client modifications and automated quest/API activity violate Discord's Terms of Service. Although **Ban Prevention** and human-like pacing are built in to reduce detection signals, no automation is 100% risk-free — **use at your own risk**.

> [!IMPORTANT]
> **Auto-Nitro (Free Orbs Only — Never Paid Billing)**
> Auto-Nitro **only** redeems the free 3-day Nitro reward using your **Discord Orbs** balance (`/virtual-currency/skus/1333912750274904064/redeem`). It **never** accesses paid checkout endpoints, payment methods, or real-money Nitro subscriptions. Once Orbs are spent on a redemption, Discord does not refund them — keep Auto-Nitro disabled if you prefer to redeem manually.

---

<div align="center">
  <a href="CHANGELOG.md">Changelog</a> · <a href="https://ko-fi.com/d4ruerk">Support on Ko-fi</a>
</div>
