/** v0.1.9 — logique de la Vue Grille extraite du store (testée dans
 * Vitest sans mounting) : périmètre, filtres, statement/UID, verrou
 * readonly, afteredit (miroir + PENDING). */
import { store, pushEdit, pushAttr, applyLocal, uidOf } from "./store";
import type { ItemDto } from "./api";

/** v0.1.9 — ligne de la Vue Grille (logique extraite du composant pour la
 * tester unitairement dans Vitest) : périmètre (Document courant / Tous),
 * filtres status/kind, statement = corps réel, UID composé. */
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

/** afteredit de la grille : miroir local + file PENDING ; renvoie `false`
 * si la ligne est verrouillée (readonly, objet tabulaire) ou inconnue.
 * statement → body_md, rationale → attrs, autres champs scalaires. */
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
