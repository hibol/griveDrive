// Mirrors what the Rust side sends (crates/core/src/overview.rs and
// src-tauri/src/snapshot.rs). Keep both in sync by hand: the shapes are small.

export type RunState =
  | "idle"
  | "running"
  | "ok"
  | "warning"
  | "error"
  | "paused"
  | "offline"
  | "quota_deferred"
  | "interrupted";

export type IconKind = "ok" | "running" | "warning" | "error" | "paused";

export type ErrorKindName =
  | "source_unavailable"
  | "rclone_unavailable"
  | "remote_config"
  | "token_expired"
  | "max_delete"
  | "rclone"
  | "internal";

export interface ActiveFile {
  name: string;
  bytes: number;
  /** 0 when rclone does not know the size yet. */
  size: number;
}

export interface Progress {
  bytes: number;
  total_bytes: number;
  files: number;
  total_files: number;
  speed_bps: number;
  eta_s: number | null;
  /** Files being transferred right now (a few at most). */
  active: ActiveFile[];
}

export interface LastResult {
  state: RunState;
  finished_at: string;
  transferred_files: number;
  errors: number;
}

export interface JobOverview {
  id: string;
  name: string;
  state: RunState;
  enabled: boolean;
  paused: boolean;
  started_at: string | null;
  finished_at: string | null;
  next_run: string | null;
  progress: Progress | null;
  last_result: LastResult | null;
  last_error: { kind: ErrorKindName; message: string } | null;
}

export interface Overview {
  icon: IconKind;
  jobs: JobOverview[];
  running: number;
  errors: number;
  warnings: number;
}

export type Language = "en" | "fr";

export interface RemoteInfo {
  name: string;
  kind: string;
}

/** Everything the window needs, sent by the Rust side. */
export interface Snapshot {
  language: Language;
  autostart: boolean;
  remotes: RemoteInfo[];
  overview: Overview;
  /** Set when config.toml cannot be read: the window shows it. */
  config_error: string | null;
}

// ---- Jobs (crates/core/src/jobs.rs). Same names as in config.toml.

export type Mode = "copy" | "sync";
/** French words on purpose: that is what config.toml contains. */
export type Profile = "prudent" | "normal" | "rapide";
export type Frequency = "daily" | "weekly";
export type Weekday = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";

export interface Schedule {
  frequency: Frequency;
  time: string;
  weekday: Weekday | null;
  ac_power_only: boolean;
  skip_on_metered: boolean;
}

export interface Exclude {
  paths: string[];
  global_patterns: string[];
  marker_file: string;
  exclude_caches: boolean;
}

export interface Job {
  id: string;
  name: string;
  source: string;
  remote: string;
  destination: string;
  mode: Mode;
  enabled: boolean;
  paused: boolean;
  profile: Profile;
  max_delete: number;
  schedule: Schedule;
  exclude: Exclude;
}

// ---- Folders

export type AutoExclusion = "marker" | "cache_tag" | "pattern";

export interface SourceDir {
  name: string;
  auto_excluded: AutoExclusion | null;
}

export interface SizeEstimate {
  bytes: number;
  files: number;
  complete: boolean;
}

// ---- Preview

export interface PreviewSample {
  action: string;
  object: string;
}

export interface Preview {
  status: "done" | "offline" | "failed";
  would_copy_files: number;
  would_copy_bytes: number;
  would_delete_files: number;
  samples: PreviewSample[];
  file_errors: number;
  error: { kind: ErrorKindName; message: string } | null;
}

// ---- Journal

export interface RunRecord {
  job_id: string;
  started_at: string;
  dry_run: boolean;
  state: RunState;
  exit_code: number | null;
  transferred_files: number;
  file_errors: number;
}

export interface RunDetail {
  record: RunRecord;
  command: string | null;
  file_issues: { object: string; message: string }[];
  messages: string[];
  report: string;
}

// ---- Settings and sign-in

export interface RcloneInfo {
  status: "ready" | "not_found" | "too_old" | "unusable";
  path: string | null;
  version: string | null;
  message: string | null;
}

export interface RcloneSettings {
  info: RcloneInfo;
  configured_path: string | null;
}

export interface ClientInput {
  json?: string;
  client_id?: string;
  client_secret?: string;
}

export interface ConnectFinished {
  result: "connected" | "token_expired" | "failed" | "cancelled";
  message: string | null;
}

/** What a failed command rejects with (src-tauri/src/api_error.rs). */
export interface ApiError {
  kind: "token_expired" | "rclone_missing" | "error";
  message: string;
}

export interface SavedJob {
  job: Job;
  /** Set when the configuration is saved but the timer could not be installed. */
  schedule_error: string | null;
}
