# FrameDoctor Milestone 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A small Windows tray app with Health Check, Session Mode and Stutter Detective, built, tested and measured.

**Architecture:** A Cargo workspace with three crates. `framedoctor-core` holds every rule, model and parser with no Windows dependencies, behind two traits (`SystemProbe` for reads, `SystemActions` for writes), so all logic is unit-tested with fakes. `framedoctor-winsys` implements the traits and the event sources (foreground hook, process waits, sampler, PresentMon runner) on Win32. `src-tauri` wires them into a Tauri 2 tray app with a Svelte 5 frontend.

**Tech Stack:** Rust 1.100 (MSVC), Tauri 2.12 (`tauri = "2"`), `windows` 0.62, `wmi` (only if it shares our `windows` version, else raw COM), `serde`/`serde_json`, Svelte 5, Vite 8, TypeScript, Vitest, svelte-check. PresentMon 2.6.0 as a sidecar.

**Spec:** `docs/superpowers/specs/2026-11-27-framedoctor-design.md`

## Global Constraints

- Release profile: `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`.
- Installer ≤ 10 MB not counting PresentMon; idle CPU < 0.1 % of one core; idle RAM < 30 MB private with no WebView2 processes left; recording overhead < 1 % total CPU.
- No injection, no overlays, no kernel drivers, no undocumented APIs for changes. Out-of-context `SetWinEventHook` only.
- The app never runs elevated. Elevation only through `FrameDoctor.exe --elevated <op>` (one operation, then exit) or PresentMon started with verb `runas`.
- Every write goes through `SystemActions::write` and is recorded in the change log (and the journal for sessions) before it happens.
- No UI kit, no chart library. Only Tauri plugin: `tauri-plugin-single-instance`.
- PresentMon 2.6.0: `https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe`, 980 320 bytes, `sha256:b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af`. Never committed.
- Data dir: `%LOCALAPPDATA%\FrameDoctor\` with `settings.json`, `changes.json`, `journal.json`, `sessions\`.
- Paths compare case-insensitively after normalising separators and stripping a `\\?\` prefix.
- Proprietary: `Cargo.toml` `license-file = "LICENSE"`, `publish = false`; `package.json` `"license": "UNLICENSED"`, `"private": true`; copyright header in `src-tauri/src/main.rs`, `crates/core/src/lib.rs`, `src/main.ts` only.

## Review Focus

1. **Odd exe paths:** mixed case, `/` vs `\`, `\\?\` prefixes, apostrophes and non-ASCII (`Assassin's Creed`, a user folder with `š`). Detection and GPU-preference lookups must still match. Pinned in Task 9.
2. **Several monitors:** one at max, one below, a mirrored or inactive one, 59.94/119.88 Hz rounding. One result per active display, no false warning from rounding. Pinned in Task 5.
3. **A corrupt or truncated `journal.json` / `changes.json`** (power cut mid-write, older version). The app must start, keep the bad file as `*.corrupt`, and tell the user instead of crashing or losing undo data silently. Pinned in Tasks 3 and 12.
4. **A game exits while its profile is still being applied, or an app ignores `WM_CLOSE`.** The session must still restore everything already applied; the stubborn app is left running and logged. Pinned in Task 12.
5. **An empty, partial or very long recording** (PresentMon access error, game closed in 2 s, a 3-hour session). The parser and analysis must return a clear "no frames" state or finish in reasonable time; the chart must not freeze. Pinned in Tasks 16, 18 and 20.

---

## File structure

```
Cargo.toml                         workspace + release profile
package.json, vite.config.ts, tsconfig.json, svelte.config.js, index.html
CLAUDE.md, .gitattributes, .github/workflows/ci.yml
scripts/fetch-presentmon.mjs       download + verify sidecar
crates/core/src/
  lib.rs            re-exports
  model.rs          probe data types (DisplayMode, MemoryModule, GpuAdapter, PcieLink, MediaType, PowerScheme, Ymd, Hive)
  setting.rs        Setting enum (the unit of every change)
  traits.rs         SystemProbe, SystemActions, errors
  store.rs          write_atomic, load_json_or_quarantine
  changelog.rs      ChangeLog: apply, undo, conflict
  checks/mod.rs     CheckResult, Status, Action, run_all
  checks/display.rs checks/power.rs checks/registry.rs (game mode, HAGS, VRR, DND)
  checks/ram.rs     incl. part-number decoder
  checks/gpu.rs     hybrid preference, PCIe, ReBAR, driver age
  checks/storage.rs games on HDD
  library/vdf.rs library/steam.rs library/epic.rs library/xbox.rs library/mod.rs (Library, Game, detection)
  apps.rs           close methods, reopen args, launchers
  session.rs        Settings, Profile, plan_session
  journal.rs        Journal, recover
  presentmon.rs     args, CSV parser, failure classification
  analysis.rs       Summary, spikes, causes, offenders
  record.rs         SessionRecord save/load/prune
crates/winsys/src/
  lib.rs, probe.rs (WinProbe), actions.rs (WinActions), display.rs, registry.rs, power.rs,
  wmi.rs, gpu.rs (DXGI/D3D12/SetupAPI), storage.rs, libraries.rs, process.rs,
  foreground.rs, sampler.rs, presentmon.rs (Runner), elevate.rs, qpc.rs, paths.rs
crates/winsys/examples/ probe.rs measure.rs fake_game.rs
src-tauri/src/
  main.rs (handles --elevated before Tauri), lib.rs (builder), state.rs, tray.rs,
  commands.rs, session_manager.rs, recorder.rs
src/
  main.ts, App.svelte, lib/api.ts, lib/types.ts, lib/chart.ts, lib/chart.test.ts, lib/fixtures/,
  pages/Health.svelte, pages/Session.svelte, pages/Stutter.svelte, pages/Changes.svelte
```

---

### Task 1: Workspace, app shell, tray, CI, CLAUDE.md

**Files:**
- Create: `Cargo.toml`, `crates/core/{Cargo.toml,src/lib.rs}`, `crates/winsys/{Cargo.toml,src/lib.rs}`, `src-tauri/*` (Tauri 2 app: `tauri.conf.json`, `capabilities/default.json`, `src/main.rs`, `src/lib.rs`, `src/tray.rs`, icons), `package.json`, `vite.config.ts`, `tsconfig.json`, `svelte.config.js`, `index.html`, `src/main.ts`, `src/App.svelte`, `.gitattributes` (`* text=auto eol=lf`), `.github/workflows/ci.yml`, `CLAUDE.md`

**Interfaces:**
- Produces: npm scripts `dev`, `build` (`vite build`), `typecheck` (`svelte-check`), `test` (`vitest run --passWithNoTests && cargo test -p framedoctor-core`), `lint` (`cargo clippy -p framedoctor-core -- -D warnings`), `test:all` (`vitest run && cargo test --workspace`), `tauri`, `bundle` (`node scripts/fetch-presentmon.mjs && tauri build`; the fetch script is a stub that exits 0 until Task 15).
- Produces: `tray::setup(app: &AppHandle) -> tauri::Result<()>` with menu items `open`, `quit`; `tray::open_main_window(app: &AppHandle)` creates the `main` window if missing, else focuses it.

