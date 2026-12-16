// Folder sizes are computed one folder at a time on the Rust side, and each
// can take seconds on a big disk. This queue lets at most two run at once and
// remembers the answers, so opening and closing a folder costs nothing more.
import { dirSize } from "../api";
import type { SizeEstimate } from "../types";

const MAX_AT_ONCE = 2;
const cache = new Map<string, Promise<SizeEstimate>>();
const waiting: (() => void)[] = [];
let running = 0;

function pump() {
  while (running < MAX_AT_ONCE && waiting.length > 0) {
    running += 1;
    waiting.shift()?.();
  }
}

export function estimateSize(source: string, relative: string): Promise<SizeEstimate> {
  const key = `${source}\u0000${relative}`;
  const known = cache.get(key);
  if (known) return known;
  const promise = new Promise<SizeEstimate>((resolve, reject) => {
    waiting.push(() => {
      dirSize(source, relative)
        .then(resolve, reject)
        .finally(() => {
          running -= 1;
          pump();
        });
    });
  });
  // A failure is not remembered: the next request tries again.
  promise.catch(() => cache.delete(key));
  cache.set(key, promise);
  pump();
  return promise;
}

/** Forget everything (the source folder changed). */
export function resetSizes() {
  cache.clear();
}
