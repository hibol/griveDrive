// The rules of the exclusion tree, as plain functions (no Vue here).
//
// `excluded` is the list stored in config.toml (`exclude.paths`): folders
// relative to the source, written like "/Videos/raw". We only ever *exclude*;
// a folder that is not listed is backed up, which is also what makes a folder
// created later part of the backup (SPEC.md, acceptance criterion 4).

export type NodeState =
  /** Backed up, nothing below it is excluded. */
  | "included"
  /** Listed itself. */
  | "excluded"
  /** Under an excluded folder: excluded too, and cannot be re-included. */
  | "inherited"
  /** Backed up, but something below it is excluded. */
  | "partial";

/** `"a//b/"` becomes `"/a/b"`. The root is the empty string. */
export function normalize(path: string): string {
  const parts = path.split("/").filter((part) => part !== "");
  return parts.length === 0 ? "" : "/" + parts.join("/");
}

export function child(parent: string, name: string): string {
  return normalize(`${parent}/${name}`);
}

function isUnder(path: string, ancestor: string): boolean {
  return path.startsWith(ancestor + "/");
}

export function nodeState(excluded: string[], path: string): NodeState {
  const here = normalize(path);
  const list = excluded.map(normalize);
  if (list.includes(here)) return "excluded";
  if (list.some((entry) => isUnder(here, entry))) return "inherited";
  if (list.some((entry) => isUnder(entry, here))) return "partial";
  return "included";
}

/**
 * Click on a folder's box. Returns the new list (the input is not changed).
 * - included or partial: exclude it, and drop the now redundant entries below it;
 * - excluded: include it again;
 * - inherited: nothing (the box is disabled; the parent decides).
 */
export function toggle(excluded: string[], path: string): string[] {
  const here = normalize(path);
  const list = excluded.map(normalize);
  switch (nodeState(list, here)) {
    case "excluded":
      return list.filter((entry) => entry !== here);
    case "inherited":
      return list;
    default:
      return [...list.filter((entry) => !isUnder(entry, here)), here].sort();
  }
}
