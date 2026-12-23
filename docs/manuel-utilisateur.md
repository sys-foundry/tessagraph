# Tessagraph — manuel utilisateur (paquet Debian de test)

Version 1.47.0 · 10 décembre 2026 · destiné à l'évaluation du paquet `.deb`.

## 1. Installation

```bash
sudo dpkg -i tessagraph_1.47.0-1_amd64.deb
```

Le paquet installe :
- `/usr/bin/tessagraph` — le moteur (text-first ALM, serveur web intégré) ;
- `/usr/bin/typst` — le moteur de composition PDF, **embarqué** pour que le
  rendu fonctionne sans installation externe ;
- `/usr/share/doc/tessagraph/` — README, journal, illustrations ;
- `/usr/share/man/man1/tessagraph.1.gz` — page de manuel (`man tessagraph`).

Désinstallation : `sudo dpkg -r tessagraph`.

## 2. Démarrage rapide

```bash
# créer un projet de démonstration
tessagraph init mon-projet --key DEMO

# créer et relier deux exigences
tessagraph --root mon-projet new requirement "Premiere exigence"
tessagraph --root mon-projet link REQ-0002 derived_from REQ-0001

# lancer l'interface web
tessagraph serve --root mon-projet --port 8080
```

Ouvrir http://localhost:8080 dans un navigateur.

## 3. L'interface web

Trois vues : **Documents** (rendu paginé du document), **Table** (tableau
classique + grille type Excel), **Revue** (dossiers de discussion).

- **Barre gauche** : onglet *Artefacts* (liste filtrable) et *États*
  (répartition du workflow, filtres par état).
- **Panneau droit** : *Propriétés* de l'objet sélectionné — titre, état,
  responsable, contexte d'identifiant, attributs, **Rationale**, corps
  (Markdown) ; *Revue* (fils de discussion) ; *Historique* (révisions, diff).
- **Vue document** : sommaire cliquable ; chaque objet suit le gabarit
  d'affichage standard — `UID` + `révision` (lettre) + titre sur une ligne,
  statement justifié, `Rationale:` justifié, lignes `Covers:` et
  `Deviates from:` avec les UIDs des objets liés.
- **Édition sans clic** : cliquer le texte du statement ou du Rationale
  ouvre l'éditeur ; *Enregistrer* écrit sur le serveur (conflits par
  révision). L'immuabilité suit le workflow : les objets `draft` et
  `in_review` sont éditables, au-delà (`approved`, …) ils sont verrouillés.
- **Grille type Excel** (bouton *Grille*) : colonnes par défaut
  `UID`, `ID`, `Statement`, `Rationale`, `Couverture` ; édition directe des
  cellules ; panneau *Colonnes* pour afficher/masquer.

### Nomenclature
- **UID** (affiché partout) : `TYPE-CONTEXTE-N°`, ex. `REQ-MUT-0004` — le
  contexte d'identifiant est propre à l'objet (champ *Contexte* des
  propriétés) ;
- **ID** : `KEY-N°` du projet, ex. `SAN-0004` — même numéro que l'UID.

### Révision d'objet
La révision est un **attribut de l'objet** (souvent une lettre : A, B…),
affichée entre l'UID et le titre. L'incrément automatique au passage de
workflow est prévu pour une version ultérieure.

## 4. Rendu PDF

```bash
tessagraph render --all --root mon-projet -o mon-projet/out
```

