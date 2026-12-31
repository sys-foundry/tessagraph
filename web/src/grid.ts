/** v0.1.9 — Grid View logic extracted from the store (tested in
 * Vitest without mounting): scope, filters, statement/UID, readonly
 * lock, afteredit (mirror + PENDING). */
import { store, editField, pushAttr, docHolds, staleBody, uidOf } from "./store";
import type { ItemDto } from "./api";

/** v0.1.9 — Grid View row (logic extracted from the component so it can
 * be unit-tested in Vitest): scope (current document / all),
 * status/kind filters, statement = real body, composite UID. */
export interface GridRow extends ItemDto {
  statement: string;
  rationale: string;
  uid: string;
  readonly: boolean;
}

export function gridRows(docId: string = store.docId): GridRow[] {
  return store.items
    .filter(
      (i) =>
        (store.gridScope === "all" || docHolds(docId, i)) &&
        (!store.statusFilter || i.status === store.statusFilter) &&
        (!store.kindFilter || i.kind === store.kindFilter),
    )
    .sort((a, b) => (a.id < b.id ? -1 : 1))
    .map((i) => ({
      ...i,
      readonly: i.readonly ?? false,
      uid: uidOf(i.id),
      statement: store.bodies[i.id] ?? "",
      rationale: i.attrs?.rationale ?? "",
    }));
}

/** What RevoGrid says after an edit: one cell, or a range (paste, fill)
 * given as the changed values by row. */
export interface GridEdit {
  val?: unknown;
  prop?: string;
  rowIndex?: number;
  model?: { id?: string };
  data?: Record<number, Record<string, unknown>>;
  models?: Record<number, { id?: string } | undefined>;
}

/** Local mirror + PENDING queue for one cell; `false` when it is locked.
 * statement -> body_md, rationale -> attrs, other scalar fields. */
function editCell(row: GridRow | undefined, prop: string, value: string): boolean {
  if (!row || row.readonly) return false;
  if (prop === "rationale") return pushAttr(row.id, { rationale: value });
  if (prop === "statement") {
    const item = store.items.find((i) => i.id === row.id);
    if (!item || staleBody(item)) {
      store.status = `The statement of ${row.id} is still loading`;
      return false;
    }
    return editField(row.id, "body_md", value);
  }
  if (!["title", "status", "section"].includes(prop)) return false;
  const statuses = store.boot?.statuses ?? [];
  if (prop === "status" && statuses.length && !statuses.includes(value)) {
    store.status = `Unknown status "${value}" (expected: ${statuses.join(", ")})`;
    return false;
  }
  return editField(row.id, prop, value);
}

/** Grid afteredit, cell or range. The rows are found by id, because the grid
 * may be sorted. Returns `false` if a cell was refused: the caller then shows
 * the rows again, since the grid has already drawn the typed value. */
export function gridAfterEdit(e: GridEdit, docId: string = store.docId): boolean {
  const rows = gridRows(docId);
  const find = (index: number, model?: { id?: string }): GridRow | undefined =>
    model?.id ? rows.find((r) => r.id === model.id) : rows[index];
  if (e.data) {
    let taken = true;
    for (const [index, values] of Object.entries(e.data)) {
      const row = find(Number(index), e.models?.[Number(index)]);
      for (const [prop, value] of Object.entries(values)) {
        taken = editCell(row, prop, String(value ?? "")) && taken;
      }
    }
    return taken;
  }
  if (e.prop === undefined || e.rowIndex === undefined) return false;
  return editCell(find(e.rowIndex, e.model), e.prop, String(e.val ?? ""));
}
