# Passage à l'échelle — de 10^4 à 10^6 artefacts

Ce document révise **ADR-1** (« pas de base de données en v0.1 ») à la lumière de
l'exigence : **10^6 artefacts est la cible standard**, pas un cas extrême.

---

## 1. Pourquoi 10^6 change la conception

À 10^4, un dépôt de fichiers Markdown se charge en mémoire sans douleur :
`read_dir` + parse + `BTreeMap`, quelques dizaines de millisecondes. La v0.1
assumait ce modèle ; c'était acceptable, ce n'était pas une architecture.

À 10^6, trois murs apparaissent, dans cet ordre :

| Mur | Symptôme mesurable | Cause |
|---|---|---|
| Entrées/sorties | chaque commande paie 10^6 `stat` + 10^6 `read` | le modèle est *O(fichiers)* par opération |
| Mémoire | ~2 Go de chaînes parsées, arbres de liens complets | tout est matérialisé en RAM |
| Système de fichiers | un répertoire de 10^6 entrées dégrade `readdir`, `ls`, le diff | structure plate |

La réponse n'est pas « remplacer les fichiers par une base ». C'est de séparer
**la source de vérité** (les fichiers, pour l'humain, le diff et l'audit) de
**la vue de service** (un index, pour la machine).

## 2. L'architecture retenue

```
items/REQ/000/REQ-0000001.md   ← source de vérité (shardée, une par artefact)
            │
            │  stat → size+mtime inchangés ? on saute
            ▼
.tessagraph/index.sqlite          ← cache dérivé, supprimable, reconstructible
   items(id, kind, title, status, owner, doc, section, path, size, mtime, hash)
   attrs(uid, key, value)
   links(uid, rel, dst)
   search  ← FTS5 (titre + corps)
```

Trois propriétés portent la charge :

1. **L'index n'est jamais autoritaire.** Supprimer `.tessagraph/index.sqlite` ne
   perd aucune donnée ; `tessagraph index sync` le reconstruit.
2. **La synchronisation est incrémentale et à mémoire plate.** Les ensembles
   *inchangé / modifié / supprimé* sont calculés par jointure SQL contre une
   table temporaire — pas de `HashMap` de 10^6 entrées.
3. **Les règles sont exprimées en SQL.** `tessagraph check --fast` valide 10^6
   artéfacts par jointures, là où le chemin arbre charge tout. Les deux
   implémentations doivent rendre *les mêmes* constats : un test de parité
   l'impose.

## 3. Sharding du dépôt

`layout: shard` range les fichiers en `items/<PREFIX>/<NNN>/<ID>.md`
(5 000 artéfacts par seau). Conséquences :

- aucun répertoire au-delà de 5 000 entrées ;
- profondeur constante (3 niveaux), ce que git gère bien ;
- un sous-ensemble logique (un préfixe, un seau) se *sparse-checkout* seul.

`layout: flat` reste le défaut pour les petits projets : la lisibilité prime
quand le volume ne justifie rien.

## 4. Ce que git/jj supporte, et ce qu'il faut lui donner

À 10^6 fichiers, git reste correct mais il faut l'aider :

```bash
git config core.fsmonitor true
git config core.untrackedCache true
git config feature.manyFiles true
git sparse-checkout set items/REQ items/TC   # ne matérialiser que son sous-système
```

Pour l'audit, `jj` reste préférable : `jj op log` conserve l'historique des
opérations sans réécriture destructive, et les conflits sont matérialisés dans
l'arbre plutôt que bloquants.

**Limite honnête** : un `git status` sur 10^6 fichiers coûte des secondes même
avec fsmonitor. C'est le prix du choix « le dépôt est la base ». Les équipes qui
ne peuvent pas le payer doivent utiliser le mode « index seul + export », décrit
en §6.

## 5. Les deux vues (la dualité Polarion)

Polarion tient le marché sur ce point précis : le même artefact se lit comme un
document et se travaille comme un tableau. Tessagraph reproduit cette dualité sur
le même modèle, sans duplication de données :

| Vue | Ce qu'elle montre | Source |
|---|---|---|
| **Document** (LiveDoc) | la spécification telle qu'elle s'imprime, bloc par bloc, éditable au clic | gabarits Typst pour le PDF, rendu HTML pour l'écran |
| **Tableau** | colonnes paramétrables, filtres, tri, édition en ligne, actions de masse | index SQLite |

Les deux écrivent dans les mêmes fichiers Markdown, avec la même validation de
workflow et le même incrément de révision. Un changement fait dans le tableau
apparaît dans le document au rechargement, et inversement — parce qu'il n'y a
qu'une donnée.

Le rendu écran (HTML) et le rendu papier (Typst) partagent le même sous-ensemble
Markdown : ce que vous lisez à l'écran est ce qui s'imprime, aux césures près.

## 6. Mode « index seul »

Pour les organisations qui refusent un dépôt de 10^6 fichiers, l'index peut
devenir la surface de travail : les fichiers restent la source, mais seuls les
artefacts modifiés du jour sont matérialisés (checkout partiel). L'index sert
alors de catalogue complet. Ce mode est prévu, non implémenté en v0.2.

## 7. Ce qui reste à faire pour tenir 10^6 en production

- **sync événementiel** (inotify) pour éviter le balayage complet : aujourd'hui
  une synchro à froid coûte le balayage des 10^6 fichiers ;
- **pagination serveur réelle** dans la vue tableau (l'API la supporte déjà,
  l'UI charge par pages) ;
- **validation incrémentale** : ne revalider que les artéfacts dont le hash a
  changé, plus leurs dépendants inverses ;
- **compaction** de l'index et `VACUUM` planifié ;
- **partitionnement par projet** si un index unique dépasse quelques Go.
