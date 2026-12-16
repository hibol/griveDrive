// The current snapshot, shared by every screen. The Rust side is the source
// of truth: this only keeps the last copy it sent.
import { computed, ref } from "vue";
import { getSnapshot, onSnapshot } from "./api";
import type { Snapshot } from "./types";

export const snapshot = ref<Snapshot | null>(null);
export const jobs = computed(() => snapshot.value?.overview.jobs ?? []);
export const driveRemotes = computed(
  () => snapshot.value?.remotes.filter((remote) => remote.kind === "drive") ?? [],
);

export async function startStore(): Promise<() => void> {
  const stop = await onSnapshot((next) => (snapshot.value = next));
  snapshot.value = await getSnapshot();
  return stop;
}
