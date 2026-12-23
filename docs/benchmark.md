# Benchmark — 10⁶ artefacts, mesuré

Toutes les valeurs ci-dessous viennent d'une exécution réelle de
`tessagraph bench --items 1000000`, pas d'une extrapolation.

**Environnement** : 2 vCPU, 4 Go de RAM, disque ext4 (`/dev/vdc`, 18 Go libres),
Rust 1.100 en `--release`, Typst 0.15.1. Corpus synthétique : 1 000 000
d'artefacts répartis sur 7 types, 5 états, liens `verified_by` entre exigences et
tests, corps Markdown de ~2 lignes.

---

## Résultats

| Mesure | Valeur | Commentaire |
|---|---|---|
| Génération du corpus | **21,4 s** | 1 000 000 fichiers, 200 répertoires de shard |
| Index à froid (1er passage) | **237,8 s** | 1 000 000 fichiers lus et analysés, 1 000 000 insérés |
| Index à tiède (2e passage) | **10,3 s** | 1 000 000 `stat`, 0 fichier réanalysé |
| Taille de l'index | **818 Mo** | items + attributs + liens + index plein texte |
| Requête par identifiant | **0,6 ms** | index unique sur `items.id` |
| `status = approved`, 100 lignes | **0,6 ms** | index `(kind, status)` |
| `kind = requirement`, 100 lignes triées | **149,8 ms** | voir ci-dessous |
| Recherche texte (`LIKE` sur titre + corps) | **215 ms** | balayage des 10⁶ lignes indexées |

## Lecture honnête de ces chiffres

**Ce qui tient.** Les requêtes ponctuelles et les filtres d'état sont en
sous-milliseconde sur 10⁶ lignes : c'est le point qui compte pour l'usage
quotidien (ouvrir une exigence, filtrer un tableau). La synchronisation à tiède
passe de 238 s à 10 s parce qu'elle ne réanalyse rien : seuls les fichiers dont
`size` ou `mtime` a bougé sont relus.

**Ce qui coûte.** La synchronisation à froid reste *O(fichiers)* : 238 s pour
10⁶ fichiers, dont l'essentiel en `sys` (lecture et écriture de l'index). Ce
n'est acceptable qu'en tâche de fond (CI, post-merge), pas dans une boucle
interactive. Mitigations prévues : `inotify` pour un mode événementiel, et
validation incrémentale par hash.

**La recherche texte.** 215 ms sur 10⁶ titres avec `LIKE` : c'est un balayage,
pas un index plein texte. FTS5 a été retiré du chemin SQLite après un défaut de
correction sur les corps ; PostgreSQL utilise `to_tsvector` + index GIN et reste
la voie rapide. Le chiffre est mesuré, pas estimé.

**Le cas `kind = requirement`.** 149,8 ms alors que `status` coûte 0,6 ms : le
tri par `id` sur 142 857 lignes filtrées (1/7 du corpus) coûte un tri, là où
`status = approved` tombe sur un index plus sélectif. C'est un défaut de plan
d'exécution, pas une limite du modèle ; un index couvrant `(kind, id)` le
ramènerait sous la milliseconde.

**Mémoire.** Le pic reste sous 1 Go : la synchronisation calcule les ensembles
*inchangé / modifié / supprimé* par jointure SQL contre une table temporaire,
sans jamais matérialiser 10⁶ entrées en RAM. C'est ce qui permet de tenir sur
une machine à 4 Go.

## Comparaison avec le chemin arbre (v0.1)

Le chemin de la v0.1 (`Project::load` : lire et parser tout l'arbre en mémoire)
est conservé pour la correction et la compatibilité. Il reste compétitif
jusqu'à ~10⁴ artefacts (quelques dizaines de ms), puis devient inutilisable :
à 10⁶ il demanderait plusieurs Go de RAM et plusieurs minutes par commande.

C'est exactement la justification de l'index — et la raison pour laquelle la
v0.1 aurait échoué sur l'exigence « 10⁶ en standard ».

## Reproduire

```bash
cargo build --release
./target/release/tessagraph bench --items 1000000 --dir /tmp/tessagraph-bench
```

Le corpus est conservé entre deux exécutions avec `--reuse`, ce qui permet de
mesurer les requêtes sans repayer la génération.

## Ce que ce benchmark ne prouve pas

- Il ne mesure pas les performances **sous charge concurrente** (plusieurs
  éditeurs simultanés) : le serveur d'édition est mono-utilisateur en v0.2.
- Le corpus est synthétique : la distribution réelle des tailles de corps, des
  attributs et des liens modifiera la taille de l'index (±30 % plausible).
- Le disque du sandbox est un volume réseau (`vdc`) : les valeurs absolues
  seraient meilleures sur un NVMe local, et pires sur un NFS distant.
