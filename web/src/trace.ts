/** What each item of a type is linked to, by type of the other end. */
import type { LinkRelDto } from "./api";

/** The types that an item of this type is expected to be linked to: those that
 * its own relations lead to. Without any, those whose relations lead to it. */
export function traceColumns(kind: string, rels: LinkRelDto[]): string[] {
  // An end open to any type is empty: it names no column.
  const out = rels.filter((r) => r.from === kind && r.to && r.to !== kind).map((r) => r.to);
  const into = rels.filter((r) => r.to === kind && r.from && r.from !== kind).map((r) => r.from);
  return [...new Set(out.length ? out : into)];
}
