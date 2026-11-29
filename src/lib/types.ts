// Mirrors the Rust serde shapes exactly (enum tags are `kind`).

export type Status = "Ok" | "Warn" | "Info" | "Manual" | "Error";

export type Setting = { kind: string; [field: string]: unknown };

export type Action = { kind: "Fix"; label: string; after: Setting } | { kind: "Steps"; text: string };

export interface CheckResult {
  id: string;
  title: string;
  status: Status;
  summary: string;
  why: string;
  evidence: string[];
  actions: Action[];
}

export type Source = { kind: "Health"; check: string } | { kind: "Session"; game: string } | { kind: "App" };

export type ChangeStatus =
  | { kind: "Pending" }
  | { kind: "Applied" }
  | { kind: "Undone" }
  | { kind: "Restored" }
  | { kind: "Failed"; error: string };

export interface Change {
  id: number;
  time: number;
  source: Source;
  title: string;
  before: Setting;
  after: Setting;
  status: ChangeStatus;
}

export type UndoOutcome = { kind: "Undone" } | { kind: "Conflict"; current: Setting };

export interface AppRef {
  exe_name: string;
  exe: string | null;
}

export interface Profile {
  raise_power_plan: boolean;
  close_apps: AppRef[];
  record: boolean;
}

export interface GameOverride {
  enabled: boolean;
  profile: Profile | null;
}

export interface KnownGame {
  name: string;
  exe: string;
  install_dir: string;
}

export interface Settings {
  session_mode: boolean;
  default_profile: Profile;
  overrides: Record<string, GameOverride>;
  user_paths: string[];
  known_games: KnownGame[];
  autostart: boolean;
}

export type Launcher = "Steam" | "Epic" | "Gog" | "Xbox" | "User";

export interface Game {
  name: string;
  install_dir: string;
  exe: string | null;
  launcher: Launcher;
}

export interface AppChoice {
  exe_name: string;
  exe: string;
  has_windows: boolean;
  closeable: boolean;
  launcher: boolean;
}

export interface SessionStatus {
  game: string;
  pid: number;
  started_unix: number;
  changes: string[];
  notes: string[];
  recording: boolean;
  in_focus: boolean;
}

export interface RecordingStatus {
  game: string;
  started_unix: number;
}

export interface AutostartStatus {
  enabled: boolean;
  registered: boolean;
  current_path: boolean;
  blocked_by_windows: boolean;
}

export interface RecordingPermission {
  active: boolean;
  member: boolean;
}

export interface SessionSummary {
  id: string;
  game: string;
  started_unix: number;
  duration_s: number;
  avg_fps: number;
  low1_fps: number;
  spikes: number;
}

export interface PcieLink {
  gpu: string;
  current_width: number;
  max_width: number;
  current_gen: number;
  max_gen: number;
}

export interface Frame {
  t_ms: number;
  frame_ms: number;
}

export type CauseKind =
  | "WindowsUpdate"
  | "Antivirus"
  | "Sync"
  | "Indexer"
  | "OtherProcess"
  | "MemoryPressure"
  | "GameItself"
  | "NoneFound";

export interface Cause {
  kind: CauseKind;
  process: string | null;
  evidence: string;
  score: number;
}

export interface Spike {
  t_ms: number;
  frame_ms: number;
  baseline_ms: number;
  causes: Cause[];
}

export interface Summary {
  frames: number;
  duration_s: number;
  avg_fps: number;
  low1_fps: number;
  low01_fps: number;
  p99_ms: number;
  /** Frame generation was on: the figures above count real frames only. */
  frame_generation?: boolean;
  /** Every frame shown, generated ones included. */
  presented_fps?: number;
}

export interface Offender {
  name: string;
  spikes: number;
}

export interface SessionRecord {
  meta: {
    id: string;
    game: string;
    exe: string;
    started_unix: number;
    duration_s: number;
    game_luid: number | null;
    pcie: PcieLink[];
    elevated: boolean;
  };
  frames: Frame[];
  samples: unknown[];
  analysis: { summary: Summary; spikes: Spike[]; offenders: Offender[] };
}
