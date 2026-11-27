# FrameDoctor — design (milestone 1)

Date: 2026-11-27 · Status: draft for approval

## 1. Intent

Gamers lose real performance to wrong settings (a 144 Hz monitor left at 60 Hz, RAM without XMP, a laptop game on the integrated GPU, a game on a hard drive) and to background work that hits at the wrong moment (an antivirus scan, Windows Update, a sync client). Most "game booster" apps answer this with placebo: RAM cleaners, registry tweaks, priority hacks. FrameDoctor does the opposite. It finds misconfigurations it can prove, fixes only what the user clicks, undoes any change in one click, and measures stutters instead of guessing at them.

Three features in one small tray app:

1. **Health Check:** finds performance lost to wrong settings.
2. **Session Mode:** prepares the PC when a game starts and restores it when the game closes, even after a crash or reboot.
3. **Stutter Detective:** records frame times during a game and names the likely cause of each spike.

## 2. Goals, non-goals, anti-goals

**Goals (milestone 1)**
- Health Check runs every check in section 6, with status, why it matters, and a fix button or manual steps. Every fix it applies is logged with one-click undo.
- Session Mode detects a game start without polling, applies the game's profile, and restores everything when the game exits. A crash or reboot still restores on the next launch.
- Stutter Detective records one game session and shows a frame-time chart with spikes marked and a likely cause for each.
- Small and quiet: targets in section 4, measured and reported.

**Non-goals (milestone 1)**
- Overclocking, fan control, sensor readouts (they need kernel drivers).
- Automatic driver downloads or updates.
- Comparing sessions over time, sharing reports, in-game overlays.

**Anti-goals (a failure even if it works)**
- Any tweak without a measured or documented benefit: no RAM cleaning, no registry "optimizations", no timer-resolution or priority hacks.
- Touching the game process: no injection, no overlay hooks, nothing anti-cheat could flag. FrameDoctor only reads ETW (through PresentMon) and public OS state.
- Kernel drivers of any kind (WinRing0, the LibreHardwareMonitor driver).
- Changing anything without a click. Turning Session Mode on for a game is that click; its changes are temporary and restored automatically.
- An app that sits in the tray using CPU or a lot of RAM.

## 3. Constraints

- Windows 10 22H2 and Windows 11, x64. This machine runs Windows 11 build 26300.
- Tauri 2 (stable 2.x; Tauri 3 is still alpha), Rust backend, Svelte 5 + Vite + TypeScript frontend. No UI kit and no chart library: the chart is a hand-written canvas.
- Release profile: `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`.
- NSIS installer (smaller than MSI). WebView2 is not bundled; Windows 11 ships it and the NSIS bootstrapper installs it on Windows 10 if missing.
- Admin rights only for the one operation that needs them (section 8.3), each time in a short-lived elevated process. The app itself never runs elevated.
- Proprietary, all rights reserved.

## 4. Size and efficiency targets (measured in milestone 1)

| Target | Value | How it is measured |
|---|---|---|
| Installer | ≤ 10 MB, not counting PresentMon (0.98 MB) | Size of `src-tauri/target/release/bundle/nsis/*.exe`, reported with and without the sidecar |
| Idle CPU in tray | ≈ 0 % (< 0.1 % average of one core) | Process CPU time delta over 5 minutes, window closed, no game running |
| Idle RAM in tray | < 30 MB private bytes, no WebView2 processes left | Private bytes of FrameDoctor.exe plus any `msedgewebview2.exe` children, 60 s after closing the window |
| Recording overhead | < 1 % total CPU for FrameDoctor + PresentMon | Same CPU method, during a recording |

Measurement is a small Rust example (`cargo run -p framedoctor-winsys --example measure -- <pid>`), so it runs the same way every time. Closing the window destroys the webview (not just hides it); the tray keeps only the Rust process alive.

## 5. Approaches considered

### 5.1 Frame-time capture: PresentMon sidecar (chosen) vs ETW from Rust

Both read the same ETW events, and both need admin rights or membership in Windows' **Performance Log Users** group to start a trace session.

