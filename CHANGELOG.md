# Changelog

## 1.0.3

- Fixed concurrency scheduling so free video/game slots run in parallel (1 video + 1 game with Ban Prevention ON, 1 video + 2 games with Ban Prevention OFF) while prioritizing already-started quests per slot.
- Enabled `Orbs Only` by default on fresh installs and triggered immediate rescan when disabling Ban Prevention.
- Unified plugin UI, settings, notifications, and User Panel strings in consistent English (`Obtainable: +X - Accumulated: +Y (N)`, `Ready`).
- Removed Claim/CAPTCHA buttons from the User Panel and added automatic background sync for pending rewards and Orbs totals.
- Calibrated multi-quest User Panel rows with game/video icons (`🎮` / `🎬`), no bullet separator, right-aligned percentage, and smooth monotonic 1-second timer updates.
- Added fast Desktop platform selection and automatic skipping of console-only or unsupported `AND`-joined quests.
- Updated Auto-Nitro to verify real Discord subscriptions/entitlements and redeem 3-day Nitro via Orbs only when inactive or under 12 hours remaining.
