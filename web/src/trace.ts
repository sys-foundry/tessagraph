/** What each item of a type is linked to, by type of the other end. */
import type { ItemDto, LinkRelDto } from "./api";

export interface TraceRow {
  item: ItemDto;
  /** For each column, the items at the other end, whoever carries the link. */
  linked: Map<string, ItemDto[]>;
  complete: boolean;
}

/** The types that an item of this type is expected to be linked to: those that
 * its own relations lead to. Without any, those whose relations lead to it. */
export function traceColumns(kind: string, rels: LinkRelDto[]): string[] {
  const out = rels.filter((r) => r.from === kind && r.to !== kind).map((r) => r.to);
  const into = rels.filter((r) => r.to === kind && r.from !== kind).map((r) => r.from);
  return [...new Set(out.length ? out : into)].filter(Boolean);
}

export function traceRows(kind: string, items: ItemDto[], columns: string[]): TraceRow[] {
  const byId = new Map(items.map((i) => [i.id, i]));
  const ends = new Map<string, Set<string>>();
  const join = (a: string, b: string): void => {
    const known = ends.get(a);
    if (known) known.add(b);
    else ends.set(a, new Set([b]));
  };
  for (const i of items)
    for (const l of i.links ?? []) {
      join(i.id, l.to);
      join(l.to, i.id);
    }
  return items
    .filter((i) => i.kind === kind)
    .map((item) => {
      const others = [...(ends.get(item.id) ?? [])].map((id) => byId.get(id)).filter((i) => i !== undefined);
      const linked = new Map(columns.map((c) => [c, others.filter((o) => o.kind === c)]));
      return { item, linked, complete: columns.every((c) => (linked.get(c)?.length ?? 0) > 0) };
    });
}
