# Magic Sand v2

Réécriture moderne, multiplateforme (**macOS**, **Windows**, **Linux**) et **ultra-simple à utiliser** du projet [Magic-Sand](https://github.com/thomwolf/Magic-Sand) (bac à sable en réalité augmentée avec **Kinect Xbox 360** et vidéoprojecteur).

> **Objectif principal** : permettre à une enseignante (sans connaissances techniques) de brancher le matériel sur son Mac en classe, de double-cliquer sur l'application et de lancer la projection topographique avec ses élèves en toute autonomie.

---

## Architecture du dépôt

```text
magic-sand-v2/
├── Cargo.toml                 # Workspace Rust principal
├── README.md                  # Ce fichier
├── LICENSE                    # Licence GPL-2.0-or-later
├── docs/
│   ├── ARCHITECTURE.md        # Architecture technique (Rust + libfreenect + Tauri/WebGL2)
│   ├── HARDWARE_SETUP.md      # Guide matériel (Kinect 1414/1473, udev, macOS, projecteur)
│   └── ROADMAP.md             # Feuille de route par étapes
├── scripts/
│   ├── 51-kinect.rules        # Règles udev Linux (accès USB sans root)
│   ├── setup-linux-fedora.sh  # Installation des dépendances sur Fedora
│   ├── setup-linux-debian.sh  # Installation des dépendances sur Ubuntu/Debian
│   └── setup-macos.sh         # Installation des dépendances sur macOS (Homebrew)
├── crates/
│   ├── kinect-freenect/       # Wrapper Rust sûr autour de libfreenect (capture RGB + Profondeur)
│   └── sand-core/             # Traitement profondeur, statistiques, palettes, (futur filtrage/calibration)
├── tools/
│   └── kinect-test/           # Outil CLI de diagnostic & capture (RGB + Profondeur -> PNG)
├── assets/
│   └── colorMaps/             # Palettes de couleurs topographiques (reprises de Magic-Sand)
└── app/                       # (Étape suivante) Application desktop Tauri v2 + WebGL2
```

---

## Prérequis

- **Matériel** : Kinect Xbox 360 modèle **1414** (recommandé) ou **1473**, avec son bloc d'alimentation secteur 12 V et son adaptateur USB.
- **Développement** :
  - [Rust](https://rustup.rs/) (1.80+)
  - `libfreenect` et `libusb-1.0` (installés via les scripts dans `scripts/`)
  - *(Pour l'app desktop à venir)* Node.js 20+

---

## Installation rapide (Linux — Fedora)

1. **Installer `libfreenect` et les permissions USB (`udev`)** :
   ```bash
   ./scripts/setup-linux-fedora.sh
   ```
   *(Puis débranchez et rebranchez le câble USB de la Kinect pour appliquer les nouvelles permissions.)*

2. **Lancer l'application Magic Sand v2 en temps réel** :
   ```bash
   cargo run --release -p magic-sand-app
   ```
   Puis ouvrez dans votre navigateur :
   - **Interface Enseignant** : `http://127.0.0.1:8765/`
   - **Fenêtre Projecteur** : cliquez sur **« Ouvrir la fenêtre Projecteur »** (ou `http://127.0.0.1:8765/projector`), glissez-la sur l'écran du vidéoprojecteur et appuyez sur **`F`** (plein écran).

   *(Pour tester sans Kinect branchée : `cargo run --release -p magic-sand-app -- --mock`.)*

3. **Tester uniquement la capture brute Kinect (outil CLI `kinect-test`)** :
   ```bash
   cargo run -p kinect-test
   ```
   Les images capturées sont enregistrées dans `output/` :
   - `output/kinect_rgb.png` : image couleur `640×480`
   - `output/kinect_depth_color.png` : carte de profondeur colorisée (topographie visuelle)
   - `output/kinect_depth_raw16.png` : carte de profondeur brute en niveaux de gris 16 bits (valeurs en millimètres)

---

## Options de l'outil `kinect-test`

```bash
cargo run -p kinect-test -- --help
```

| Option | Description | Défaut |
| --- | --- | --- |
| `--out <dossier>` | Dossier de sortie des images PNG | `output` |
| `--depth-mode <mode>` | `registered` (mm aligné RGB), `mm` (mm brut), `raw11` (disparité 11 bits) | `registered` |
| `--warmup <N>` | Nombre d'images ignorées au démarrage pour stabiliser l'exposition | `10` |
| `--timeout <sec>` | Délai maximal d'attente de la Kinect en secondes | `10` |
| `--mock` | Génère une scène synthétique (sans Kinect) | désactivé |

---

## Documentation complémentaire

- [Guide Enseignant (utilisation simple en classe)](docs/GUIDE_ENSEIGNANT.md)
- [Architecture technique](docs/ARCHITECTURE.md)
- [Guide matériel (Kinect 1414, Linux, macOS, Windows)](docs/HARDWARE_SETUP.md)
- [Feuille de route (Roadmap)](docs/ROADMAP.md)

## Empaquetage (macOS `.dmg` & Linux `.tar.gz`)

Le binaire `magic-sand` embarque l'ensemble de l'interface web et des palettes XML : il fonctionne de manière **100 % autonome** (un seul fichier).

- **macOS** (génère `dist/Magic Sand.app` + `dist/Magic-Sand-v2-macos-*.dmg` avec `libfreenect` et `libusb` intégrés) :
  ```bash
  ./scripts/package-macos.sh
  ```
- **Linux** (génère `dist/magic-sand-v2-linux-*.tar.gz` avec lanceur `.desktop` et règles `udev`) :
  ```bash
  ./scripts/package-linux.sh
  ```
- **GitHub Actions** : `.github/workflows/release.yml` compile et empaquette automatiquement macOS (Apple Silicon + Intel), Linux et Windows sur chaque tag `v*` ou déclenchement manuel.

---

## Crédits & Licence

Ce projet est inspiré de [Magic-Sand](https://github.com/thomwolf/Magic-Sand) (Thomas Wolf, Rasmus R. Paulsen) et du [SARndbox](https://arsandbox.ucdavis.edu) (Oliver Kreylos, UC Davis).  
Distribué sous licence **GNU GPL v2 ou ultérieure** (voir [LICENSE](LICENSE)).
