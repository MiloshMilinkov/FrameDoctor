# FrameDoctor

Windows tray app that makes games run better through real fixes: Health Check, Session Mode, Stutter Detective.
Proprietary (all rights reserved). Spec and plan: `docs/superpowers/specs/`, `docs/superpowers/plans/`.

## Commands

| What | Command |
|---|---|
| Install | `npm ci` |
| Dev (app with hot reload) | `npm run tauri dev` |
| Frontend only, in a browser (uses fixtures) | `npm run dev` → http://localhost:1420 |
| Frontend build | `npm run build` |
| Typecheck (Svelte/TS) | `npm run typecheck` |
| Tests (CI-safe: Vitest + core crate) | `npm test` |
| All tests on Windows | `npm run test:all` |
| Windows-only integration tests | `cargo test -p framedoctor-winsys -- --ignored` |
| Lint | `npm run lint` (core) · `cargo clippy --workspace --all-targets -- -D warnings` |
| Installer (fetches PresentMon first) | `npm run bundle` → `target/release/bundle/nsis/` (workspace target dir) |
| Real-hardware snapshot | `cargo run -p framedoctor-winsys --example probe` |
| Idle CPU/RAM of a process tree | `cargo run -p framedoctor-winsys --example measure -- --name FrameDoctor.exe --seconds 300` |
| Test game with scripted hitches | `cargo run -p framedoctor-winsys --example fake_game` |

Deploy: none yet (local installer only). Commit locally; push only when asked.

## Stack and layout

- Tauri 2 (stable 2.x, not the 3.0 alpha), Rust 2024 edition, Svelte 5 + Vite + TypeScript. No UI kit, no chart library.
- `crates/core` (`framedoctor-core`): models, `SystemProbe`/`SystemActions` traits, checks, change log, journal, library parsers, PresentMon CSV parser, spike analysis. No Windows deps, so it builds and tests on Linux CI.
- `crates/winsys` (`framedoctor-winsys`): Win32/WMI/DXGI implementations, foreground watcher, sampler, PresentMon runner, elevation helper; examples `probe`, `measure`, `fake_game`.
- `src-tauri` (`framedoctor`): tray, window lifecycle, commands, session manager, recorder.
- `src/`: Svelte pages (Health, Session, Stutter, Changes); `src/lib/api.ts` returns fixtures in `npm run dev` outside Tauri.

## Rules

- No injection, no overlays, no kernel drivers, no undocumented APIs for changes. Foreground detection uses out-of-context `SetWinEventHook` only.
- The app never runs elevated. Elevation only via `FrameDoctor.exe --elevated <op>` (handled in `main` before Tauri starts) or PresentMon with verb `runas`.
- Every write goes through `SystemActions::write` and is logged in `changes.json` (and `journal.json` for sessions) before it happens. Every change has an undo.
- No tweak without a measured or documented benefit.
- Closing the window destroys the webview (keeps idle RAM low); the tray keeps the process alive. Quit is the only real exit.
- Release profile stays `opt-level="s"`, `lto`, `codegen-units=1`, `strip`, `panic="abort"`. Targets: installer ≤ 10 MB without PresentMon, idle CPU < 0.1 %, idle RAM < 30 MB.
- PresentMon 2.6.0 is downloaded by `scripts/fetch-presentmon.mjs` (SHA-256 pinned) into `src-tauri/binaries/`; never commit it.
- Data dir: `%LOCALAPPDATA%\FrameDoctor\` (`settings.json`, `changes.json`, `journal.json`, `sessions\`).
- Paths compare case-insensitively after normalising separators and stripping `\?\`.
- Copyright header only in `src-tauri/src/main.rs`, `crates/core/src/lib.rs`, `src/main.ts`.

## Gotchas

- `tauri::generate_context!` embeds `dist/`, so run `npm run build` before `cargo build`/`clippy` of `src-tauri` on a clean checkout.
- The Cargo target dir is the workspace root `target/` (installer: `target/release/bundle/nsis/`). Plain `cargo build` runs Tauri in dev mode; use `npm run bundle` or `--features tauri/custom-protocol` for a real build.
- In Git Bash, Windows tools with `/flags` need `MSYS_NO_PATHCONV=1` (e.g. `MSYS_NO_PATHCONV=1 powercfg /getactivescheme`).
- Never import `dxgi.dll`/`d3d12.dll`/`d3d11.dll` into the app binary: overlay tools (RivaTuner) inject into any process that does (~50 MB). `winsys::gpu` loads them at run time and the app runs GPU queries in `FrameDoctor.exe --probe-gpus`. Check with `tasklist /M /FI "PID eq <pid>"`.
- `main.rs` handles `--elevated …` and `--probe-gpus` before Tauri starts; examples that use elevation must call `elevate::handle_elevated_args` first too.
- Elevated recordings run PresentMon under `FrameDoctor.exe --elevated presentmon <pid> <csv> <event>`; PresentMon's own `--terminate_on_proc_exit` is not reliable. `FRAMEDOCTOR_TRACE=1` prints recorder progress (`examples/record_session`).
- PresentMon CSVs start with a UTF-8 BOM and end with a truncated row; its console output is UTF-16 when redirected to a file.
- Windows process paths are long paths; user-entered 8.3 paths (`OPTIMU~1`) are canonicalised before matching.
- Browser preview of the UI: `npm run dev` serves sample data from `src/lib/fixtures` when not inside Tauri. README screenshots (`docs/screenshots/`) are taken there at the window size, 960×680, 2× scale.
