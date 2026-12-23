// Manuel utilisateur Tessagraph 0.1.16 — compilable : `typst compile manuel.typ`
#set document(title: "Tessagraph 0.1.16 — Manuel utilisateur", author: "Sys Foundry")
#set page(paper: "a4", margin: 2.2cm, numbering: "1 / 1")
#set text(lang: "fr", font: "Linux Libertine", size: 10.5pt)
#set heading(numbering: "1.")

#align(center)[
  #text(size: 26pt, weight: "bold")[Tessagraph]
  #v(0.3em)
  #text(size: 13pt)[Manuel utilisateur — version 0.1.16]
  #v(0.6em)
  #text(size: 10pt, fill: gray)[Sys Foundry — licence MIT]
]

= Principes

Tessagraph gère exigences, cas de test et décisions de conception avec un
principe unique : *le dépôt versionné est la base de données*. Chaque objet est
un fichier Markdown typé par un front-matter YAML ; l'interface n'écrit jamais
rien d'autre que ces fichiers, et `git diff` montre exactement ce qui a changé.

= Démarrage

#box(stroke: 0.5pt + gray, inset: 10pt, width: 100%)[
```bash
bash scripts/build-web.sh
cargo build --release
./target/release/tessagraph serve --root examples/acme-aeb --port 8123
```
]

L'interface s'ouvre sur `http://localhost:8123`. En multi-projets :
`serve --projects-dir <dir>`, chaque projet est servi sous `/api/p/<id>`.

= Les trois vues

- *Vue Document* : lecture/édition WYSIWYG (TipTap) — titre, sections,
  cartes d'objets avec justification ; `Ctrl+S` enregistre la file d'éditions.
- *Vue Grille* : tableau RevoGrid exhaustif (édition directe du titre, statut,
  énoncé ; périmètre « document courant » ou « tous les objets »).
- *Vue Schémas* : graphe de traçabilité (SVG), badges cycles et orphelins.

= Split View

Le bouton ◫ ouvre un second panneau synchronisé : sélectionner un objet à
gauche le sélectionne à droite. La file d'éditions (bandeau « Enregistrer
(N) ») est commune aux deux panneaux.

= Baselines et redline

Une *baseline* capture l'état signé des objets (projet entier ou document).
Le mode *Comparaison* affiche la redline inline : ajouts surlignés en vert,
suppressions barrées en rouge, badges de champs — exportable en PDF
(« Exporter PDF Redline »).

= Import / export Excel

Chaque document s'exporte en `.xlsx` ; un classeur importé devient une table
`tables/*.csv` versionnée (objets en lecture seule, réimportables).

= Recherche

La recherche plein texte (Tantivy) couvre titres, identifiants et corps ;
les résultats s'ouvrent directement dans la vue Document.
