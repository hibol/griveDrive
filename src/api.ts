// The only file that talks to the Rust side. Components never call
// `invoke` themselves, which keeps the list of commands in one place.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Language, Snapshot } from "./types";

export const getSnapshot = () => invoke<Snapshot>("get_snapshot");
export const setLanguage = (language: Language) => invoke<void>("set_language", { language });
export const setAutostart = (enabled: boolean) => invoke<void>("set_autostart", { enabled });
export const runJobNow = (jobId: string) => invoke<void>("run_job_now", { jobId });

/** Called each time the Rust side sees a change (status, config, language...). */
export const onSnapshot = (handler: (snapshot: Snapshot) => void): Promise<UnlistenFn> =>
  listen<Snapshot>("snapshot-changed", (event) => handler(event.payload));
