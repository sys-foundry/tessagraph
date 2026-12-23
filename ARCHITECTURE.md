# Architecture — Tessagraph (0.1.16)

Ce document explique *pourquoi* le code est ainsi fait et où sont les limites.
Il est destiné à être relu avant toute contribution structurante.

## 1. Principe directeur

> Le dépôt est la base de données. Le VCS est l'historique. Rust tient les
> invariants. Typst tient la page. L'UI ne fait que refléter et écrire.

## 2. Les 7 crates

| Crate | Rôle |
|---|---|
| `tessagraph-core` | modèle `WorkItem` (Markdown + front-matter YAML), store `Project`, config typée, workflow, liens, xlsx, seal HMAC |
| `tessagraph-dto` | contrats serde partagés serveur ↔ frontend (miroir `web/src/api.ts`) |
| `tessagraph-index` | index dérivable SQLite + Tantivy (requêtes, recherche, pagination) |
| `tessagraph-layout` | folios ISO 5457 / cartouche 7200, A3/A4 |
| `tessagraph-typst` | modèles de document → Typst → PDF (document, schémas, redline, dossier) |
| `tessagraph-server` | HTTP `tiny_http`, routes `/api/...`, UI embarquée, baselines, redline, commentaires |
| `tessagraph-cli` | CLI clap (serve, render, export/import, check, gate…) |

Durcissement ANSSI (workspace lints) : `#![forbid(unsafe_code)]` partout,
`overflow-checks = true` en release, `unwrap/expect/panic/indexing_slicing`
en deny clippy (exceptions localisées justifiées), `cargo-deny` (licences
MIT-compatibles, advisories bloquantes).

## 3. Flux de données

```
items/*.md + tables/*.csv   (source de vérité, versionnée git)
        │  Project::load            ── cache Arc<Project> (0.1.16)
        ▼
   tessagraph-server  ──►  index SQLite/Tantivy (dérivable, reconstruit au boot)
        │                        ▲ requêtes paginées / recherche / GET par id (O(log n))
        ▼
   routes /api/p/<id>/...     ──►  UI Vue 3 (bundle Vite embarqué dans le binaire)
```

- **Lectures** : servies depuis le cache projet (`cached_project`) — le
  re-parse complet de l'arborescence (~360 ms à 20 000 objets) n'est plus payé
  par requête ; `GET /item/<id>` interroge l'index SQL par égalité d'identifiant.
- **Écritures** : file PENDING côté UI (dédoublonnée, vidée par `Ctrl+S`) →
  PATCH par objet (rebase de `base_revision`) → fichiers Markdown réécrits →
  invalidation du cache (`serve_registry` après tout POST/PATCH/PUT/DELETE).
- **Index et recherche** : reconstruits au démarrage, mis à jour à chaque
  écriture — jamais la source de vérité (supprimables à volonté).

## 4. Multi-projets (ProjectRegistry)

`serve --projects-dir <dir>` construit une `Registry` (un `App` par projet) ;
`resolve_request` réécrit `/api/p/<id>/...` vers le projet cible, les URL non
scopées restent routées vers le projet par défaut. Les routes de niveau
registre (`/api/projects`) ne sont jamais scopées.

## 5. Frontend embarqué (web/)

Vue 3 + Vite + TypeScript strict + Tailwind v4 + TipTap 3 + RevoGrid.
`scripts/build-web.sh` produit le bundle (vue-tsc + Vite) embarqué à la
compilation dans `tessagraph-server` — zéro ressource externe au runtime
(CSP strict, aucune requête hors origine). L'état applicatif vit dans un
store réactif unique (`web/src/store.ts`) : toute mutation passe par la file
PENDING, le miroir Document ↔ Grille est immédiat.

## 6. Limites assumées

- Le cache projet est invalidé globalement après écriture (re-parse au prochain
  accès) : un `Project::load` incrémental serait l'étape suivante.
- Les corps hors document courant ne sont pas préchargés dans la grille
  (un GET par objet sur 20 000 serait prohibitif).
- La valeur probante réglementaire (signature qualifiée, horodatage tiers)
  reste hors périmètre.
