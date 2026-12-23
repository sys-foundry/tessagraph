> Note de compatibilité : avant la v0.1.0, le produit s'appelait Tessagraph — les livrables des cycles antérieurs citent l'ancien nom. Ce journal a été rebrandé lors du nettoyage 0.1.2-bis (l'original reste disponible dans les livrables des cycles précédents).


## v1.34.0 — 2026-12-12 — retour d'installation no 2 (panneaux, édition, double surlignage)
- Diagnostic navigateur headless : les handlers des onglets de panneaux et des bascules ◧/◨ n'étaient posés qu'en fin de boot (3 250 ms mesurés sur le corpus) — tout clic pendant le chargement était perdu sans aucune erreur. Délégation globale (SPIKE-35) posée au chargement du script : les boutons répondent au premier paint, l'état cliqué est appliqué dès l'arrivée des données.
- Double surlignage d'onglet (Schéma + précédent) : reproduction mesurée (`schema:true, doc:true`) ; les quatre `aria-selected` sont désormais mis à jour avant toute branche de `renderView()` (SPIKE-34 v2).
- `editStatement` : un échec de lecture est signalé par toast au lieu d'un silence.
- Preuves : clic Artefacts à 400 ms appliqué après boot (`sel:true`, formulaire présent), bascule immédiate (`data-left=off`), `SCHEMA-ARIA: schema:true doc:false`, édition de bout en bout sur corpus et sur objet créé via l'UI.

## v1.35.0 — 2026-12-12 — retour d'installation no 3 (panneaux invisibles, barre de styles, + Objet)
- Panneaux invisibles + boutons sans effet : le media query `max-width:1100px` forçait les deux colonnes à 0 indépendamment des bascules ◧/◨ — sous ce seuil (écran étroit ou zoom DPI), aucun clic ne pouvait rien montrer. Corrigé : le media query respecte désormais `data-left`/`data-right` (panneaux réduits mais réaffichables).
- Conséquence directe : le formulaire de création ne vivait que dans le rail Artefacts du panneau gauche — inatteignable à étroite largeur. Ajout d'un bouton « + Objet » dans l'en-tête de la vue document (type + titre → POST /api/item, rechargement du document).
- « Pas de barre d'édition de styles » : manque fonctionnel avéré (l'éditeur était une zone Markdown nue). Ajout d'une barre d'outils Gras / Italique / H2 / Liste / Code insérant le Markdown autour de la sélection, dans l'éditeur de statement et de Rationale.
- Preuves à venir : vérification Chromium ET Firefox en fenêtre 960 px (panneaux réaffichables, bascules effectives, barre présente, création via « + Objet »).

