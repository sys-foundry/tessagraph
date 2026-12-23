# L'édition : qui écrit quoi, et où

Question posée : « on écrit dans un `.yaml`, ou il y a une abstraction ? »
Réponse : **ni l'un ni l'autre exclusivement**. Trois surfaces, un seul modèle,
un format de fichier qui reste lisible.

---

## 1. Le chemin d'écriture

```
  Navigateur (vue Document ou Tableau)
        │  PATCH /api/item/REQ-0002   {status, owner, attrs, body_md,
        │                               expected_revision: 4}
        ▼
  Serveur (Rust)  ── WorkItem (struct typée)
        │            ├─ contrôle du workflow (transitions légales)
        │            ├─ verrou optimiste (révision attendue)
        │            └─ text::patch_preserving()
        ▼
  items/REQ-0002.md   front matter YAML + corps Markdown
        │
        ▼
  Index (SQLite local / PostgreSQL équipe) — réindexation d'un seul fichier
```

Il n'y a **pas** de YAML à écrire à la main dans l'interface. Ce que l'ingénieur
voit est un formulaire (vue tableau) ou un bloc de document (vue document) ; ce
qui circule est du JSON typé ; ce qui est stocké est un fichier texte.

## 2. Pourquoi le fichier reste au milieu

Parce que c'est lui qui rend possible ce que la base ne sait pas faire :
`git diff` sur une revue, une archive lisible dans vingt ans, une restauration
exacte par checkout. Le fichier n'est donc pas un détail d'implémentation : c'est
la surface de secours et de revue. En cas d'incident, un `git checkout` suffit.

C'est aussi le point qui permet l'édition manuelle : le fichier reste éditable
dans VS Code, et l'outil ne le « casse » pas au passage suivant.

## 3. Écriture chirurgicale (et non réécriture complète)

La première implémentation relisait puis réécrivait **tout** le fichier via
`serde_yaml::to_string`. Conséquence : un commentaire, une clé inconnue
(`external_ticket: JIRA-4211`), l'ordre des clés — tout disparaissait au premier
enregistrement depuis l'UI.

`text::patch_preserving()` corrige cela : seuls les blocs dont la valeur a changé
sont réécrits ; tout le reste est recopié à l'identique. Mesuré sur un fichier
portant un commentaire et une clé étrangère :

```diff
-status: draft
-revision: 1
+status: in_review
+revision: 2
```

Deux lignes. Le commentaire et `external_ticket` sont toujours là.

## 4. Deux éditeurs, une exigence

Verrou optimiste : le client envoie la révision sur laquelle il a travaillé
(`expected_revision`). Si elle ne correspond plus, le serveur refuse et renvoie
l'état courant — jamais d'écrasement silencieux.

```
PATCH /api/item/REQ-0001 {status:"in_review", expected_revision:1}
→ HTTP 200  {"ok":true,"revision":2,"status":"in_review"}

PATCH /api/item/REQ-0001 {title:"Écrasé", expected_revision:1}
→ HTTP 409  {"error":"conflict",
             "message":"REQ-0001 was modified since you opened it
                        (your base revision 1, current 2)",
             "current_revision":2,
             "current":{...}}
```

L'interface recharge alors le bloc et signale le conflit. Le fichier n'a pas été
touché par la requête perdante.

## 5. Ce que l'utilisateur peut éditer, et comment

| Champ | Vue tableau | Vue document | Fichier | Validation |
|---|---|---|---|---|
| titre | cellule | clic sur le bloc | `title:` | non vide |
| état | liste déroulante | (lecture) | `status:` | transition légale |
| responsable | cellule | (lecture) | `owner:` | libre |
| attributs | colonnes dynamiques | (lecture) | `attrs:` | clés requises par type |
| corps (prose) | — | éditeur Markdown | corps | Markdown valide |
| liens | — | — | `links:` | vocabulaire typé |
| sections de document | — | `doc move` | `docs/<ID>.yaml` | blocs existants |

Le corps est du **Markdown**, pas du YAML : c'est de la prose, elle doit rester
lisible en diff. Le front matter est la partie structurée ; c'est là que la
typage et la validation s'appliquent.

## 6. Limites actuelles, assumées

- **Conflit au niveau de l'artefact, pas du champ.** Deux personnes qui éditent
  deux champs différents du même artefact se bloquent mutuellement (409) au lieu
  de fusionner. Une fusion par champ suppose un journal de patches ; c'est un
  travail réel, non fait.
- **Pas de verrou pessimiste** (réserver un artefact 30 minutes). Utile en
  revue formelle, absent.
- **Le corps n'a pas d'historique fin** dans l'UI : l'historique est celui du
  VCS, consultable en dehors de l'outil.
- **Pas d'édition collaborative temps réel.** Deux navigateurs ne voient pas les
  frappes de l'autre ; ils voient un 409.

## 7. Éditer sans interface

Le fichier est une API stable, donc l'édition manuelle reste un chemin de
premier ordre :

```bash
vim items/REQ-0002.md          # édition libre, commentaires autorisés
tessagraph check                 # les règles valident ce qui vient d'être écrit
tessagraph index sync            # l'index rattrape le changement
git commit -am "REQ-0002: budget resserré"
```