- **PresentMon sidecar (chosen).** Intel's console tool, MIT licence, v2.6.0, `PresentMon-2.6.0-x64.exe` is 0.98 MB. It already tracks presents correctly for DirectX 9–12, Vulkan and OpenGL across flip, independent-flip and composed modes. FrameDoctor starts it only while recording and reads its CSV afterwards. Because it is a separate process, FrameDoctor itself never needs the trace privilege. Cost: a second binary in the installer, and a CSV contract to parse.
- **ETW from Rust (`ferrisetw`).** Adds maybe a few hundred KB to the app instead of a 1 MB exe, but means re-implementing PresentMon's present tracking. DXGI `Present` events alone are easy but miss Vulkan and OpenGL, which go through DxgKrnl events that PresentMon correlates across several providers. The app process would also need the trace privilege while recording.

PresentMon keeps FrameDoctor's code smaller and simpler, which is what the request asked for. The sidecar is fetched by `scripts/fetch-presentmon` (pinned version and SHA-256) and is not committed. The flags and columns used in 8.1 and 8.2 are taken from the v2.6.0 console README; the first implementation task runs the pinned PresentMon against `fake_game` and freezes a real CSV as the parser's test fixture.

### 5.2 Game-start detection: foreground-window event (chosen) vs WMI vs ETW

- **Foreground-window event (chosen).** `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, …, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)` on a dedicated thread with a blocking message loop. Out-of-context hooks load nothing into other processes; Windows posts the event to FrameDoctor's own thread. It costs nothing until focus changes, needs no admin, and games always take focus. Exit is detected by waiting on the game's process handle (`OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION)` + `WaitForSingleObject`), which also costs nothing while waiting.
- **WMI `Win32_ProcessStartTrace`.** Event-driven but needs admin.
- **WMI `__InstanceCreationEvent WITHIN n`.** Works without admin, but WMI polls the process list every n seconds inside `WmiPrvSE.exe`, so it is not idle.
- **ETW `Microsoft-Windows-Kernel-Process`.** Needs the trace privilege and keeps a trace session running all the time.

A game that starts in the background and never takes focus is not detected until it does. That is acceptable: Session Mode matters only while the user is playing.

### 5.3 Process model: one tray process plus short-lived helpers (chosen) vs a Windows service

A service would need admin to install and would run all the time. Instead there is one user-level Tauri process, PresentMon only while recording, and an elevated copy of FrameDoctor only for the single operation in 8.3.

## 6. Health Check

Each check returns a `CheckResult { id, title, status, summary, why, evidence, action }`:

- `status`: `Ok`, `Warn` (real loss found), `Info` (worth knowing, or can't tell), `Manual` (can't be detected; steps only), `Error` (the query failed; show the error).
- `action`: `Fix { label, change }` (FrameDoctor can apply and undo it), `Steps { text }` (BIOS, driver panel, launcher), or none.

Checks run on demand ("Run Health Check") on a background thread; the last results are kept in memory and the summary counts are shown in the tray tooltip.