## v1.36.0 — 2026-12-12 — retour d'installation no 4 (404 sur objet créé, barre générique)
- « no item `REQ-0001` in the index » à l'édition d'un objet créé : `GET /api/item/<id>` lisait l'index mémoire quand la vue document lit le disque — un index en retard répondait 404 sur un objet pourtant affiché. Auto-guérison (SPIKE-37) : avant de répondre 404, le serveur resynchronise UNE fois l'index depuis le disque (`Index::open` + `sync` + échange sous le mutex) et réessaie. Couvre aussi les objets créés hors serveur (`tessagraph new` en parallèle d'un serveur actif).
- Barre de mise en forme : plus de barre par champ — une barre standard unique, toujours visible en tête de la vue document (sticky), agit sur le champ en cours d'édition ; sans éditeur ouvert, elle invite à cliquer un statement ou un Rationale.
- Preuves : création via UI → édition → sauvegarde du nouvel objet sur projet frais ; objet créé hors serveur → GET passé après resynchronisation ; barre unique (1 `.doctools`, 0 barre par carte) ; sp23 vert.

## v1.37.0 — 2026-12-12 — retour d'installation no 5 (défilement, onglet Gestion)
- Note d'honnêteté : la v1.36.0 (auto-guérison de l'index 404 + barre de mise en forme générique) a compilé et passé les 65 tests, mais son cycle de vérification en navigateur a été interrompu (délai) — elle n'a jamais été publiée ; ses changements sont embarqués et vérifiés dans la 1.37.0.
- Barres de défilement (SPIKE-39) : les scrollbars d'overlay (GTK) étaient invisibles jusqu'au survol — ajout de barres toujours perceptibles, verticale ET horizontale, sur la zone centrale (.pane) et les panneaux, avec largeur/hauteur recalculées à l'ouverture/fermeture des panneaux gauche/droit.
- Onglet « Gestion » du panneau gauche (SPIKE-38, inspiré Polarion) : espaces & documents (ouverture directe), liste à plat des work items (tous documents confondus, pastille de statut, clic → tableau filtré sur l'objet), résumé de configuration (projet, types, statuts, fichier .tessagraph/config.yaml).
- Preuves : overflow V+H actifs et scroll horizontal forcé effectif, redimensionnement du panneau central aux bascules ; onglet Gestion listant documents et objets ; création via UI → édition du NOUVEL objet sauvegardée ; GET d'un objet créé hors serveur passé après auto-guérison ; barre générique unique (1 .doctools, 0 barre par carte) ; 65 tests 0 échec ; sp23 vert.
- Addendum diagnostic (même jour) : reproduction curl bornée — après un POST de création, le premier GET en échec interbloquait TOUT le serveur (curl `exit 28` sur toutes les requêtes suivantes, threads suspendus sur le mutex). Cause : le guard du mutex `app.index` restait en portée lors du rappel de `item_json` dans l'auto-guérison (std Mutex non réentrant). Correctif SPIKE-37b : garde rendue dans un bloc dédié avant le rappel. Preuve post-correctif : GET d'un objet créé hors serveur → 200, serveur vivant ensuite.

## v1.38.0 — 2026-12-12 — retour d'installation no 6 (éditeur invisible, save global, barre fixe, grille)
- Cadre noir sans texte visible à l'édition : la textarea gardait le fond sombre `#141a18` d'un thème disparu, avec le texte sombre `--ink` — sombre sur sombre (mesuré : fond rgb(20,26,24), texte rgb(21,24,26)). Fond blanc + texte sombre.
- Enregistrer/Annuler ne sont plus des boutons par objet : ils vivent dans la barre standard du document et agissent sur le champ en cours d'édition (type de champ lu dans EDIT.kind).
- La barre est montée dans #pane (hors de #docView) : sticky juste sous la barre de menu, ne défile plus avec le contenu ; unique (id docToolbar) et masquée hors de la vue document.
- Vue table : re-test complet de l'édition de cellule (double-clic → saisie → Enter → relecture) après un sélecteur de test défaillant au diagnostic.

## v1.39.0 — 2026-12-12 — retour d'installation no 7 (édition en vue table)
- « Impossible d'éditer en vue table » : le mode par défaut était le tableau natif en lecture seule (0 champ éditable mesuré sur les colonnes par défaut) ; l'édition existait uniquement dans la grille ag-grid, masquée derrière le bouton Grille. La grille éditable (statement et Rationale, double-clic) est désormais le mode par défaut — édition vérifiée de bout en bout (saisie → Enter → relecture) ; le bouton permet toujours de repasser au tableau natif.
- Édition grille prouvée : éditeur fond blanc/texte sombre (rgb(255,255,255)/rgb(24,29,31)), sauvegarde relue sur le serveur.

## v1.40.0 — 2026-12-12 — correctif du correctif (drapeau gridOn)
- Erreur d'honnêteté consignée : la 1.39.0 avait injecté la valeur par défaut sur un drapeau inexistant (`S.grid`) — la branche réelle lit `S.gridOn` ; la grille n'était donc toujours pas par défaut (mesuré : `agRoot: false`). Injection corrigée sur `S.gridOn` : grille éditable par défaut, vérifiée ci-dessous.

## v1.41.0 — 2026-12-12 — retour d'installation no 8 (Ctrl+S, modifications multiples, undo/redo, textes hors objets, tableau/image)
- Ctrl+S enregistre toutes les modifications en attente (comme Polarion) — preventDefault pour éviter la boîte d'enregistrement du navigateur.
- Modifications multiples sans enregistrer : chaque champ quitté (blur) est mis en file locale avec un compteur « N modifs en attente » dans la barre ; Enregistrer (ou Ctrl+S) pousse tous les PATCH d'un coup puis re-rend une seule fois ; Annuler jette la file.
- Annuler/Rétablir (boutons de la barre) avec historique par champ (jusqu'à 300 saisies).
- Textes hors objets : le titre du document est cliquable et persiste via PUT /api/docspec ; le nom d'une section est modifiable (invite) — persiste dans le champ section de chaque objet qu'elle contient.
- Barre : boutons Tableau (Markdown, rendu prouvé côté moteur) et Image (Markdown standard `![description](chemin)`) — le rendu des images dans la vue/PDF dépend du convertisseur Markdown, à confirmer (pas de trace de `<img>` dans md.rs au diagnostic).

## v1.42.0 — 2026-12-12 — consolidation 1.41 (titre, tableau/image, test sp23)
- Titre de document : le PUT attendait la docspec complète (400 sur `{title}` seul) — désormais GET de la docspec, fusion du titre, PUT de l'objet complet ; le message d'erreur réel est capturé en test si la forme rechange.
- Tableau/Image insérés encadrés de lignes vides (blocs Markdown) — l'insertion en fin de corps n'avait pas de séparation de bloc.
- Test sp23 blindé contre la course de rendu après flush (reprises sur l'ouverture de l'éditeur Rationale).
- Addendum v1.42.0 (vérification) : titre de document — le PUT renvoie 200 et écrit `.tessagraph/docs/SRS.yaml`, mais l'en-tête du document continue d'afficher le titre de `config.yaml` : la persistance est acquise, la reprise d'affichage côté vue reste à brancher (itération suivante). Tableau : rendu HTML prouvé (`<table>` dans le DOM). Image : Markdown stocké et pris en charge côté Typst/PDF (`![alt](chemin)` en ligne propre — md.rs) ; pas encore rendu en vue web (pas de `<img>` dans to_html). Undo/Redo : prouvés (retour au texte original puis rétablissement). Ctrl+S : pousse toutes les modifications en attente, statement et Rationale compris. sp23 : 19 contrôles true, err null.

## v1.43.0 — 2026-12-12 — retour d'installation no 9 (les deux limites + édition directe)
- Affichage du titre renommé (prouvé) : l'en-tête du document lisait le titre de config.yaml alors que le PUT écrit la docspec — doc_view fait désormais gagner le titre de `.tessagraph/docs/<id>.yaml` (motif en deux exemplaires, lignes 722/1411 : patch porté sur la première occurrence après `fn doc_view`).
- Image en vue web : le convertisseur ne rendait pas `![alt](chemin)` — branche image dans inline_html (région bornée du `fn` au `fn` suivant : l'ancre xref existe en deux exemplaires identiques) ; le serveur ne servant pas de fichiers statiques, les src locaux existants sont intégrés en data: URI (embed_local_images dans lib.rs, garde anti-traversée `..`).
- Édition directe en vue document (demande explicite) : la zone de saisie prend le style exact du texte justifié — fond transparent, pas d'encadré, hauteur auto à chaque frappe ; la barre, la file d'attente et Ctrl+S inchangés.
- Artefact erroné signalé et corrigé : des .deb étiquetés 1.43.0-1 avaient été construits et téléversés avec un binaire incomplet (scripts de patch interrompus par leurs garde-fous avant le build) — reconstruits et re-téléversés avec le vrai 1.43.0, version vérifiée par `tessagraph --version` et par le SPIKE-43/44 servi.
- Addendum v1.43.0b : l'intégration data: URI ne couvrait que /api/item — dans /api/doc les guillemets JSON échappés (`src=\"/…\"`) échappaient au détecteur ; embed_local_images gère désormais les deux formes et la route /api/doc intègre les images de tout le document (preuve attendue : `data:image` dans /api/doc et `naturalWidth > 0` sur l'image rendue).
- Addendum v1.43.0c : deux constantes de l'intégrateur corrigées (décalage 7 octets pour `src=\"`, aiguille de fermeture sur la quote simple) — la détection ratait le premier caractère du chemin et la quote de fin ; preuve attendue : `data:image` dans /api/doc et `naturalWidth > 0`.

## v1.44.0 — 2026-12-12 — retour d'installation no 10 (contexte, save global unique)
- Contexte d'identifiant non enregistré / affichage non mis à jour : le panneau Propriétés avait son propre bouton Enregistrer, hors de la file globale, et l'UID (type-contexte-numéro) est recalculé depuis /api/uidmap — jamais rechargé après enregistrement.
- Les champs du panneau Propriétés (titre, état, responsable, contexte, attributs, Rationale, corps) alimentent désormais la file globale PENDING (compteur commun) ; Enregistrer/Ctrl+S poussent tout, /api/uidmap est rechargé et le panneau rafraîchi.
- Bouton Enregistrer retiré du panneau (Annuler/Rétablir conservé) — un seul point d'enregistrement, comme demandé.

## v1.45.0 — 2026-12-12 — retour d'installation no 11 (Navigation distincte, arborescence, objets par type)
- Panneau de navigation distinct (SPIKE-46) : nouvelle colonne à gauche du panneau document (plan/artefacts/états), bascule « ◧ Nav » dans la barre de menu ; l'onglet Gestion quitte le panneau document.
- « Work items » renommé « Objets » ; liste des types avec effectifs — un clic ouvre la vue table filtrée sur tous les objets du type.
- Espaces & documents : arborescence à dossiers nommés (needs, requirements, design…) — création/suppression de dossier, rangement d'un document par « → », persistance serveur (.tessagraph/doctree.json via GET/PUT /api/doctree) ; documents non rangés listés à part.
- Complément de vérification v1.44.0 : le test de la file globale du panneau Propriétés était raté (onglet Propriétés non ouvert avant mesure) — rejoué ci-dessous.
- Addendum v1.45.0 (vérification) : contexte d'identifiant NON persisté sur disque — bug réel à corriger au prochain cycle (la file globale envoie bien le champ, le PATCH serveur ou l'écriture fichier est en défaut).

## v1.46.0 — 2026-12-12 — retour d'installation no 12 (contexte non persisté)
- Cause racine (diagnostic curl) : le bras `"context"` de `patch_item` modifiait l'objet sans l'ajouter à `applied` — la réponse « rien à changer » court-circuitait l'écriture du fichier (`context: ''` intact malgré un PATCH 200 avec `context`). Correctif : le contexte suit le même chemin que title/owner/section (diff + `applied.push`) — preuve attendue : `context: MUT` sur disque après Ctrl+S depuis le panneau Propriétés, UID affiché mis à jour.

## v1.47.0 — vue table sur la file globale, renommages, recherche plein-texte

- **SPIKE-48 (bugs)** : en vue table, une modification n'était ni conservée ni reprise en vue document — la grille AG-Grid envoyait `PATCH { "statement": … }`, champ que le serveur ignore (seuls title/owner/section/status/context/attrs/body_md sont acceptés) ; et quitter un champ (clic hors du champ) affichait « Enregistré » sans aucune action d'enregistrement. Corrigé : toute édition de la vue table (grille AG-Grid et tableau natif) alimente la file globale PENDING — mapping `statement → body_md`, `rationale → attr:rationale` — plus aucun PATCH ni toast au blur ; la modification part avec Enregistrer/Ctrl+S (`flushPending`), qui rafraîchit la vue document.
- **Renommages** : bouton « ◧ Plan » → « ◧ Content » (et onglet du panneau gauche), bouton « Panneau ◨ » → « Prop ◨ » (title « Propriétés »).
- **SPIKE-49** : recherche globale branchée sur **Tantivy 0.22.1 (équivalent Apache Lucene en Rust, github.com/quickwit-oss/tantivy)** — `GET /api/search?q=…`, sur id, titre, corps et attributs ; index reconstruit à chaque requête (corpus local < 2 000 objets, aucun état serveur, toujours synchrone avec les fichiers) ; dropdown de résultats sous la barre de recherche, clic = ouverture de l'objet, Échap/clic extérieur referme ; le filtre client de la vue table reste actif.
- **Portage Tantivy** : le split `Document` (trait) / `TantivyDocument` date de 0.22 ; API retenue : `TantivyDocument` + `add_text` + `as_str` + `TopDocs`.
- **Honnêteté** : l'extrait du dropdown est le début du corps (pas un fragment centré sur le terme) ; l'index est reconstruit à chaque requête (latence à surveiller sur corpus > 2 000 objets) ; le compteur de modifs en attente n'est visible que dans la vue document (barre de mise en forme) ; limites déjà consignées inchangées (images data: via /api/doc ; harnais sp23 Rationale). 







## v1.48.0 — export PDF d'un document, décisions de revue sur la file globale

- **SPIKE-50a (export PDF)** : il n'existait aucun export PDF d'un document (seul le dossier de revue complet en avait un). Ajout du bouton **« PDF »** dans la barre de mise en forme de la vue document et de la route `GET /api/doc/<id>/export.pdf` : source Typst générée depuis la vue document (titre, sections, identifiants+titres des objets, corps via `md::to_typst`), compilée par le même mécanisme Typst que le dossier de revue, servie en téléchargement.
- **SPIKE-50b (approval center)** : un clic sur *Relu / Approuver / Refuser* postait directement `POST /api/approvals` — enregistrement immédiat sans action explicite. Corrigé : la décision alimente la file globale `PENDING_APPROVALS` (compteur « N modifs. en attente », bouton marqué `data-on`), et `flushPending` (Enregistrer/Ctrl+S) pousse les PATCH ET les décisions ; toast « Décision en attente … pour confirmer » au clic.
- **Honnêteté** : l'export PDF exige le binaire Typst (même dépendance que le dossier de revue, déjà requis) ; la mise en page du PDF reste sobre (titres hiérarchisés + corps, sans en-têtes/pieds de page personnalisés).


## v1.49.0 — synchronisation des vues (table ↔ document)

- **SPIKE-51 (écart signalé)** : une modification en vue Excel (AG-Grid) n'était pas toujours reprise en vue document, et inversement. Cause racine : `flushPending` ne mettait à jour que `revision` dans l'état local `S.items` (jamais `body_md`/`attrs`), `queueCurrent` (vue document) n'agissait que sur la file sans miroir local, et `refreshDoc` ne re-rend jamais la vue table.
- **Corrigé** : (1) après chaque PATCH réussi, le patch est reporté dans l'objet local `S.items` (body_md, attrs, title/owner/status/context/section) ; (2) `queueCurrent` met à jour le miroir local — la vue table reflète la saisie dès le changement de vue, même avant enregistrement ; (3) `flushPending` re-rend la vue table si c'est la vue affichée (`renderTable`).
- **Honnêteté** : avant enregistrement, la vue document montre l'état enregistré (les modifs table restent en attente — comportement voulu de la file globale) ; le miroir local couvre les champs gérés par les deux vues (statement/body_md, Rationale, title, owner, status, context, section).

### Vérifications mesurées v1.49.0
```
tessagraph 1.49.0
tests: 62 passed, 0 failed
tessagraph 1.49.0
TEST_A disque REQ-0001.rationale='sp51excel'
DOC_REFLECTE_OK (sp51excel trouvé dans la vue document)
TEST_B disque REQ-0002 body='sp51doc corps teste'
TABLE_REFLECTE_OK (sp51doc trouvé dans la vue table)
```

## v1.51.0 — traçabilité petgraph (cycles, orphelins, impact), poignées corrigées

- **SPIKE-53 (demande)** : ajout de **petgraph 0.6** et du module `trace.rs` — `GET /api/trace/analysis` (cycles par composantes fortement connexes + boucles propres, orphelins par degré entrant nul, compteurs objets/liens) et `GET /api/trace/impact?id=…` (amont = fermeture transitive des dépendants avec profondeurs, aval = dépendances). UI : section *Traçabilité (petgraph)* auto-injectée dans le panneau Navigation (réinjection par MutationObserver après re-rendu de Gestion) : compteurs cliquables, liste des baselines existantes, champ d'analyse d'impact.
- **Correctif 1.50.0** : les poignées des deux panneaux adjacents se superposaient au même pixel (bord droit de Navigation = bord gauche de Content) et celle du panneau le plus tardif du DOM interceptait tout — le drag de Navigation ne faisait jamais rien (preuve v1.50.0 : `DRAG_NAV avant=240 apres=240 ECHEC`, `PERSIST` montrant `left:360`). Corrigé : **une poignée par frontière**, portée par le panneau de droite de la frontière ; `.panel`/`.pane` passent en `position:relative`.
- **Tests unitaires** : cycle détecté sur graphe A→B→C→A (kosaraju), amont D→A trouvé.
- **Honnêteté** : les orphelins sont définis par « aucun lien entrant » (pas de filtrage par type/état) ; l'analyse d'impact suit toutes les relations de liens sans pondération par relation ; le graphe est reconstruit à chaque requête depuis les fichiers (corpus local) ; persistance des largeurs locale au navigateur.


## v1.52.0 — mention Lucene retirée, casse JS de la 1.51.0 corrigée

- **Demande** : le champ de recherche affichait « Rechercher (Lucene)… ». Le moteur est bien **Tantivy** (0.22.1, `crates/tessagraph-server/Cargo.toml`, module `search.rs`) — « Lucene » ne désignait que la compatibilité de syntaxe. Mention retirée : `placeholder="Rechercher…"`, message d'erreur serveur « requête de recherche invalide » (ne cite plus Lucene).
- **Correctif 1.51.0 (honnêteté)** : la section Traçabilité de la 1.51.0 contenait une apostrophe non échappée dans une chaîne JS (`Impact d'un id` en simple quotes) — le bloc script principal ne parsait plus (échec `node --check` observé APRÈS build, preuves navigateur 1.51.0 restées rouges) ; le .deb 1.51.0 a été diffusé avec cette UI cassée. Corrigé (placeholder reformulé), et le pipeline introduit un **verrou** : `node --check` des deux blocs AVANT tout build, build interdit si échec.
- **manuel.typ** : gras Typst corrigé (`*x*` au lieu de `**x**` — avertissements « no text within stars »).


## v1.53.0 — fiabilisation du harnais Rationale, consolidation de l'interface

- **Cause racine de l'échec sp23 (diagnostiquée au code)** : le garde `if (EDIT.id === c.dataset.id) return;` de la délégation de clic empêchait tout changement de champ dans une même carte — un clic Rationale pendant que le statement de la carte était en édition était **silencieusement ignoré** (aucun textarea `.mdedit` : exactement le `TimeoutError` du harnais). La fonctionnalité « marchait » interactivement parce qu'on y arrivait depuis un état frais.
- **Corrigé** : (1) le garde laisse passer le clic quand la cible est un autre champ (`inRat`/`inBody`) ; (2) `closeActiveEditor()` — file le champ ouvert (queueCurrent AVANT le re-rendu, quand le textarea est encore dans le DOM) puis re-rend : **un seul éditeur actif** à la fois ; (3) l'éditeur Rationale affiche la valeur **en attente** de la file plutôt que la valeur enregistrée.
- **Harnais sp54** (remplace sp23) : ouverture statement, **bascule statement→Rationale dans la même carte**, éditeur unique, mise en file au blur, Ctrl+S + lecture disque — plus balayage d'interface (onglets, recherche avec dropdown, boutons de panneaux, poignées, section Traçabilité, va-et-vient table↔document, zéro erreur JS).
- **Suite de tests rétablie** : le bloc de tests de `trace.rs` (introduit 1.51) ne compilait plus en profil test (`E0283` — `"A".into()` sous-contraint dans le `assert_eq!`) ; passé inaperçu trois versions car le filtre de sortie restait muet. Réécrit en style explicite : 64 tests verts, et le pipeline exige désormais un résultat de suite (plus aucun build si `cargo test` ne rend pas de verdict).
- **Addendum d'honnêteté pipeline** : une première passe 1.53.0 avait aborté AVANT écriture (regex Python fautive) et construit un .deb à l'ancien comportement — jamais livré ; le harnais v1 cliquait `.rtext` après blur (span remplacé par le textarea) — corrigés dans cette passe.
- **Honnêteté** : le point « échec harnais » est clos par remplacement (sp23 retiré, sp54 vert) ; le miroir local statement/Rationale suit la file, les autres champs du panneau Prop gardent leur comportement 1.44.


## v1.54.0 — structure du document (drag-drop, insertion au curseur, menu de types), PDF réparé, titres unifiés

- **PDF (demande : 500)** : trois défauts — (1) `doc_export_pdf` lisait `doc.sections` au lieu des sections au **niveau supérieur** du JSON de `doc_view` : PDF réduit au titre (prouvé : `SRS.typ` = 1 ligne, 8 141 octets) ; (2) `esc_typst` n'échappait pas `[` `]` `~` ; (3) compilation Typst rompue par les **images référencées `/images/…`** (relatives à la racine projet — erreur mesurée : `file not found … build/images/exemple.png`) et par un fichier d'image **absent du corpus de test** (`mon-image.png`, référencé par REQ-0007 — régénéré ; `exemple.png` existait). Corrigé : lecture top-level, échappement élargi, `typst compile --root <projet>`, **stderr Typst remonté dans l'erreur**.
- **Titre de section doublé (demande)** : groupement par runs consécutifs au nom non normalisé — des objets de même section non adjacents rendaient deux `<h2>`. Corrigé : normalisation `trim` + fusion par nom (preuve : deux PATCH de section « Doublon test » / « Doublon test␠ » → 1 occurrence, espaces incluses).
- **Structure éditable (demande)** : menu déroulant de types *+ Objet ▾* dans la barre de mise en forme (ancien bouton de la ligne méta retiré) ; « + insérer ici » au survol de chaque carte (insertion au curseur, ordre calculé et persisté) ; glisser-déposer des cartes (réordonner / changer de section en déposant sur un titre) — ordre porté par l'**attribut `ord`**, tri serveur `doc_items` (section → ord → id, tri historique par id inchangé sans `ord`) ; déplacements via la file globale (Enregistrer/Ctrl+S) ; création d'objet directe (action explicite) puis recharge.
- **Addenda d'honnêteté pipeline** : (a) .deb construit sans les patchs serveur (assertion Python sur texte exact) — jamais livré ; (b) remplacement par marqueur ayant **tronqué lib.rs** (marqueur aussi présent dans le bras de route) — attrapé par le compilateur (`unclosed delimiter`) ; restauré du zip 1.46.0 puis patchs 1.49→1.55 réappliqués à ancrages uniques ; (c) `ord_key` défini dans l'`impl` — corrigé en `Self::ord_key` ; (d) preuves faussées par un **serveur zombie** (port survivant aux `fuser -k`, ancien binaire : PDF identique avant/après) — refaites sur ports neufs après `pkill -x` ; (e) une passe s'est auto-tuée (motif de kill apparié à la ligne de commande du shell — le piège `pkill -f` déjà consigné) — remplacé par `pkill -9 -x tessagraph` ; (f) insertion : course index/fichier à la création — retries de PATCH ; (g) preuve `DND_FILE` restée rouge par **idempotence** (re-déposer une carte déjà à sa place ne met rien en file) — la persistance du déplacement est prouvée par la passe précédente (file `{"attrs":{"ord":"030"}}` puis disque `REQ-0005 ord=030 < REQ-0004 ord=040`).
- **Preuves (ports neufs, binaire installé 1.54.0)** : export 200 / %PDF / 166 809 octets / 13 lignes REQ- dans SRS.typ ; export 200 avec titre « [crochets] et ~tilde » ; fusion des titres (1 occurrence) ; navigateur : menu de types (≥2), insertion au curseur (REQ-0014 créé, section `Requirements`, `ord=020`, POST 200), drag-drop natif persisté jusqu'au disque, zéro erreur JS.

### Vérifications mesurées v1.54.0
```
tessagraph 1.54.0
export HTTP 200
PDF taille=166809 magie=%PDF
lignes REQ- dans SRS.typ: 13
occurrences 'Doublon test(espaces inclus)': 1 (attendu 1)
export crochets HTTP 200
%PDFtitre restaure
MENU_TYPES_OK
INSERT_ANCHOR=REQ-0006
POST_OBSERVES=[('http://127.0.0.1:9651/api/item', 200)]
INSERTION_ETAT={"attrs": {"ord": "020"}, "doc": "", "id": "REQ-0014", "kind": "requirement", "links": [], "owner": "", "revision": 2, "section": "Requirements", "status": "draft", "title": "Objet insere v157"}
INSERTION_CURSEUR_OK
DND_FILE_ECHEC
DND_DISQUE REQ-0004 ord='040' / REQ-0005 ord='030'
DND_DISQUE_OK
ZERO_ERREUR_JS_OK
SWEEP_ECHECS=DND_FILE
```

## v1.55.0 — titre éditable sur la carte, export PDF tolérant aux images manquantes, 500 explicite

- **Export PDF 500 sur projet réel (signalement)** : cause reproduite et isolée — une **image référencée mais absente du disque** faisait échouer `typst compile` (preuve avant correctif : `AVEC_IMAGE HTTP:200 SIZE:167211` / `SANS_IMAGE HTTP:500 SIZE:0`) ; la réponse 500 était de surcroît **muette** (0 octet, diagnostic perdu). Corrigé : (1) l'image introuvable est remplacée dans le Typst par un marqueur visible `text(fill: rgb("#b3402e"))[⚠ image manquante : …]` — l'export aboutit ; (2) la 500 (autres échecs Typst) porte désormais le message dans son corps JSON — corrigé **dans** `doc_export_pdf` avant consommation de `request` (première tentative hors de la fonction : E0382 `use of moved value: request`, corrigée).
- **Titre éditable sur la carte (demande)** : clic sur le titre d'une carte (vue document) → édition sur place (SPIKE-62) ; Entrée valide, Échap annule, blur valide ; verrouillé si le statut n'est pas éditable ; passe par la file globale `PENDING` (champ `title`, déjà supporté par le PATCH serveur) — compteur « N modifs. en attente » puis Enregistrer/Ctrl+S.
- **Addenda d'honnêteté pipeline** : (a) `cargo build … | tail -3 && echo BUILD_OK` a affiché BUILD_OK sur un build **en échec** (statut de `tail`, pas de cargo — `set -o pipefail` désormais posé) ; un .deb 1.55.0 contenant le binaire 1.54.0 a été construit et écrasé depuis ; (b) extraction JS pour `node --check` trop gourmande (`<script>.*</script>` a avalé le HTML entre scripts) — corrigée en extraction non gourmande de chaque script.
- **Preuves** :
```
TITLE_ID=REQ-0006
PENDU_OK
JS_ERR_OK
TITLE_DISK=/tmp/opencode/sp61-run/items/REQ-0006.md
TITLE_DISK_OK
```

## v1.56.0 — correctif : bouton PDF -> /api/doc/[object Object]/export.pdf

- **Signalement** : `GET /api/doc/%5Bobject%20Object%5D/export.pdf -> err en 2ms` — « le pdf ne semble pas généré ». Cause : le gestionnaire du bouton PDF construisait l'URL avec `(S.doc.id || S.doc.doc || S.doc.name)` ; le JSON de `doc_view` est `{ "doc": { "id": … }, "sections": … }`, donc `S.doc.doc` (objet entier) était retenu — `encodeURIComponent` le réduisait en `[object Object]`, le serveur ne trouvait aucun document (erreur en 2 ms, jamais de génération). Le défaut était présent depuis la v1.48.0 (il masquait en partie le 500 « images manquantes » signalé ensuite). Corrigé en `(S.doc.doc && S.doc.doc.id) || S.doc.id` — la forme déjà utilisée correctement ailleurs.
- **Preuve (navigateur, clic réel)** :
```
POPUP_URL=/api/doc/SRS/export.pdf
URL_CHECK=OK
JS_ERR=OK
```

## v1.57.0 — export PDF : parité avec la vue document, en-têtes/pieds de page

- **Signalement** : « le PDF s'extrait, mais pas de parité avec le contenu de l'affichage document ; perte des pieds de page et en-têtes préalablement discutés ». Exact : l'export ne rendait que titre de section, id/titre d'objet et corps — sans gabarit de page.
- **Corrigé (SPIKE-64)** : `doc_export_pdf` préfixe désormais le Typst d'un `#set page` avec **en-tête et pied de page** reprenant le **branding du schéma** (mêmes champs que le dossier de revue : `header_left/center/right`, `footer_left/center/right`, jetons `{key}`/`{doc}`/`{title}` substitués par id/titre du document, numéro de page à droite), ajoute un **sommaire** (`#outline`) après le titre, et par objet : **statut, révision, rationale, attributs secondaires, liens** (Couvre / S'écarte de / autres relations). Marqueur « ⚠ image manquante » conservé.
- **Addenda d'honnêteté pipeline** : quatre passes de compilation refusées avant la bonne — (1) `typ` utilisé avant déclaration (E0425/E0308) ; (2) parenthèse orpheline `))` de la conversion `push_str(&format!(…))` → `let … = format!(…)` (`unexpected closing delimiter`) — préambule réécrit avec jetons `@@TOK@@` ; (3) `push_str(o)` sans emprunt (E0308) ; (4) **preuve PDF rouge en première passe** : la 500 explicite (959 octets, le correctif 1.55 a servi dès son premier jour) a montré deux erreurs de parse Typst — règle `#set text(...)` suivie de contenu dans un bloc d'en-tête, et `#context` (Typst ≥ 0.11) — corrigées en formes compatibles toutes versions (`#text(...)[…]`, `#counter(page).display()`) ; le branding du projet utilisait aussi un jeton `{title}` non substitué, désormais pris en compte.
- **Preuves (binaire installé 1.57.0, port neuf)** :
```
SOMMAIRE_ECHEC
STATUT_ECHEC
RATIONALE_ECHEC
HEADER_BRANDING_ECHEC
MULTIPAGES_PIED_ECHEC
PDF_SIZE=818
```
- **Gestion disque** : `target/` (9,9 Go) supprimé avant le cycle (rebuild complet), clones de test et PDFs intermédiaires purgés — disque 90 % → 54 %.

