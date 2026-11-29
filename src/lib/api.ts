// Typed wrappers around FrameDoctor's Tauri commands. In `npm run dev` outside the app
// (a plain browser), calls return sample data so the pages can be previewed.

import type {
  AppChoice,
  AutostartStatus,
  Change,
  CheckResult,
  Game,
  RecordingPermission,
  RecordingStatus,
  SessionRecord,
  SessionStatus,
  SessionSummary,
  Settings,
  UndoOutcome,
} from "./types";

const inApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (inApp) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<T>(cmd, args);
  }
  if (import.meta.env.DEV) {
    const { mock } = await import("./mock");
    return mock(cmd, args) as T;
  }
  throw new Error("FrameDoctor's background service isn't available.");
}

/** Subscribes to a backend event; returns an unsubscribe function. */
export async function onEvent(name: string, handler: () => void): Promise<() => void> {
  if (!inApp) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen(name, handler);
}

export const api = {
  runHealthCheck: () => call<CheckResult[]>("run_health_check"),
  applyFix: (resultId: string, actionIndex: number) => call<Change>("apply_fix", { resultId, actionIndex }),
  listChanges: () => call<Change[]>("list_changes"),
  undoChange: (id: number, force: boolean) => call<UndoOutcome>("undo_change", { id, force }),
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<void>("save_settings", { settings }),
  listGames: () => call<Game[]>("list_games"),
  runningApps: () => call<AppChoice[]>("running_apps"),
  sessionStatus: () => call<SessionStatus | null>("session_status"),
  endSession: () => call<void>("end_session"),
  recordingStatus: () => call<RecordingStatus | null>("recording_status"),
  startRecording: (elevated: boolean) => call<void>("start_recording", { elevated }),
  stopRecording: () => call<SessionSummary>("stop_recording"),
  recordingPermission: () => call<RecordingPermission>("recording_permission"),
  allowRecording: (enable: boolean) => call<Change>("allow_recording", { enable }),
  listSessions: () => call<SessionSummary[]>("list_sessions"),
  loadSession: (id: string) => call<{ record: SessionRecord; checks: CheckResult[] }>("load_session", { id }),
  takeNotices: () => call<string[]>("take_notices"),
  autostartStatus: () => call<AutostartStatus>("autostart_status"),
};

/** Error text from a rejected command. */
export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
