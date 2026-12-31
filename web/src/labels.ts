/** Words shown for the identifiers of the files. */
import { store } from "./store";

/** `in_review` -> "In review". */
export function humanise(id: string): string {
  const text = id.replaceAll("_", " ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** Name of a relation, as the project calls it. */
export function relLabel(rel: string): string {
  return store.linkRels.find((r) => r.rel === rel)?.label || humanise(rel);
}

/** Name of an item type, as the project calls it. */
export function kindLabel(kind: string): string {
  return store.boot?.kinds.find((k) => k.kind === kind)?.label ?? humanise(kind);
}

/** "1 item", "3 items". */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}
