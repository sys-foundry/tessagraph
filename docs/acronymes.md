# Acronymes (objets `ABR`)

## Pourquoi un objet, et pas un paquet Typst

Des paquets existent — [`i-am-acro`](https://typst.app/universe/package/i-am-acro/),
`acrotastic`, `abbr`, `abbrev` — et ils font bien leur travail d'**affichage** :
développement à la première occurrence, suffixe, multilingue.

Aucun ne sait ce qu'est un artefact du référentiel. Un acronyme, ici, doit avoir un
identifiant, un cycle de vie, une revue, et compter dans la couverture documentaire :
c'est ce que le moteur Rust apporte, et le Typst n'en est que le consommateur.

## Déclarer un acronyme

```bash
tessagraph new acronym "Unité de contrôle moteur" --attr short=UCM --doc SRS --section 1.1
```

| Source | Rôle |
|---|---|
| type | `acronym`, préfixe `ABR` |
| `attrs.short` | le sigle — **seul champ obligatoire** : sans lui, l'objet existe mais n'est pas développé |
| `title` (ou `attrs.long`) | la forme développée |
| corps | la définition, reprise dans la liste |

## Ce que le rendu fait automatiquement

1. **Développement à la première occurrence**, une seule fois par document :
   `UCM` → `Unité de contrôle moteur (UCM)`, puis `UCM` seul.
2. **Liste en tête du document**, dans les premiers paragraphes, limitée aux sigles
   **réellement employés** — pas de liste fantôme de sigles déclarés et jamais écrits.
3. **Protection du code** : un sigle entre accents graves ou dans un bloc ```` ``` ````
   n'est jamais réécrit (une commande `UCM --force` reste intacte).

Le mécanisme est dans `crates/tessagraph-core/src/acronym.rs`, branché dans
`render.rs` en deux passes : une passe sonde le document pour connaître les sigles
employés, la seconde développe et insère la liste.

## Limites assumées

- **Pas de gestion du pluriel** : `UCMs` n'est pas reconnu (il faudrait une règle par
  langue, et le français écrit aussi `UCM`). Écrire le sigle au singulier.
- **Pas de détection des sigles non déclarés** : le moteur développe ce qui est
  déclaré, il n'invente pas. Une passe `acr check` (usage non déclaré, déclaration
  inutilisée) est le prolongement naturel — `Expander::unused()` expose déjà la
  moitié du travail.
- **Portée projet** : le registre est celui du dépôt, pas d'un document. Un sigle
  défini pour un sous-système et employé dans un autre document sera développé là
  aussi ; `attrs.doc` n'est pas encore filtrant.

## Auditer : `tessagraph acr check`

```bash
tessagraph acr check          # rapport lisible, sortie 1 s'il y a une erreur
tessagraph acr check --json   # pour l'outillage
tessagraph acr list           # registre déclaré
```

| Code | Gravité | Ce qu'il attrape |
|---|---|---|
| `E-ACR-01` | erreur | acronyme sans `attrs.short`, ou sigle qui n'en est pas un (`trop-long`) |
| `E-ACR-02` | erreur | même sigle déclaré deux fois avec des formes développées **différentes** |
| `W-ACR-03` | avertissement | sigle employé au moins deux fois sans déclaration, avec la commande pour le créer |
| `W-ACR-04` | avertissement | sigle déclaré mais jamais employé dans le dépôt |

Les constats remontent aussi dans `tessagraph check`, donc dans le tableau de l'UI et
dans `tessagraph gate` : une règle de qualité qui ne s'applique qu'à une commande
qu'on oublie n'est pas une règle.

**Faux positifs** : le scan retient les jetons de 2 à 5 caractères comptant au moins
deux majuscules et au plus une minuscule, hors code. `PDF`, `UCM`, `4x4` passent ;
`Le`, `systeme`, `TODO` (3 majuscules) aussi — d'où le seuil de deux occurrences
avant de signaler W-ACR-03 : un sigle isolé peut être un acronyme anglais courant,
deux occurrences dans un référentiel français, c'est une déclaration manquante.