Les PDF reprennent fidèlement le gabarit de la vue document (WYSIWYG) :
fiches insécables (un objet n'est jamais coupé entre deux pages), marges
standard, en-tête haut droit `numéro de document` / `REV X` /
`PAGE 001 / 00N` (3 chiffres), pied de page `export control` /
`info de contrôle` / `date-heure de génération`.

Personnalisation par document — `.tessagraph/docs/<ID>.yaml` :

```yaml
id: SRS
title: Software Requirements Specification
attrs:
  doc_number: DOC-SRS-001     # numéro affiché en haut à droite
  doc_rev: A                  # révision du document
  export_control: EXPORT CONTROLE
  confidentiality: DIFFUSION RESTREINTE
```

Ces attributs sont aussi éditables dans l'onglet *Schéma* de l'interface
(`GET/PUT /api/docspec/<id>`).

## 5. Dépannage

| Symptôme | Cause / remède |
|---|---|
| « address already in use » | le port est occupé — choisir un autre `--port` |
| `cannot run typst` | `typst` absent du PATH — le paquet l'installe dans `/usr/bin` ; sinon `export TESSAGRAPH_TYPST=/chemin/typst` |
| PDF non régénéré | les gabarits vivent dans `templates/` du projet ; après modification, relancer `render` |
| Rationale grisé / non éditable | l'objet n'est plus dans un état éditable (voir workflow) — le changer via la grille ou les propriétés |

## v1.47.0 — recherche globale et enregistrement unifié

**Recherche** : la barre *Rechercher* interroge le moteur plein-texte **Tantivy** : `terme`, `"expression exacte"`, `champ:valeur`, `AND`, `OR`, `NOT`/`-terme`, `x*`. Champs indexés : identifiants, titres, corps, attributs. Un clic sur un résultat ouvre l'objet ; Échap ou un clic extérieur referme.

**Enregistrement** : toute modification — vue document, panneau Propriétés, vue table (grille ou tableau natif) — alimente une file unique. Un seul bouton *Enregistrer* ou Ctrl+S écrit tout et rafraîchit les vues. Quitter un champ (clic hors du champ) n'enregistre pas.

## v1.48.0 — export PDF d'un document, décisions de revue

**Export PDF** : dans la vue document, la barre de mise en forme comporte un bouton *PDF* — il génère et télécharge le PDF du document courant (titre, sections, corps des objets), par le même mécanisme Typst que le dossier de revue.

**Décisions de revue** : dans le centre d'approbation, *Relu / Approuver / Refuser* préparent la décision (compteur « N modifs. en attente ») ; elle n'est enregistrée qu'avec *Enregistrer* ou Ctrl+S.

## v1.49.0 — synchronisation des vues

Après *Enregistrer* ou Ctrl+S, l'enregistrement est répercuté immédiatement dans l'autre vue : une saisie faite en vue table (grille Excel ou tableau) apparaît en vue document, et une saisie faite en vue document apparaît en vue table — l'état local est mis à jour au fil de la saisie, et la vue affichée se re-rend après enregistrement.

## v1.51.0 — traçabilité petgraph, poignées corrigées

**Traçabilité** : le panneau *Navigation* comporte une section *Traçabilité (petgraph)* — cycles de liens (composantes fortement connexes), orphelins (aucun lien entrant), analyse d'impact par identifiant (amont = qui dépend de l'objet, aval = ses dépendances, avec profondeurs), et repère des baselines existantes.

