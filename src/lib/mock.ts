// Sample data for previewing the UI in a browser (`npm run dev`). Never bundled in the app.

import changes from "./fixtures/changes.json";
import health from "./fixtures/health.json";
import session from "./fixtures/session.json";
import sessions from "./fixtures/sessions.json";
import type { Settings } from "./types";

let settings: Settings = {
  session_mode: true,
  default_profile: { raise_power_plan: true, close_apps: [{ exe_name: "OneDrive.exe", exe: null }], record: false },
  overrides: {},
  user_paths: ["E:\\Games"],
  known_games: [],
  autostart: true,
};

export function mock(cmd: string, args?: Record<string, unknown>): unknown {
  switch (cmd) {
    case "run_health_check":
      return new Promise((r) => setTimeout(() => r(health), 600));
    case "list_changes":
      return changes;
    case "get_settings":
      return settings;
    case "save_settings":
      settings = (args?.settings as Settings) ?? settings;
      return null;
    case "list_games":
      return [
        { name: "Red Dead Redemption 2", install_dir: "E:\\SteamLibrary\\steamapps\\common\\Red Dead Redemption 2", exe: null, launcher: "Steam" },
        { name: "Warhammer 40,000: Space Marine 2", install_dir: "E:\\SteamLibrary\\steamapps\\common\\Space Marine 2", exe: null, launcher: "Steam" },
        { name: "Alan Wake 2", install_dir: "D:\\Epic Games\\AlanWake2", exe: "D:\\Epic Games\\AlanWake2\\AlanWake2.exe", launcher: "Epic" },
      ];
    case "running_apps":
      return [
        { exe_name: "OneDrive.exe", exe: "C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe", has_windows: false, closeable: true, launcher: false },
        { exe_name: "chrome.exe", exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", has_windows: true, closeable: true, launcher: false },
        { exe_name: "steam.exe", exe: "C:\\Program Files (x86)\\Steam\\steam.exe", has_windows: true, closeable: true, launcher: true },
        { exe_name: "TabletDriver.exe", exe: "C:\\Tools\\TabletDriver.exe", has_windows: false, closeable: false, launcher: false },
      ];
    case "session_status":
      return {
        game: "Crimson Desert Enhanced",
        pid: 4242,
        started_unix: Math.floor(Date.now() / 1000) - 600,
        changes: ["Raise the power plan for the game", "Close OneDrive.exe during the game"],
        notes: [],
        recording: true,
        in_focus: true,
      };
    case "recording_status":
      return null;
    case "autostart_status":
      return { enabled: true, registered: true, current_path: true, blocked_by_windows: false };
    case "recording_permission":
      return { active: false, member: false };
    case "start_recording":
      return Promise.reject("access_denied");
    case "list_sessions":
      return sessions;
    case "load_session":
      return {
        record: session,
        checks: [
          {
            id: "pcie_load:NVIDIA GeForce RTX 5070",
            title: "PCIe speed under load — NVIDIA GeForce RTX 5070",
            status: "Info",
            summary: "While the game ran, the GPU linked at PCIe gen 4 instead of gen 5.",
            why: "",
            evidence: [],
            actions: [{ kind: "Steps", text: "Many motherboards and CPUs only support PCIe gen 4, and then nothing is wrong. If yours supports gen 5, check the BIOS PCIe slot setting (Auto or Gen5) and that the card is in the CPU-connected top slot." }],
          },
        ],
      };
    case "take_notices":
      return [];
    default:
      return null;
  }
}
