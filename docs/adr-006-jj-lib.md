# ADR-006 — jj-lib : évalué, non adopté comme moteur par défaut

**Statut** : accepté · complète ADR-005 · concerne l'accès au VCS, pas le stockage

---

## La question

Tessagraph délègue l'historique à git/jj. Aujourd'hui, il le fait en **lançant la
commande** (`Command::new("jj")`). `jj-lib` permettrait de faire la même chose **en
processus**, sans binaire externe ni analyse de sortie. Faut-il basculer ?

## Ce qui a été mesuré, et non supposé

Évaluation réelle sur cette machine (spike compilé puis jeté) :

| Mesure | Valeur |
|---|---|
| Version évaluée | `jj-lib` 0.47.1 (Apache-2.0), publiée le 2026-11-05 |
| Rust requis par la crate | 1.97.1 — notre chaîne est 1.100.1, compatible |
| Packages ajoutés à l'arbre | **228** (contre 141 aujourd'hui) |
| Temps de compilation (release, depuis zéro) | **3 min 01 s** |
| Résultat | **compile**, mais la première API essayée n'existe pas |

Le dernier point n'est pas un détail. La [documentation d'architecture de jj](https://docs.jj-vcs.dev/latest/technical/architecture/)
l'annonce elle-même :

> A lot of thought has gone into making the library crate's API easy to use, but
> not much has gone into "details" such as which collection types are used, or
> which symbols are exposed in the API.

Et ça s'est vérifié immédiatement : `StoreFactories::default()` n'existe pas dans
0.47.1 — c'est `StoreFactories::empty()`. Une API qui se réorganise entre deux
versions mineures est une API qui casse les builds sans préavis.

## Le fait décisif : la surface nécessaire est minuscule

Tout ce qu'Tessagraph demande au VCS tient en **deux opérations** :

1. révision courante + arbre sale → sert à `baseline create` ;
2. restaurer des chemins depuis une révision → sert à `baseline restore`.

Le reste (branches, revues, fusions, `describe`, diff) n'est jamais appelé : c'est
l'utilisateur qui le fait avec son outil, et c'est précisément ce que veut
ADR-005 (« la revue est un diff »).

## La décision

**On garde la ligne de commande comme implémentation par défaut, et on introduit
un point de couture** — `tessagraph_core::vcs::Backend`, avec ses deux méthodes
`capture` et `restore`. Conséquences :

- aucun paquet ajouté, aucun coût de compilation, `cargo audit` inchangé ;
- Tessagraph fonctionne avec **n'importe quelle version de jj ou git installée** —
  c'est l'utilisateur qui choisit son binaire, y compris une version patchée par
  sa distribution ;
- un moteur en processus pourra être ajouté **derrière le même trait**, sans
  toucher au reste du code.

## Quand rebasculer vers `jj-lib`

Trois conditions cumulatives, à revérifier avant toute adoption :

1. jj-lib publie une **garantie de stabilité d'API** (ou nous nous engageons à
   suivre ses ruptures à chaque version mineure) ;
2. le besoin dépasse deux opérations — par exemple un `--watch` sur l'op log, ou
   la lecture de métadonnées par changement sans `jj log` ;
3. le coût mesuré (228 paquets, 3 min) reste acceptable pour les utilisateurs, ou
   le moteur devient une **feature optionnelle** (`--features jj-lib`) qui ne
   pénalise pas le build par défaut.

Tant que ces trois conditions ne sont pas réunies, ajouter 228 paquets et 3 minutes
de compilation pour éviter deux `Command::new` serait un mauvais échange.

## Ce que cette décision coûte

- Si jj-lib devient la voie normale, il faudra réécrire `vcs.rs` (une trentaine de
  lignes) : c'est le prix, et il est faible.
- Tant qu'on passe par la CLI, une erreur de l'outil se lit dans `stderr` et non
  dans un type d'erreur : `restore` renvoie le message brut, ce qui est suffisant
  pour un diagnostic utilisateur.

## Vérification

`crates/tessagraph-core/tests/vcs_backend.rs` crée un vrai dépôt git et exerce le
point de couture : détection, capture d'une révision, détection d'un arbre sale,
restauration d'un fichier modifié. Si ce test passe, le contrat que devra
respecter un futur moteur `jj-lib` est explicite.
