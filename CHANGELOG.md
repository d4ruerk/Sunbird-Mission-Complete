# Changelog

## 1.0.4

- Fixed video quest detection and simulation reliability: added `WATCH_VIDEO_ON_DESKTOP` and fallback `WATCH_VIDEO_ON_MOBILE` support, tighter 5.2–7.8s real-time progress steps, sibling video key parsing, automatic recovery from transient `403`/`400` enrollment/progress responses via `/quests/@me`, and server-confirmed completion before claiming.
- Updated quest chaining delay: when **Ban Prevention** is **ON**, each new quest starts after a randomized **1–8 second** delay after finishing the previous one; when **Ban Prevention** is **OFF**, the next quest starts immediately (**0s** wait, no stagger or pre-enroll delay).
- Prevented missed follow-up scans when a quick scan fires during an active periodic scan, and triggered immediate slot refill if a quest is skipped.
- Freed completed quest slots and scheduled the next quest immediately before running reward claims (and launched queued candidates before `claim_queue` during scans), preventing unclaimed rewards or claim CAPTCHAs/errors from blocking the next game or video quest.
- Added `locally_completed_at` grace guard in quest scanning so stale `/quests/@me` snapshots cannot restart a quest that just completed locally.
- Recalibrated User Panel right-aligned percentage padding (`PANEL_ROW_NBSP_WIDTH = 100.0`) so percentages stay aligned to the right edge without clipping long titles.
- Hid the bottom progress bar and timestamps in the User Panel whenever 2 or more quests are active simultaneously OR when only a completed quest remains to be displayed.
- Updated `Obtainable` subtitle calculation to count only active quests and display `Obtainable: ?` for non-Orb (item) quests.

## 1.0.3

- Fixed concurrency scheduling so free video/game slots run in parallel (1 video + 1 game with Ban Prevention ON, 1 video + 2 games with Ban Prevention OFF) while prioritizing already-started quests per slot.
- Enabled `Orbs Only` by default on fresh installs and triggered immediate rescan when disabling Ban Prevention.
- Unified plugin UI, settings, notifications, and User Panel strings in consistent English (`Obtainable: +X - Accumulated: +Y (N)`, `Ready`).
- Removed Claim/CAPTCHA buttons from the User Panel and added automatic background sync for pending rewards and Orbs totals.
- Calibrated multi-quest User Panel rows with game/video icons (`🎮` / `🎬`), no bullet separator, right-aligned percentage, and smooth monotonic 1-second timer updates.
- Added fast Desktop platform selection and automatic skipping of console-only or unsupported `AND`-joined quests.
- Updated Auto-Nitro to verify real Discord subscriptions/entitlements and redeem 3-day Nitro via Orbs only when inactive or under 12 hours remaining.
