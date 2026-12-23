# ADR-005 — Où vivent les artefacts, où vit la gouvernance

**Statut** : accepté · remplace ADR-1 (révisé en v0.2) · décide la question
« garde-t-on git/jj + SQL, ou passe-t-on à PostgreSQL en standard ? »

---

## Le problème posé

À 10⁶ artefacts et plusieurs dizaines d'ingénieurs, deux exigences entrent en
tension :

1. **concurrence et contrôle d'accès** — plusieurs éditeurs, des rôles, des
   approbations, une piste d'audit : c'est le terrain d'une base relationnelle ;
2. **revue et auditabilité du contenu** — un diff relisible, des branches par
   sous-système, une restauration exacte, un format lisible dans vingt ans :
   c'est le terrain d'un VCS.

La tentation est de trancher « tout en base » (le modèle Polarion) ou « tout en
fichiers » (le modèle v0.1). Les deux échouent, pour des raisons symétriques.

## La décision

**Deux magasins, deux classes de données disjointes, une seule source de
vérité par classe.**

| Classe de donnée | Magasin | Source de vérité | Reconstructible ? |
|---|---|---|---|
| Artefacts (exigences, tests, risques), structure des documents, collections | fichiers texte, git/jj | **oui** | — |
| Index de requête (items, attributs, liens, plein texte) | PostgreSQL (standard équipe) ou SQLite (local) | non (dérivé) | **oui**, par `sync` |
| Comptes, rôles, commentaires de revue, approbations/signatures, piste d'audit | PostgreSQL | **oui** | non — c'est pour cela qu'il est en base |

Le point décisif : **aucune donnée n'est écrite deux fois**. Les artefacts ne
sont jamais saisis dans la base ; la gouvernance n'est jamais committée dans le
dépôt. Il n'y a donc pas de réconciliation, pas de « dual write », pas de
fenêtre de divergence.

C'est précisément ce qui distingue cette architecture d'un « git + base en
double » : le piège n'est pas d'avoir deux moteurs, c'est d'avoir deux copies
de la même vérité.

## Pourquoi PostgreSQL devient le standard

- **Concurrence réelle** : MVCC, verrous de ligne, transactions — deux
  ingénieurs peuvent éditer deux exigences, et un conflit sur la *même* exigence
  se règle par verrou optimiste (révision attendue), pas par écrasement.
- **Droits** : rôles par projet, lecture seule pour un auditeur, écriture
  restreinte par type d'artefact.
- **Audit** : table append-only (trigger qui refuse `UPDATE`/`DELETE`),
  horodatage serveur, donc non falsifiable par le client.
- **Sauvegarde et PITR** : `pg_dump`, réplication, restauration à l'instant —
  ce qu'un dépôt git ne sait pas faire seul.
- **Échelle** : 10⁷ lignes, index partiels, `EXPLAIN` — au-delà de ce qu'un
  fichier SQLite partagé supporte.
- **Un seul composant à exploiter** : les équipes savent déjà opérer
  PostgreSQL ; personne ne veut opérer un serveur Tessagraph propriétaire.

SQLite reste le profil **local / hors-ligne / CI** : même schéma, même code de
requête, zéro service à démarrer. Un ingénieur qui ouvre un dépôt sur son poste
n'a pas besoin d'une base ; une équipe qui collabore, si.

## Pourquoi git/jj reste, et n'est pas un legs

Quatre capacités que la base ne rend pas, ou rend mal :

1. **La revue est un diff.** Un changement d'exigence se relit dans une merge
   request, à côté du code qu'il impacte. C'est le mécanisme de gouvernance que
   les ingénieurs utilisent réellement ; le remplacer par un écran de
   comparaison propriétaire est une régression d'usage, pas un progrès.
2. **La restauration de baseline est gratuite.** `baseline create` enregistre
   `{hash, revision VCS}` ; `baseline restore` est un `checkout`. Dans un modèle
   100 % base, restaurer exige de stocker chaque révision de chaque artefact —
   un `items_history` qui grossit sans fin et qu'il faut compacter. Nous
   l'obtenons avec dix caracteres de SHA.
3. **L'archivage est lisible.** Dans vingt ans, un auditeur ouvre un `.md` et un
   PDF. Il n'a pas besoin d'une instance PostgreSQL 16 ni d'un binaire Tessagraph.
   C'est une exigence réelle des dossiers réglementaires (durée de vie d'un
   programme véhicule : 15 à 30 ans).
4. **La branche est l'unité de travail.** Un lot de modifications sur un
   sous-système se prépare, se révise, se fusionne — sans verrouiller le projet.

Le coût assumé : `git status` sur 10⁶ fichiers coûte des secondes, et il faut
`fsmonitor`, `untrackedCache`, `feature.manyFiles` et du sparse-checkout. Ce
coût est documenté dans `docs/scale.md` ; il est réel mais borné, et payé une
fois par poste, pas à chaque requête.

## Le mode « base seule » (pour qui refuse le dépôt)

Certaines organisations interdiront un dépôt de 10⁶ fichiers (postes Windows
verrouillés, réseau lent, politique de sauvegarde). Le mode `db-first` est prévu
et **non implémenté** :

- PostgreSQL porte le contenu, avec une table `item_history(id, revision,
  content_hash, content, actor, at)` en ajout seul ;
- le dépôt devient une **projection** : `tessagraph export --tree` matérialise
  l'arbre à la demande, et `baseline restore` rejoue l'historique ;
- le prix est explicite : plus de revue par diff, un stockage environ 3 à 5 fois
  supérieur (contenu + index), et un export d'archivage à maintenir.

Le choix se fait **par projet**, jamais en même temps. Un projet `db-first` n'a
pas de vérité dans git ; un projet `git-first` n'a pas de contenu en base.

## Conséquences

- Le schéma de la base est **identique** en SQLite et PostgreSQL (types mis à
  part) : une seule définition de requête, deux moteurs.
- `tessagraph check` continue de fonctionner sans base (chemin arbre), et
  `check --fast` utilise l'index — un test de parité impose le même résultat.
- La gouvernance (commentaires, approbations, audit) **exige** PostgreSQL : un
  commentaire de revue n'a pas sa place dans l'historique du contenu.
- Un déploiement d'équipe typique : PostgreSQL managé + un miroir git par
  projet + le serveur Tessagraph en stateless.

## Ce que cette décision n'est pas

Ce n'est pas « git pour le code, base pour les exigences ». Les deux magasins
sont dans le **même** dépôt, pour le **même** projet, et le lien entre les deux
est un hash vérifiable — pas une synchronisation applicative.
