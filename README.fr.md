<p align="center"><img src="docs/logo-c16an.png" alt="c16an" width="320"></p>

# c16an JSON Viewer — afficher de très gros fichiers JSON (Rust)

[Tiếng Việt](README.md) · [English](README.en.md) · [한국어](README.ko.md) · [中文](README.zh.md) · **Français** · [Español](README.es.md)

Une application de bureau pour afficher des fichiers JSON de 1 Go à 50 Go, avec un outil en ligne de commande.
Conception :

- Le fichier est **mappé en mémoire** (mmap) ; il n'est jamais chargé entièrement en RAM.
- Un **index structurel en une passe** ne stocke que les conteneurs (`{}`/`[]`), 32 octets chacun.
- **Arbre paresseux** : les enfants ne sont parcourus qu'au dépliage d'un nœud. Les grands tableaux/objets
  sont découpés en **groupes de plage** imbriqués `[0 … 999]`, si bien que déplier un tableau de dizaines de
  millions d'éléments est instantané.
- **Défilement virtualisé** : seules les lignes visibles sont dessinées.
- **La recherche s'exécute en arrière-plan** et déplie l'arbre jusqu'au résultat ; **Tout rechercher** liste
  toutes les correspondances (chemin, ligne) dans un tableau ; le JSONPath copié fonctionne tel quel avec la
  commande `get`.
- **Un seul exécutable, `c16an-json-viewer`**, pour l'interface et la ligne de commande.
- **Langues de l'interface** : Tiếng Việt, English, 한국어, 中文, Français, Español (menu **Affichage → Langue**).

