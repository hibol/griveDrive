// Which screen is shown. Small enough not to need vue-router.
import { reactive } from "vue";

export type View = "dashboard" | "editor" | "wizard" | "journal" | "settings";

export const route = reactive<{ view: View; jobId: string | null }>({
  view: "dashboard",
  jobId: null,
});

export function go(view: View, jobId: string | null = null) {
  route.view = view;
  route.jobId = jobId;
}

/** Names sent by the tray menu (`navigate` event, `take_pending_view`). */
export function goByName(name: string) {
  if (name === "journal" || name === "settings" || name === "dashboard") go(name);
}

/** Small flags that outlive a screen. */
export const flags = { wizardDismissed: false };

/** Errors and warnings appear at the top of a screen: bring them into view. */
export function showTop() {
  window.scrollTo({ top: 0, behavior: "smooth" });
}