- [ ] **Step 1:** Scaffold the Tauri 2 + Svelte 5 + TS app by hand (no template UI kit). Product name `FrameDoctor`, identifier `dev.milinkov.framedoctor`, window 960×680, NSIS target only, `bundle.externalBin` left out until Task 15. Workspace members: `crates/core`, `crates/winsys`, `src-tauri`. Release profile from Global Constraints in the workspace `Cargo.toml`.
- [ ] **Step 2:** Window lifecycle: on the `main` window's `CloseRequested`, let it close (the webview is destroyed); in `RunEvent::ExitRequested` call `api.prevent_exit()` unless the exit came from the tray's `quit`. `main.rs` returns early for `--elevated` args (stub that exits 2 for now). Single-instance plugin: a second launch calls `open_main_window`. Launch with `--tray` starts without a window.
- [ ] **Step 3:** Metadata from Global Constraints (`license-file`, `publish = false`, `authors = ["Miloš Milinkov <milos300399@gmail.com>"]` in each crate; package.json fields) and copyright headers.
- [ ] **Step 4:** CI: copy the Node caller from `MiloshMilinkov/.github` README into `.github/workflows/ci.yml` (job id `ci`, `node-ci.yml@main`, default scripts), plus a job `windows` on `windows-latest` running `npm ci`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`. Add the CI badge under the README title.
- [ ] **Step 5:** `CLAUDE.md` (< 80 lines): install (`npm ci`), dev (`npm run tauri dev`), build/bundle, typecheck, test, test:all, lint, the crate layout, the rules from Global Constraints, the data dir, and "PresentMon is fetched, never committed".
- [ ] **Step 6: Verify.** `npm ci && npm run typecheck && npm test && npm run build` pass. `npm run tauri build` produces `src-tauri/target/release/bundle/nsis/FrameDoctor_0.1.0_x64-setup.exe`. Launch it, close the window, the process stays in the tray; tray Open recreates the window; Quit exits.
- [ ] **Step 7: Commit** `chore: scaffold Tauri workspace, tray shell, CI and CLAUDE.md`.

### Task 2: Measure tool and WebView2 lifetime check (risk R2)

**Files:**
- Create: `crates/winsys/examples/measure.rs`, `crates/winsys/src/process.rs` (first functions)

**Interfaces:**
- Produces: `process::children_of(pid: u32) -> Vec<u32>` (Toolhelp32, recursive), `process::cpu_time_100ns(pid) -> Option<u64>`, `process::private_bytes(pid) -> Option<u64>` (`GetProcessMemoryInfo` → `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage`), `process::find_by_name(name: &str) -> Vec<u32>`.
- Produces CLI: `cargo run -p framedoctor-winsys --example measure -- --name FrameDoctor.exe --seconds 300` printing one JSON line `{ "seconds", "cpu_pct_one_core", "private_mb_total", "process_count" }` over the process and all its descendants.

- [ ] **Step 1:** Implement the process helpers and the example. CPU % = Δ(sum of CPU time) / (seconds × 10⁷) × 100.
- [ ] **Step 2: Verify R2.** Build release, start with `--tray`, open and close the window once, wait 60 s, run the example for 300 s. Record the JSON in this plan under "Measurements". If `process_count > 1` (WebView2 still alive), try Tauri's webview close/destroy APIs; if nothing frees it, record the real number and move on.
- [ ] **Step 3: Commit** `feat(winsys): add measure example and process helpers`.

### Task 3: Core models, Setting, atomic store

**Files:**
- Create: `crates/core/src/{model.rs,setting.rs,traits.rs,store.rs}`
- Test: in-file `#[cfg(test)]` modules (convention for all core tasks)

**Interfaces:**
- Produces (`model.rs`, all `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]`):
  - `DisplayMode { width: u32, height: u32, bits_per_pel: u32, frequency: u32, interlaced: bool }`
  - `DisplayInfo { device: String, name: String, active: bool, current: DisplayMode, modes: Vec<DisplayMode> }`
  - `MemoryModule { manufacturer: String, part_number: String, speed: Option<u32>, configured_speed: Option<u32>, smbios_type: u32 }`
  - `GpuAdapter { name: String, vendor_id: u32, luid: u64, dedicated_vram: u64, uma: Option<bool>, upload_heap: Option<bool>, driver_version: Option<String>, driver_date: Option<Ymd> }`
  - `PcieLink { gpu: String, current_width: u32, max_width: u32, current_gen: u32, max_gen: u32 }`
  - `MediaType { Hdd, Ssd, Scm, Unspecified }`, `PowerScheme { guid: String, name: String }`, `Hive { CurrentUser, LocalMachine }`
  - `KnownGame { name: String, exe: PathBuf, install_dir: PathBuf }`
  - `Ymd { y: i32, m: u32, d: u32 }` with `fn days(&self) -> i64` (days since 1970-01-01)
- Produces (`setting.rs`): `#[serde(tag = "kind")] enum Setting { DisplayMode { device: String, mode: DisplayMode }, RegDword { hive: Hive, key: String, value: String, data: Option<u32> }, RegString { hive: Hive, key: String, value: String, data: Option<String> }, PowerScheme { guid: String }, AppRunning { exe: PathBuf, args: Vec<String>, running: bool }, PerfLogUsersMember { member: bool } }` with `fn same_target(&self, other: &Setting) -> bool`.
- Produces (`traits.rs`): `ProbeError(String)`, `ActionError { Failed(String), NeedsElevation, Unsupported(String) }`; `trait SystemActions { fn read(&self, target: &Setting) -> Result<Setting, ActionError>; fn write(&self, s: &Setting) -> Result<(), ActionError>; }`. `SystemProbe` is declared here and grows method by method in Tasks 5–9 (each task adds the methods it needs).
- Produces (`store.rs`): `write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()>` (temp file in same dir, `sync_all`, `fs::rename`); `load_json_or_quarantine<T: DeserializeOwned + Default>(path) -> LoadResult<T>` where `LoadResult { value: T, quarantined: Option<PathBuf> }`.

- [ ] **Step 1: Failing tests**
  - `ymd_days_epoch`: `Ymd{y:1970,m:1,d:1}.days() == 0`, `Ymd{y:2026,m:11,d:27}.days() == 20784`.
  - `setting_roundtrip_json`: every variant serialises and parses back equal.
  - `same_target_ignores_data`: two `RegDword` with same hive/key/value and different `data` → true; different value name → false.
  - `write_atomic_replaces_existing`: write "a", then "b"; file reads "b"; no temp files left in dir.
  - `load_missing_gives_default`, `load_corrupt_quarantines`: truncated JSON → `value == T::default()`, original moved to `<name>.corrupt`, `quarantined == Some(..)`.
- [ ] **Step 2:** Run `cargo test -p framedoctor-core` → fails to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5: Commit** `feat(core): add models, Setting and atomic store`.

### Task 4: Change log with undo and conflict detection

**Files:** Create `crates/core/src/changelog.rs`; test module includes `FakeActions` in `crates/core/src/testutil.rs` (`#[cfg(test)]`, a `RefCell<Vec<Setting>>` state store + a `fail_on: Option<Setting>` switch), reused by Tasks 12 and later.

**Interfaces:**
- Produces: `Change { id: u64, time: i64, source: Source, title: String, before: Setting, after: Setting, status: ChangeStatus }`, `Source { Health { check: String }, Session { game: String }, App }`, `ChangeStatus { Pending, Applied, Undone, Restored, Failed { error: String } }`.
- Produces: `ChangeLog::load(path) -> LoadResult<ChangeLog>`, `apply(&mut self, a: &dyn SystemActions, source: Source, title: &str, after: Setting, now: i64) -> Result<u64, ActionError>` (reads `before`, saves `Pending`, writes, saves `Applied` or `Failed`), `undo(&mut self, a, id: u64, force: bool) -> Result<UndoOutcome, ActionError>` with `UndoOutcome { Undone, Conflict { current: Setting } }`, `mark(&mut self, id, status)`, `entries(&self) -> &[Change]`.

- [ ] **Step 1: Failing tests**
  - `apply_records_before_and_after`: fake holds `RegDword data Some(0)`; apply `Some(1)` → entry `before.data == Some(0)`, `after.data == Some(1)`, status `Applied`, file on disk contains the entry.
  - `apply_failure_is_logged`: fake fails the write → `Err`, entry status `Failed`.
  - `undo_restores_before`: after apply, undo → fake holds `Some(0)`, status `Undone`.
  - `undo_conflict_when_changed_since`: after apply, fake set to `Some(5)` → `UndoOutcome::Conflict { current }` with `Some(5)`, fake unchanged; `undo(.., force: true)` → `Undone`, fake `Some(0)`.
  - `pending_entry_survives_reload`: save after `Pending` (simulate crash by not calling write), reload → status `Pending`.
- [ ] **Step 2–4:** fail, implement, pass.
- [ ] **Step 5: Commit** `feat(core): add change log with undo and conflict detection`.

### Task 5: Simple checks — refresh rate, power plan, Game Mode, HAGS, VRR, Do Not Disturb

