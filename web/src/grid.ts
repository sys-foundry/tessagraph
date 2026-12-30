/** v0.1.9 — Grid View logic extracted from the store (tested in
 * Vitest without mounting): scope, filters, statement/UID, readonly
 * lock, afteredit (mirror + PENDING). */
import { store, pushEdit, pushAttr, applyLocal, uidOf } from "./store";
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

export function gridRows(): GridRow[] {
  return store.items
    .filter(
      (i) =>
        (store.gridScope === "all" || i.doc === store.docId) &&
        (!store.statusFilter || i.status === store.statusFilter) &&
        (!store.kindFilter || i.kind === store.kindFilter),
    )
    .map((i) => ({
      ...i,
      readonly: i.readonly ?? false,
      uid: uidOf(i.id),
      statement: store.bodies[i.id] ?? "",
      rationale: i.attrs?.rationale ?? "",
    }));
}

/** Grid afteredit: local mirror + PENDING queue; returns `false`
 * if the row is locked (readonly, tabular item) or unknown.
 * statement -> body_md, rationale -> attrs, other scalar fields. */
export function gridAfterEdit(e: { val: string; prop?: string; rowIndex?: number }): boolean {
  if (e.prop === undefined || e.rowIndex === undefined) return false;
  const item = gridRows()[e.rowIndex];
  if (!item || item.readonly) return false;
  if (e.prop === "statement") {
    store.bodies[item.id] = e.val;
    pushEdit(item.id, "body_md", e.val, item.revision);
  } else if (e.prop === "rationale") {
    pushAttr(item.id, { rationale: e.val });
  } else {
    applyLocal(item.id, e.prop, e.val);
    pushEdit(item.id, e.prop, e.val, item.revision);
  }
  return true;
}
