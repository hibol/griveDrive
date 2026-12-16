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

export interface Progress {
  bytes: number;
  total_bytes: number;
  files: number;
  total_files: number;
  speed_bps: number;
  eta_s: number | null;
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

/** Everything the window needs, sent by the Rust side. */
export interface Snapshot {
  language: Language;
  autostart: boolean;
  overview: Overview;
  /** Set when config.toml cannot be read: the window shows it. */
  config_error: string | null;
}