**Files:** Create `crates/core/src/checks/{mod.rs,display.rs,power.rs,registry.rs}`

**Interfaces:**
- Produces: `Status { Ok, Warn, Info, Manual, Error }`, `Action { Fix { label: String, after: Setting }, Steps { text: String } }`, `CheckResult { id: String, title: String, status: Status, summary: String, why: String, evidence: Vec<String>, actions: Vec<Action> }`.
- Produces: `SystemProbe` methods `displays() -> Result<Vec<DisplayInfo>, ProbeError>`, `power_schemes() -> Result<(String, Vec<PowerScheme>), ProbeError>` (active GUID, all), `reg_dword(hive, key: &str, value: &str) -> Result<Option<u32>, ProbeError>`, `reg_string(hive, key, value) -> Result<Option<String>, ProbeError>`, `today() -> Ymd`.
- Produces: `checks::display::check(&[DisplayInfo]) -> Vec<CheckResult>`, `checks::power::check(active: &str, &[PowerScheme]) -> CheckResult`, `checks::registry::{game_mode(Option<u32>), hags(Option<u32>), vrr(Option<String>), dnd()} -> CheckResult`, and constants `POWER_SAVER = "a1841308-3541-4fab-bc81-f71556f20b4a"`, `BALANCED = "381b4222-f694-41f0-9685-ff5bb260df2e"`, `HIGH_PERFORMANCE = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"`, `ULTIMATE = "e9a42b02-d5df-448d-aa00-03f14749eb61"`, `GAMEBAR_KEY = r"Software\Microsoft\GameBar"`, `HAGS_KEY = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers"`, `DX_PREFS_KEY = r"Software\Microsoft\DirectX\UserGpuPreferences"`.
- Produces: `checks::run_all(p: &dyn SystemProbe, known: &[KnownGame], user_paths: &[PathBuf]) -> Vec<CheckResult>` (grows as checks are added; a probe error becomes one `Status::Error` result with the error text).

- [ ] **Step 1: Failing tests** (`display.rs`)
  - `refresh_below_max_warns_with_fix`: current 1920×1080@60, modes include @144 → `Warn`, `Fix.after == Setting::DisplayMode { mode.frequency == 144, same width/height/bpp }`.
  - `refresh_rounding_ok`: current @59, max @60 → `Ok`.
  - `refresh_ignores_other_resolutions_and_interlaced`: @165 only at 2560×1440 or interlaced → `Ok`.
  - `one_result_per_active_display`: two active + one inactive → 2 results, ids `refresh_rate:\\.\DISPLAY1`, `refresh_rate:\\.\DISPLAY2`.
- [ ] **Step 2: Failing tests** (`power.rs`, `registry.rs`)
  - `power_saver_warns_fix_balanced`: active `POWER_SAVER` → `Warn`, `Fix.after == PowerScheme { guid: BALANCED }`. Balanced or high performance → `Ok`. Matching is case-insensitive.
  - `game_mode_missing_is_on`: `None` → `Ok`; `Some(0)` → `Warn` with `Fix.after == RegDword { CurrentUser, GAMEBAR_KEY, "AutoGameModeEnabled", Some(1) }`.
  - `hags_is_info_only`: `Some(2)`, `Some(1)`, `None` → `Info`, no `Fix`.
  - `vrr_and_dnd_are_manual`: `Manual` with `Steps`; VRR evidence mentions `VRROptimizeEnable=1` when the string contains it.
- [ ] **Step 3–4:** implement, pass. Wording for `why` and `Steps` is the builder's, following the spec's tone (plain, no hype, says when a benefit varies).
- [ ] **Step 5: Commit** `feat(core): add display, power and registry checks`.

### Task 6: RAM check and part-number decoder

**Files:** Create `crates/core/src/checks/ram.rs`

**Interfaces:**
- Produces: `SystemProbe::memory_modules() -> Result<Vec<MemoryModule>, ProbeError>`; `ram::rated_from_part(part: &str) -> Option<u32>`; `ram::check(&[MemoryModule]) -> Vec<CheckResult>`.

- [ ] **Step 1: Failing tests**
  - `decode_known_parts`: `CMK16GX4M2B3200C16`→3200, `F4-3600C16D-16GVKC`→3600, `F5-6000J3038F16G`→6000, `KF432C16BB/8`→3200, `KF556C40BB-16`→5600, `BL8G32C16U4B`→3200, `TF3D416G3200HC16F01`→3200, `CT16G4DFRA32A`→3200; `M378A1K43EB2-CWE`→`None`; `""`→`None`.
  - `xmp_off_warns`: two DDR4 modules, `speed 2133`, `configured 2133`, part `F4-3600C16D-16GVKC` → `Warn`, evidence names 2133 and 3600, `Steps` mentions XMP.
  - `xmp_on_ok`: configured 3600, part 3600 → `Ok`.
  - `jedec_unknown_part_info`: configured 4800, smbios 34, unknown part → `Info` ("can't confirm").
  - `speed_field_higher_than_configured`: `speed 3200`, `configured 2400`, unknown part → `Warn` (rated = max of both).
  - `single_module_info`: one module → an extra `Info` result id `ram_single_channel`.
  - `missing_speeds_no_panic`: `None` speeds → `Info`.
- [ ] **Step 2–4:** fail, implement (per-vendor regex-free matchers are fine; `regex` crate only if it stays out of the release size budget), pass.
- [ ] **Step 5: Commit** `feat(core): add RAM speed check and part-number decoder`.

### Task 7: GPU checks — hybrid preference, PCIe, Resizable BAR, driver age

**Files:** Create `crates/core/src/checks/gpu.rs`

**Interfaces:**
- Consumes: `Setting`, `DX_PREFS_KEY`, `KnownGame` (Task 3).
- Produces: `SystemProbe::{gpus() -> Result<Vec<GpuAdapter>, _>, pcie_links() -> Result<Vec<PcieLink>, _>, reg_string_values(hive, key) -> Result<Vec<(String, String)>, _>}`; `gpu::is_integrated(&GpuAdapter) -> bool` (`uma == Some(true)`, else `dedicated_vram < 512 MiB`); `gpu::is_hybrid(&[GpuAdapter]) -> bool` (≥ 2 adapters, skip vendor 0x1414, at least one integrated and one not); `gpu::merge_pref(existing: Option<&str>, pref: u32) -> String`; `gpu::gpu_pref_checks(adapters, games: &[(KnownGame, Option<String>)]) -> Vec<CheckResult>`; `gpu::pcie(&[PcieLink]) -> Vec<CheckResult>`; `gpu::rebar(&[GpuAdapter]) -> CheckResult`; `gpu::driver_age(&[GpuAdapter], today: Ymd) -> Vec<CheckResult>`.

- [ ] **Step 1: Failing tests**
  - `merge_pref_keeps_other_fields`: `merge_pref(Some("AppStatus=0;"), 2) == "AppStatus=0;GpuPreference=2;"`; `merge_pref(Some("GpuPreference=1;AppStatus=0;"), 2) == "GpuPreference=2;AppStatus=0;"`; `merge_pref(None, 2) == "GpuPreference=2;"`.
  - `gpu_pref_only_on_hybrid`: one discrete GPU → empty vec.
  - `gpu_pref_statuses`: hybrid; pref `GpuPreference=2;` → `Ok`; `=1;` → `Warn` with `Fix.after == RegString { CurrentUser, DX_PREFS_KEY, value: exe path, data: Some("GpuPreference=2;") }`; `None` → `Info` with the same fix.
  - `pcie_width_below_max_warns`: x8 of x16 → `Warn`; x16 of x16 → `Ok`; max ≤ 4 → skipped; current gen 1 of max 4 at idle → `Ok` (speed not judged).
  - `rebar_states`: `upload_heap Some(true)`→`Ok`, `Some(false)`→`Info`, `None`→`Info` "can't tell"; integrated adapters ignored.
  - `driver_age_thresholds`: 100 days → `Ok`, 200 days → `Info`, 400 days → `Warn`, `None` date → `Info`.