| # | Check | Detection | Status rules | Action | Admin |
|---|---|---|---|---|---|
| 1 | **Refresh rate below max** | Per active display: `EnumDisplayDevices`, current mode from `EnumDisplaySettingsEx(ENUM_CURRENT_SETTINGS)`, all modes from `EnumDisplaySettingsEx(i)`. Compare at the current resolution and bit depth, non-interlaced modes only. | Warn when current < max − 1 Hz (so 59.94 vs 60 passes). | Fix: `ChangeDisplaySettingsEx` with `CDS_TEST`, then `CDS_UPDATEREGISTRY`. Undo sets the previous mode. | No |
| 2 | **RAM below rated speed (XMP/EXPO off)** | WMI `Win32_PhysicalMemory`: `Speed`, `ConfiguredClockSpeed`, `PartNumber`, `Manufacturer`, `SMBIOSMemoryType`. Rated speed = max(`Speed`, speed decoded from the part number). | Warn when configured < 95 % of rated. Info ("can't confirm") when configured equals a JEDEC base speed (DDR4 2133/2400/2666/2933/3200, DDR5 4800/5200/5600) and the part number can't be decoded. Info when only one module is installed (single channel). | Steps: enable XMP/EXPO in BIOS. | No |
| 3 | **Laptop game on the integrated GPU** | DXGI `EnumAdapters1`, skipping software adapters. Hybrid = two or more hardware adapters, one integrated (D3D12 `ARCHITECTURE.UMA`; fallback: dedicated VRAM < 512 MB). Per known game exe, read `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` (value = exe path, data like `GpuPreference=2;AppStatus=0;`). | Only on hybrid systems. Known game exes are only those FrameDoctor knows for sure: launch exes from Epic and GOG manifests, exes seen by Session Mode, exes in the user list, and existing `UserGpuPreferences` entries under a library folder. Steam folders are not scanned for exes. `GpuPreference=2` → Ok, `=1` → Warn, missing or `=0` → Info ("Windows decides"). | Fix: set `GpuPreference=2`, keeping the other fields. Undo restores the old string or deletes the value. | No |
| 4 | **Games on a hard drive** | Library folders (section 9) → drive letter → `MSFT_Partition` (DiskNumber) → `MSFT_PhysicalDisk` (`MediaType`: 3 HDD, 4 SSD, 5 SCM, 0 unspecified) in `root\Microsoft\Windows\Storage`. | Warn per library on an HDD, listing its games. Info when the media type is unspecified (RAID, Storage Spaces). | Steps per launcher (for example Steam: Properties → Installed Files → Move install folder). | No |
| 5 | **GPU PCIe link below max** | SetupAPI on display-class PCI devices: `DEVPKEY_PciDevice_CurrentLinkWidth`, `MaxLinkWidth`, `CurrentLinkSpeed`, `MaxLinkSpeed`. Skip integrated GPUs and devices whose max width ≤ 4 (eGPUs). | Width: Warn when current < max (wrong slot, or lanes shared with an M.2 drive; the wording mentions that the board or CPU may cap it). Speed: GPUs drop link speed when idle, so idle speed is not judged; Stutter Detective reads it during a recording and Warns then if it stays below max under load. | Steps. | No |
| 6 | **Resizable BAR** | D3D12 `CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16).GPUUploadHeapSupported` on the discrete adapter. | true → Ok. false → Info ("appears off or unsupported"). Query not supported → Info ("can't tell"). Benefit varies by game, and the text says so. | Steps: "Above 4G decoding" and "Re-Size BAR" in BIOS. | No |
| 7 | **VRR (G-Sync / FreeSync)** | No vendor-neutral way to read whether G-Sync or FreeSync is on without NVAPI/ADLX. Read Windows' "Variable refresh rate" toggle (`DirectXUserGlobalSettings` `VRROptimizeEnable`) as evidence only. | Manual. | Steps for NVIDIA, AMD and Intel control panels. | No |
| 8 | **Graphics driver age** | WMI `Win32_VideoController` `DriverDate`, `DriverVersion` per adapter. | Info when older than 6 months, Warn when older than 12. Never claims newer is always better. | Steps: vendor download page. | No |
| 9 | **Power plan** | `PowerGetActiveScheme`, `PowerEnumerate`, `PowerReadFriendlyName`. | Warn on "Power saver". Ok on Balanced or High performance (Session Mode raises it during games). | Fix: switch to Balanced. Undo restores the old plan. | No |
| 10 | **Game Mode** | `HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled`; missing means on (the Windows default). | Warn when 0. | Fix: set 1. Undo restores 0 or deletes the value. | No |
| 11 | **Hardware-accelerated GPU scheduling (HAGS)** | `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\HwSchMode` (2 on, 1 off, missing = driver default). | Info only: required for DLSS / FSR frame generation, otherwise the effect is small and varies. | Steps (changing it needs admin and a restart, so FrameDoctor does not). | No |
| 12 | **Do Not Disturb while gaming** | No supported API reads or sets it. | Manual. | Steps: Settings → System → Notifications → Turn on do not disturb automatically → When playing a game. | No |

The RAM part-number decoder is a table of per-vendor patterns, each with tests (Corsair `CMK16GX4M2B3200C16` → 3200, G.Skill `F4-3600C16D-16GVKC` → 3600, Kingston Fury `KF432C16BB/8` → 3200 and `KF556C40BB-16` → 5600, Crucial Ballistix `BL8G32C16U4B` → 3200, TeamGroup `…3200HC16…` → 3200). Unknown part numbers decode to nothing, never to a guess.