**Poignées** : une seule poignée par frontière de colonnes (le glissement près d'une bordure élargit la colonne de gauche) — l'échec de redimensionnement de *Navigation* en 1.50.0 venait de deux poignées superposées au même pixel.

## v1.53.0 — édition fiabilisée, un seul éditeur actif

Dans la vue document, cliquer un autre champ (statement ↔ Rationale) d'une même carte ferme l'éditeur ouvert et met sa saisie en file — auparavant le clic était ignoré. Un seul éditeur est actif à la fois ; l'éditeur affiche la valeur en attente s'il existe une modification non enregistrée.

## v1.54.0 — structure du document éditable, PDF réparé, titres unifiés

**Éditer la structure** : *+ Objet ▾* dans la barre de mise en forme ouvre un menu déroulant de types avec saisie du titre ; chaque carte propose « + insérer ici » pour placer un nouvel objet à ce point ; les cartes se glisser-déposent pour être réordonnées ou déplacées vers une autre section (déposez-les sur un titre de section). L'ordre est persisté (attribut `ord`, tri section → ord → id) et les déplacements passent par la file globale (Enregistrer/Ctrl+S).

**PDF** : le bouton *PDF* exporte désormais le document complet — sections, objets et images résolues depuis la racine du projet — ; les titres contenant `[`, `]`, `~` ne cassent plus la compilation ; en cas d'échec, l'erreur Typst est affichée.

**Titres de section** : les objets d'une même section s'affichent sous un titre unique (fusion par nom normalisé) — le doublage après modification est corrigé.

## v1.55.0 — titre éditable sur la carte, export PDF tolérant aux images manquantes

**Titre éditable** : cliquez sur le titre d'une carte dans la vue document pour l'éditer sur place (Entrée valide, Échap annule) — la modification passe par la file globale (Enregistrer/Ctrl+S).

**PDF** : une image référencée mais absente du disque n'échoue plus l'export (marqueur « ⚠ image manquante » dans le PDF) ; les erreurs Typst sont désormais portées dans la réponse HTTP au lieu d'un 500 silencieux.

## v1.57.0 — export PDF : parité avec la vue document, en-têtes/pieds de page

L'export PDF d'un document reprend la présentation du dossier de revue : **en-tête et pied de page sur chaque page** (textes issus du branding du projet, numéro de page à droite), un **sommaire** après le titre, et pour chaque objet : **statut, révision, rationale, attributs secondaires et liens** (Couvre / S'écarte de / autres relations) — la même information que la carte de la vue document. Une image référencée absente reste signalée par le marqueur « ⚠ image manquante » sans bloquer l'export.

## v1.58.0 — parité wysiwyg du PDF : pastilles à droite du titre, contexte exporté

Dans l'export PDF, le **statut** et la **révision** de chaque objet figurent en **pastilles à droite du titre** (mêmes couleurs que les pilules de la vue document) au lieu d'une ligne sous le titre ; le **contexte** de l'objet est repris dans le PDF.

## v1.60.0 — « + Section », doublons de titres corrigés, sommaire du PDF allégé, polices partagées

- **Nouvelle section** : bouton *+ Section* dans la barre de mise en forme de la vue document — donnez le nom de la section et le type du premier objet ; la section apparaît en fin de document.
- **Titres de section** : plus d'affichage en double (le nom de section n'est plus répété en sous-titre, ni dans le sommaire de la vue).
- **Titre d'objet** : le champ d'édition en place a un fond blanc lisible.
- **PDF** : le sommaire ne liste que le titre et les sections (ni objets, ni statuts) ; polices identiques à l'interface (Carlito / DejaVu Sans Mono, embarquées), identifiants composés en mono.

## v1.61.0 — « + Section » : la section est réellement créée
Le bouton *+ Section* pose désormais la section sur le nouvel objet (champ `section`), elle apparaît immédiatement en fin de document — le correctif 1.60 créait l'objet sans le rattacher à la nouvelle section.

## v1.66.0 — démarrage blindé, contexte dans le nom composé, ord masqué

- **Démarrage** : un échec ou un gel du chargement initial est désormais rattrapé (relance automatique, message visible dans la vue si rien ne aboutit) — plus de panneau blanc silencieux.
- **PDF** : le contexte de l'objet apparaît dans son **nom composé** (type-contexte-numéro), plus de ligne « Contexte : » séparée.
- **`ord`** : attribut d'ordre interne — masqué des cartes et du PDF, conservé en stockage.

## v1.67.0 — compteur Artefacts à jour, pied de page PDF depuis les attributs du document

- **Artefacts** : le compteur du panneau se met à jour dès la création d'un objet, quel qu'en soit le type.
- **Pied de page du PDF** : bas gauche = mention d'**export control** du document, bas centre = niveau de **confidentialité**, bas droite = **date et heure de génération** (UTC). Ces champs se règlent dans les attributs du document (docspec).


## v1.70.0 — les attributs du document saisis dans l'éditeur sont enregistrés

Les champs d'attributs du document (export control, confidentialité, code, logo…) se trouvent dans le **panneau de gestion (Navigation)**, section « Documents — structure », bloc de chaque document — le bouton « Enregistrer la structure » les **conserve désormais** (avant : perdus à l'enregistrement, d'où un pied de page PDF vide). Ils alimentent le pied de page du PDF.

---

## Interface 0.1.2 (Dioxus) — repères courants

- **Topbar sobre + sous-barre contextuelle** : les commandes disponibles changent selon la vue active ; la palette `Ctrl+K` filtre les commandes par libellé et par vue.
- **Triple vue** : Document (TipTap, largeur de lecture), Grille (RevoGrid, édition par cellule), Schémas (SVG paginés ISO A3/A4, zoom `+`/`−`/`0`).
- **Split View (`◫`, `Alt+S`)** : deux panneaux indépendants (document/vue/sélection), liaison `A → B` entre les sélections.
- **Enregistrement** : toute édition s'empile dans `PENDING` ; `Ctrl+S` envoie la file (le statutbar affiche « Enregistré : N objet(s), M champ(s) »).
- **Approbations / Baselines / Redline** : file de revue et threads, gel `+ Baseline…` (projet/document), PDF de révision entre deux références.
- **Données ▾** : `Excel (.xlsx)` exporte le document courant ; `Importer Excel (.xlsx)…` choisit un classeur → `tables/<nom>.csv` réingéré (ids frais exigés, un doublon est refusé proprement) ; les objets issus de `tables/` sont en lecture seule (`409 locked-table`), leur édition passe par le fichier source.
- **PDF** : export document, schémas A3/A4, redline — tous servis par le binaire, sans CDN.