- [ ] **Step 2–4:** fail, implement, pass.
- [ ] **Step 5: Commit** `feat(core): add GPU preference, PCIe, ReBAR and driver age checks`.

### Task 8: Library parsers and the HDD check

**Files:** Create `crates/core/src/library/{mod.rs,vdf.rs,steam.rs,epic.rs,xbox.rs}`, `crates/core/src/checks/storage.rs`, fixtures in `crates/core/tests/fixtures/` (`libraryfolders.vdf`, `appmanifest_*.acf`, `epic.item`, `GamingRoot.bin` built from the documented layout: `RGBX` magic, u32 count, then NUL-terminated UTF-16 paths)

**Interfaces:**
- Produces: `Launcher { Steam, Epic, Gog, Xbox, User }`, `Game { name: String, install_dir: PathBuf, exe: Option<PathBuf>, launcher: Launcher }`, `Library { launcher: Launcher, root: PathBuf, games: Vec<Game> }`.
- Produces: `vdf::parse(text) -> Result<VdfNode, String>`; `steam::library_paths(vdf_text) -> Vec<PathBuf>`; `steam::app_manifest(text) -> Option<(String /*name*/, String /*installdir*/)>`; `epic::parse_item(json) -> Option<Game>`; `xbox::parse_gaming_root(bytes: &[u8]) -> Vec<String>`.
- Produces: `SystemProbe::{libraries() -> Result<Vec<Library>, _>, drive_media(letter: char) -> Result<MediaType, _>}`; `storage::check(libs: &[Library], media: &dyn Fn(char) -> Result<MediaType, ProbeError>) -> Vec<CheckResult>`.

- [ ] **Step 1: Failing tests**
  - `vdf_library_paths`: fixture with two libraries (`C:\\Program Files (x86)\\Steam`, `E:\\SteamLibrary`) → both paths, escaped backslashes unescaped.
  - `vdf_app_manifest`: `("Ghost Recon Breakpoint", "Ghost Recon Breakpoint")`.
  - `epic_item`: `InstallLocation`, `LaunchExecutable` joined into `exe`, `DisplayName` as name; invalid JSON → `None`.
  - `gaming_root`: fixture → `["XboxGames"]`; wrong magic → empty.
  - `hdd_library_warns`: library on `E:` with 2 games, media `Hdd` → `Warn` listing both names; `Ssd` → `Ok`; `Unspecified` → `Info`; media error → `Error`.
- [ ] **Step 2–4:** fail, implement, pass.
- [ ] **Step 5: Commit** `feat(core): add game library parsers and HDD check`.

### Task 9: Game detection and app rules

**Files:** Create `crates/core/src/library/detect.rs`, `crates/core/src/apps.rs`

