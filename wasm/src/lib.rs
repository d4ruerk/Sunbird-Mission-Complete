// Placeholder Rust crate for Sunbird WebAssembly (.wasm) plugin builds.
//
// In Sunbird:
// - `Mission Complete.js` (at repository root) is a complete, ready-to-use
//   JavaScript plugin executed natively by Sunbird's QuickJS runtime.
// - `.wasm` plugins in Sunbird are Rust WebAssembly components built against
//   `sunbird-sdk` and packed via `plugin-pack` from `sunbird-tools/sunbird`.
//
// Once you pin a `sunbird-sdk` commit revision in `wasm/Cargo.toml`, replace
// this file with your `#[sunbird_sdk::plugin(...)]` implementation using
// `grants: [discord_read, discord_write]`, and `.github/workflows/build.yml`
// will automatically compile and publish `dist/mission-complete.wasm`.