## 7. Session Mode

### 7.1 Profiles

A profile is `{ enabled, raise_power_plan, close_apps: [AppRef], record: bool }`. There is one default profile; each game can override it. Session Mode has a global switch, off by default; when on, it applies to every detected game except games the user switched off. While a session is active the tray tooltip names the game, and the tray menu has "End session now", which restores immediately.

- **raise_power_plan:** switch to High performance (or Ultimate performance if it exists). If neither exists (common on Modern Standby laptops), skip it and say so. No undocumented power-mode overlay calls.
- **close_apps:** close the background apps the user picked and reopen them after the game.
  - Close politely: post `WM_CLOSE` to the app's top-level windows, wait up to 10 s, never kill. If it is still running, leave it and log "couldn't close".
  - Apps without windows need a known handler (OneDrive: `OneDrive.exe /shutdown`, reopened with `/background`). Apps with no window and no handler are shown as "can't be closed safely" and can't be picked.
  - Reopen with the recorded exe path (and the handler's arguments), only if the app isn't already running.
  - Launchers (Steam, Epic, GOG Galaxy, EA app, Ubisoft Connect, Battle.net) are never closed while a game from their library runs; the picker warns about this.
  - No suspending of processes: it needs an undocumented call and can leave sync apps stuck.
- **Notifications:** not changed (no supported API). Health Check item 12 points to Windows' own rule.
- **record:** start Stutter Detective for this session.

### 7.2 Detection and lifecycle

1. The foreground hook thread receives `EVENT_SYSTEM_FOREGROUND`, resolves the window's process id and exe path, and checks it against the game list (section 9). Results are cached per process id.
2. On a game with Session Mode on and no active session: open a session, apply the profile (7.3), start recording if `record`.
3. A waiter thread blocks on the game's process handle. When it exits, wait 3 s (launchers handing off, games that restart themselves), then restore unless a process from the same install folder is running; if one is, wait on that one instead.
4. Only one session at a time. A second game while one is active is logged and ignored.

### 7.3 Crash-safe journal

`%LOCALAPPDATA%\FrameDoctor\journal.json` records each session change before it happens:

1. Write the entry as `pending`, with its `before` state, using write-temp + flush + rename.
2. Apply the change.
3. Mark it `applied` the same way.

Restore runs in reverse order and deletes the journal when every entry is restored. On every launch, if a journal exists:

- the game's process is still running (same pid and start time) → resume the session and wait on it again;
- otherwise (crash, kill, reboot) → restore now, then tell the user what was restored.

A `pending` entry is restored only if the current state differs from its `before` state. Restoring an app reopens it only if it isn't already running (after a reboot, OneDrive usually is).

## 8. Stutter Detective

### 8.1 Recording

- Starts automatically with a session whose profile has `record`, or manually ("Record the running game").
- PresentMon runs hidden (`CREATE_NO_WINDOW`):
  `PresentMon.exe --process_id <pid> --output_file <file.csv> --terminate_on_proc_exit --session_name FrameDoctor --stop_existing_session --no_console_stats --qpc_time`
- Manual stop: `PresentMon.exe --terminate_existing_session --session_name FrameDoctor`.
- **Sampler** (FrameDoctor's own thread, only while recording), every 500 ms, each sample stamped with `QueryPerformanceCounter` so it lines up with PresentMon's `CPUStartQPC`:
  - per process: CPU time (`GetProcessTimes`) and I/O bytes (`GetProcessIoCounters`) through `PROCESS_QUERY_LIMITED_INFORMATION`, from a Toolhelp32 snapshot;
  - per process GPU use: PDH `\GPU Engine(*)\Utilization Percentage` (instance names carry pid, adapter LUID and engine type), which also shows which GPU the game ran on;
  - system: PDH `\Memory\Pages Input/sec` (hard faults) and `\Memory\Available MBytes`;
  - the GPU's current PCIe link speed, once at the start and once a minute (feeds check 5).
- Samples keep only processes with non-zero activity in the interval.

### 8.2 Analysis (pure Rust, unit-tested)

- Frame time = PresentMon `MsBetweenPresents`; timestamp = `CPUStartQPC`.
- Summary: average FPS, 1 % low and 0.1 % low FPS, 99th-percentile frame time.
- **Spike:** frame time ≥ 2 × the rolling median of the previous 1 s of frames **and** ≥ median + 4 ms. Spikes within 250 ms of each other merge into one event.
- **Likely cause** per spike, from samples in [spike − 1.0 s, spike + 0.5 s]:
  - a non-game process is a candidate when its CPU use ≥ max(3 × its session median, 15 % of one core), or its I/O ≥ max(3 × its median, 5 MB/s), or its GPU use ≥ 10 %;
  - candidates are named by category from an exe-name table: Windows Update (`TiWorker`, `TrustedInstaller`, `MoUsoCoreWorker`, `UsoClient`, `WaaSMedicAgent`), antivirus (`MsMpEng`, `MpDefenderCoreService`, `NisSrv`, common third-party scanners), sync (`OneDrive`, `Dropbox`, `GoogleDriveFS`, `iCloudDrive`), search indexer (`SearchIndexer`, `SearchProtocolHost`), otherwise "other process";
  - memory pressure when hard faults ≥ 1000 pages/s in the window;
  - "the game itself (loading or compiling shaders)" when only the game's own CPU or I/O jumps;
  - "no outside cause found" when nothing stands out;
  - each cause carries evidence text, for example "MsMpEng.exe: 45 % CPU, 30 MB/s read". At most two causes per spike, ranked by how far above baseline they are.
- **Repeat offenders:** processes implicated in 3 or more spikes, listed at the top.

### 8.3 Recording permission

PresentMon needs admin or Performance Log Users membership. Flow:

1. First recording without the privilege: PresentMon exits with an access error. FrameDoctor shows two choices:
   - **Allow recording (recommended):** adds the user to Performance Log Users (group found by SID `S-1-5-32-559`, so it works on non-English Windows). FrameDoctor relaunches itself elevated with `--elevated add-perflog-user`, which does only that and exits. `main` handles `--elevated …` before the Tauri builder and the single-instance plugin run, so the helper never opens a window or hands off to the running instance. One UAC prompt; it takes effect after signing out. Logged as a change; undo removes the membership (another UAC prompt).
   - **Record as admin this time:** starts PresentMon elevated (`ShellExecuteEx` verb `runas`), one UAC prompt per recording.
2. Until the user signs out, the group isn't active yet, so recordings in that time use "Record as admin this time".
3. Whether PresentMon works with the group alone must be verified on this machine first (risk R1). If it doesn't, only "Record as admin this time" ships.

### 8.4 Storage and chart

- Session file: `%LOCALAPPDATA%\FrameDoctor\sessions\<date>-<game>.json` with metadata, frame arrays, samples, and analysis. The CSV is deleted after parsing. The last 20 sessions are kept.
- Chart: canvas, x = time, y = frame time (ms), min/max decimation per pixel column so a 30-minute session at 144 fps (≈ 260 000 frames) draws instantly. Guide lines at 16.7 and 33.3 ms. Spikes are marked; clicking one shows its causes and evidence. A list of spikes and the repeat offenders sits beside it.

## 9. Game and library discovery

- **Steam:** `HKCU\Software\Valve\Steam\SteamPath` → `steamapps\libraryfolders.vdf` (small VDF parser) → `<library>\steamapps\common\*`.
- **Epic:** `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` (JSON: `InstallLocation`, `LaunchExecutable`, `DisplayName`).
- **GOG:** `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\*` (`path`, `exe`, `gameName`).
- **Xbox / Microsoft Store:** the `.GamingRoot` file at each fixed drive's root lists the game folders; fallback `X:\XboxGames`.
- **User list:** folders or exes the user adds.

A process is a game when its exe path is under one of these folders and its name is not a known helper (uninstallers `unins*`, crash reporters `*crash*`, redistributable installers `vc_redist*`, `dxsetup`, `UE4PrereqSetup*`). A game's identity is its install folder, not its exe, so a launcher handing off to the game exe in the same folder stays one session. Game names come from the manifests or the folder name. Games seen by Session Mode are remembered (exe path, name, library) so Health Check item 3 can list them.

## 10. Changes and undo

Every change, from a Health Check fix or a session, goes into `%LOCALAPPDATA%\FrameDoctor\changes.json`: `{ id, time, source (check id or session), kind, before, after, status }`. Kinds in milestone 1: `DisplayMode`, `GpuPreference`, `PowerScheme`, `RegistryDword` (Game Mode), `AppClosed`, `PerfLogUsersMembership`.

- Health fixes stay until the user undoes them. Session changes are restored automatically and shown as "restored at …".
- Undo first checks the current state still equals `after`. If the user has changed it since, FrameDoctor shows that and asks before overwriting.
- The Changes page lists everything with an Undo button per entry.

## 11. Architecture

```
FrameDoctor/
  package.json            Vite + Svelte + Tauri CLI scripts
  src/                    Svelte frontend (pages: Health, Session, Stutter, Changes)
  src-tauri/              Tauri app: commands, tray, window lifecycle, wiring
  crates/core/            framedoctor-core: models, traits, checks, journal, change log,
                          library parsers, PresentMon CSV parser, spike analysis. No Windows deps.
  crates/winsys/          framedoctor-winsys: Windows implementations of the traits
                          (windows crate, wmi crate), plus examples: probe, measure, fake_game
  scripts/                fetch-presentmon
  docs/superpowers/       specs and plans
```

- `core` defines `SystemProbe` (read-only queries returning plain data: displays and modes, memory modules, adapters, disks and partitions, libraries, power schemes, registry values, PCIe links) and `SystemActions` (set display mode, set registry value, set power scheme, close app, launch app, is process running). Checks, the journal and undo take these traits, so every rule is tested with fakes and never touches the real system in tests.
- `winsys` implements both traits for Windows. Its `probe` example prints a real snapshot so detection can be checked against real data on this machine.
- `fake_game` is a tiny D3D11 window that presents frames with a scripted hitch every few seconds and can generate disk load on demand. It is the repeatable test target for Session Mode and Stutter Detective.
- Tauri plugins: `single-instance` only. R2 (WebView2 lifetime) is spiked with the bare app shell before any page is built. Autostart is a `HKCU\…\Run` value written by FrameDoctor (logged and undoable like any change). The tray uses Tauri's built-in tray feature.
- Data lives in `%LOCALAPPDATA%\FrameDoctor\` (settings, changes, journal, sessions).

## 12. Testing

- `core`: unit tests for every check's status rules, the part-number decoder, the VDF / Epic / GOG / `.GamingRoot` parsers, journal write and restore (including a crash between `pending` and `applied`), undo conflict detection, PresentMon CSV parsing, spike detection and cause attribution on synthetic data.
- `winsys`: `#[ignore]` integration tests that run real queries; `probe` checked by hand on this machine.
- End to end: `fake_game` in a user-list folder triggers Session Mode, gets recorded, and shows its scripted hitches as spikes; a disk-load burst during a hitch should be named as the cause. Then a real game, run by the user.
- Frontend: `svelte-check` for types; Vitest for the chart decimation helper.
- CI: the shared `node-ci.yml` (Ubuntu) runs `typecheck`, `test` and `build`, where `test` covers Vitest and `cargo test -p framedoctor-core` (which has no Windows deps). A second job on `windows-latest` runs `cargo test --workspace` and `cargo clippy`.

## 13. Risks to verify first

| # | Risk | If it fails |
|---|---|---|
| R1 | PresentMon may need full admin even for Performance Log Users members | Ship only "Record as admin this time" |
| R2 | WebView2 may stay in memory after the window is destroyed | Report the real number; look at Tauri's webview lifecycle options |
| R3 | `Win32_PhysicalMemory` values on this machine may be odd | Adjust the RAM rules to what real firmware reports |
| R4 | PCIe link properties may be missing or not update live | Report width only, or mark the check Info |
| R5 | `D3D12_OPTIONS16` may be unavailable on older drivers | Resizable BAR check shows "can't tell" |
| R6 | Only this Windows 11 desktop is available for testing | Windows 10 and hybrid-GPU laptops are tested with fakes only in milestone 1; the report says so |

## 14. Left to the builder

Exact UI layout and styling, file formats beyond the fields named here, more part-number patterns and exe-name categories, thresholds tuned against `fake_game` and real sessions, and the order of work, provided the risks in section 13 are checked before the features that depend on them.