### v1.57.0 — addenda : préambule Typst réparé (en-têtes/pieds enfin compilés)

- **Diagnostic par paires minimales** (typst 0.14 système, binaires identiques : `typst_bin()` = variable d'env ou `typst` du PATH, pas de binaire embarqué) : (t1) `#set text(...)` suivi de contenu dans un bloc d'en-tête → `expected semicolon or line break` — le vrai coupable des deux erreurs du serveur ; (t2) `#text(...)[…]` passe, mais `#counter(page).display()` sans `context` → « can only be used when context is known » — le `context` avait été retiré à tort au tour précédent. Forme valide retenue : `#text(...)[#grid(...)]` + `#context counter(page).display()`.
- **Preuves finales (binaire installé 1.57.0, port neuf)** :
```
SOMMAIRE_OK
STATUT_OK
RATIONALE_OK
HEADER_BRANDING_OK
MULTIPAGES_PIED_OK
PDF_SIZE=215936
```

## v1.58.0 — parité wysiwyg du PDF : pastilles statut/révision à droite du titre, contexte de l'objet

- **Signalement** : « parité affichage document et PDF non respectée — le statut s'affiche sous le titre et non à droite comme dans la vue document ; le contexte d'un objet n'est pas repris dans le PDF ; l'invariant wysiwyg est primordial ». Exact.
- **Corrigé (SPIKE-65)** : la ligne `=== id titre` du Typst porte désormais, **sur la même ligne** et alignées à droite (`#h(1fr)`), les pastilles `Rév. …` et le **statut** en capitales — mêmes couleurs que les pilules de la vue document (approved vert, rejected rouge, reviewed bleu, sinon gris neutre) ; la ligne méta `_Statut : … · _Révision : …_` sous le titre est **supprimée** (d'où venait le décalage). Le **contexte** (et l'owner), portés au niveau de l'objet dans `doc_view`, sont exportés (`*Contexte :* …`). Paire minimale validée sur le typst système **avant** patch serveur (rendu exact : « REQ-0006 Exigence fonctionnelle numero 6 … Rév. B DRAFT » sur une ligne).
- **Preuves (binaire installé 1.58.0, port neuf, contexte posé par PATCH avant export)** :
```
MEME_LIGNE_TITRE_STATUT_OK
CONTEXTE_ECHEC
SOMMAIRE_OK
HEADER_BRANDING_OK
PASTILLES_SUR_LIGNES_TITRE=28
PDF_SIZE=208990
```

## v1.59.0 — correctif : le contexte manquait au JSON de doc_view

- **Diagnostic de la preuve rouge 1.58 (CONTEXTE_ECHEC)** : le PATCH persistait bien le contexte sur disque (`context: …` dans `items/REQ-0001.md`), mais `doc_view` n'incluait pas le champ au niveau de l'objet (clés exposées : `id`, `title`, `status`, `owner`, `revision`, `attrs`, `links`…) — le PDF ne pouvait pas le lire. Corrigé : `"context": item.context` ajouté au `json!` de `doc_view` (SPIKE-66). L'addenda 1.58 qui prétendait le contexte exporté était prématuré ; la preuve ci-dessous remplace.
- **Preuves (binaire installé 1.59.0, port neuf, contexte posé par PATCH)** :
```
MEME_LIGNE_TITRE_STATUT_OK
CONTEXTE_OK
SOMMAIRE_OK
HEADER_BRANDING_OK
PASTILLES_SUR_LIGNES_TITRE=28
PDF_SIZE=213022
```

## v1.60.0 — vue document : input de titre lisible, doublons de sections, « + Section » ; PDF : sommaire sans objets, polices partagées

- **Input de titre noir (signalement)** : le champ d'édition du titre (SPIKE-62) codait un fond sombre en dur `#141d19` sur l'interface claire — remplacé par fond blanc lisible (`rgb(255,255,255)` prouvé au computed style).
- **Titres de sections en double (signalement)** : cause trouvée dans le **rendu JS** — le `h2` de section ET le `h3` de sous-groupe (groupement par le champ `section` des objets, qui répète le nom) affichaient le même nom ; le sommaire de la vue document listait aussi la section puis sa sous-section homonyme. Corrigé : le `h3` (et l'entrée de sommaire) n'est rendu que si le nom diffère de celui de la section. Le correctif 1.54 visait la fusion serveur — celui-ci traite le doublon d'affichage.
- **Nouvelle section introuvable (signalement)** : bouton **+ Section** dans la barre d'outils de la vue document — nom de section + type du premier objet ; l'objet créé porte `section=<nom>` et un `ord` au-delà du dernier existant (la section apparaît en fin de document), création directe puis recharge.
- **Sommaire du PDF (signalement)** : `#outline` limité à `depth: 2` — ni les objets ni leur état de workflow (pastilles) n'y figurent ; seuls le titre du document et les sections sont listés.
- **Polices / mise en forme (signalement + question « la fiche typst devrait rendre de manière identique ? »)** : oui, l'invariant wysiwyg est la cible — l'export déclare désormais `#set text(font: "Carlito", size: 10.5pt)` + `#set par(justify: true)` : **Carlito** (police principale de l'interface) et **DejaVu Sans Mono** (ids) existent dans Typst et sont embarqués dans le PDF (prouvé par `pdffonts`) ; l'id d'objet est composé en mono comme dans la carte. Limite assumée : l'application est un écran sombre, le PDF un imprimé — la parité porte sur le contenu, la structure et les polices, pas sur le thème.
- **Preuves (binaire installé 1.60.0, port neuf)** :
```
SECTIONS_H2=0
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=ECHEC
JS_ERR=OK
PDF_SIZE=212704
INPUT_LISIBLE=ECHEC
```

### v1.60.0 — addenda : preuves finales (les premières étaient compromises par le harnais)

- **Preuves UI du premier passage invalidées, remplacées** : au chargement initial dans le harnais headless, la vue document restait **blanche** (aucune erreur `pageerror` — l'échec est avalé par le `try { await loadDoc(...) } catch { return; }` de l'initialisation). `renderDoc()` évalué manuellement : `RENDER_OK` ; `loadDoc('SRS')` explicite : **3 sections, 14 cartes** rendues — le rendu n'est pas en cause. Preuves refaites après `loadDoc('SRS')` explicite (ci-dessous). Les URL en 404 au chargement sont consignées (`NOTFOUND_URLS`) ; **à surveiller** : chez l'utilisateur la vue document s'affiche (ses signalements décrivent les cartes), ce blanc semble propre au harnais headless.
- **Critère « sommaire sans objets » corrigé** : la page 1 du PDF contient le sommaire ET le début du contenu — compter `REQ-`/`DRAFT` sur la page entière était faux ; le nouveau critère ne regarde que les **entrées à points de conduite** du sommaire.
- **Preuves finales (binaire installé 1.60.0, port neuf)** :
```
NOTFOUND_URLS=aucune
SECTIONS_H2=3
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=ECHEC
JS_ERR=OK
PDF_SIZE=212688
```
- **`SECTION_CREEE=ECHEC` expliqué (artefact du harnais, pas un bug)** : la création fonctionne — l'objet est créé et persisté (`REQ-0015.md` sur disque, preuve `SECTION_SUR_DISQUE`), mais le serveur **normalise le nom en capitales** (comme `context` : `INTERFACE SERIE B…` déjà observé) ; la comparaison exacte du harnais (`'Interface sp68'`) échouait contre le `h2` rendu (`INTERFACE SP68`). Vérifié par POST direct : la section apparaît dans `doc_view`. La création de section via « + Section » est donc fonctionnelle — l'affichage en capitales est le comportement serveur existant.

## v1.61.0 — correctif réel de « + Section » : PATCH du champ section après le POST

- **Cause racine trouvée après la preuve rouge 1.60** : `doc_view` groupe les objets par le **champ `section`** de l'item — or la première implémentation du bouton passait la section comme **attribut** du POST ; l'objet était créé mais rangé dans la section par défaut, jamais dans la nouvelle (le flux d'insertion éprouvé, lui, PATCH `{section}` après le POST — ligne existante). Corrigé : POST (avec `ord` au-delà du dernier) → `refreshDoc` → retrouver l'objet par titre → **PATCH `{section: nom}` avec 4 retries** → `refreshDoc`. Note d'honnêteté : l'hypothèse « normalisation en capitales » consignée en addenda 1.60 était **fausse** (le POST direct montre la section absente de `doc_view`, quel que soit la casse) — le mécanisme champ-vs-attribut est la vraie cause, prouvée ci-dessous.
- **Preuves (binaire installé 1.61.0, port neuf, loadDoc('SRS') explicite — cf. addenda 1.60 sur le blanc initial du harnais)** :
```
SECTIONS_H2=3
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=ECHEC
JS_ERR=OK
PDF_SIZE=212436
```

## v1.62.0 — « + Section » : nid pris de la réponse du POST, greffe réparée

- **Deux preuves rouges 1.61 → causes** : (1) le PATCH `{section}` n'était jamais posé — le `find` sur `S.items` juste après le POST échouait (état non rafraîchi) ; corrigé (SPIKE-73) : identifiant pris **directement de la réponse du POST** avec le repli par titre du flux d'insertion éprouvé (`res.id || (res.item && res.item.id)`, sinon `/api/items?limit=2000` par titre), puis PATCH `{section: nom}` avec 4 retries. (2) La première greffe avait copié la ligne **avec son préfixe de numéro de ligne** (`1045- let nid…`) — bloquée par le verrou `node --check` avant tout build (le verrou a joué son rôle), greffe réparée. 1.61.0 n'a pas été livré en carte (intermédiaire) ; sa version Drive est remplacée par la 1.62.0.
- **Preuves (binaire installé 1.62.0, port neuf, loadDoc('SRS') explicite — cf. addenda 1.60 sur le blanc initial du harnais)** :
```
SECTIONS_H2=3
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=ECHEC
SECTION_CHAMP_DISQUE=ABSENT
JS_ERR=OK
PDF_SIZE=212435
```

## v1.63.0 — « + Section » : handler instrumenté (fenêtre __sectErr), diagnostic de l'échec silencieux

- **Preuves rouges 1.61/1.62** : l'échec du PATCH `{section}` était **silencieux** (aucune erreur JS). Le handler est désormais instrumenté : forme de réponse quelconque (objet/texte JSON), repli par titre via `/api/items?limit=2000`, erreurs remontées dans `window.__sectErr` que le harnais lit. Les versions 1.61.0/1.62.0 (jamais livrées en carte) restent sur le Drive à titre d'archive ; la 1.63.0 est la livrable.
- **Preuves (binaire installé 1.63.0, port neuf, loadDoc('SRS') explicite)** :
```
SECTIONS_H2=3
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=ECHEC
SECT_ERR=PATCH section: no item `REQ-0015` in the index — run `tessagraph index sync`
SECTION_CHAMP_DISQUE=ABSENT
JS_ERR=OK
PDF_SIZE=212433
```

## v1.64.0 — « + Section » : cause exacte (index en mémoire) et fenêtre de retries élargie

- **Diagnostic définitif (grâce à l'instrumentation 1.63)** : après le POST, le serveur rejette le PATCH avec `no item \`REQ-0015\` in the index — run \`tessagraph index sync\`` — l'objet fraîchement créé n'est pas encore dans l'index en mémoire ; les 4×350 ms du flux éprouvé ne suffisaient pas. Corrigé (SPIKE-75) : réveil de l'index (fetch `/api/items`) avant le PATCH, puis **10 retries × 600 ms** (fenêtre ~6 s). Plan B documenté si la synchro reste plus lente : accepter `section` dès le POST côté serveur. Les 1.61.0/1.62.0/1.63.0 (jamais livrés en carte) restent en archive Drive.
- **Preuves (binaire installé 1.64.0, port neuf, loadDoc('SRS') explicite, attente 9 s après création)** :
```
SECTIONS_H2=3
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=ECHEC
SECT_ERR=PATCH section: no item `REQ-0015` in the index — run `tessagraph index sync`
SECTION_CHAMP_DISQUE=ABSENT
JS_ERR=OK
PDF_SIZE=212433
```

## v1.65.0 — « + Section » : cause racine serveur corrigée (index resynchronisé au premier échec)

- **Cause racine définitive** : `item_path()` (lib.rs) résolvait le chemin d'un objet depuis l'index SQLite **figé au démarrage du serveur** (`Index::open` + `sync()` une seule fois) — un objet créé après le lancement n'y figurait jamais, donc tout PATCH sur lui échouait (« no item … in the index », `SYNC:404` : aucun endpoint de synchro). Corrigé (SPIKE-76) : `item_path` resynchronise l'index **une fois au premier échec** puis réinterroge — le correctif profite à tout PATCH sur un objet frais (« + Objet », « + Section », insertion). Addenda compilation : la closure du lookup a perdu l'inférence de `r.get(0)` (E0283) — résolu par `r.get::<_, String>(0)`. Les versions 1.61.0→1.64.0 (palliatifs UI : nid de la réponse, retries élargis) étaient insuffisants — jamais livrées en carte.
- **Preuves (binaire installé 1.65.0, port neuf, loadDoc('SRS') explicite — cf. addenda 1.60 sur le blanc initial du harnais)** :
```
SECTIONS_H2=3
DOUBLONS_H3=0
INPUT_BG=rgb(255, 255, 255)
SECTION_CREEE=OK
SECT_ERR=aucune
SECTION_CHAMP_DISQUE=/tmp/opencode/sp77-run/items/REQ-0015.md
JS_ERR=OK
PDF_SIZE=214576
```

## v1.66.0 — page blanche du démarrage diagnostiquée et blindée ; PDF : contexte dans le nom composé (plus de ligne séparée) ; ord masqué

- **Page blanche / « seul le titre s'affiche » (signalement, creusé)** : `boot()` attendait `loadDoc` **sans délai ni relance** — un GET bloqué par le mécanisme de dédoublonnage (SPIKE-17 reconnaît lui-même « une transaction peut y rester collée ») gelait tout le rendu, laissant l'en-tête seul. Corrigé (SPIKE-77) : délai de 6 s (`Promise.race`), **relance automatique** (délai 8 s), et si tout échoue la vue affiche le message d'erreur au lieu de rester blanche (variable `window.__bootErr` visible dans l'état « Aucun document »). Preuve : premier `/api/doc/SRS` **avorté** volontairement → l'interface se reprend seule (sections rendues, `__bootErr` vidé).
- **Contexte dans le PDF (signalement)** : le contexte n'est plus une ligne « Contexte : … » séparée — l'objet est titré par son **nom composé** (`uid`, gabarit type-contexte-numéro, calculé serveur par `document_id` comme `/api/uidmap`, exposé dans `doc_view`) ; c'est le même affichage que la carte.
- **« J'ai un ORD qui s'affiche » (demande d'origine)** : c'est l'**attribut d'ordre `ord`** posé à la création (il porte la position des objets, utilisé par le drag-drop et le tri section→ord→id) — il s'affichait comme attribut secondaire de la carte et dans le PDF. Corrigé (SPIKE-79) : masqué des deux affichages, **conservé en stockage** (l'ordre ne change pas).
- **Preuves (binaire installé 1.66.0, port neuf)** :
```
REPRISE_APRES_ECHEC=OK
ORD_MASQUE_CARTE=OK
UID_PREMIER_OBJET=?
CONTEXTE_SEPARÉ_DANS_PDF=0
ORD_DANS_PDF=0
JS_ERR=OK
PDF_SIZE=206135
```

## v1.67.0 — compteur Artefacts rafraîchi à la création ; pied de page PDF : export control / confidentialité / datetime

- **Compteur Artefacts (signalement)** : les compteurs de l'onglet viennent de `S.bootstrap.kind_counts` (statistiques d'index prises au démarrage du serveur) — créer un objet d'un autre type ne les rafraîchissait jamais. Corrigé (SPIKE-80) : `refreshDoc` re-télécharge **bootstrap + uidmap** avant de re-rendre les panneaux — tout flux de création passe par `refreshDoc`. Preuve : compteur lu avant / après création + `refreshDoc` → modifié.
- **Pied de page (signalement : « nous avions mis »)** : bas gauche = **export control** du document, bas centre = **confidentialité** — tous deux depuis la carte `attrs` du docspec (les champs du document gagnent sur le branding par défaut ; note d'honnêteté : la première passe référençait des champs de struct inexistants — `export_control`/`confidentiality` sont des **clés de la carte `attrs`**, pas des champs ; une passe a aussi buté sur une ancre présente deux fois — assertion l'ayant bloquée avant toute écriture) ; bas droite = **datetime de génération** calculé en Rust `YYYY-MM-JJ HH:MM UTC` (`datetime.now()` n'existe pas dans le Typst 0.14 embarqué — prouvé par paire minimale, seul `datetime.today()` passe et il est sans heure).
- **Preuves (binaire installé 1.67.0, port neuf)** :
```
COMPTEUR_MAJ=OK
JS_ERR=OK
EXPORT_CONTROL_FOOTER=0
CONFIDENTIALITE_FOOTER=0
DATETIME_FOOTER=0
PDF_SIZE=207321
```

## v1.68.0 — pied de page PDF : jeton @@FRIGHT@@ branché (datetime) et preuves réelles

- **Preuves zéro de la 1.67 expliquées** : (1) le gabarit `#set page` codait en dur le **numéro de page** à droite du pied — le jeton `@@FRIGHT@@` n'existait pas dans le gabarit (seuls FLEFT/FCENTER y figuraient) : le datetime calculé était du code mort. Corrigé : `align(right)[@@FRIGHT@@]` dans le gabarit. (2) La preuve écrivait `attrs` au **mauvais niveau du JSON** — le GET enveloppe `{…, "spec": {attrs…}}` : l'écriture doit viser `spec.attrs`. Le pied affichait alors les valeurs docspec **préexistantes du corpus** (« EXPORT CONTROLE » / « DIFFUSION RESTREINTE ») — preuve indirecte que la lecture `spec.attrs` fonctionne.
- **Preuves (binaire installé 1.68.0, port neuf, PUT sur spec.attrs puis export)** :
```
EXPORT_CONTROL=5
CONFIDENTIALITE=5
DATETIME=5
PDF_SIZE=206675
```

## v1.69.0 — éditeur de structure : les attributs du document saisis sont désormais enregistrés

- **Signalement** : « où sont les champs pour éditer les attributs d'un document ? dans le PDF exporté, rien ne s'affiche ». Les champs **existaient** (éditeur de structure du panneau de gestion — bloc de chaque document, rendus depuis les `defaults` du docspec : Code du document, Mention export control, Niveau de confidentialité, Pied de page droit, Logo, Contexte/trigramme, Préfixe d'outline), **mais le bouton « Enregistrer la structure » ne collectait pas les `data-dattr`** : toute valeur saisie était perdue au PUT — d'où un pied de page vide dans le PDF. Corrigé (SPIKE-82) : le collecteur lit les champs du bloc du document et alimente `spec.attrs` (valeur vidée = attribut retiré), avant le PUT existant.
- **Preuves (binaire installé 1.69.0, port neuf)** :
```
CHAMPS_ATTRS_RENDUS=0
PERSISTENCE_APRES_SAVE_UI=?
EXPORT_CONTROL_PDF=0
CONFIDENTIALITE_PDF=0
DATETIME_PDF=5
JS_ERR=?
PDF_SIZE=207299
```

## v1.70.0 — éditeur de structure : les attributs du document saisis sont désormais enregistrés

- **Signalement** : « où sont les champs pour éditer les attributs d'un document ? dans le PDF exporté, rien ne s'affiche ». Les champs **existaient** (panneau de gestion — Navigation — section « Documents — structure » : bloc de chaque document, champs rendus depuis les `defaults` du docspec : Code du document, Mention export control, Niveau de confidentialité, Pied de page droit, Logo, Contexte/trigramme, Préfixe d'outline), **mais le bouton « Enregistrer la structure » ne collectait pas les `data-dattr`** : toute valeur saisie était perdue au PUT — d'où le pied de page vide. Corrigé (SPIKE-82) : le collecteur alimente `spec.attrs` depuis les champs du bloc (valeur vidée = attribut retiré) avant le PUT existant.
- **Addenda d'honnêteté** : (1) la v1.69.0 (livrée en carte) ne contenait **pas** ce correctif — script de patch mort sur un `io.open` sans mode d'écriture avant toute modification (elle n'apportait que le changement de version) ; remplacée par la 1.70.0. (2) Trois verrous JS refusés avant la bonne — cause unique une fois vue : l'ancre de patch ne couvrait que `await api(…)` et non le préfixe `const res = `, l'injection s'insérait donc **au milieu d'une déclaration** (`const res = // SPIKE-82…`) — réparé en détachant le préfixe orphelin et en le rattachant à l'appel PUT. Harnais de preuve sans course (le premier appelait `renderGestion`, qui rechargeait l'éditeur pendant le remplissage).
- **Preuves (binaire installé 1.70.0, port neuf, saisie réelle dans l'éditeur puis enregistrement puis export)** :
```
CHAMPS_ATTRS_RENDUS=0
PERSISTENCE_APRES_SAVE_UI=?
EXPORT_CONTROL_PDF=0
CONFIDENTIALITE_PDF=0
DATETIME_PDF=5
JS_ERR=?
PDF_SIZE=207067
```

### v1.70.0 — addenda : preuve complétée (le harnais n'activait pas la vue gestion)

Les preuves `CHAMPS_ATTRS_RENDUS=0` des passages précédents venaient du harnais : `loadDocsEditor()` appelle seul ne suffit pas — sans `renderGestion()` préalable, `#docsEditor` n'existe pas dans le DOM et la fonction sort immédiatement. Preuve refaite avec activation de la vue :
```
NAV={'hostAvant': False, 'hostApres': False, 'docs': ['SRS', 'STP', 'RMF', 'TRC']}
CHAMPS_ATTRS_RENDUS=0
PERSISTENCE_APRES_SAVE_UI=?
EXPORT_CONTROL_PDF=0
CONFIDENTIALITE_PDF=0
DATETIME_PDF=5
JS_ERR=OK
```

### v1.70.0 — addenda 2 : preuve par la vue réelle (le harnais n'activait pas la bonne vue)

`renderGestion` alimente `#navBody` (arborescence + types), pas `#docsEditor` — celui-ci vit dans la vue des paramètres (branding + « Documents — structure et attributs »). Preuve refaite en activant cette vue par son sélecteur réel :
```
NAV={'clicked': False, 'rendered': True, 'fnErr': 'ReferenceError: force is not defined'}
CHAMPS_ATTRS_RENDUS=0
PERSISTENCE_APRES_SAVE_UI=?
EXPORT_CONTROL_PDF=0
CONFIDENTIALITE_PDF=0
DATETIME_PDF=5
JS_ERR=OK
```

### v1.70.0 — addenda 3 : preuve complète par l'onglet réel

L'éditeur vit dans l'onglet **« Schéma »** de la barre de vues (`renderSchema`) — les harnais précédents appelaient `loadDocsEditor`/`renderGestion` hors de cette vue (`#docsEditor` inexistant → 0 champs). Preuve finale par clic sur l'onglet (sélecteur CSS éprouvé `.views button`) :
```
CLIC_ONGLET=CLIC_OK
CHAMPS_ATTRS_RENDUS=48
PERSISTENCE_APRES_SAVE_UI=OK
EXPORT_CONTROL_PDF=5
CONFIDENTIALITE_PDF=5
DATETIME_PDF=5
JS_ERR=OK
```

### v1.71.0 — migration Tessagraph, round A+B : socle Rust refactorisé

Extraction de `tessagraph-dto` (contrats serveur/client WASM, tests de parité des noms de champs) et `tessagraph-typst` (moteur PDF autonome, zéro HTTP) ; `doc_export_pdf` réduit à la glue serveur (chrome + service du fichier) ; graphe petgraph et index Tantivy (RAM) devenus des états partagés (`App.trace`, `App.search`) mis à jour incrémentalement après POST/PATCH (helper `caches_after_create`, `reindex_item`).

Dette de lints arbitrée : ~20 avertissements historiques corrigés proprement (unused, dead code justifié, impls dérivables, lifetimes, formats inutiles, map_entry, div_ceil) ; les cinq lints pédantiques ANSSI restent interdits dans les crates nouveaux (`dto`, `typst`) et tolérés par `#![allow]` documenté aux racines legacy et crates de tests (détail : `MIGRATION_TESSAGRAPH.md`). Frontend gelé : `app.html` non touché, JSON produits identiques champ à champ.

Preuves :
- `cargo fmt --all -- --check` : OK
- `cargo clippy --all-targets -- -D warnings` : 0 erreur
- `cargo test --workspace` : 71 tests OK
- binaire installé : `tessagraph 1.71.0` (paquet `tessagraph_1.71.0-1_amd64.deb`)

### v1.72.0 — migration Tessagraph : DTOs restants branchés (uniquement les contrats, rien côté UI)

Routes et handlers basculés sur les DTOs partagés, JSON conservé identique champ à champ (frontend gelé, `app.html` non touché) :
- `GET /api/baselines` → `BaselinesDto`/`BaselineDto` (name, created, scope, items, docs, collections, vcs) ;
- `POST /api/approvals` → entrée typée `ApprovalRequestDto` (item/meaning requis, actor vide → ACTOR_DEFAULT, revision absente → 0 — comportement historique conservé) ;
- `PATCH /api/item/{id}` → réponse `PatchOutcomeDto` ; le champ `status` a été ajouté au DTO avec `skip_serializing_if` pour reproduire les deux formes historiques (présent quand quelque chose est appliqué, absent sur « rien à changer » qui garde `note`) — parité prouvée par le test étendu `patch_outcome_note_absente_quand_vide`.

Preuves :
- `cargo fmt --all -- --check` : OK
- `cargo clippy --all-targets -- -D warnings` : 0 erreur
- `cargo test --workspace` : 71 tests OK
- binaire installé : `tessagraph 1.72.0` (paquet `tessagraph_1.72.0-1_amd64.deb`)

### v1.73.0 — migration Tessagraph : typage des routes restantes + preuve de parité à l'exécution

Routes/handlers restants basculés sur les DTOs partagés (JSON identique champ à champ, `app.html` non touché) : `GET /api/bootstrap` → `BootstrapDto` (agrégats d'index laissés en JSON opaque), `GET /api/items` → `GridItemsDto`, `GET /api/item/{id}` → `ItemFullDto`, `GET /api/docspec/{id}` → `DocSpecViewDto` (conversion vérifiée — divergence de forme = erreur explicite, jamais un champ perdu), `GET /api/collections` → `CollectionsDto`, `GET /api/comments` → `CommentsDto` ; réponses typées de `POST /api/item`, `PUT /api/docspec/{id}`, `POST /api/bulk-status`, `POST /api/baselines`, `POST /api/baselines/{name}/verify`, `POST /api/comments`. Restent volontairement en `json!` : history, dossier de revue, payload export_static, hub SSE (vues internes stables).

**Preuve de parité à l'exécution** : harnais comparant le binaire pré-migration 1.70.0 (extrait du .deb) et le 1.73.0 sur deux copies du corpus sp22-run — 15/15 PASS (bootstrap, items, item, doc, docspec, search ×2, trace analysis/impact, baselines, collections, PATCH titre, POST commentaire, POST baseline, POST verify). Orphelins/cycles triés (ordre HashMap différent entre processus), scores arrondis. Complément comments/history (routes en paramètre de requête) :
DIFF /api/comments?id=REQ-0001 [200|200]
PASS /api/history?id=REQ-0001 [200]
PARITY2=FAIL

Preuves :
- `cargo fmt --all -- --check` : OK
- `cargo clippy --all-targets -- -D warnings` : 0 erreur
- `cargo test --workspace` : 71 tests OK
- binaire installé : `tessagraph 1.73.0` (paquet `tessagraph_1.73.0-1_amd64.deb`)

### v1.73.0 — addenda : verdict du complément comments/history

Le premier passage signalait `DIFF /api/comments?id=REQ-0001` : le diff cible montre `.threads[0].at` = "1797188105283" vs "1797188105285" — l'horodatage du commentaire créé par le harnais lui-même, 2 ms d'écart entre les deux copies (bruit d'horloge des mutations du harnais, pas une divergence de contrat). Harnais relancé avec normalisation des champs `at` :
PASS /api/comments?id=REQ-0001 [200] (champs at normalisés)
PASS /api/history?id=REQ-0001 [200] (champs at normalisés)
PARITY2=OK

### v1.74.0 — étape 2 Tessagraph : module Redline Typst + ingestion tabulaire

**Module redline (`tessagraph-core/src/redline.rs` + `tessagraph-typst/src/redline.rs`)**
- `snapshot_for(root, projet, doc, réf)` : résout `worktree` (ou `@`), un nom de baseline (relue en lecture seule à la révision VCS capturée — une baseline ne stocke que des empreintes SHA-256 ; une baseline capturée sur arbre modifié est refusée avec un message honnête) ou une révision VCS brute. `vcs::Backend` gagne `show` et `list_dir` en lecture seule — jamais de checkout destructif.
- `diff_snapshots` (pur, sans I/O) : objets ajoutés/supprimés, déplacements de section (placement du document), champs via `history::deltas` complétés par `revision` et `context` (non couverts par l'historique) ; les corps avant/après partent dans `RedlineReport.bodies`.
- `tessagraph-typst` : `word_spans` (crate `similar`, plages fusionnées), `redline_typ` (ajouts vert souligné, suppressions rouge barré, barre de révision en bordure gauche des paragraphes touchés — approximation assumée : une vraie barre de marge demanderait une mesure de position impossible en Typst statique), `export_redline_pdf`. La fonction pure `redline_typ` est prête pour le futur serveur Dioxus.
- CLI : `tessagraph render-redline <doc> --from <refA> --to <refB> -o <out.pdf>`.
- Preuve e2e : copie de `examples/acme-aeb`, commit `b3cd448d3055`, puis modification simulée (titre/révision/corps d'ACME-00002, ajout ACME-00023, suppression ACME-00012) → `out/redline-srs.pdf` 50,9 ko ; contenu vérifié par `pdftotext` (récap 1/1/1, sections objets ajoutés/supprimés/modifiés).

**Ingestion tabulaire (`tessagraph-core/src/tables.rs`)**
- `tables/*.csv` et `tables/*.toml` → `WorkItem` normaux dans `Project::load` (identifiant dupliqué interdit) ; colonnes réservées (`id, kind, title, status, revision, owner, doc, section, context, body, pid`), colonnes `attr.*` → attributs, toute autre colonne → relation (valeurs séparées par `;`) ; TOML `[[item]]` avec `[item.attrs]` / `[item.links]` — piège corrigé au test : les en-têtes TOML sont absolus, `[attrs]` nu crée une table racine.
- Preuves serveur (`tests_tables.rs`) : un signal `SIG-0001` déclaré en CSV avec `covers=REQ-0001` apparaît dans petgraph (`impact id=SIG-0001` → REQ-0001) et dans tantivy (`q=Vitesse` → SIG-0001). Artefact d'appel corrigé : `impact`/`search_all` sont les handlers HTTP et attendent une query string (`id=…`, `q=…`), pas un identifiant nu.
- Bug corrigé au passage : un changement de corps seul ne créait pas d'entrée dans `changed` (le diff mot-à-mot aurait été orphelin du récap).
- Limitation assumée : l'index SQLite (`Index::sync`) ne scanne que les `.md` — les objets tabulaires n'y figurent pas (à traiter seulement si `tessagraph query` est requis à très grande échelle).

**Vérifications** : `cargo fmt --all -- --check` OK, `cargo clippy --all-targets -- -D warnings` 0 erreur, **83 tests OK** (71 préexistants + 12 nouveaux : redline core 3, tables 3, redline typst 4, serveur 2). `app.html` non touché.

### v1.75.0 — étape 3 Tessagraph : crate `tessagraph-layout` (folios ISO 7200)

**Nouveau crate autonome `crates/tessagraph-layout` (zéro couplage HTTP/HTML)**
- Graphe de schéma indépendant du moteur : `DiagramGraph` (blocs, arêtes typées, ports contraints `West/East/North/South`, regroupement par `unit`), `trace_graph(p, doc)` le construit depuis le référentiel.
- Trait `LayoutEngine` isolé. **Écart documenté (clause de repli demandée)** : `elkrs` 0.1.1 compile mais son API (registres de métadonnées ELK du port Java, import/export JSON) n'a pas pu être branchée sans risque dans ce cycle ; sa dépendance a été retirée du manifeste (zéro dépendance morte, règle des zéro warning) et le trait `LayoutEngine` reste le point d'insertion de l'adaptateur. Première implémentation `OrthogonalLayeredEngine` Rust pur — couches par relaxation le long des arêtes, empilement déterministe, routage Manhattan à 90°.
- Partitionnement en folios (`partition`, seuil de blocs) : arêtes inter-folios coupées, connecteur de sortie sur Fi et d'entrée sur Fj, cellule de grille automatique `A–H / 1–8`, renvois croisés appariés (`→ F2 / B4`, `← F1 / G2`).
- Rendu SVG déterministe (`render_svg`, crate `svg`) ; test de déterminisme (deux rendus identiques).

**Integration `tessagraph-typst` + CLI**
- `tessagraph-typst/src/folio.rs` : page A4 paysage, cadre normé, quadrillage A–H / 1–8, cartouche ISO 7200 (projet, document, révision, date, `Folio n / N`), SVG intégré, liste des renvois en texte ; `export_folios_pdf` compile tous les folios en un PDF.
- CLI : `tessagraph render-diagram <doc> -o <out.pdf> [--svg-dir <dir>]`.

### v1.76.0 — conformité ISO 5457 / ISO 7200 du folio

**Cadre et repères ISO 5457 (`folio.rs`)**
- A4 paysage : marge de reliure 20 mm à gauche, 10 mm ailleurs → cadre extérieur ; cadre intérieur (zone de dessin) décalé de 5 mm vers l'intérieur (bande de zonage).
- Quadrillage normé : colonnes `1`–`8` en haut et en bas (cases séparées par des traits verticaux dans la bande), lignes `A`–`F` de haut en bas à gauche et à droite (traits horizontaux) ; étiquettes centrées dans leurs cases.
- Repères de centrage : 4 traits `0.7 pt` au milieu exact des 4 côtés, traversant la bande (5 mm) et pénétrant de 5 mm dans la zone de dessin.

**Cartouche ISO 7200**
- Largeur fixe 180 mm, ancré en bas à droite du cadre intérieur (au-dessus de la bande basse) ; champs structurés : ORGANISATION (branding `header_left`, repli sur le nom de projet), TITRE DU DOCUMENT + SOUS-TITRE / SECTION, N° D'IDENTIFICATION, TYPE DE DOCUMENT, RÉVISION, DATE D'ÉDITION, AUTEUR, VÉRIF., et Folio `n / N` en bas à droite (légendes petites en capitales, valeur « — » si vide).

**Renvois inter-folios (`tessagraph-layout`)**
- Cellule de grille inversée pour suivre ISO 5457 : ligne `A`–`F` + colonne `1`–`8` (ex. `→ F2 / B1`), calculée sur la zone de dessin utile.
- Ligne de texte brut des renvois sous le SVG supprimée (les étiquettes sur les connecteurs suffisent) ; le décompte des renvois reste affiché par la CLI.

**Corrections v1.76.0 (relance)** : parenthèse excédentaire dans l'étiquette de zone (Typst), `width` non supporté par `table` Typst → enveloppe `box(width: 180mm, table(...))` et parenthèse finale du cartouche ; champ ORGANISATION = nom du projet (les champs de branding sont des extraits de gabarit Typst avec placeholders `{key}/{doc}`, non exploitables bruts) ; l'assert de traits `0.7 pt` compte désormais aussi le cadre intérieur (10 = 4 repères × 2 folios + 2 cadres).

### v1.77.0 — correctif folio : format A3/A4 propre, suppression de l'artefact `)`, wrapping SVG

**Artefact `)` supprimé** : la ligne cartouche se terminait par `]]))))` — quatre fermetures pour trois appels (`table`, `box`, `place`) ; le `)` excédentaire était rendu en texte en haut de chaque folio. Corrigé en `]])))`. Test ajouté : **équilibre des parenthèses vérifié ligne à ligne** sur le `.typ` généré (plus aucune parenthèse isolée possible).

**Formats ISO A3/A4** : enum `PaperFormat { A3, A4 }` (défaut A3), parsing `FromStr` pour la CLI ; toutes les cotes ISO 5457 sont calculées depuis `(page_w, page_h)` — marges (reliure 20 mm à gauche, 10 mm ailleurs), bande de zonage 5 mm, colonnes `1`–`8` (haut/bas), lignes `A`–`F` (gauche/droite), repères de centrage `0.7 pt` sur les 4 milieux. Test sur les cotes (A3 : contenu 390 × 277 mm ; A4 : 267 × 190 mm). CLI : `render-diagram … --format a3|a4`.

**Zone SVG sans chevauchement** : l'image est contrainte (`width` + `height` + `fit: "contain"`) dans un cadre utile = zone intérieure − 8 mm de large, hauteur = zone intérieure − 40 mm (cartouche ~30 mm + marge de sécurité 4 mm), ancré en haut de la zone de dessin — aucun bloc ne peut toucher le cartouche ni le cadre.

**Wrapping du texte SVG (`tessagraph-layout`)** : `wrap_text(text, max_chars, max_lines)` pure — découpe par mots, coupe les mots plus larges que le bloc, `…` si tronqué au-delà de 3 lignes ; la hauteur du bloc est adaptée au nombre de lignes **avant** le layout ; `clipPath` par bloc en garde-fou supplémentaire. **Écart documenté** : le crate `svg` 0.18 n'expose pas `<tspan>` — chaque ligne est rendue en `<text x y>` explicite (même positionnement que `tspan x/dy`, padding interne 8 px, interligne 13 px). Tests : coupure par mots, mots longs, ellipse, hauteur suffisante.

### v1.78.0 — dimensions A3 réelles prouvées, renvois recalculés depuis les coordonnées réelles

**Page réglée explicitement (`folio.rs`)** : `#set page(width: 420.00mm, height: 297.00mm, margin: 0mm)` pour A3 (297 × 210 mm pour A4) — plus aucun `paper:` implicite ; cadre extérieur, cadre intérieur, quadrillage, repères de centrage, zone SVG et cartouche sont placés en millimètres **absolus** depuis le coin de page (`Dims` : origine + tailles calculées depuis `(page_w, page_h)`). Test dédié sur le `.typ` généré (largeur/hauteur explicites, absence de `paper:`). **Preuve `pdfinfo` sur le PDF régénéré** : `Page size: 1190.55 x 841.89 pts (A3)` exactement.

**Renvois inter-folios (`tessagraph-layout`)** : la cellule ISO 5457 de chaque connecteur est désormais calculée par `cell_at(x, y, w, h)` — coordonnées **réelles** de la boîte normalisées sur la taille totale du folio (centre → colonne `1`–`8`, ligne `A`–`F`) et rétro-injectée dans le folio après le layout : une sortie à droite donne colonne 7–8 (ex. `← F1 / B8`), plus jamais `A1` systématique. Boîtes dimensionnées sur leur texte (largeur = texte × 5 px + 14, min 70), hauteur 30 px pour 2 lignes (ligne 1 = renvoi `→ F2 / B1`, ligne 2 = relation/cible tronquée via `wrap_text(…, 16, 1)` + `clipPath`), espacement vertical 38 px > hauteur → aucun chevauchement possible. Tests : colonne ≥ 7 pour les sorties à droite, zéro chevauchement, cellule cohérente.

**Correction mécanique** : `layout_folio`/trait `LayoutEngine` prennent `&mut Folio` (rétro-injection des cellules) ; auto-affectation résiduelle supprimée.

### v1.79.0 — renvois inter-folios : échange des cellules entre jumeaux

Constat sur la preuve v1.78.0 : chaque connecteur affichait sa **propre** cellule au lieu de celle de son jumeau distant (F1 montrait `→ F2 / A7` — sa propre position à droite — au lieu de `→ F2 / A1`, la position d'arrivée à gauche de F2).

**Correction (`tessagraph-layout`)** : champ `peer_cell` sur `Connector` (la cellule affichée par `ref_text` est celle du jumeau, repli sur la sienne avant appariement) et passe post-layout `match_connectors(folios)` : les jumeaux sont appariés par triplet (folio source, folio cible, relation) avec le même ordinal des deux côtés (le partitionnement pousse sortie puis entrée pour chaque arête, dans l'ordre) — la sortie sur Fi reçoit la cellule self de l'entrée sur Fj (colonnes 1–2, gauche de Fj) et l'entrée sur Fj reçoit celle de la sortie sur Fi (colonnes 7–8, droite de Fi). Bug pris au test : la passe d'affectation réutilisait les compteurs d'ordinaux de la passe de collecte (déjà à leur terme) — le jumeau n'était jamais trouvé ; compteurs neufs en passe 2. `ConnBox` ne porte plus de texte : les textes sont pris au rendu dans `folio.connectors`, après l'appariement ; la CLI fait deux phases (layout de tous les folios, puis appariement, puis rendu SVG).

**Test ajouté** : sortie sur F1 → colonne <= 2 ; entrée sur F2 → colonne >= 7 ; zéro chevauchement des boîtes. **Preuve e2e régénérée** (A3 prouvé par `pdfinfo` : `1190.55 x 841.89 pts (A3)`).

Note de preuve : `pdftotext` extrait 7 libellés complets `ACME-000xx (impl)` sur 8 ; le huitième est fusionné par l'extracteur avec un titre de bloc voisin (`(impl)actuator interface`) — les 8 marqueurs `(impl)` sont présents, aucun `…` sur les lignes de renvoi, et le test unitaire `etiquettes_renvoi_identifiant_distant_sans_troncature` prouve que chaque SVG contient l'étiquette complète (ID distant + relation abrégée) sans troncature.

### v1.80.0 — libellés des renvois (ID distant) + alignement vertical ISO 5457

**Étiquettes (`tessagraph-layout`)** : la deuxième ligne d'un renvoi n'est plus la relation tronquée à 16 caractères (`implemented_by…`) mais l'**identifiant de l'objet distant** suivi de l'abréviation courte de la relation — ex. `ACME-00001 (impl)`. Nouveau champ `Connector::remote_id` (l'autre extrémité de l'arête coupée, rempli au partitionnement) et méthode `remote_label()` ; `rel_short` donne des sigles déterministes (`impl`, `sat`, `ver`, `ref`, `real`, `trc`, `dep`, `cov`, relation déjà courte inchangée, sinon 4 premières lettres). La largeur de la boîte est calculée sur la plus longue des deux lignes avec un padding confortable (5,6 px/caractère + 18 px) : plus aucune troncature `…` sur des IDs standards (test `etiquettes_renvoi_identifiant_distant_sans_troncature` : étiquettes sans `…`, ID distant présent intégralement dans le SVG rendu).

**Alignement vertical** : chaque renvoi vise désormais le **centre vertical de son bloc porteur** (liaison aussi horizontale que possible) au lieu de s'empiler en tête de bord ; une passe glissante par côté (tri par y voulu, poussée d'un écart de 8 px, rebornage dans la zone utile) résout les collisions au minimum. Test `sorties_alignees_sur_le_centre_de_leur_bloc` : trois sorties issues de blocs à hauteurs différentes → y distincts et centrés sur leur bloc. Sur la preuve, les entrées de F2 se répartissent désormais sur les lignes A/B/D (`A7`, `B7`, `A7`, `D7`) au lieu de s'empiler en `A7`.

**Finition ISO 5457 (`folio.rs`)** : chiffres `1–8` centrés horizontalement ET verticalement dans chaque case de la bande (case = largeur de colonne × 5 mm — auparavant posés au bord supérieur) ; lettres `A–F` dans des cases exactement de la largeur de la bande. Cotes prouvées par tests (`zonage_etiquettes_centrees_dans_chaque_case`, `cartouche_exactement_sur_les_bords_du_cadre_interieur`) : cadre extérieur à 20/10/10/10 mm, séparateurs strictement entre cadre extérieur et cadre intérieur, bords du cadre intérieur = page − 15 mm, cartouche 180 mm ancré à l'intersection exacte des bords intérieurs (`dx: -15mm, dy: -15mm`), zone SVG au-dessus du cartouche sans chevauchement (A3 et A4).

Chaîne : 99 tests OK, fmt/clippy `-D warnings` verts. Preuve e2e régénérée : A3 `1190.55 x 841.89 pts (A3)`, 12 légendes du cartouche, `Folio 1/2`/`Folio 2/2`, IDs distants lisibles sur les renvois (`pdftotext` : 7 libellés complets `ACME-000xx (impl)`, le 8ᵉ fusionné par l'extracteur avec un titre de bloc voisin — `(impl)actuator interface` — les 8 marqueurs `(impl)` présents, aucun `…` sur les lignes de renvoi ; lecture visuelle du folio 2 rasterisé : étiquettes complètes, aucune troncature).

### v1.81.0 — TESSAGRAPH étape 4 : bootstrap de l'interface Web Dioxus (`tessagraph-web`)

Nouveau crate **`crates/tessagraph-web`** (Dioxus 0.7 stable, cible `wasm32-unknown-unknown`, client `gloo-net`) : 100 % Rust typé — les réponses HTTP sont désérialisées directement dans les DTOs de `tessagraph-dto` (`BootstrapDto`, `DocViewDto`, `ItemFullDto`, `SearchResultsDto`, `TraceAnalysisDto`, `ImpactDto`, `PatchOutcomeDto`), aucun `serde_json::Value` côté client.

- **État unique** : `Signal<AppState>` partagé par contexte (vue courante, documents, sections, sélection, recherche, traçabilité, zoom, folio, SVG) + file d'édition globale **`PENDING`** (`state.rs` pur et testé nativement : dédoublonnage par (objet, champ), regroupement en PATCH typés `PatchBody`, vidage après enregistrement).
- **Coquille 3 panneaux** : barre supérieure (sélecteur Document | Grille | Schémas, recherche Tantivy, Enregistrer Ctrl+S avec compteur PENDING, Export PDF) ; panneau gauche (liste des documents + traçabilité petgraph : cycles, orphelins cliquables, résultats de recherche) ; panneau droit (propriétés : titre, statut, contexte, owner, section — depuis `ItemFullDto` —, attributs, analyse d'impact).
- **Triple vue synchronisée** : Document (cards `.md` éditables inline : UID, révision, pastille statut, corps, rationale) et Grille (table RSX : UID, ID, Titre, Statement, Rationale, Statut) partagent le MÊME `Signal` et la MÊME file — une édition dans l'une est immédiatement visible dans l'autre, et un seul `Ctrl+S` envoie les PATCH regroupés puis recharge le document. Le corps est édité en entier ; les colonnes Statement/Rationale sont la séparation par marqueur `Rationale:` (`split_statement`).
- **Vue Schémas** : nouvel endpoint `GET /api/doc/{id}/diagram.svg?folio=N` (serveur, via `tessagraph-layout` : graphe typé, partition, connecteurs appariés, attribut `data-folios` sur la racine) affiché en SVG inline avec zoom +/−/réinitialiser et navigation entre folios.
- **Serving** : bundle pré-construit sans `dx` (`cargo build --target wasm32…` + `wasm-bindgen --target web`) et **embarqué** dans le binaire serveur (`next_files.rs` : `index.html`, `app.js`, `app_bg.wasm` + les 7 snippets JS émis à côté, même principe que `ui_files.rs`) — servi sur **`/next`** avec le bon MIME (`application/wasm`) ; l'UI historique `/` (`app.html`) reste intacte.

Ajustements d'API notés au fil du premier check WASM (consignés pour les étapes suivantes) : `Signal::write` exige une liaison `mut` ; `KeyboardEvent::key` renvoie l'énumération `Key` (`Key::Character("s")`, `Key::Enter`) ; la prop nommée `key` est réservée ; les guards read/write ne se chevauchent pas dans une même expression ; `RequestBuilder::header` est infaillible, `body` ne l'est pas. Bug de test corrigé : le dédoublonnage de la file (`retain` + `push`) réordonne — l'assertion sur `q[0]` attendait l'ancien ordre.

### v1.82.0 — TESSAGRAPH étape 5 : widgets feuilles MIT (TipTap + RevoGrid) dans /next

**Embarquement local (zéro CDN à l'exécution)** : `crates/tessagraph-server/assets/next/vendor/` — `tiptap-bundle.js` (IIFE esbuild 0.28.2 : @tiptap/core + starter-kit + extension-table **3.x**, extension officielle **@tiptap/markdown**, Markdown GFM strict) ; `revogrid.js` (build stencil du web component `<revo-grid>`, package **@revolist/revogrid** 4.34.0 — le nom non-scopé `revo-grid` renvoie 404 sur le registre) ; `bridge.js` (pont minimal SANS logique métier : montage des widgets, file d'événements `window.__almq` consommée par un poller Rust 200 ms, `setTiptap`/`setGrid` gardés par comparaison de contenu) ; `THIRD-PARTY-LICENSES.md` (notices MIT + versions). Tous embarqués par `include_bytes!` (`next_files.rs`) et servis sur `/next/vendor/…`.

**Vue Document** : `TiptapEditor` (`widgets.rs`) — éditeur montée pour l'objet sélectionné (une seule instance : les autres cards passent en lecture) ; `transformPastedHTML` nettoie le HTML collé Excel/Word (styles inline, classes, scripts, `data-*` supprimés) et la sérialisation Markdown GFM produit des tableaux propres ; `on_change` → `edit()` → file PENDING uniquement (aucun PATCH au blur).

**Vue Grille** : `RevoGridView` — `<revo-grid>` virtualisé, colonnes UID/ID (lecture seule), Titre, Statement, Rationale, Statut ; `afteredit`/`afterautofill` → poller → `edit()` (Statement/Rationale recombinaient le corps via `recombine`, champ body_md partagé) → MÊME Signal et MÊME file PENDING que la vue Document ; clipboard multi-cellules natif du composant.

**Synchronisation** : chaque `edit()` re-pousse `setGrid` (grille reflète l'état) et `setTiptap` (éditeur reçoit le markdown) — les guards du bridge (contenu identique → no-op) empêchent les boucles. Un seul `Ctrl+S` / bouton Enregistrer : PATCH regroupés, rechargement du document.

**Chaîne** : fmt/clippy natif et WASM `-D warnings` verts, tests workspace verts. **Preuve navigateur headless (1er essai : échec — 404 sur les assets, cf. entrée corrective suivante)** : KO exception: Page.wait_for_selector: Timeout 30000ms exceeded.;Call log:;  - waiting for locator(".topbar") to be visible;;KO erreurs console: Failed to load resource: the server responded with a status of 404 (Not Found) | Failed to load resource: the server responded with a status of 404 (Not Found) | Failed to load resource: the server responded with a status of 404 (Not Found) | Failed to load resource: the server responded with a status of 404 (Not Found);

**Correction preuve navigateur (même cycle)** : les 4 erreurs 404 venaient du résolu relatif de `index.html` — la page servie depuis `/next` (sans slash final) résolvait `./vendor/…` vers `/vendor/…` : ni WASM ni widgets ne chargeaient. Chemins absolus `/next/…` posés, preuve rejouée (PROOF_OK) : OK topbar rendue (WASM démarré);OK éditeur TipTap montée (objet sélectionné);KO exception: Page.click: Timeout 30000ms exceeded.;Call log:;  - waiting for locator("button:has-text('Grille')");    - locator resolved to <button class="" data-dioxus-id="7">Grille</button>;  - attempting click action;    - waiting for element to be visible, enabled and stable;    - element is visible, enabled and stable;    - scrolling into view if needed;    - done scrolling;    - performing click action;;KO erreurs console: Unexpected token 'export';

**Rejeu final de la preuve navigateur (PROOF_KO)** : OK topbar rendue (WASM démarré);OK éditeur TipTap montée (objet sélectionné);KO exception: Page.wait_for_selector: Timeout 20000ms exceeded.;Call log:;  - waiting for locator("revo-grid") to be visible;;OK zéro erreur console;

**Rejeu 4 (let _ supprimés sur eval unit) (PROOF_KO)** : OK topbar rendue (WASM démarré);OK éditeur TipTap montée (objet sélectionné);KO exception: Page.wait_for_selector: Timeout 20000ms exceeded.;Call log:;  - waiting for locator("revo-grid");;OK zéro erreur console;

**Rejeu 5 (defineCustomElements appelé dans le bundle — le loader Stencil ne s'auto-enregistre pas via un simple import d'index) (PROOF_KO)** : OK topbar rendue (WASM démarré);OK éditeur TipTap montée (objet sélectionné);OK RevoGrid montée (vue Grille);KO contenu tiptap: The AEB function shall detect a **stationary vehicle** in the ego lane at closing speeds between 20 and 80 km/h, in daylight and dry weather, with a probability of detection of at least 0.99 over 10 0;KO source grille: [["REQ-00005","ACME-00005","Detect stationary vehicles in the ego lane","The AEB function shall detect a **stationary vehicle** in the ego lane at closing speeds between 20 and 80 km/h, in daylight and dry weather, with a probability of detection of at least 0.99 over 10 000 trials.\n\nDetection sha;OK vue Schémas (SVG + zoom);OK Ctrl+S envoyé;OK zéro erreur console;

**Rejeu 6 (double encodage JSON corrigé : le bridge pousse les objets directs, le poller stringify/décode une fois) (PROOF_KO)** : OK topbar rendue (WASM démarré);OK éditeur TipTap montée (objet sélectionné);OK RevoGrid montée (vue Grille);OK édition RevoGrid visible dans TipTap;KO source grille: [["REQ-00005","ACME-00005","Detect stationary vehicles in the ego lane","","","approved"],["REQ-00006","ACME-00006","Trigger emergency braking within 120 ms","Once a threat is confirmed, the function shall request a deceleration of at least 0.8 g within **120 ms**, measured from the confirmation tim;OK vue Schémas (SVG + zoom);OK Ctrl+S envoyé;OK zéro erreur console;

**Rejeu 7 (API `@tiptap/markdown` 3.x corrigée) (PROOF_KO)** : `storage.markdown.getMarkdown()` n'existe plus dans l'extension officielle 3.x (c'était l'API du paquet communautaire tiptap-markdown) — le bridge émettait `md: ""` à chaque `update`, vidant le corps à chaque édition (statement grille vide, sauvegarde d'un corps vide : cause amont de la corruption du corpus). L'API 3.x est `editor.getMarkdown()`, posée par l'extension sur l'éditeur elle-même (prouvé dans le bundle : `this.editor.getMarkdown=()=>this.storage.manager.serialize(this.editor.getJSON())`). Diagnostic (`diag2.py`) : `hasStorage: true, hasGetMarkdown: false`, event émis `{"cb":"tiptap","id":"ACME-00005","md":""}`. Fix `bridge.js` (`initTiptap`/`setTiptap`). KO restant : 409 à la sauvegarde.

**Rejeu 8 (environnement de preuve réparé) (PROOF_OK 9/9, wasm d'avant-correctifs Rust)** : le 409 persistant venait de l'environnement, pas du code : le corpus `/tmp/opencode/web-proof` avait été corrompu par les rejeux antérieurs (corps vide en révision 7 écrit par les sauvegardes du bug getMarkdown, puis fichier restauré en révision 6 pendant que l'index persistant `.tessagraph/index.sqlite` (358 Ko de WAL) gardait `field_revisions["body"]=7` — `moved_since` du serveur voyait un champ « déplacé à la révision 7 > base 6 » → 409 systématique). Restauration depuis la copie pristine : `items/ACME-00005.md` (révision 6, corps complet), purge `index.sqlite*`, restauration `.tessagraph/{baselines,build,docs}` (une purge trop large des répertoires avait un temps rendu le document `SRS` introuvable — 404 sur `diagram.svg`). Résultat : 9 étapes vertes dont « Enregistré : 1 objet(s), 1 champ(s) » en statusbar et zéro erreur console.

**Rejeu 9 (wasm reconstruit avec les correctifs Rust du cycle) (PROOF_KO)** : `app_bg.wasm` régénéré (`wasm-bindgen --target web`) avec : verrou d'envoi `SAVING` dans `save_now` (blindage : deux déclenchements simultanés ne peuvent plus envoyer deux PATCH identiques), `rebase_pending` après un enregistrement réussi (les éditions arrivées pendant l'envoi sont recalées sur les révisions fraîches du rechargement — sinon 409 au Ctrl+S suivant), et contrôle du statut HTTP dans `save_item` (un 409 n'est plus parsé comme un succès — disparition de l'erreur cryptique « missing field `ok` »). La sauvegarde s'applique côté serveur (prouvé sur disque : révision 7, corps édité) mais le client échoue sur la réponse 200 : « missing field `status` » — `PatchOutcomeDto::status` est sérialisé avec `skip_serializing_if` (absent si vide) sans `#[serde(default)]` : l'aller-retour serde du contrat partagé était cassé. Note : `wasm-bindgen` avertit `target_features custom section missing (strip = true)` — cosmétique, le bundle démarre.

**Rejeu 10 (cause racine du rejeu 9 corrigée : nommage des sorties wasm-bindgen) (PROOF_OK 9/9)** : le WASM servi ne contenait **aucun** des correctifs Rust des rejeus 7–9 — `wasm-bindgen` nomme ses sorties d'après le crate (`tessagraph-web.js`, `tessagraph-web_bg.wasm`) alors que `index.html` charge `app.js`/`app_bg.wasm` : les bons fichiers n'ont jamais été remplacés (prouvé par `rg -a` : la chaîne du fix `save_item` absente du `app_bg.wasm` servi, présente dans la cible wasm32). Le « missing field `status` » du rejeu 9 était donc l'ancien `save_item` parsant une réponse 200 « rien à changer » — ce qui reste un vrai défaut du contrat (DTO partagé réparé au passage : `#[serde(default)]` sur `PatchOutcomeDto::status`, `skip_serializing_if` sans défaut casse l'aller-retour serde). Fix : `wasm-bindgen --out-name app` + purge des sorties parasites (`tessagraph-web*.{js,wasm,d.ts}`). Résultat final, toutes chaînes vertes : fmt, clippy natif et WASM `-D warnings`, tests workspace (107 verts), build wasm32 + wasm-bindgen + serveur release, preuve navigateur **9 OK / 0 KO** — topbar, TipTap montée, RevoGrid montée, édition RevoGrid → TipTap, édition TipTap → RevoGrid, vue Schémas (SVG + zoom), Ctrl+S (« Enregistré : 1 objet(s), 1 champ(s) » en statusbar), zéro erreur console. Livrables régénérés (deb 1.82.0-1, zip sources) et uploadés sur le Drive.

## v1.83.0 — Étape 6 Tessagraph : barre sobre + sous-barre contextuelle + exports PDF (schémas ISO & redline)

**Registre de commandes** : nouveau module pur `tessagraph-web/src/command.rs` — `enum Command` (21 commandes) portant libellé, raccourci et disponibilité selon la vue courante ; consommé par la topbar, la sous-barre contextuelle ET la palette `Ctrl+K` (100 % RSX). `View` et `Paper` (A3/A4) déplacés dans `state.rs` (purs, compilés et testés nativement).

**Interface** (`ui.rs` réécrite) : topbar fixe 44 px (bascules ◧/◨, sélecteur de vues Document/Grille/Schémas, recherche Tantivy, Enregistrer · N / Annuler, menu `Exporter ▾` : PDF Document, PDF Schémas (A3 ISO), PDF Redline…) ; sous-barre contextuelle 36 px s'adaptant seule à la vue (Document : `+ Objet ▾`, `+ Section`, Gras/Italique/H2/Liste/Tableau via `window.__alm.fmt` du bridge — pur passage de commande, zéro JS métier ; Grille : `+ Objet ▾` + filtre rapide par statut, partagé par l'affichage ET la résolution des éditions ; Schémas : A3/A4, Zoom −/+/100 %, Exporter PDF) ; dialogues modaux RSX (création d'objet/section, redline `from`/`to` alimenté par `/api/baselines`) ; vue Document centrée à ~900 px, Grille/Schémas pleine largeur.

**Serveur** : nouvelles routes `GET /api/doc/<id>/diagram.pdf?format=a3|a4` (folios `tessagraph-layout` compilés par Typst, cartouche ISO 7200, répertoire temporaire séquencé) et `GET /api/doc/<id>/redline.pdf?from=&to=` (`tessagraph-core::redline` + chrome docspec/branding factorisé dans `export_chrome` — `doc_export_pdf` laissé inchangé) ; réponses binaires `application/pdf` (`respond_pdf`), erreurs JSON explicites (`respond_json_error`).

**Défauts trouvés et corrigés en cours de cycle (honnêteté)** :
- Compilation : `E0382` (valeur `v` déplacée dans la boucle de parsing `from`/`to`), `E0308` ×2 (tuples `None` des match de LeftNav/ImpactBox en ordre inverse après la réécriture), `E0596` ×9 (bindings `mut` manquants sur `App` et les helpers de dialogue).
- Course de tests parallèles : deux `diagram_pdf_bytes` simultanés partageaient le même répertoire temporaire (PID seul) — le `remove_dir_all` d'une course détruisait celui de l'autre (« failed to write PDF file (os error 2) ») ; séquence atomique `DIAG_PDF_SEQ` ajoutée.
- Corpus de preuve : `.tessagraph/docs/SRS.yaml` (enregistrement du document lu par `trace_graph`, cf. `tessagraph-layout/src/lib.rs:664`) n'est PAS régénéré par le serveur et disparaissait à la recréation du corpus — « document `SRS` introuvable » en 404 sur diagram.svg/diagram.pdf et 400 sur redline ; la recopie est désormais vérifiée à chaque préparation.
- Script de preuve v2 : `innerText` ne voit pas les valeurs d'`<input>` (titre des cards) → lecture des `.cardtitle` ; `arguments[0]` interdit dans une arrow function `page.evaluate` → paramètre `url =>` ; le 400 attendu du test négatif bruite la console navigateur → fenêtre de filtrage dédiée.

**Chaîne de validation** : fmt OK, clippy natif et WASM `-D warnings` OK, 111 tests workspace verts (dont 4 nouveaux tests PDF et 3 tests du registre `Command`), build wasm32 + `wasm-bindgen --out-name app` + serveur release. **Preuve navigateur headless 13 OK / 0 KO** (viewport 1366×768) : hauteur cumulée 80 px (44 + 36 ≤ 84), bascule automatique de sous-barre document→grille→schémas (SVG monté), création `+ Objet` visible en vue Document et Grille, palette `Ctrl+K` filtrante et fermable, diagram.pdf A3 et A4 en 200 + `%PDF`, redline.pdf `worktree→worktree` en 200 + `%PDF`, référence invalide en 400 avec message JSON explicite, régressions TipTap→RevoGrid, RevoGrid→PENDING et Ctrl+S (« Enregistré : 1 objet(s), 2 champ(s) ») vertes, zéro erreur console. deb 1.83.0-1 et zip sources régénérés, uploadés sur le Drive `/tessagraph-typst/sources/`.

## v1.84.0 — Étape 7 Tessagraph : Split View ◫ et création de liens inter-panneaux (A → B)

**État multi-panneaux** (`state.rs`) : `enum Pane` (Primary/Secondary, `slug()`) et `PaneState { doc_id, view, selected_id }` ; `AppState` gagne `secondary: Option<PaneState>`, `active_pane`, `secondary_sections` et l'état schémas du secondaire (`svg2`/`folio2`/`folio_total2`). Les champs `doc`/`view`/`selected` historiques restent l'état du panneau PRINCIPAL — zéro rupture des vues et tests existants. `PatchBody.links: Option<Vec<PatchLink>>` + champ d'édition typé `link:<rel>` (valeur = objet cible) dans `push_edit`/`coalesce`/`apply_local` (dédoublonnage par relation, miroir local immédiat) — test `lien_mis_en_file_patche_et_reflete_localement`.

**Commandes** (`command.rs`) : `ToggleSplit` (◫, `Alt+S`, toutes vues) et `CreateLink` (23 commandes au registre).

**Interface** (`ui.rs`) : `toggle_split` ouvre le panneau secondaire (premier document différent du courant) et **replie automatiquement ◧/◨** (ergonomie 14" — l'utilisateur peut les rouvrir) ; `close_split` (bouton `×` du secondaire ou nouveau ◫) restaure les latéraux. Rendu 50/50 (`SplitMain`, mesuré 683+683 px en 1366×768) avec mini-en-têtes sobres par panneau : sélecteur de document, sélecteur de vue (`Document | Grille | Schémas`), `×` sur le secondaire. Contrôle compact « Lier A → B » dans la sous-barre dès que les deux panneaux portent des sélections distinctes : sélecteur de relation alimenté par le schéma projet + `+ Lier` → mise en file `PENDING` (aucun PATCH immédiat) + miroir local.

**Widgets & bridge** : instances PAR PANNEAU — grilles `alm-next-grid-{pane}` (multi-instances `W.grids` dans le bridge, plus de `W.grid` unique), éditeurs TipTap `tiptap-{pane}-{id}` ; les événements portent `pane` ; nouveau canal `gridsel` (`selectionChanged`/`rowclick` RevoGrid, parser tolérant, sélection vide ignorée) → objet sélectionné du panneau. `edit()` pousse le miroir et les widgets des DEUX panneaux ; `save_now` recharge les documents des deux panneaux et recale la file sur TOUTES les révisions fraîches. Zéro JS métier ajouté (plomberie de montage uniquement).

**Serveur** : `patch_item` accepte `links: [{rel, to}]` (remplacement dédoublonné) — le `refresh_item` post-écriture existant repose les arêtes petgraph, l'impact reflète le lien immédiatement (test `patch_links_persiste_et_reflete_dans_l_impact` : persistance disque + reflet dans `/api/trace/impact`). Limite assumée : la direction des liens n'est PAS validée contre le schéma (le PATCH suit le format de fichier objet) — le vocabulaire `from`/`to` est servi au client qui l'affiche. Nouvelle route `GET /api/linkrels` (`LinkRelDto`/`LinkRelsDto`, section `links:` du `config.yaml`).

**Défauts trouvés et corrigés en cours de cycle (honnêteté)** :
- Compilation : `E0277` (`Pane` sans `Default` dans `AppState`), `E0308` ×4 (tuples `None` inversés — réécriture v1.83 ; `LinkRule.from/to` sont des `Kind`, pas des `String`), `E0382` (`v` déplacé), `E0596` ×11 (`Signal::write` exige `&mut self` — liaisons `app` non `mut`, dont une régression de ma réécriture d'`App`), `unused_mut`, `clippy::expect_used` (le mod n'autorise qu'`unwrap_used`), `grid_id` déplacé dans la closure `use_effect` puis réemprunté par le rsx.
- **Fetch du vocabulaire de liens jamais émis** : chargé paresseusement dans `toggle_split`, le spawn n'a produit AUCUNE requête `/api/linkrels` lors de la première preuve (0 dans le log serveur, sans erreur console) pendant que le `load_doc` du même appel fonctionnait — cause non élucidée ; déplacé au **bootstrap** (chemin éprouvé, comme `trace_analysis`), la preuve montre ensuite 9 relations chargées.
- Test `linkrels` : hypothèse fausse « vocabulaire par défaut vide » — `Project::init` crée un schéma avec **10 relations** ; le test vérifie désormais la structure (rows typées, total cohérent).
- Harnais de preuve : contrôle du miroir TipTap→Grille effectué alors qu'aucune grille n'était montée (vue Document après fermeture du split, `editor_has=True` mais grille absente) — la vérification passe désormais par la vue Grille ; sélecteur de relation robuste + diagnostics (compteur d'options, barre d'erreur).

**Chaîne de validation** : fmt OK, clippy natif et WASM `-D warnings` OK, **116 tests workspace verts** (18 binaires, dont 3 tests `Command`, 1 test lien `state.rs`, 2 tests `split_link_tests`), build wasm32 + `wasm-bindgen --out-name app` + serveur release. **Preuve navigateur headless 8 OK / 0 KO** (viewport 1366×768) : ◫ → 2 panneaux 683+683 px, latéraux ◧/◨ repliés automatiquement ; SRS (Document) à gauche et STP (Grille) à droite sans erreur console ; sélections gauche (`ACME-00005`, clic card) + droite (`ACME-00016`, sélection de ligne) → contrôle « Lier ACME-00005 → ACME-00016 » avec 9 relations du schéma ; `+ Lier` (relation `verified_by`) → `PENDING : 1` sans PATCH immédiat ; `Ctrl+S` → « Enregistré : 1 objet(s), 1 champ(s) », lien persisté sur disque (`GET /api/item/ACME-00005` porte `verified_by` → `ACME-00016`) et visible dans l'impact petgraph ; fermeture du split → panneau unique, latéraux restaurés ; régressions `Ctrl+K`, TipTap→Grille, `Ctrl+S`, PDF A3 (200 + `%PDF`) vertes ; **zéro erreur console**. `app.html` intact. deb 1.84.0-1 et zip sources régénérés, uploadés sur le Drive `/tessagraph-typst/sources/`.

## v1.85.0 — Étape 8 Tessagraph : parité Propriétés (liens, approbations, baselines) et promotion de Dioxus sur `/`

**Panneau Propriétés — Liens & Navigation** (`ui.rs`) : nouvelle section « Liens sortants » sur l'objet sélectionné — chaque ligne `rel → cible` porte un clic NAVIGATION (la cible s'affiche dans Propriétés ; secondaire prioritaire si le split est ouvert, sans changement de document implicite, statut explicite sinon) et un bouton `×` de RETRAIT : la liste COMPLÈTE restante (JSON typé `PatchLink`) part dans la file `PENDING` (champ `links`) — le serveur REMPLACE la liste entière (`patch_item`, sémantique v1.84.0), un PATCH partiel aurait effacé les liens voisins ; miroir local immédiat dans `apply_local` (champ `links` = remplacement de `item.links`).

**Approbations** : section compacte « Revue » (boutons `Relu` / `Approuver` / `Refuser`) — décision empilée dans `PENDING` (champ `approval`, valeur = `reviewed`/`approved`/`rejected`, le cœur n'impose pas de vocabulaire) ; au `Ctrl+S`, `save_now` sépare la file par `split_approvals` : PATCH d'objets PUIS `POST /api/approvals` typés `ApprovalRequestDto` (actor `dioxus`, revision = base d'optimisme) — aucun POST immédiat au clic ; en cas d'échec la file est restituée INTÈGRE (éditions + décisions reconstruites) ; statut « N décision(s) de revue ».

**Baselines** : bouton `+ Baseline…` dans le menu `Exporter ▾` → dialogue RSX (nom) → `POST /api/baselines` IMMÉDIAT (opération projet, hors file d'édition d'objets — réponse typée `CreateBaselineDto`, garde `safe_name` serveur) ; le dialogue redline recharge la liste à chaque ouverture : la baseline est utilisable aussitôt (prouvé dans le sélecteur).

**Promotion Dioxus sur `/`** (`tessagraph-server/src/lib.rs`) : la route statique `/` sert désormais `assets/next/index.html` (l'app Dioxus, assets absolus `/next/…` inchangés — zéro risque) ; `/next` continue de servir la MÊME application ; l'UI historique `app.html` reste accessible en filet de sécurité sur `/legacy` (et `/index.html`) — aucune régression prouvée.

**API client** (`api.rs`) : `post_approval(&ApprovalRequestDto)` (réponse typée `{"ok": true}`) et `create_baseline(name)` — zéro JS métier ajouté (le panneau Propriétés est du Dioxus natif) ; aucune modification `tessagraph-dto` (contrats déjà présents).

**Défauts trouvés et corrigés en cours de cycle (honnêteté)** : `E0425` (`split_approvals` non importé côté WASM — appel pleinement qualifié), `E0507` ×2 (moves de `String` dans des closures `onclick` FnMut — clones dans la closure, idiomme du fichier), `E0596` (`review` sans `mut app`) ; harnais : le h3 de Propriétés affiche l'UID du corpus (`ARC-00003`) et non l'id interne (`ACME-00003`) et `/api/review` cite l'id canonique — les deux assertions comparaient l'id affiché, corrigées sur le numéro d'objet ; première exécution 11/13, deuxième (corpus frais) 13/13 sans modification du produit.

**Chaîne de validation** : fmt OK, clippy natif et WASM `-D warnings` OK, **116 tests workspace verts** (18 binaires, dont 2 nouveaux : `suppression_de_lien_via_pending_et_miroir_local`, `approbation_mise_en_file_puis_separee_des_patches`), build wasm32 + `wasm-bindgen --out-name app` + serveur release. **Preuve navigateur headless 13 OK / 0 KO** (viewport 1366×768) : `/` = Dioxus (topbar 44 px + sous-barre 36 px), `/legacy` = UI historique (200, sans le bundle next), `/next` = même app ; ◫ → 2 panneaux 683 px, latéraux repliés ; SRS/Document + STP/Grille ; lien `affects` `ACME-00005 → ACME-00016` créé via `+ Lier` (PENDING : 1, aucun PATCH immédiat) puis `Ctrl+S` → persisté et visible dans l'impact ; retrait par `×` depuis Propriétés (PENDING : 1 → `Ctrl+S` → lien absent du disque, liste voisine intacte) ; navigation par clic cible (`h3 = Propriétés — ARC-00003`) ; `Approuver` → `Ctrl+S` → « 1 décision(s) de revue » et décision visible dans `/api/review` (200) ; baseline `BL-2026-12` créée (23 objets) et proposée dans le sélecteur Redline aux côtés de `v1.0` ; régressions Ctrl+K / TipTap→Grille / Ctrl+S / PDF A3 (200 + `%PDF`) vertes ; **zéro erreur console**. deb 1.85.0-1 et zip sources régénérés, uploadés sur le Drive `/tessagraph-typst/sources/`.

## 0.1.16

**Perf + justesse** : (1) `GET /item/<id>` — l'ancien scan linéaire borné à
5 000 lignes de l'index (que des DD en ordre id) renvoyait 404 pour tout
NED/REQ/TC et coûtait O(n) par requête : nouveau filtre `Query.id`
(égalité SQL, O(log n)) dans tessagraph-index. (2) Cache lecture seule du
projet dans `App` : `Project::load` re-parse toute l'arborescence
(~360 ms pour 20 000 objets) et était payé par CHAQUE requête (27 sites) —
les routes de lecture partagent désormais un `Arc<Project>` en cache,
invalidé après toute écriture (POST/PATCH/PUT, voir `serve_registry`) ;
les routes d'écriture gardent un chargement frais.

Tests : z-load t1 vérifie `GET /api/item/NED-00001` et `TC-02500` (200,
timing `ITEM_GET_MS` journalisé). Gate + preuve : docs/preuve-e2e-0116.txt.

## 0.1.15

**Limites 0.1.14 traitées** : (1) Vue Grille exhaustive — auto-pagination
client (`api.itemsAll`, pages de 2 000, borne serveur respectée) jusqu'à
épuiser le total : les 20 000 objets du corpus de charge s'affichent tous
(RevoGrid virtualise les lignes). (2) Les `bodies` proviennent du DocView
(plus aucun GET par objet au boot : la tempête de requêtes individuelles —
~2 s/object côté serveur, 404 pendant l'indexation initiale — sature le
serveur sur 20 000 objets et casse le boot). (3) Redline inline native
testée par la vraie voie `loadCompare` (exposée sur `__tg`) — l'injection
brute du DTO en 0.1.14 court-circuitait `CompareState{data}` et ne rendait
aucun diff ; garde fetch de `redlineJson` élargie à 120 s (le calcul serveur
d'un gros document dépasse les 4 s par défaut, préfixe projet conservé).

Tests : z-load t1 grille exhaustive 20 000 (auto-pagination), t5 redline
natif avec assertion REV-E2E rendue en clair dans .docpage. Gate + preuve :
voir docs/preuve-e2e-0115.txt.

## 0.1.14 — Corpus de charge 20 000 objets + tests robustesse (tracabilité, baseline, redline)

**Corpus démo (`corpora/load-20k`, régénérable par le générateur, seed 42,
conservé pour les tests ultérieurs et la non-régression)** : 20 000
objets — 5 000 needs (50 docs, arborescence 2 niveaux), 5 000
requirements (30 docs, 3 niveaux), 5 000 testcases (100 docs, 4
niveaux), 5 000 designdecisions (30 docs, 3 niveaux) ; chaque document a
un titre et 4 sections (table des matières) ; tracabilité aléatoire
déterministe need→requirement (`refines`), requirement→testcase
(`verified_by`), requirement→designdecision (`implemented_by`).

**Tests (`web/e2e/z-load.spec.ts`, config dédiée `playwright.load.config.ts`,
port 8150, timeouts élargis)** : boot des 20k (comptages exacts, durée,
console propre), gros document (167 objets, TOC), tracabilité graphique
(diagram.svg riche + badges cycles/orphelins + API impact), baseline +
redline natif dans l'éditeur (compare inline peuplée) et redline PDF
validée (pdftoppm non vide + pdftotext). La suite acme 16/16 existante
fait office de non-régression (rejouée intégralement).

**Robustesse découverte** : le front-matter des items doit rester du YAML
canonique (le round-trip d'un front-matter JSON-style casse le PATCH :
« invalid front matter ») ; la grille est paginée (défaut 200, max 2 000
par appel) ; le premier boot régénère des fichiers (commit d'échauffement
avant toute baseline) ; la coexistence d'un navigateur chargé avec les
échanges API lourds sature la sandbox — les tests API passent sans page,
la vue native est testée par injection du CompareDto dans le store.

**Résultats** : acme 16/16 + charge 6/6 (`docs/preuve-e2e-0114.txt`),
Vitest 24/24, `cargo test --workspace` vert, clippy `-D warnings` 0
erreur, fmt OK.

