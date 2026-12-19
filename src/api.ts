// The only file that talks to the Rust side. Components never call
// `invoke` themselves, which keeps the list of commands in one place.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ApiError,
  ClientInput,
  ConnectFinished,
  Exclude,
  Job,
  Language,
  Preview,
  RcloneInfo,
  RcloneSettings,
  RunDetail,
  RunRecord,
  SavedJob,
  SizeEstimate,
  Snapshot,
  SourceDir,
} from "./types";

// ---- Overview and settings
export const getSnapshot = () => invoke<Snapshot>("get_snapshot");
export const takePendingView = () => invoke<string | null>("take_pending_view");
export const setLanguage = (language: Language) => invoke<void>("set_language", { language });
export const setAutostart = (enabled: boolean) => invoke<void>("set_autostart", { enabled });
export const setRclonePath = (path: string | null) =>
  invoke<RcloneInfo>("set_rclone_path", { path });
export const getRcloneSettings = () => invoke<RcloneSettings>("get_rclone_settings");

// ---- Jobs
export const getJob = (jobId: string) => invoke<Job>("get_job", { jobId });
export const newJob = () => invoke<Job>("new_job");
export const saveJob = (job: Job) => invoke<SavedJob>("save_job", { job });
export const deleteJob = (jobId: string) => invoke<void>("delete_job", { jobId });
export const setJobPaused = (jobId: string, paused: boolean) =>
  invoke<void>("set_job_paused", { jobId, paused });
export const runJobNow = (jobId: string) => invoke<void>("run_job_now", { jobId });
export const stopJob = (jobId: string) => invoke<void>("stop_job", { jobId });
export const previewJob = (job: Job) => invoke<Preview>("preview_job", { job });
export const jobCommand = (job: Job) => invoke<string>("job_command", { job });

// ---- Folders
export const homeDir = () => invoke<string>("home_dir");
export const listLocalDirs = (path: string) => invoke<string[]>("list_local_dirs", { path });
export const listSourceDirs = (source: string, relative: string, exclude: Exclude) =>
  invoke<SourceDir[]>("list_source_dirs", { source, relative, exclude });
export const dirSize = (source: string, relative: string) =>
  invoke<SizeEstimate>("dir_size", { source, relative });
export const listRemoteDirs = (remote: string, path: string) =>
  invoke<string[]>("list_remote_dirs", { remote, path });

// ---- Journal
export const listRuns = (jobId: string | null) => invoke<RunRecord[]>("list_runs", { jobId });
export const runDetail = (jobId: string, startedAt: string) =>
  invoke<RunDetail | null>("run_detail", { jobId, startedAt });

// ---- Google
export const checkConnection = (remote: string) => invoke<string>("check_connection", { remote });
export const startConnect = (remote: string, client: ClientInput | null) =>
  invoke<void>("start_connect", { remote, client });
export const cancelConnect = () => invoke<void>("cancel_connect");

// ---- Events from Rust
/** Called each time the Rust side sees a change (status, config, language...). */
export const onSnapshot = (handler: (snapshot: Snapshot) => void): Promise<UnlistenFn> =>
  listen<Snapshot>("snapshot-changed", (event) => handler(event.payload));
export const onNavigate = (handler: (view: string) => void): Promise<UnlistenFn> =>
  listen<string>("navigate", (event) => handler(event.payload));
export const onConnectUrl = (handler: (url: string) => void): Promise<UnlistenFn> =>
  listen<{ url: string }>("connect-url", (event) => handler(event.payload.url));
export const onConnectFinished = (handler: (result: ConnectFinished) => void): Promise<UnlistenFn> =>
  listen<ConnectFinished>("connect-finished", (event) => handler(event.payload));

/** A rejected command gives `{kind, message}`; anything else is turned into text. */
export function describeError(error: unknown): ApiError {
  if (error && typeof error === "object" && "message" in error) {
    const { kind, message } = error as ApiError;
    return { kind: kind ?? "error", message: String(message) };
  }
  return { kind: "error", message: String(error) };
}