**Interfaces:**
- Produces: `norm(p: &Path) -> String` (lowercase, `/`→`\`, strip `\\?\`, no trailing `\`); `detect::game_for_exe(exe: &Path, libs: &[Library], user_paths: &[PathBuf]) -> Option<GameRef>` with `GameRef { name: String, install_dir: PathBuf, exe: PathBuf, launcher: Launcher }`; `detect::is_helper_exe(file_name: &str) -> bool`; `detect::same_game(a: &GameRef, b_exe: &Path) -> bool` (b under a's install dir).
- Produces: `detect::known_games(libs: &[Library], seen: &[KnownGame], user_paths: &[PathBuf], pref_values: &[(String, String)]) -> Vec<KnownGame>` (spec check 3: Epic/GOG exes, games seen, user-listed exes, existing `UserGpuPreferences` values whose path is under a library; deduplicated by normalised exe; no Steam folder scanning). `run_all` uses it for check 3.
- Produces: `apps::CloseMethod { Windows, Command { args: Vec<String> }, Unsupported }`; `apps::close_method(exe_name: &str, has_windows: bool) -> CloseMethod`; `apps::reopen_args(exe_name) -> Vec<String>`; `apps::launcher_of(exe_name) -> Option<Launcher>`.

- [ ] **Step 1: Failing tests**
  - `detects_steam_game_install_dir`: exe `E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe` → install dir `e:\steamlibrary\steamapps\common\wildlands` (normalised compare), name from the library's game entry.
  - `detects_with_odd_paths` (Review Focus 1): `\\?\E:/steamlibrary/STEAMAPPS/common/Assassin's Creed Mirage/ACMirage.exe` and a user folder `D:\Igre\Miloš` → both match.
  - `excludes_helpers`: `unins000.exe`, `UnityCrashHandler64.exe`, `vc_redist.x64.exe`, `UE4PrereqSetup_x64.exe`, `dxsetup.exe` → `None`.
  - `outside_libraries_none`: `C:\Windows\notepad.exe` → `None`.
  - `user_exe_entry`: user path is an exe file → that exe matches, install dir = its parent.
  - `same_game_launcher_handoff`: game `...\common\Foo\Launcher.exe`, other exe `...\common\Foo\bin\Foo.exe` → true.
  - `onedrive_close_method`: `OneDrive.exe` without windows → `Command { ["/shutdown"] }`, reopen args `["/background"]`; unknown exe without windows → `Unsupported`; any exe with windows → `Windows`.
  - `known_games_sources`: Epic game with exe + `pref_values` entry `E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe` under a Steam library + a pref entry for `C:\Windows\notepad.exe` → two known games (notepad excluded); duplicates in `seen` collapse to one.
  - `launchers_known`: `steam.exe`→Steam, `EpicGamesLauncher.exe`→Epic, `GalaxyClient.exe`→Gog; `EADesktop.exe`, `UbisoftConnect.exe`, `Battle.net.exe` recognised as launchers (`Launcher::User` is fine for those).
- [ ] **Step 2–4:** fail, implement, pass.
- [ ] **Step 5: Commit** `feat(core): add game detection and background app rules`.

### Task 10: WinProbe part 1 — displays, registry, power, and WinActions

**Files:** Create `crates/winsys/src/{probe.rs,actions.rs,display.rs,registry.rs,power.rs,paths.rs}`, `crates/winsys/examples/probe.rs`

**Interfaces:**
- Consumes: `SystemProbe`, `SystemActions`, `Setting` (Tasks 3, 5).
- Produces: `WinProbe::new() -> WinProbe` implementing the Task 5 methods; `WinActions::new() -> WinActions` implementing `read`/`write` for `DisplayMode` (`ChangeDisplaySettingsExW` with `CDS_TEST` then `CDS_UPDATEREGISTRY`), `RegDword`/`RegString` (`None` deletes the value), `PowerScheme` (`PowerSetActiveScheme`); `AppRunning` and `PerfLogUsersMember` return `Unsupported` until Tasks 13 and 17. `paths::data_dir() -> PathBuf` (creates `%LOCALAPPDATA%\FrameDoctor`).
- Produces CLI: `cargo run -p framedoctor-winsys --example probe` prints each probe result as pretty JSON, then `run_all` results.

- [ ] **Step 1:** Implement. `#[ignore]` integration tests: `displays_has_active`, `power_active_is_listed`, `reg_roundtrip_in_scratch_key` (writes and deletes `HKCU\Software\FrameDoctorTest`).
- [ ] **Step 2: Verify:** `cargo test -p framedoctor-winsys -- --ignored` passes; `probe` output matches this PC (displays and modes, active plan). Note anything odd under "Measurements".
- [ ] **Step 3: Commit** `feat(winsys): add display, registry and power probes and actions`.

### Task 11: WinProbe part 2 — WMI, GPUs, PCIe, storage, libraries (risks R3–R5)

**Files:** Create `crates/winsys/src/{wmi.rs,gpu.rs,storage.rs,libraries.rs}`

**Interfaces:**
- Produces: the remaining `SystemProbe` methods: `memory_modules` (WMI `Win32_PhysicalMemory`), `gpus` (DXGI `EnumAdapters1` + D3D12 device per hardware adapter for `ARCHITECTURE1.UMA` and `OPTIONS16.GPUUploadHeapSupported`, joined to WMI `Win32_VideoController` by name for driver version/date), `pcie_links` (SetupAPI, display class, `DEVPKEY_PciDevice_{Current,Max}Link{Width,Speed}`), `drive_media` (`root\Microsoft\Windows\Storage`: `MSFT_Partition` → `MSFT_PhysicalDisk`), `libraries` (Steam registry + VDF + manifests, Epic manifests in `%ProgramData%`, GOG registry, `.GamingRoot` on fixed drives, user paths from settings passed in via `WinProbe::with_user_paths`).
- Produces: `wmi::query<T: DeserializeOwned>(namespace: &str, wql: &str) -> Result<Vec<T>, ProbeError>` (one COM init per thread).

- [ ] **Step 1:** Decide `wmi` crate vs raw COM: add `wmi`, run `cargo tree -d -p framedoctor-winsys`; if it pulls a second `windows` version, replace with a ~100-line raw COM `query`.
- [ ] **Step 2:** Implement; `#[ignore]` tests `memory_has_modules`, `gpus_has_hardware_adapter`, `libraries_finds_steam_or_none`.
- [ ] **Step 3: Verify R3–R5 on this PC with `probe`:** record RAM `Speed`/`ConfiguredClockSpeed`/part number, PCIe values (and whether they change under load: run a GPU load such as `fake_game` once Task 14 exists, or note "re-check in Task 19"), `upload_heap`, libraries found (expect D:\ and E:\ Steam libraries and `E:\Games`). If any rule from Tasks 6–7 is wrong for real data, fix the rule and its test in this task.
- [ ] **Step 4: Commit** `feat(winsys): add WMI, GPU, PCIe, storage and library probes`.

### Task 12: Session core — settings, profiles, plan, journal, recovery

**Files:** Create `crates/core/src/session.rs`, `crates/core/src/journal.rs`

**Interfaces:**
- Consumes: `ChangeLog` (Task 4), `GameRef` (Task 9), `apps::*` (Task 9), power GUID constants (Task 5).
- Produces: `Profile { raise_power_plan: bool, close_apps: Vec<AppRef>, record: bool }` (default: `true`, empty, `false`), `AppRef { exe_name: String, exe: Option<PathBuf> }`, `GameOverride { enabled: bool, profile: Option<Profile> }`, `Settings { session_mode: bool, default_profile: Profile, overrides: BTreeMap<String /*norm install dir*/, GameOverride>, user_paths: Vec<PathBuf>, known_games: Vec<KnownGame>, autostart: bool }` (`Default`: session_mode false).
- Produces: `RunningApp { pid: u32, exe: PathBuf, exe_name: String, has_windows: bool }`; `session::profile_for(&Settings, &GameRef) -> Option<Profile>` (None when Session Mode is off or the game is switched off); `session::plan(profile: &Profile, game: &GameRef, active_scheme: &str, schemes: &[PowerScheme], running: &[RunningApp]) -> PlanOutcome { settings: Vec<Setting>, notes: Vec<String> }`.
- Produces: `JournalGame { pid: u32, start_time: u64, name: String, exe: PathBuf, install_dir: PathBuf }`; `Journal::begin(path, game) -> io::Result<Journal>`; `Journal::apply(&mut self, a: &dyn SystemActions, log: &mut ChangeLog, after: Setting, now: i64) -> Result<(), ActionError>` (writes the journal entry `Pending` with `before` and the change id, writes, marks `Applied`; log entry with `Source::Session`); `Journal::restore(self, a, log: &mut ChangeLog) -> RestoreReport { restored: Vec<String>, failed: Vec<(String, String)> }` (reverse order, marks log entries `Restored`, deletes the journal file only if `failed` is empty); `journal::recover(path, a, log, is_running: &dyn Fn(u32, u64) -> bool) -> Recovery { None, Resume(Journal), Restored(RestoreReport), Corrupt(PathBuf) }`.

- [ ] **Step 1: Failing tests** (`session.rs`)
  - `profile_off_by_default`: default settings → `None`; `session_mode = true` → default profile; override `enabled: false` → `None`.
  - `plan_raises_to_high_performance`: active balanced, schemes include high and ultimate → one `PowerScheme { ULTIMATE }`; ultimate absent → `HIGH_PERFORMANCE`; neither → no setting and a note; already active → no setting.
  - `plan_ultimate_by_name`: a scheme with a different GUID named "Ultimate Performance" is picked.
  - `plan_closes_running_picked_apps_only`: profile lists `OneDrive.exe` and `Dropbox.exe`, only OneDrive running → one `AppRunning { running: false, args: ["/background"] }`.
  - `plan_never_closes_games_launcher`: game launcher Steam, profile lists `steam.exe` → skipped with a note.
  - `plan_skips_unsupported_apps`: running app with no windows and no handler → skipped with a note.
- [ ] **Step 2: Failing tests** (`journal.rs`)
  - `apply_then_restore_reverse_order`: apply power then app close → restore writes app first, then power; fake ends in original state; journal file gone; log statuses `Restored`.
  - `crash_between_pending_and_applied`: journal saved with a `Pending` entry whose write never happened → `recover` with `is_running = false` → `Restored`, no write for that entry (state already equals `before`).
  - `recover_resumes_when_game_still_running`: `is_running(pid, start) == true` → `Resume`.
  - `recover_after_reboot_reopens_app_once`: `AppRunning before { running: true }` and fake reports app already running → no launch.
  - `corrupt_journal_quarantined` (Review Focus 3): garbage file → `Corrupt(path)` and the app can continue.
  - `restore_after_partial_apply` (Review Focus 4): second apply fails → restore still restores the first; report lists the failure.
  - `restore_failure_keeps_journal`: one restore write fails → journal file kept for the next launch.
- [ ] **Step 3–4:** implement, pass.
- [ ] **Step 5: Commit** `feat(core): add session profiles, planning and crash-safe journal`.

### Task 13: Processes, foreground watcher, app close and launch

**Files:** Extend `crates/winsys/src/process.rs`; create `crates/winsys/src/foreground.rs`; extend `actions.rs`

**Interfaces:**
- Produces: `process::exe_path(pid) -> Option<PathBuf>` (`QueryFullProcessImageNameW`), `process::start_time(pid) -> Option<u64>` (`GetProcessTimes` creation time), `process::is_running(pid, start_time) -> bool`, `process::running_apps() -> Vec<RunningApp>` (has_windows = any visible top-level window via `EnumWindows`), `process::wait_exit(pid) -> io::Result<()>` (blocking `WaitForSingleObject`), `process::launch(exe: &Path, args: &[String]) -> io::Result<()>` (`CreateProcessW`, normal user).
- Produces: `ForegroundWatcher::start(on_change: Box<dyn Fn(u32) + Send>) -> ForegroundWatcher` (own thread, `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, cb, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)`, `GetMessageW` loop), `ForegroundWatcher::stop(self)` (posts `WM_QUIT` to the thread).
- Produces: `WinActions` support for `AppRunning`: `running: false` → `apps::close_method`; `Windows` posts `WM_CLOSE` to each top-level window and polls `is_running` every 250 ms for up to 10 s; `Command` runs `exe args`; still running → `ActionError::Failed("still running")`, never killed. `running: true` → `launch` only if no process with that exe path runs. `read` returns `running` = any process with that exe path.

- [ ] **Step 1:** Implement; `#[ignore]` tests: `foreground_reports_notepad` (launch notepad, expect its pid within 2 s, close it via `AppRunning { running: false }`, assert not running, then `running: true` relaunches it, then close again).
- [ ] **Step 2:** Verify the hook adds no CPU: with the watcher running and no focus changes, `measure` over 60 s shows `cpu_pct_one_core < 0.1`.
- [ ] **Step 3: Commit** `feat(winsys): add foreground watcher and polite app close/launch`.

### Task 14: fake_game test target

**Files:** Create `crates/winsys/examples/fake_game.rs`

**Interfaces:**
- Produces CLI: `fake_game [--hitch-every <s>=5] [--hitch-ms <ms>=80] [--seconds <n>=0 (forever)] [--disk-hog]`. Normal mode: Win32 window + D3D11 device + flip-model swap chain (`DXGI_SWAP_EFFECT_FLIP_DISCARD`), clears to a changing colour, `Present(0, 0)`, paced to ~16.7 ms with a waitable timer; every `hitch-every` s sleeps `hitch-ms` before presenting. `--disk-hog`: no window; every 10 s writes and `sync_all`s 256 MB to a temp file for ~1 s, then deletes it.

- [ ] **Step 1:** Implement.
- [ ] **Step 2: Verify:** runs, window animates, exits cleanly on close and after `--seconds`.
- [ ] **Step 3: Commit** `test(winsys): add fake_game example as a repeatable test target`.

### Task 15: PresentMon sidecar and real CSV fixture (risk R1)

**Files:** Replace stub `scripts/fetch-presentmon.mjs`; modify `src-tauri/tauri.conf.json` (`bundle.externalBin: ["binaries/presentmon"]`); create `crates/core/src/presentmon.rs`, `crates/winsys/src/{presentmon.rs,qpc.rs}`, fixture `crates/core/tests/fixtures/presentmon_fake_game.csv`

**Interfaces:**
- Produces: `fetch-presentmon.mjs` downloads the URL in Global Constraints to `src-tauri/binaries/presentmon-x86_64-pc-windows-msvc.exe` if missing, verifies size and SHA-256, deletes and fails on mismatch. No dependencies beyond Node built-ins.
- Produces (core): `presentmon::args(pid: u32, out: &Path) -> Vec<String>` = `--process_id <pid> --output_file <out> --terminate_on_proc_exit --session_name FrameDoctor --stop_existing_session --no_console_stats --qpc_time`; `presentmon::stop_args() -> Vec<String>` = `--terminate_existing_session --session_name FrameDoctor`; `Frame { t_ms: f64, frame_ms: f32 }`; `presentmon::parse_csv(text: &str, qpc_freq: u64, start_qpc: u64) -> Result<Vec<Frame>, String>` (columns found by header name: `CPUStartQPC`, `MsBetweenPresents`; rows with `NA` skipped; frames before `start_qpc` dropped); `presentmon::classify_failure(exit_code: i32, output: &str) -> PmFailure { AccessDenied, Other(String) }`.
- Produces (winsys): `qpc::now() -> u64`, `qpc::freq() -> u64`; `presentmon::Runner::start(exe: &Path, pid: u32, out: &Path, elevated: bool) -> io::Result<Runner>` (hidden, `CREATE_NO_WINDOW`, stdout/stderr captured when not elevated; elevated uses `ShellExecuteExW` verb `runas` with `SEE_MASK_NOCLOSEPROCESS`), `Runner::stop(&mut self)` (runs the stop args, waits up to 5 s), `Runner::wait(self) -> RunnerExit { code: i32, output: String }`; `presentmon::sidecar_path() -> PathBuf` (next to the current exe, else `src-tauri/binaries/…` in dev).

- [ ] **Step 1:** Ask the user before the first download (filename, source, size from Global Constraints). Implement the fetch script; run it; verify the hash check by corrupting one byte in a copy.
- [ ] **Step 2: Capture the real fixture (R1).** Start `fake_game --seconds 20`, run PresentMon elevated with `args()`, save the CSV as the fixture (trimmed to ~300 rows). Record the header line and the exact access-denied output from a non-elevated run under "Measurements".
- [ ] **Step 3: R1 check.** Ask the user whether to add their account to Performance Log Users now (one UAC prompt, sign-out needed) to test non-elevated recording; if they decline or it fails, record "R1: admin path only" and keep going.
- [ ] **Step 4: Failing tests** (core): `args_exact` (the exact vector above), `parse_fixture` (frame count = fixture rows minus `NA` rows, every `frame_ms > 0`, `t_ms` increasing, median within 15–19 ms, at least 3 frames ≥ 80 ms), `parse_missing_column_errors`, `parse_empty_is_empty_vec` (header only → `Ok(vec![])`), `classify_access_denied` (the recorded output → `AccessDenied`).
- [ ] **Step 5–6:** implement, pass.
- [ ] **Step 7: Commit** `feat: add PresentMon sidecar fetch, runner and CSV parser`.

### Task 16: Spike and cause analysis

**Files:** Create `crates/core/src/analysis.rs`

**Interfaces:**
- Consumes: `Frame` (Task 15).
- Produces: `ProcSample { pid: u32, name: String, cpu_pct: f32 /* of one core */, io_bps: f64, gpu_pct: f32 }`, `Sample { t_ms: f64, procs: Vec<ProcSample>, hard_faults_ps: f32, avail_mb: f32 }`; `CauseKind { WindowsUpdate, Antivirus, Sync, Indexer, OtherProcess, MemoryPressure, GameItself, NoneFound }`; `Cause { kind: CauseKind, process: Option<String>, evidence: String, score: f32 }`; `Spike { t_ms: f64, frame_ms: f32, baseline_ms: f32, causes: Vec<Cause> }`; `Summary { frames: usize, duration_s: f32, avg_fps: f32, low1_fps: f32, low01_fps: f32, p99_ms: f32 }`; `Offender { name: String, spikes: u32 }`; `Analysis { summary: Summary, spikes: Vec<Spike>, offenders: Vec<Offender> }`; `analysis::category(exe_name: &str) -> CauseKind`; `analysis::analyze(frames: &[Frame], samples: &[Sample], game_pid: u32) -> Analysis`.
- Values from the spec: spike when `frame_ms ≥ 2 × median(prev 1 s)` and `≥ median + 4 ms`; merge within 250 ms (keep the largest frame); cause window `[t − 1000, t + 500]` ms; CPU ≥ max(3 × process median, 15); IO ≥ max(3 × median, 5 MB/s); GPU ≥ 10; hard faults ≥ 1000/s; ≤ 2 causes ranked by score (ratio over threshold); offenders with ≥ 3 spikes. Low FPS = 1000 / average of the slowest 1 % (0.1 %) frame times.

- [ ] **Step 1: Failing tests** (synthetic data, 60 s at 16.7 ms)
  - `summary_steady`: avg FPS 59.9–60.0, `p99_ms` ≈ 16.7, no spikes.
  - `detects_hitch_and_merges`: frames of 80 ms at t = 10 s, and 50 ms + 60 ms 100 ms apart at 20 s → 2 spikes, second keeps 60 ms.
  - `small_jitter_not_spike`: steady 16.7 ms with one 30 ms frame → no spike (below 2×).
  - `plus_4ms_rule_at_very_high_fps`: steady 2 ms with one 5 ms frame → no spike (below median + 4); a 6.5 ms frame → spike.
  - `names_antivirus`: `MsMpEng.exe` 45 % CPU in the window, ~1 % elsewhere → cause `Antivirus`, evidence contains `MsMpEng.exe` and `45`.
  - `game_itself_when_only_game_active`: only the game pid jumps → `GameItself`.
  - `memory_pressure`: hard faults 2500/s in window → `MemoryPressure`.
  - `none_found`: quiet samples → `NoneFound`.
  - `offenders_counted`: OneDrive implicated in 3 spikes → `Offender { "OneDrive.exe", 3 }`.
  - `empty_input` (Review Focus 5): no frames → summary zeros, no spikes, no panic.
  - `long_session_fast` (Review Focus 5): 3 h at 144 FPS (≈ 1.55 M frames) analyses in < 2 s in release (`#[ignore]`d in debug).
- [ ] **Step 2–4:** fail, implement (rolling median over a time window with a two-heap or sorted-window approach; must meet `long_session_fast`), pass.
- [ ] **Step 5: Commit** `feat(core): add frame-time spike and cause analysis`.

### Task 17: Sampler, elevation helper, Performance Log Users setting

**Files:** Create `crates/winsys/src/{sampler.rs,elevate.rs}`; extend `actions.rs`; modify `src-tauri/src/main.rs`

**Interfaces:**
- Produces: `Sampler::new(game_pid: u32) -> Result<Sampler, ProbeError>`, `Sampler::sample(&mut self, t_ms: f64) -> Sample` (Toolhelp32 + `GetProcessTimes` + `GetProcessIoCounters` deltas since the last call; PDH `\GPU Engine(*)\Utilization Percentage` summed per pid from instance names `pid_<n>_luid_…_engtype_<t>`; `\Memory\Pages Input/sec`; `\Memory\Available MBytes`), `Sampler::game_luid(&self) -> Option<u64>` (adapter with the game's highest 3D use), `Sampler::pcie_now(&self) -> Vec<PcieLink>`.
- Produces: `elevate::run_self_elevated(op: &str, arg: &str) -> Result<i32, ActionError>` (`ShellExecuteExW` verb `runas` on the current exe with `--elevated <op> <arg>`, waits, returns exit code; user cancel → `NeedsElevation`); `elevate::handle_elevated_args(args: &[String]) -> Option<i32>` (called first in `main`; ops `add-perflog-user <sid>` / `remove-perflog-user <sid>` via `NetLocalGroupAddMembers` / `NetLocalGroupDelMembers` on the group resolved from SID `S-1-5-32-559` with `LookupAccountSidW`); `elevate::is_perflog_member() -> bool` (`NetUserGetLocalGroups`, not the token).
- Produces: `WinActions` support for `PerfLogUsersMember` through `run_self_elevated`.

- [ ] **Step 1:** Implement; `#[ignore]` test `sampler_sees_fake_game` (start `fake_game`, two samples 500 ms apart, game pid present with `cpu_pct > 0`; `game_luid` is Some).
- [ ] **Step 2: Verify overhead:** run the sampler at 500 ms for 60 s in an example loop under `measure`; `cpu_pct_one_core` must keep total recording overhead < 1 % of all cores (record the number).
- [ ] **Step 3: Commit** `feat(winsys): add activity sampler and elevated helper`.

### Task 18: Recording orchestration and session files

**Files:** Create `crates/core/src/record.rs`, `src-tauri/src/recorder.rs`

**Interfaces:**
- Consumes: `Runner`, `Sampler`, `parse_csv`, `analyze`, `classify_failure`.
- Produces (core): `SessionMeta { id: String, game: String, exe: PathBuf, started_unix: i64, duration_s: f32, game_luid: Option<u64>, pcie: Vec<PcieLink> }`, `SessionRecord { meta: SessionMeta, frames: Vec<Frame>, samples: Vec<Sample>, analysis: Analysis }`, `SessionSummary { id, game, started_unix, duration_s, avg_fps, spikes: usize }`; `record::save(dir: &Path, r: &SessionRecord) -> io::Result<PathBuf>` (`<yyyy-mm-dd-hhmmss>-<game-slug>.json`, `write_atomic`); `record::list(dir) -> Vec<SessionSummary>` (newest first, unreadable files skipped); `record::load(dir, id) -> io::Result<SessionRecord>`; `record::prune(dir, keep: usize = 20)`.
- Produces (app): `Recorder::start(app: AppHandle, pid: u32, game: GameRef, elevated: bool) -> Result<Recorder, RecordError>` (starts the runner, a sampler thread at 500 ms storing samples, a PCIe read at start and every 60 s), `Recorder::stop(self) -> Result<SessionSummary, RecordError>` (stops runner if needed, parses, analyses, saves, prunes, emits `session-recorded` event), `RecordError { AccessDenied, NoFrames, Other(String) }`. Check 5's live speed: a `pcie` result recorded in the meta is shown on the Stutter page when it stayed below max under load.

- [ ] **Step 1: Failing tests** (core `record.rs`): `save_list_load_roundtrip`, `prune_keeps_20_newest`, `list_skips_corrupt_file`.
- [ ] **Step 2:** Implement recorder; access denied → `RecordError::AccessDenied` (UI offers the two choices from spec 8.3); zero frames → `NoFrames`, nothing saved (Review Focus 5).
- [ ] **Step 3: Verify:** a dev command records `fake_game` for 30 s (elevated) and a session file appears with ≥ 5 spikes at the scripted hitch times.
- [ ] **Step 4: Commit** `feat: add recording orchestration and session files`.

### Task 19: SessionManager, commands, autostart, startup recovery

**Files:** Create `src-tauri/src/{state.rs,session_manager.rs,commands.rs}`; modify `lib.rs`, `tray.rs`

**Interfaces:**
- Consumes: everything above.
- Produces: `AppState { settings: Mutex<Settings>, log: Mutex<ChangeLog>, health: Mutex<Vec<CheckResult>>, session: Mutex<Option<ActiveSession>>, recorder: Mutex<Option<Recorder>> }` with `settings.json` and `changes.json` in `paths::data_dir()`.
- Produces: `SessionManager::start(app: AppHandle)`: runs `journal::recover` first (`Restored` or `Corrupt` → emit `notice` event and store the message for the UI); starts `ForegroundWatcher`; on a pid: cached lookup → `detect::game_for_exe` → add to `settings.known_games` if new → `profile_for` → `plan` → `Journal::apply` each setting → recorder if `record` → waiter thread (if the game already exited during apply, `wait_exit` returns at once and the restore runs; Review Focus 4) (`wait_exit`, then 3 s grace, `same_game` check over running processes, restore, stop recorder). `end_session_now()` restores immediately. Tray tooltip `FrameDoctor — session: <game>` while active; tray menu gains `End session now`, `Session Mode on/off`.
- Produces Tauri commands (all `async`, errors as `String`): `run_health_check() -> Vec<CheckResult>`, `apply_fix(result_id: String, action_index: usize) -> Change`, `list_changes() -> Vec<Change>`, `undo_change(id: u64, force: bool) -> UndoOutcome`, `get_settings() -> Settings`, `save_settings(settings: Settings)`, `list_games() -> Vec<Game>`, `running_apps() -> Vec<RunningApp>`, `session_status() -> Option<JournalGame>`, `end_session()`, `start_recording(elevated: bool) -> ()` (records the current game; error `"no game running"` otherwise), `stop_recording() -> SessionSummary`, `allow_recording(enable: bool) -> Change`, `list_sessions() -> Vec<SessionSummary>`, `load_session(id: String) -> SessionRecord`, `take_notices() -> Vec<String>`.
- Autostart: `save_settings` with a changed `autostart` applies `RegString { CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Run", "FrameDoctor", Some("\"<exe>\" --tray") }` (or `None`) through the change log.

- [ ] **Step 1:** Implement.
- [ ] **Step 2: Verify end to end with `fake_game`** (copy it to `%TEMP%\FrameDoctorTest\FakeGame\`, add `%TEMP%\FrameDoctorTest` to `user_paths`, `session_mode: true`, profile closes Notepad (running) and raises the power plan):
  - focus the fake game → `journal.json` appears, the plan switches (`MSYS_NO_PATHCONV=1 powercfg /getactivescheme`), Notepad closes;
  - close the fake game → after ~3 s the plan is back, Notepad reopens, `journal.json` is gone, `changes.json` shows `Restored`;
  - crash test: start a session, kill FrameDoctor, close the fake game, start FrameDoctor → restored on launch with a notice;
  - idle: with the watcher running and no game, `measure` 300 s → CPU < 0.1 %.
- [ ] **Step 3: Commit** `feat: wire Session Mode, commands, autostart and startup recovery`.

### Task 20: Frontend pages and chart

**Files:** Create `src/lib/{api.ts,types.ts,chart.ts,chart.test.ts}`, `src/lib/fixtures/{health.json,session.json,changes.json}`, `src/pages/{Health,Session,Stutter,Changes}.svelte`; modify `src/App.svelte`

**Interfaces:**
- Consumes: the Task 19 commands; types in `types.ts` mirror the Rust serde shapes exactly (enum tags as `kind`).
- Produces: `api.ts` wraps each command with `invoke`; in `import.meta.env.DEV` without Tauri (`!('__TAURI_INTERNALS__' in window)`) it returns the fixtures, so pages can be previewed in a browser.
- Produces: `chart.ts`: `decimate(t: Float64Array, y: Float32Array, x0: number, x1: number, columns: number) -> { min: Float32Array, max: Float32Array }`; `drawChart(ctx: CanvasRenderingContext2D, data, spikes, view: { x0, x1, yMax }, size)`; `hitSpike(spikes, px, view, size, tolerancePx = 6) -> number | -1`.
- Pages: **Health** (Run button, results grouped by status with why, evidence, Fix / Steps, last-run time); **Session** (Session Mode switch, default profile editor, app picker from `running_apps` with "can't be closed safely" and launcher warnings, per-game list with on/off, user folders, autostart switch, active session banner with End now); **Stutter** (Record / Stop with the access-denied two-choice prompt, session list, summary numbers, canvas chart with 16.7 / 33.3 ms guide lines and spike markers, click a spike → causes with evidence, repeat offenders, PCIe-under-load note); **Changes** (all entries, status, Undo, conflict dialog → "Undo anyway"). A notice bar shows `take_notices()` messages.

- [ ] **Step 1: Failing tests** (`chart.test.ts`): `decimate keeps extremes per column` (spike value survives in its column), `decimate 1.55M points under 50 ms`, `hitSpike finds marker within tolerance and returns -1 outside`.
- [ ] **Step 2:** Implement `chart.ts`; tests pass.
- [ ] **Step 3:** Build the pages. Export a real session from Task 18 as `fixtures/session.json` (trim samples if > 1 MB).
- [ ] **Step 4: Verify in the browser pane** with `npm run dev` (fixtures): read the page text for each page; one screenshot at desktop size and one at 960×680 for layout; console has no errors. Then in the real app: run Health Check, apply and undo the Game Mode fix in a scratch way (only if it is already on: verify Undo conflict flow by changing it back via the probe example), record `fake_game` and open its chart.
- [ ] **Step 5: Commit** `feat(ui): add Health, Session, Stutter and Changes pages with canvas chart`.

### Task 21: Measure, review, document

**Files:** Modify this plan (Measurements, Review), `README.md` ("How it was built" above License), `CLAUDE.md`

- [ ] **Step 1: Measure:** `npm run bundle`; installer size with the sidecar, and without (`size - 980320`); idle CPU/RAM (Task 2 method, 300 s, window closed, Session Mode on, no game); recording overhead during a 60 s `fake_game` recording. Record all numbers below.
- [ ] **Step 2: Real game:** ask the user to play a real game for a few minutes with recording on; check the chart and causes; note results.
- [ ] **Step 3: Review:** `simplify`, then `code-review` at `medium` (elevation and process control are security-sensitive); fix confirmed findings; `npm run test:all`, `npm run typecheck`, `cargo clippy --workspace -- -D warnings` pass.
- [ ] **Step 4:** Add `## Review` below with findings, fixes, skips and test results. README "How it was built" linking `CLAUDE.md`, `docs/superpowers/`, and https://github.com/MiloshMilinkov/claude-workflow. Update `CLAUDE.md` with gotchas found.
- [ ] **Step 5: Commit** `docs: record measurements and review for milestone 1`. Do not push.

---

## Measurements

All on the development PC: Windows 11 build 26300, 16 hardware threads, NVIDIA GeForce RTX 5070, 2 × Kingston KF3600C18D4/16GX, displays 2560×1440 @ 200 Hz and 1920×1080 @ 60 Hz. CPU % is of one core.

| What | Result | Target |
|---|---|---|
| Installer (NSIS, incl. PresentMon 2.6.0) | 1.67 MiB (`FrameDoctor_0.1.0_x64-setup.exe`); app exe 3.76 MiB uncompressed | ≤ 10 MB without PresentMon |
| Idle in tray, Session Mode on, watcher running, 300 s | 0.0000 % CPU, 3.3 MB private, 1 process | ≈ 0 % CPU, < 30 MB |
| Window open (WebView2 running) | 7 processes, ~165–215 MB private in total | (not a target) |
| After closing the window | WebView2 processes exit; back to 1 process | no WebView2 left |
| Foreground watcher alone, 60 s | 0.0000 % CPU, 0.9 MB | ≈ 0 % |
| Sampler during a recording (500 ms ticks), 60 s | 0.885 % of one core ≈ 0.06 % of the CPU, 5.4 MB | recording overhead < 1 % |
| Analysis of a 3 h, 144 fps session (1.55 M frames) | ~0.15 s (release) | < 2 s |
| Chart decimation of 1.55 M points | < 50 ms (Vitest) | < 50 ms |

Findings recorded while measuring:

- **R2 (WebView2 lifetime):** closing the window destroys the webview and all `msedgewebview2.exe` children exit.
- **RivaTuner injection:** RTSS (MSI Afterburner) injects `RTSSHooks64.dll` into any process that imports `dxgi.dll`/`d3d12.dll`; that cost the tray process ~50 MB (57 MB private). GPU queries now load those DLLs at run time in a short-lived `--probe-gpus` child, bringing the tray back to 3.3 MB.
- **R3 (RAM):** this firmware reports `Speed` 3600 and `ConfiguredClockSpeed` 3600 (MT/s) for an XMP-enabled kit; the part-number decoder also gives 3600.
- **R4 (PCIe):** link properties are readable without admin; idle x16 gen 4 of 5; under fake_game load still gen 4 (likely the board's limit), so the under-load result is Info, not Warn.
- **R5 (ReBAR):** `D3D12_OPTIONS16` is available; `GPUUploadHeapSupported` = true.
- **R1 (recording permission):** PresentMon without admin exits with code 6 and says it needs admin or "Performance Log Users"; group route offered in the app, untested here (needs a sign-out).
- **PresentMon `--terminate_on_proc_exit`:** did not stop an elevated PresentMon when the game exited (and it kept its CSV locked), so FrameDoctor ends the trace itself through an elevated helper.
- **End to end:** fake_game session applied Ultimate Performance and closed Character Map, restored both ~3 s after exit; after killing FrameDoctor mid-session, the next start restored both. A 31.6 s fake_game recording found all 6 scripted hitches (~97 ms) and named a disk-load process (507 MB/s) on the 3 it overlapped.

## Review

**Executed inline** (superpowers executing-plans), TDD per task, ledger kept outside the repo.

**Simplify pass** (4 parallel reviewers: reuse, simplification, efficiency, altitude). Fixed: one `unix_now`, one own-tool rule, generic median, `ChangeLog::get`; `record::save` returns its summary (with PCIe readings, so Health Check no longer loads whole sessions); `exe_path` without a 64 KB allocation per call; set lookups in the sampler and `running_apps`; focus changes resolve libraries off the hook thread; removed duplicated recording state; user paths stored long-form once; PCIe-under-load worded only by core; the chart resizes its canvas only on size changes and redraws once per frame; PresentMon output decoded as UTF-16 with the helper's notes in their own file; removed the redundant `record` example. Skipped: removing the env-gated recorder trace (documented diagnostic), dropping the sampler's `alive()` check (guards reused pids), off-screen grid pre-render, sharing one handle for start time + exe path.

**Code review** (`code-review`, medium). 8 findings, all fixed:
- important: two focus events could start two sessions and the loser deleted the shared `journal.json` → a start lock serialises session starts.
- important: auto-recording stayed on a launcher's pid after it handed off to the game → the recording follows the handoff.
- important: a Session-page save overwrote `known_games` the app had added meanwhile → the app keeps that field.
- important: firmware reporting `ConfiguredClockSpeed` in MHz would give a false "XMP off" → half-rate values count as the same speed (test `mhz_reporting_firmware_is_not_a_warning`).
- nit: autostart's Run key was written before settings were saved → save first, roll back on registry failure.
- nit: session files without a summary were never pruned (test `prune_removes_orphan_full_files`).
- nit: the Session page loaded twice on open.
- nit: copyright headers in `index.html` and `Cargo.toml` (project rule: three entry files only).

**Results after fixes:** `npm run test:all` → Vitest 5/5, core 111 passed (1 ignored timing test, passes in release), winsys 18 passed (11 hardware tests ignored by default; all passed when run on this PC). `npm run typecheck` 0 errors 0 warnings; `cargo clippy --workspace --all-targets -D warnings` clean. Final installer 1.67 MiB; idle 120 s on the final build 0.0000 % CPU, 3.2 MB private.

**Not verified here:** clicking through the real app window (no desktop automation in this session; the UI was checked in a browser with real-data fixtures), a real game recording, the Performance Log Users route (needs a sign-out), Windows 10 and hybrid-GPU laptops (fakes only), CI on GitHub (repo not pushed).
