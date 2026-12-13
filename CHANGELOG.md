# Changelog

Toutes les modifications notables de ce projet sont documentées dans ce fichier.

Le format s'inspire de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/)
et le projet suit le [versionnage sémantique](https://semver.org/lang/fr/).

## 0.8.0 — 2026-12-13 · « Arborescence Artiste / Année - Album »

### Modifié
- **Template par défaut hiérarchique** : les fichiers sont désormais rangés par
  défaut dans `Artiste/Année - Album/NN - Titre.ext`
  (`{album_artist}/{year} - {album}/{track} - {title}`) et
  `Various Artists/Année - Album/NN - Artiste - Titre.ext` pour les compilations.
- **Réutilisation de dossiers insensible à la casse à chaque niveau** :
  `build_destination_path_with_template` résout désormais tous les dossiers
  parents (artiste **et** album) plutôt que le premier niveau seul.
- **Heuristique dossier parent (`tags::parse_folder_metadata`)** : reconnaît
  désormais le format imbriqué `Artiste/Année - Album/piste.ext` sans prendre
  l'année pour le nom d'artiste.

## 0.7.1 — 2026-12-13 · « Audit, robustesse & TLS pur Rust »

### Corrigé
- **Critique (perte de données sur `--rollback --apply`)** : après un retri sur
  place (`source == destination`), `rollback::decide_action` traitait l'entrée
  comme une copie (`DeleteDest`) et supprimait le fichier. Nouvelle variante
  `RollbackAction::SameFile` : le fichier est préservé et seule l'entrée de
  cache est nettoyée.
- **Rollback cross-filesystem** : `MoveBack` utilise désormais un repli
  copie + suppression si `rename(2)` échoue entre deux systèmes de fichiers.
- **Build portable sans OpenSSL système** : `reqwest` bascule sur `rustls-tls`
  (résout l'échec de compilation d'`openssl-sys` sur les systèmes équipés
  d'OpenSSL 4.x).
- **Encodage URL RFC 3986 & échappement Lucene** : les caractères spéciaux
  (`&`, `#`, `%`, `+`, `/`, `"`, `\`) et UTF-8 dans les noms d'artistes/titres
  ne cassent plus les requêtes MusicBrainz, Discogs et AcoustID.
- **Pochette cohérente sur `existing_album`** : `musicbrainz::extract_release_id`
  prend désormais en compte `existing_album` comme `parse_recording_response`,
  évitant de télécharger la pochette d'un autre release.
- **Client HTTP AcoustID partagé & rate-limité** : remplace l'instanciation d'un
  `Client::new()` sans timeout à chaque lookup par un client partagé (timeout
  10 s, User-Agent, pool de connexions) et un limiteur de débit (~3 req/s).
- **Cohérence du cache sur remplacement (`CopyResult::Replaced`)** : redirection
  systématique des références en base (`redirect_dest`), comme sur `Copied`.

### Amélioré
- **Qualité & CI** : zéro warning sous `cargo clippy --all-targets -- -D warnings`,
  CI durcie avec `cargo fmt --all -- --check` et `clippy -D warnings`.
- **Tests d'intégration instantanés** : exécution directe du binaire compilé
  (`CARGO_BIN_EXE_music-sorter`) au lieu de `cargo run`.
- **Documentation (`README.md`)** : mise à jour complète (flags
  `--retry-unsorted`, `compilation_template`, `audio_dedup`, `{album_artist}`,
  `_errors/`, tables SQLite, architecture et feuille de route).

### Tests
- 216 tests unitaires (+ 7) + 3 tests d'intégration.

## 0.7.0 — 2026-09-29 · « Compilations fiables & tags assainis »

### Corrigé
- **Compilation décidée par l'album, plus par la piste** : le secondary-type
  « Compilation » de MusicBrainz (qui couvre aussi des rééditions mono-artiste,
  ex. deux EP réunis) ne bascule plus un album en `Various Artists`. Seul un
  crédit de release « Various Artists » compte, et un album-artist local
  explicite prime toujours sur le flag d'une DB externe. Fini l'album éclaté
  entre `Artiste - Année - Album/` et `Various Artists - Année - Album/`.
- **Album-artist multi-crédité** (`A / B / C`, `A; B`) reconnu comme
  compilation → dossier `Various Artists` au lieu d'un nom de dossier de 170
  caractères.
- **Album-artist canonisé** via le registre d'artistes, désormais insensible à
  l'article initial : « Future Sound of London » rejoint le dossier
  « The Future Sound of London ».
- **Registre d'albums indexé par album-artist** : les pistes d'une compilation
  sans année héritent de l'année vue sur les autres pistes (plus de dossier
  sans année à côté du dossier daté).
- **Dossiers de service exclus du scan** (`_unsorted/`, `_review/`, `_errors/`) :
  un tri sur place ne recopie plus `_unsorted/` dans `_unsorted/_unsorted/`.
- **Dédup acoustique propre** : quand un fichier de meilleure qualité remplace un
  exemplaire déjà rangé, le dossier d'album vidé (reste `cover.jpg`) part aussi
  à la corbeille et toutes les références en base (`processed_files`,
  `content_index`, `acoustic_index`) sont redirigées vers le remplaçant.
- **Retri sur place sûr en `--move`** : un fichier n'est plus considéré
  « doublon de contenu » de lui-même (il aurait été supprimé), et un fichier
  renommé sur place voit ses références en base suivre le nouveau chemin.
- **Registre d'artistes migré** à l'ouverture : les clés enregistrées avec
  l'article (« the … ») par les versions précédentes rejoignent la clé sans
  article.

### Ajouté
- **Normalisation des tags** (`tag_normalizer.rs`) avant rangement :
  extension audio collée au titre (`Red World.wav`) retirée ; piste de
  compilation dont l'artiste est caché dans le titre (`100 Soda303 - Red World`
  avec artist = Various Artists) éclatée en artiste + titre, numéro de piste
  redondant retiré ; album préfixé du catalogue et de l'artiste
  (`ANJDEE234 Cubicolor - Down The Wall EP`) nettoyé ; groupes répétés en fin de
  titre (`Recovery (Vessels Remix) [Bonus Track] (Vessels Remix)`) dédoublonnés.
- **Format WAV** pris en charge (lecture/écriture des tags via lofty, empreinte
  via fpcalc).
- **Tags corrigés réécrits** dans le fichier dès que la normalisation a modifié
  artiste, titre ou album, même sans `--fix-tags` (correction déterministe,
  sans appel API). `--fix-tags` reste nécessaire pour les corrections issues
  des API.

### Tests
- 207 tests unitaires (+ 24) couvrant chaque correctif ; suite d'intégration
  inchangée.

## 0.6.0 — 2026-07-15 · « Pochettes locales & compilations »

### Ajouté
- **Pochettes locales** : si le fichier n'a pas de pochette embarquée, réutilise
  une image du dossier source (`cover`/`front`/`folder`/`albumart`, sinon la plus
  grande). Priorité embarqué > local > API. La pochette est aussi écrite en
  `cover.jpg` dans le dossier d'album de destination.
- **Compilations & albums multi-artistes** : champ **album-artist** (lu des tags
  `TPE2`/`ALBUMARTIST` ou de l'artiste de release MusicBrainz). Le dossier utilise
  l'album-artist ; une compilation (flag iTunes, secondary-type MusicBrainz, ou
  album-artist « Various ») est regroupée sous **« Various Artists »**, l'artiste
  de piste figurant dans le nom de fichier (template dédié, configurable via
  `compilation_template`).
- Token **`{album_artist}`** (repli sur `{artist}`) ; le dossier par défaut passe à
  `{album_artist} - {year} - {album}` (identique pour un album normal).

## 0.5.3 — 2026-07-15 · « Retri sur place sécurisé »

### Corrigé
- **Critique (perte de données)** : lors d'un retri où source et destination sont
  le même dossier, un fichier se re-rangeant à son emplacement actuel
  (source == destination) était **supprimé** par `move_to_destination`
  (suppression de la source après un « conflit » de bitrate égal). Garde
  `is_same_file` ajoutée dans move/copy **et** dans la logique de corbeille : un
  fichier déjà à sa place n'est jamais déplacé ni supprimé. Rend le retri sur
  place (`--source X --target X --move`) sûr.

## 0.5.2 — 2026-07-15 · « Chemins de destination robustes »

### Corrigé
- **« File name too long » (os error 36)** : chaque composante du chemin de
  destination est tronquée à 200 octets (sans couper l'UTF-8), évitant l'échec
  sur les titres/albums démesurés — cause d'une grande partie des erreurs.
- **« Is a directory » (os error 21)** : un segment de nom de fichier vide
  (track + titre manquants) produisait une destination = dossier existant ; on
  utilise désormais un nom de repli (« track »).

## 0.5.1 — 2026-07-15 · « Nettoyage des copies redondantes »

### Corrigé
- En `--move`, un fichier déjà rangé (caché « organized »/« conflict » avec sa
  destination existante) est désormais mis à la **corbeille** côté source au lieu
  d'y rester : les copies laissées par d'anciens runs en mode copie sont enfin
  nettoyées, la source se vide vraiment. Garde-fou : le hit cache exige
  source_path + mtime + taille identiques (c'est bien le même fichier) ; la mise
  en corbeille est récupérable.

## 0.5.0 — 2026-07-15 · « Quarantaine des erreurs »

### Ajouté
- **Dossier `_errors/`** : les fichiers en erreur (contenu illisible, ou nom de
  destination invalide sur le système de fichiers) sont déplacés en quarantaine
  sous `target/_errors/` (structure d'origine préservée) au lieu de rester
  indéfiniment dans la source. La raison est enregistrée (via `--list-unsorted`).
- Quarantaine **auto-classifiante** : si le déplacement vers `_errors/` échoue
  aussi (cible en lecture seule, disque plein → erreur environnementale), le
  fichier reste en source pour re-tentative au prochain run. Les erreurs
  d'enrichissement (JSON/DB, transitoires) restent également en source.

### Corrigé
- Les erreurs d'I/O au rangement enregistrent désormais leur raison (auparavant
  note vide, non diagnosticable).

## 0.4.0 — 2026-07-15 · « Dédup acoustique »

### Ajouté
- **Dédup acoustique** : deux fichiers reconnus comme le même enregistrement par
  AcoustID (MBID d'enregistrement) sont dédupliqués — on conserve le meilleur
  bitrate, l'autre part à la **corbeille système** (FreeDesktop, récupérable).
  Détecte les doublons que le hash de contenu manque (même morceau ré-encodé).
  Activée par défaut (config `audio_dedup` pour désactiver) ; nécessite fpcalc +
  clé AcoustID.
- Table cache `acoustic_index` ; lookup AcoustID mémorisé (pas de double appel).

### Note de conception
- L'identité repose sur le **MBID d'enregistrement AcoustID**, pas sur l'égalité
  exacte de l'empreinte Chromaprint (qui ne survit pas au ré-encodage — vérifié).
  Les fichiers non reconnus par AcoustID ne sont **pas** dédupliqués : aucun faux
  positif, aucune suppression incertaine.

## 0.3.0 — 2026-07-15 · « Moins de non-identifiés »

### Ajouté
- **Repli AcoustID** : quand la recherche texte MusicBrainz échoue et que le
  fichier resterait non identifié, l'empreinte acoustique est désormais tentée
  (auparavant AcoustID n'était sollicité que lorsque artiste+titre manquaient).
  Sollicite la base acoustique précisément sur les cas durs (noms/tags pourris).
- **`--retry-unsorted`** : force la re-tentative des fichiers déjà marqués
  `_unsorted` dans le cache, pour profiter des améliorations d'identification
  sans re-scanner toute la source.

### Amélioré
- Parseur de noms de fichiers : reconnaît les séparateurs en-dash « – » et
  em-dash « — » en plus du tiret ASCII (fréquents dans les téléchargements).
- Nettoyage de titre avant recherche : suppression des suffixes de domaine
  parasites (« music-team.net », « www.… »).

## 0.2.0 — 2026-07-15 · « Regroupement d'albums »

### Ajouté
- **Registre d'album** : pour un même couple artiste/album, unifie la casse du
  nom d'album (première casse rencontrée) et retient l'**année de sortie la plus
  ancienne** (une réédition ne l'emporte plus sur l'original). Un fichier sans
  année hérite de celle enregistrée pour l'album. Appliqué sur **tous** les
  chemins d'enrichissement via le point de sortie unique `finalize`, convergent
  entre workers (`--workers N`).
- Nouvelle table cache `albums` et fonctions `upsert_album` / `lookup_album`.

### Note
- L'unification de la **casse** d'album prend effet dès le passage courant.
  L'**année la plus ancienne** n'est connue qu'une fois tous les fichiers vus :
  le regroupement des dossiers déjà existants se fait via une passe de
  consolidation dédiée.

## 0.1.3 — 2026-07-15 · « Casse d'artiste unifiée »

### Corrigé
- **Dossiers d'artiste dupliqués selon la casse** (ex. `Boards Of Canada` vs
  `Boards of Canada`). Deux défauts se combinaient :
  - Le registre de casse n'était appliqué que sur les matchs API : les fichiers
    déjà bien taggés ou rangés par heuristique gardaient leur casse brute. La
    canonicalisation se fait désormais sur **tous** les chemins de sortie, via un
    point unique `finalize`.
  - En parallèle (`--workers N`), `canonicalize` renvoyait sa propre casse après
    enregistrement au lieu de relire le gagnant : deux workers découvrant le même
    artiste simultanément divergeaient. Il relit maintenant le nom stocké
    (INSERT OR IGNORE → premier writer gagnant), garantissant la convergence.

## 0.1.2 — 2026-07-15 · « Intégration continue »

### Ajouté
- **Workflow CI GitHub Actions** (`.github/workflows/ci.yml`) : build release,
  suite de tests complète et `clippy` sur chaque push `main` et chaque pull request.
  Clippy est pour l'instant informatif ; le passage en `-D warnings` suivra le
  nettoyage des avertissements existants.

## 0.1.1 — 2026-07-15 · « Fiabilité réseau »

### Corrigé
- **Retries réseau réels** : tous les appels API (MusicBrainz, Discogs, AcoustID,
  Cover Art Archive) réessaient désormais sur erreur transitoire — 3 tentatives,
  backoff exponentiel 1 s → 2 s, avec respect de l'en-tête `Retry-After` (plafonné
  à 30 s) sur les réponses `429`. Les erreurs définitives (`4xx`) échouent sans
  réessai inutile.
- **Sécurité — token Discogs** : le token n'est plus jamais transmis dans l'URL de
  recherche (surface de fuite dans les logs) ; il passe exclusivement par l'en-tête
  `Authorization`, de façon cohérente avec les autres appels Discogs.

### Modifié
- Le `User-Agent` HTTP est aligné automatiquement sur la version du manifeste
  (`CARGO_PKG_VERSION`) pour éviter toute dérive.
- Suppression de l'ancien utilitaire `with_retry` (code mort, jamais câblé) au
  profit du nouveau module `retry` entièrement testé.

### Ajouté
- `README.md` complet : installation, configuration, template de nommage,
  architecture, feuille de route.
- Module `retry` : politique de retry, classification des statuts HTTP,
  calcul du backoff et pilote générique, couverts par des tests unitaires.
