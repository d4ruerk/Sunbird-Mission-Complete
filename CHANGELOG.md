# Changelog

## 1.0.5

- Fixed critical Auto-Nitro duplicate renewal bug: now checks `/users/@me` (`premium_type` / `premium_state`), active subscriptions (`ACTIVE`, `PAST_DUE`, `CANCELED`, `BILLING_RETRY`, `PAUSE_PENDING`, plus embedded entitlements), general entitlements, and explicit `FRACTIONAL_REDEMPTION` (`entitlement_type=11`) entitlements, recognizes `product_line == 11` (`FRACTIONAL_PREMIUM`) and `VIRTUAL_CURRENCY_REDEMPTION`, and no longer ignores activated (`consumed: true`) fractional Nitro entitlements that still have a future `ends_at`.
- Added Auto-Nitro fail-safe protection (never redeems if `/users/@me` reports active Nitro without a verifiable `< 12h` expiry), re-entrancy lock (`nitro_check_epoch`) to prevent concurrent double redemptions, per-user cooldown resolution from `/users/@me`, and extended post-redemption cooldown to 60 hours (or `ends_at - 12h`).
- Hardened game quest execution (`run_game_quest`) with transient `403`/`400` recovery via `/quests/@me`, sibling desktop task progress parsing (`PLAY_ON_DESKTOP` / `PLAY_ON_DESKTOP_V2`), and server-confirmed completion verification before marking quests complete.
- Fixed missing `ensure_ready_sync_loop` scheduling on mid-quest CAPTCHAs, immediate slot refill (`TAG_QUICK_SCAN`) when enrollment hits a CAPTCHA, and prevented transient `401 Unauthorized` responses from skipping valid quests for 6 hours.
- Improved `AND`-joined quest filtering (`select_task`) so quests requiring tasks disallowed by the current platform or Ban Prevention mode are skipped cleanly, added `locally_completed_at` and epoch guards to `/finish`, pruned expired reward claims and TTL maps, and calibrated `char_width_nbsp` for zero-width emoji modifiers, ellipsis, and typographic punctuation.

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