![Écran d'accueil](docs/gui-man-hinh-chao.png)
![Navigation dans l'arbre](docs/gui-dieu-huong.png)
![Recherche](docs/gui-tim-kiem.png)
![Thème clair](docs/gui-giao-dien-sang.png)

## Organisation

| Crate | Rôle |
|---|---|
| `crates/jv-core` | Toute la logique, sans dépendance à l'interface : `source` (mmap, BOM), `scan`, `index` (StructuralIndex), `navigator` (parcours des enfants + points de reprise), `tree` (TreeModel, groupes de plage, reveal), `path` (JSONPath), `preview`, `search`, `i18n` (traductions). |
| `crates/jv-gui` | Binaire `c16an-json-viewer` : sans commande → interface ; `index`/`get`/`gen`… → ligne de commande. Couche d'interface fine (eframe/egui) : `job` (threads d'arrière-plan), `document`, `app` (état), `command` (commandes partagées par menus/raccourcis/boutons), `theme` (couleurs c16an clair/sombre), `view` (mise en page, arbre, détails), `chrome` (menus, écran d'accueil), `help` (guide et licences intégrés), `settings` (langue enregistrée). |
| `crates/jv-cli` | Bibliothèque des commandes `index`, `get`, `gen`… (partagée) et binaire `jv-cli` séparé pour le développement/les scripts. |

Les décisions de conception sont consignées dans [`DECISIONS.md`](DECISIONS.md) et les mesures de
performances dans [`BENCHMARK.md`](BENCHMARK.md) (tous deux en vietnamien).

## Téléchargement

Des versions Windows 64 bits prêtes à l'emploi sont sur la page **Releases** du dépôt (sans installation) :
`c16an-JSON-Viewer-…-win64.zip` contient un unique `c16an-json-viewer.exe` autonome. Décompressez-le et
lancez-le ; le guide, les licences, l'icône et les polices sont intégrés à l'exe (menu **Aide**).

## Compilation

Nécessite Rust ≥ 1.95 (le minimum requis par egui 0.38 ; testé avec 1.97).

```bash
cargo build --release
# binaire principal : target/release/c16an-json-viewer (interface + ligne de commande)
# plus target/release/jv-cli (ligne de commande uniquement)
```

**Windows :** compilez directement avec `cargo build --release` sous Windows, ou en compilation croisée depuis
Linux :

```bash
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

`c16an-json-viewer.exe` n'a besoin que des DLL fournies avec Windows 10/11 ; l'interface utilise DirectX 12
ou Vulkan. C'est une application console, afin que le mode ligne de commande puisse afficher sa sortie,
gérer la redirection `>` et renvoyer des codes de sortie corrects. Quand vous double-cliquez pour ouvrir
l'interface, la fenêtre console créée par Windows est fermée immédiatement (elle peut apparaître un instant).

**Linux :** l'interface utilise le moteur de rendu wgpu et a donc besoin de `libxkbcommon-x11` et d'un pilote
Vulkan ou OpenGL. Par exemple sous Debian/Ubuntu : `sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers`.
La boîte de dialogue d'ouverture (rfd) utilise xdg-desktop-portal, sinon `zenity`. Sans l'un ni l'autre, on
peut toujours ouvrir un fichier par glisser-déposer ou en passant son chemin en ligne de commande.

Contrôles qualité :

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                   # unitaires + proptest + tests d'interface sans affichage
cargo test --release -- --ignored --nocapture   # tests lourds : fichier creux > 4 Go, tableau de 50 millions d'éléments
```

## Utiliser l'interface

```bash
c16an-json-viewer [fichier.json]
```

Ouvrez un fichier avec le bouton **Ouvrir un fichier…** de l'écran d'accueil, le menu **Fichier → Ouvrir un
fichier…**, `Ctrl+O`, ou en le glissant dans la fenêtre (« Déposez le fichier pour l'ouvrir » s'affiche
pendant le glissement). Pendant l'indexation, une barre de progression affiche le %, les Mo/s et un bouton
d'annulation ; la fenêtre reste réactive. Ouvrir un autre fichier pendant une indexation annule l'ancienne.

### Langue

L'interface existe en **Tiếng Việt, English, 한국어, 中文, Français et Español**. Choisissez-la dans
**Affichage → Langue / Language** ou dans la liste de l'écran d'accueil. Le choix s'applique immédiatement et
est mémorisé (`%APPDATA%\c16an-json-viewer\settings.txt` sous Windows,
`~/.config/c16an-json-viewer/settings.txt` sous Linux). Le séparateur des milliers est `.` en vietnamien et
en espagnol, une espace en français et `,` dans les autres langues. Le chinois et le coréen utilisent un
sous-ensemble intégré de Noto Sans CJK : aucune police à installer.

La ligne de commande (`check`, `find`, `csv`…) affiche toujours ses messages en vietnamien.

| Touche | Action |
|---|---|
| `↑` / `↓` | Sélectionner la ligne précédente / suivante |
| `→` / `Entrée` | Déplier le nœud (s'il est déplié, aller à son premier enfant) |
| `←` | Replier le nœud (s'il est replié, aller à son parent) |
| `PageUp` / `PageDown` | Sauter de 20 lignes |
| `Début` / `Fin` | Première / dernière ligne |
| `Ctrl+O` | Ouvrir un fichier |
| `Ctrl+F` | Aller dans la zone de recherche (`Entrée` pour chercher) |
| `F3` | Rechercher le suivant ; reprend au début à la fin du fichier |
| `Ctrl+Maj+F` | Tout rechercher : liste toutes les correspondances sous l'arbre |
| `Alt+C` | Activer / désactiver le respect de la casse (bouton **Aa**) |
| `Alt+D` | Activer / désactiver l'option ignorer les accents (bouton **Ignorer les accents**) |
| `F3` / `Maj+F3` (liste « Tout rechercher » ouverte) | Résultat suivant / précédent de la liste |
| `Ctrl+T` | Afficher le tableau sélectionné en table / retour à l'arbre |
| `Ctrl+C` | Copier le JSONPath du nœud sélectionné |
| `F7` | Valider la structure JSON (ligne et colonne de l'erreur) |
| `F2` | Modifier la valeur du nœud sélectionné |
| `Insert` / `Suppr` | Insérer un élément après / supprimer le nœud sélectionné |
| `Ctrl+Z` / `Ctrl+Y` | Annuler / rétablir |
| `Ctrl+S` / `Ctrl+Maj+S` | Enregistrer / Enregistrer sous… |
| `Ctrl +` / `Ctrl −` / `Ctrl+0` | Agrandir / réduire / taille par défaut |
| Clic | Sélectionner une ligne (n'importe où sur la ligne) ; clic sur la flèche ou double-clic pour déplier/replier |

Barre de menus :
- **Fichier** : Ouvrir un fichier…, Enregistrer, Enregistrer sous…, Quitter.
- **Modifier** : Annuler, Rétablir, Modifier la valeur…, Renommer la clé…, Insérer un élément après…, Ajouter
  un élément à la fin…, Supprimer, Rechercher…, Rechercher le suivant, Tout rechercher, Respecter la casse,
  Ignorer les accents, Copier le chemin, Copier la valeur.
- **Affichage** : Afficher en tableau / Retour à l'arbre (`Ctrl+T`), Tout réduire, thème sombre/clair (suit le
  système par défaut), agrandir/réduire, Langue.
- **Outils** : Valider la structure JSON (`F7`), Exporter en compact…, Exporter mis en forme avec une
  indentation de 2 espaces, 4 espaces ou tabulations, Exporter le tableau en CSV…, Statistiques des champs du
  tableau, Compresser en .zip.
- **Aide** : Guide d'utilisation (dans la langue de l'interface), Raccourcis clavier, Licences, offrir un café
  à l'auteur (ouvre la page MoMo).

Les éléments indisponibles, par exemple avant l'ouverture d'un fichier, sont grisés.

### Recherche

| Saisi dans la zone de recherche | Trouve | Exemple |
|---|---|---|
| `KH0001` | tout ce qui **contient** ce texte (clés, chaînes, nombres…) | `KH0001`, `KH00012`, `"maKH0001x"` |
| `"KH0001"` (entre guillemets doubles) | uniquement les clés ou valeurs **exactement égales** | `"KH0001"` ; pas `KH00012` |
| `"300"` | nombres, chaînes ou clés exactement égaux à 300 | `300`, `"300"` ; pas `3000`, `-300` |
| `"true"`, `"null"` | la valeur `true` / `null` | |

**Casse** : par défaut la recherche **ne respecte pas la casse**, y compris pour les lettres accentuées :
`hà nội` trouve `HÀ NỘI`, `Hà Nội` ; `đ` trouve `Đ`. Cliquez sur **Aa** à côté de la zone de recherche (ou
`Alt+C`) pour respecter la casse ; cela s'applique à la recherche normale, exacte et à Tout rechercher.

**Ignorer les accents** : cliquez sur **Ignorer les accents** (ou `Alt+D`) pour ignorer les diacritiques
vietnamiens : `ha noi` trouve `Hà Nội`, `HÀ NỘI` ; `da nang` trouve `Đà Nẵng` (`d` trouve `đ`). Fonctionne pour
les formes précomposées et décomposées (NFC / NFD — lettre de base plus signes séparés, fréquent dans les
données copiées depuis macOS ou Word). Une requête accentuée fonctionne aussi : option active, `Hà Nội` se
comporte comme `ha noi`. Désactivé par défaut.

`F3` trouve la correspondance suivante et reprend au début à la fin du fichier ; la barre d'état indique le
mode actif, par ex. « (correspondance exacte, respecter la casse) ».

**Tout rechercher** (bouton à côté de la zone de recherche ou `Ctrl+Maj+F`) ouvre un tableau de résultats sous
l'arbre : chaque ligne indique le numéro de ligne dans le fichier, le JSONPath et un aperçu de la valeur ; les
résultats apparaissent au fil de la recherche, et **Annuler** l'arrête en gardant les résultats déjà trouvés.
Cliquez sur une ligne (ou `F3` / `Maj+F3`) pour aller au nœud. Plusieurs occurrences dans une même valeur
comptent une fois. Au plus 10 000 résultats ; au-delà, le tableau indique qu'il y en a d'autres et invite à
affiner la recherche (par ex. avec des guillemets). **Copier la liste** copie au format TSV, à coller
directement dans Excel. Le tableau se ferme quand les données sont modifiées ou qu'un autre fichier est ouvert.

L'interface utilise **Roboto**, les données JSON **Roboto Mono**, plus un sous-ensemble de **Noto Sans CJK**
pour le texte chinois/coréen de l'interface. Tout est intégré au programme (aucune dépendance aux polices
installées).

Le panneau de droite affiche le chemin, le type et la taille du nœud sélectionné ; pour une chaîne, il affiche
aussi la **longueur** du texte décodé en caractères et en octets UTF-8 (comme `LENGTH` / `LENGTHB` d'Oracle :
`"Hà Nội"` → 6 caractères · 9 octets). Les valeurs ≤ 1 Mo sont mises en forme en conservant l'ordre des clés
et l'écriture d'origine des nombres/chaînes ; les valeurs plus grosses n'affichent que les 64 premiers Ko
bruts. **Copier la valeur** copie la valeur brute, jusqu'à 16 Mo.

### Vue en table et export CSV

Sélectionnez un tableau puis cliquez sur **Afficher en tableau** dans le panneau de détails ou appuyez sur
`Ctrl+T` : chaque élément devient une ligne et la table remplace l'arbre.
- Les **colonnes** sont les clés des 1 000 premiers éléments, dans l'ordre d'apparition ; les objets imbriqués
  deviennent des colonnes comme `addr.city` (jusqu'à 4 niveaux) et les sous-tableaux restent dans une cellule
  (`["a","b"]`). Les éléments qui ne sont pas des objets vont dans la colonne `(valeur)`. Les clés qui
  n'apparaissent qu'après les 1 000 premiers éléments n'ont pas de colonne — la table le signale.
- Faites défiler avec la molette, la barre de défilement à droite (déplaçable n'importe où, même pour des
  tableaux de dizaines de millions d'éléments) ou `↑` `↓` `PageUp` `PageDown` `Début` `Fin`. Cliquez sur une
  ligne pour voir l'élément dans le panneau de détails ; **Retour à l'arbre** (`Ctrl+T`) le sélectionne dans
  l'arbre.
- **Exporter en CSV…** écrit tout le tableau dans un fichier `.csv` en arrière-plan (avec progression,
  annulable) : UTF-8 avec BOM pour qu'Excel l'ouvre directement, séparé par des virgules. Les chaînes sont
  écrites décodées, `null` et les clés absentes donnent des cellules vides, les nombres sont écrits tels quels.
  Excel n'ouvre que les 1 048 575 premières lignes de données ; le fichier contient tout. Attention : Excel
  convertit les chaînes composées uniquement de chiffres (`00123` → `123`) à l'ouverture directe d'un CSV ;
  pour garder les zéros initiaux, utilisez **Données → À partir d'un fichier texte/CSV** et définissez la
  colonne en Texte.

### Statistiques des champs

Sélectionnez un tableau et cliquez sur **Statistiques** (panneau de détails, en-tête de la table ou **Outils →
Statistiques des champs du tableau**) : **tout** le tableau est parcouru en arrière-plan (avec progression,
annulable) et le résultat s'affiche dans un panneau en bas — une ligne par champ (colonnes aplaties comme dans
la table) :
- **Présent / Absent / Null** : nombre d'éléments ayant le champ, ne l'ayant pas, ou valant `null`.
- **Types** : part de chaque type de valeur ; les champs mêlant plusieurs types (par ex. nombres et chaînes)
  sont surlignés.
- **Min / Max** des nombres, **Longueur** (en caractères) min–max des chaînes.
- **Valeurs distinctes** et les 5 valeurs **les plus fréquentes** avec leur nombre. Chaque champ garde au plus
  256 compteurs (RAM bornée quelle que soit la taille du tableau) : un champ avec plus de 256 valeurs distinctes
  affiche `> 256`, et les fréquences sont des minorants (`≈`).

**Copier le tableau** copie au format TSV, à coller directement dans Excel.

### Validation, export compact et mis en forme

Pour ouvrir les fichiers rapidement, l'indexeur ne vérifie que la structure des crochets : un fichier avec une
petite erreur comme `[1,,2]` s'ouvre quand même. **Outils → Valider la structure JSON** (`F7`) vérifie tout le
fichier selon la RFC 8259 : crochets, virgules, deux-points, noms de clés entre guillemets, chaînes
(caractères de contrôle, échappements, UTF-8), nombres (`01`, `1.`, `1e` sont invalides) et
`true`/`false`/`null`.

En cas d'erreur, la fenêtre **Erreur de structure JSON** affiche le message, la ligne, la colonne, l'offset et
le texte autour de l'erreur avec un `^` sous l'endroit exact ; l'arbre va au nœud contenant l'erreur (**Aller à
l'erreur** pour y revenir). Les erreurs courantes ont des conseils dédiés : virgule en trop, clé sans
guillemets, apostrophes, commentaires `//`, `NaN`/`Infinity`. Les fichiers trop abîmés pour s'ouvrir affichent
aussi cette fenêtre.

**Exporter en compact / mis en forme** valide et écrit le nouveau fichier en une seule passe. La sortie est
écrite dans `<nom>.part` puis renommée à la fin : un JSON invalide, une annulation ou un disque plein ne
laissent jamais de fichier à moitié écrit. Écraser le fichier ouvert n'est pas permis.

### Modifier et enregistrer

Sélectionnez un nœud dans l'arbre puis utilisez **Modifier / Renommer la clé / Insérer après / Ajouter /
Supprimer** dans le panneau de droite, le menu **Modifier** ou les raccourcis (`F2`, `Insert`, `Suppr`).

- La boîte de modification valide au fil de la saisie : en cas d'erreur, elle indique la ligne et la colonne et
  **Appliquer** est désactivé, donc les données restent toujours du JSON valide. `Ctrl+Entrée` applique, `Échap`
  annule.
- Les chaînes se modifient en **texte brut** : tapez `Jean "A"` et le programme ajoute les guillemets et les
  échappements. Décochez « Texte brut » pour saisir du JSON (nombres, `true`, `null`, tableaux, objets…).
- Seule la partie modifiée change : indentation, ordre des clés et écriture des nombres ailleurs restent
  identiques ; les nouveaux éléments copient les espaces de leurs voisins. Supprimer un élément retire la
  virgule en trop.
- Les modifications restent en RAM. Le titre de la fenêtre affiche `●` tant qu'il y a des modifications non
  enregistrées ; `Ctrl+Z` / `Ctrl+Y` annulent / rétablissent sans limite. Fermer la fenêtre ou ouvrir un autre
  fichier avec des modifications non enregistrées demande **Enregistrer / Ne pas enregistrer / Annuler**.
- **Enregistrer** (`Ctrl+S`) écrase le fichier ouvert, **Enregistrer sous…** (`Ctrl+Maj+S`) écrit un autre
  fichier. L'écriture passe par un fichier temporaire avant de remplacer l'ancien : une panne en cours de route
  (disque plein…) n'abîme jamais l'original. Le BOM UTF-8 du fichier d'origine est conservé.
- Après chaque modification, le programme réindexe les données en arrière-plan, conserve les nœuds dépliés et
  sélectionne l'endroit modifié : instantané pour les petits fichiers, ~0,7 s pour 256 Mio, ~2,6 s pour 1 Gio.
- Les valeurs de plus de 1 Mo ne peuvent pas être modifiées dans la boîte (elles peuvent être supprimées).

### Compresser en .zip

**Outils → Compresser en .zip** compresse le fichier ouvert en un `.zip` placé à côté, de même nom avec une
nouvelle extension : `Rapport T12.json` → `Rapport T12.zip` (les autres extensions reçoivent `.zip` en plus :
`a.txt` → `a.txt.zip`). Si le `.zip` existe déjà, une confirmation est demandée avant de l'écraser. Les
modifications non enregistrées doivent d'abord être enregistrées.

- L'archive contient exactement le fichier d'origine : même nom (caractères accentués compris), mêmes octets
  (BOM compris), même date de modification. Un JSON invalide peut aussi être compressé.
- Niveau Deflate maximal (9), ZIP standard : s'ouvre avec l'Explorateur Windows, 7-Zip, WinRAR, `unzip`. Les
  fichiers de 4 Go ou plus utilisent automatiquement Zip64.
- La compression s'exécute en parallèle sur tous les cœurs : un fichier JSON de 1 Gio devient ~137 Mio (13 %)
  en ~5 s, environ 4 fois plus vite que `zip -9` pour une taille supérieure de ~2 % seulement.

## Ligne de commande

Le même exécutable `c16an-json-viewer`, avec une commande en premier argument. Le binaire `jv-cli` accepte
les mêmes commandes. Les messages sont affichés en vietnamien.

```bash
# Générer des données de test : wide = tableau très large ; deep = très imbriqué ; mixed = mélange,
# avec une chaîne de 100 Mo, une chaîne imbriquée sur 100 000 niveaux et du texte vietnamien
c16an-json-viewer gen data.json --size-mb 1024 --shape mixed

# Indexer et afficher des statistiques : taille, nombre de conteneurs, durée, Mo/s, RAM de l'index
c16an-json-viewer index data.json

# Validation JSON stricte ; en cas d'erreur, affiche la ligne, la colonne et l'endroit exact, code de sortie 1
c16an-json-viewer check data.json

# Compact / mis en forme : avec -o écrit un fichier (sûr, via un fichier temporaire), sinon sur stdout
c16an-json-viewer compact data.json -o data.min.json
c16an-json-viewer pretty data.json -o data.pretty.json            # indentation de 2 espaces
c16an-json-viewer pretty data.json --indent 4 > data.pretty.json
c16an-json-viewer pretty data.json --tab -o data.pretty.json

# Compresser en .zip à côté de l'original (data.json → data.zip), en gardant le nom ; -o pour un autre endroit
c16an-json-viewer zip data.json
c16an-json-viewer zip data.json -o D:\out\data.zip

# Tout rechercher : une ligne TSV par résultat « ligne<TAB>chemin<TAB>aperçu » ; résumé sur stderr
c16an-json-viewer find data.json KH0001                  # contient le texte
c16an-json-viewer find data.json '"KH0001"' --limit 100  # correspondance exacte, 100 résultats au plus
c16an-json-viewer find -i data.json 'hà nội'             # sans respecter la casse
c16an-json-viewer find -i -a data.json 'ha noi'          # et sans les accents (trouve "Hà Nội", NFC et NFD)

# Exporter un tableau en CSV (UTF-8 avec BOM, s'ouvre directement dans Excel) ; par défaut data.csv à côté
c16an-json-viewer csv data.json '$.items'
c16an-json-viewer csv data.json '$' -o D:\out\table.csv     # tableau à la racine

# Statistiques des champs d'un tableau : table TSV sur stdout, résumé sur stderr
c16an-json-viewer stats data.json '$.items' > stats.tsv

# Afficher la valeur brute d'un JSONPath (les chemins copiés depuis l'interface fonctionnent tels quels)
c16an-json-viewer get data.json '$.data[60000006].k'
c16an-json-viewer get data.json "\$.meta['ghi_chú']"
```

Exemple d'erreur de `check` (sortie en vietnamien : « JSON invalide à l'offset 96 : les nombres ne doivent pas
commencer par des zéros superflus ») :

```text
Lỗi: JSON không hợp lệ tại offset 96: số không được có chữ số 0 thừa ở đầu
  tại dòng 4, cột 29 (offset 96)
  │     {"mã": "KH02", "số dư": 01}
  │                             ^
```

En cas d'erreur, le programme affiche le message avec la ligne, la colonne et l'offset (si connus) et renvoie
un code de sortie non nul. Pour ouvrir l'interface avec un fichier portant le nom d'une commande (par ex. un
fichier nommé `get`), indiquez le dossier : `./get`.

Syntaxe des chemins : `$`, `.clé` (identifiant ASCII), `['clé quelconque']` (échapper `\'` et `\\`),
`[indice]`. L'interface produit toujours des chemins de la forme `$.a['x y'][3]`.

## Performances (résumé, détails dans `BENCHMARK.md`)

| Critère | Résultat |
|---|---|
| Indexation mono-thread (cache chaud), 1 Go et 5 Go, 3 formes | 525–679 Mio/s |
| Ouvrir un fichier de 1 Go jusqu'à l'affichage de la racine | 1,05–1,23 s |
| Déplier un tableau de 50 millions d'éléments : première fois / ensuite | 646 ms / < 0,1 ms |
| Rechercher dans 1 Go et révéler (points de reprise en arrière-plan) | 120 ms + 0,9 s en arrière-plan ; l'interface n'y passe que 54 ms |
| Une image avec > 1 million de lignes visibles | ~8 ms (build debug) |
| Validation stricte (`check`), 1 Gio | 2,8–3,4 s (300–380 Mio/s) |
| Compact 1 Gio / mis en forme 256 Mio | 4,1 s / 1,2–1,4 s |
| `.zip` 1 Gio (Deflate 9, 4 cœurs) | 5,3 s, 13,4 % de l'original |
| Appliquer une modification / enregistrer, fichier de 1 Gio | ~2,6 s / ~0,5 s |
| Export CSV de 2 millions d'objets (251 Mio) / 71,5 millions d'éléments (924 Mio) | 3,0 s / 12,6–13,8 s |
| Statistiques des champs des deux mêmes tableaux | 2,9 s / 11,8 s |

## Limites connues

- **Ne modifiez pas le fichier pendant qu'il est ouvert.** Le fichier est mappé avec `mmap`. Si un autre
  processus le modifie ou le tronque pendant l'affichage, les données affichées peuvent être fausses et le
  processus peut même recevoir `SIGBUS`. C'est la seule raison d'un `unsafe` dans le code
  (`crates/jv-core/src/source.rs`, avec un commentaire `// SAFETY:`).
- **L'index ne vérifie pas toute la grammaire JSON**, pour la vitesse. Par exemple `{"a" 1}` s'indexe quand
  même. Les erreurs de structure (crochets non appariés, chaîne non fermée, données en trop) sont signalées
  avec leur offset. Les erreurs de syntaxe locales sont signalées par le Navigator au dépliage du nœud
  concerné. Utilisez **Outils → Valider la structure JSON** (`F7`) ou la commande `check` pour une vérification
  complète.
- **RAM de l'index = 32 octets × nombre de conteneurs.** Un JSON dense en conteneurs peut demander un gros
  index, par ex. 5 Go de données `deep` demandent ~5 Go de RAM d'index. Les tableaux de nombres ou de chaînes
  coûtent très peu.
- **La première ouverture d'une page profonde d'un grand tableau** parcourt tout le conteneur une fois pour
  créer les points de reprise, environ 0,6–0,9 s pour 50–70 millions d'éléments. Le résultat est mis en cache.
- **La recherche** porte sur les clés et les valeurs. L'insensibilité à la casse ne rapproche que les paires
  majuscule/minuscule de même longueur UTF-8 (suffisant pour le vietnamien et les lettres latines courantes) ;
  quelques caractères rares comme `ẞ`, `İ` et le signe Kelvin `K` ne correspondent que tels que tapés. Ignorer
  les accents ne s'applique qu'aux lettres vietnamiennes (`ä`, `ç`, `ñ` restent tels quels) et à deux signes
  séparés au plus par lettre. La recherche normale compare les octets bruts tels qu'échappés dans le fichier
  (par ex. `\"`), pas la chaîne décodée. La recherche exacte (`"…"`) échappe automatiquement `"` et `\` dans la
  requête, mais une chaîne écrite `\u00e9` au lieu de `é` dans le fichier ne correspondra pas.
- **Clés en double dans un objet** : chaque clé s'affiche sur sa propre ligne ; `get` et JSONPath prennent la
  première. Renommer une clé ou insérer un élément ne vérifie pas les doublons.
- **Modifier un gros fichier consomme de la RAM** : la première modification copie toutes les données en RAM
  (~1 Go de plus pour un fichier de 1 Go, temporairement ~2 Go pendant l'application). Chaque modification
  réindexe tout (~2,6 s pour 1 Gio).
- **Le vietnamien décomposé (NFD)**, c.-à-d. lettre + signes séparés (fréquent dans les fichiers créés sous
  macOS), peut afficher ^, ˘ et le crochet de ơ/ư au mauvais endroit : Roboto n'a pas ces signes combinants.
  Les données ne changent pas ; la forme précomposée courante (NFC) s'affiche correctement.
- **La police CJK est un sous-ensemble** limité aux caractères de l'interface : du chinois, japonais ou coréen
  *dans les données JSON* peut s'afficher sous forme de carrés. Les données ne changent pas.
- **UTF-8 uniquement.** L'UTF-8 invalide dans les chaînes est affiché avec pertes (`�`) sans gêner
  l'affichage ; la commande de validation le signale comme une erreur.
- **Mettre en forme un fichier très imbriqué le fait grossir** : chaque ligne est indentée selon sa profondeur,
  donc une chaîne imbriquée sur 100 000 niveaux produit ~20 Go d'indentation. Des données courantes (quelques
  dizaines de niveaux) grossissent d'environ 1,5×.
- **La validation est grammaticale, pas sémantique** : des nombres très grands comme `1e999` sont valides (pas
  de limite `f64`) ; un `\uD800` isolé est grammaticalement valide et n'est pas signalé. Compact/mis en forme
  conservent l'écriture d'origine (`1.50` reste `1.50`, `\u00e9` n'est pas transformé en `é`).
- L'indexation est mono-thread, sans SIMD. Pistes : balayage SIMD et indexation parallèle.

## Critères d'acceptation

- [x] Ouvrir un fichier de 1 Go et voir la racine en < 3 s (mesuré 1,05–1,23 s) ; l'interface ne gèle jamais
      car l'indexation tourne en arrière-plan.
- [x] Indexation mono-thread ≥ 500 Mo/s cache chaud (mesuré 525–679 Mio/s).
- [x] Déplier un tableau de 50 millions d'éléments en < 1 s la première fois (646 ms), instantanément ensuite.
- [x] Défilement fluide avec > 1 million de lignes visibles (test `million_visible_rows_render_only_viewport`).
- [x] La recherche trouve et déplie jusqu'au bon nœud (tests sans affichage et vérification manuelle sur 1 Go).
- [x] Copier le chemin donne un JSONPath utilisable avec `get` (test `get_roundtrip` sur tous les nœuds).
- [x] Tous les cas limites de la spécification sont testés et passent ; proptest Navigator ↔ serde_json sur
      1 000 cas.
- [x] La validation concorde avec `serde_json` sur 281 769 échantillons JSON aléatoires presque valides / cassés
      (0 différence) ; compact et mis en forme préservent les valeurs.
- [x] Clippy et fmt sans avertissement ; le README couvre la compilation, l'utilisation et les limites connues.

## Développement et publication

- Chaque push sur `main` ou pull request lance `cargo fmt --check`, `clippy` et `cargo test` sous Linux et
  Windows avec GitHub Actions (`.github/workflows/ci.yml`).
- Publication : créez un tag comme `v0.4.0` et poussez-le (`git tag v0.4.0 && git push origin v0.4.0`). Le
  workflow `release.yml` compile la version Windows, place l'exe seul dans un zip et l'attache à la page
  Releases. Les guides rapides se trouvent dans `assets/guide/*.txt` et sont intégrés à la compilation.

## Soutenir l'auteur

Si c16an JSON Viewer vous est utile, offrez un café ☕ à l'auteur via MoMo :
**[me.momo.vn/1WfbFntmimCvCvtR](https://me.momo.vn/1WfbFntmimCvCvtR)** — ou dans l'application, menu
**Aide → Offrir un café à l'auteur**.

## Licence

MIT — voir [`LICENSE`](LICENSE).

Polices intégrées à l'application : Roboto et Roboto Mono (© The Roboto Project Authors) et un sous-ensemble
de Noto Sans CJK SC (© Adobe), sous SIL Open Font License 1.1 — voir
[`assets/fonts/OFL.txt`](assets/fonts/OFL.txt) et
[`assets/fonts/OFL-NotoSansCJK.txt`](assets/fonts/OFL-NotoSansCJK.txt) (textes complets également dans
l'application : **Aide → Licences**).
