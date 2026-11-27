// App-wide live state: the active session, the running recording, and notices from the backend.

import { api, onEvent } from "./api";
import type { RecordingStatus, SessionStatus } from "./types";

export const live = $state({
  session: null as SessionStatus | null,
  recording: null as RecordingStatus | null,
  notices: [] as string[],
  /** Bumped when a recording is saved, so the Stutter page reloads its list. */
  recordedTick: 0,
  /** Bumped when settings change outside the Session page (tray menu). */
  settingsTick: 0,
});

export async function refreshLive() {
  const [session, recording, notices] = await Promise.all([api.sessionStatus(), api.recordingStatus(), api.takeNotices()]);
  live.session = session;
  live.recording = recording;
  if (notices.length) live.notices = [...live.notices, ...notices];
}

export async function startLive() {
  await refreshLive();
  await onEvent("session-changed", refreshLive);
  await onEvent("recording-changed", refreshLive);
  await onEvent("notice", refreshLive);
  await onEvent("session-recorded", () => {
    live.recordedTick++;
    refreshLive();
  });
  await onEvent("settings-changed", () => live.settingsTick++);
  window.addEventListener("focus", refreshLive);
}

export const dismissNotice = (i: number) => {
  live.notices = live.notices.filter((_, j) => j !== i);
};

export function formatWhen(unix: number): string {
  return new Date(unix * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function formatDuration(seconds: number): string {
  const s = Math.round(seconds);
  const m = Math.floor(s / 60);
  return m ? `${m} min ${s % 60} s` : `${s} s`;
}
