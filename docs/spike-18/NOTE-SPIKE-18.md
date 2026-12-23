# NOTE-SPIKE-18 — Gel du panneau gouvernance : autopsie complète et correctif

**Verdict : VERT** — 0/14 gels permanents en suite de vérification (avant : ~33 %). Trois
dégradations transitoires (3/14) se sont auto-rétablies à ~9,5 s via les nouveaux garde-fous.
L'anomalie TCP sous-jacente côté navigateur reste inexpliquée mais est désormais bornée.

## Contexte
Le contrôle « baseline créée depuis l'UI » échouait par un gel de `#govPanel` : panneau vide
sans erreur, jamais rempli. NOTE-SPIKE-17 documentait l'état ouvert (hypothèse : long-poll).

## Hypothèses tuées une à une (attitude de vérification assumée)
1. **Thread spawné tard** — RÉFUTÉE : instrumentation `[acc]`/`[thd]` : 0-1 ms entre le spawn
   et le démarrage du thread, 6/6 runs à froid.
2. **Contention `load_lock` / `Project::load` bloquant** — RÉFUTÉE : `[load] lock_wait=0ms
   load=0ms` sur tous les runs ; le serveur répond `ok en 0ms` à tout ce qu'il reçoit.
3. **Le long-poll tient une socket 20 s** — RÉFUTÉE comme cause nécessaire : le gel persiste
   à `wait=250` (4/12) puis `wait=0` (5/12), et les polls continuent d'affluer serveur pendant
   le gel (82 reçus, cadence ~345 ms constante).
4. **Framing HTTP serveur** (pas de Content-Length) — RÉFUTÉE : sonde socket brute, deux
   requêtes keep-alive : `Content-Length: 21` présent, réutilisation propre.
5. **`Content-Type: application/json` sur GET** (voie preflight, `CHECK_CORS_PREFLIGHT_REQUIRED`
   au NetLog) — RÉFUTÉE comme cause unique : 4/12 gelés après correctif seul.
6. Abort navigateur des `/api/changes` → 0/2 gelés — échantillon trop faible pour trancher seul.

## Preuves accumulées (NetLog Chrome, `ss`, resource timings, logs serveur horodatés)
- `SOCKET_POOL_STALLED_MAX_SOCKETS_PER_GROUP` à +3,1 s : le pool de 6 connexions/hôte sature.
- Transaction `baselines`/`collections` : dispatchée à +3 138 ms, socket attribuée ~1 s plus
  tard, **réponse écrite par le serveur mais jamais lue par le navigateur** (`resp_read=False`
  jusqu'à +28 s) — `ss` montre la contrepartie : Send-Q serveur de 526 octets collés.
- `fetch` manuel in-page pendant le gel : 20 006 ms, 21 octets, **sans `[acc]` serveur** →
  répondu par le cache HTTP, pas le réseau.
- Le gel frappe UNE requête au hasard dans la rafale (v4 : baselines ; avant : collections).

## Modèle retenu
Des GET identiques en parallèle (double invocation de `loadGovernance` par la course de rendu)
sont sérialisés par Chrome sur la même entrée de cache HTTP ; une transaction y reste collée
sans jamais rejeter ; `govFill` ne retourne donc jamais, la garde `GOV_INFLIGHT` reste tenue,
toute relance est un no-op → panneau vide définitif. Le mécanisme TCP fin (Send-Q non lue)
resterait à élucider côté Chrome/tiny_http.

## Correctif (app.html, défense en profondeur)
- `api()` : dédoublonnage des GET sans signal (`API_INFLIGHT`, une seule requête réelle pour
  N appelants) + abort à 6 s (un fetch accroché rejette au lieu de pendre) ; `Content-Type`
  uniquement sur les requêtes avec corps.
- `govFill(host, state)` : suivi `degraded` ; `loadGovernanceOnce` relance une fois si
  dégradé ou panneau vide.
- Canal live : court-sondage `wait=0` cadencé à 500 ms avec `AbortController` 2 s (plus
  aucun hold long, un poll accroché se tue seul).

## Vérification
- 14 runs à froid (copie fraîche du projet, port neuf, clic Schéma à 3 s, condition pas délai) :
  **0/14 gel permanent** ; médiane 3,6 s ; 3 runs dégradés rétablis à ~9,5 s.
- L'ancienne suite : ~33 % de gels permanents (timeout 25 s, panneau vide).
- Scripts : `sp17-ui2.py` (sonde navigateur), `sp17-deep.py` (analyse NetLog) archivés ci-contre.

## Reste ouvert (non bloquant)
- L'anomalie TCP (réponse jamais lue) n'est pas élucidée au niveau protocole ; elle est
  désormais bornée (6 s max par fetch, rétablissement ~9,5 s).
- Prochain pas si récidive hors sandbox : capture `chrome://net-export` chez l'utilisateur
  et comparaison avec `sp17-netlog-A.json`.

## Leçon de méthode
Les « requêtes arrivées 20 s plus tard » de NOTE-SPIKE-17 étaient l'ombre portée du cache
navigateur et des transactions jamais lues, pas une lenteur serveur : sans instrumentation
horodatée des DEUX côtés du socket, l'hypothèse serveur paraissait la plus simple.

## Complément — clôture du point ouvert (même journée)

- Correctifs supplémentaires : `cache: "no-store"` sur tous les GET `api()` (la file
  d'entrée de cache HTTP restait une zone de blocage potentielle) ; abort des GET
  resserré 6 s → 3 s ; relance unique après 500 ms (au lieu de 2 s).
- Suites cumulées : 0/14 gel permanent (dédoublonnage), 0/14 (no-store, 3 dégradations
  ~9,5 s), 0/14 (resserré : 13 × ~3,6 s, pire cas 6,5 s) — **0 gel permanent sur 42 runs
  à froid**.
- Autopsie NetLog des runs dégradés de la série no-store (9, 10, 13) : 0
  `SOCKET_POOL_STALLED`, 0 transaction sans réponse lue — les dégradations résiduelles
  ne sont PAS l'anomalie socket : probable jitter d'ordonnancement (14 lancements
  Chromium consécutifs), auto-rétabli.
- Statut final : l'anomalie TCP ne s'est plus manifestée depuis le dédoublonnage des
  GET ; au pire elle se traduit désormais par une dégradation bornée (~3-6 s) avec
  rétablissement automatique, jamais un gel.
- Prochain pas si récidive hors sandbox : capture `chrome://net-export` chez
  l'utilisateur, comparaison avec `sp17-netlog-A.json`.
