<div align="center">
  <img src="assets/branding/logo-256.png" alt="Logo Magic Sand v2" width="120" />
  <h1>Magic Sand v2</h1>
  <p><strong>Bac à sable topographique en réalité augmentée — multiplateforme (macOS / Linux / Windows) et pensé pour la salle de classe</strong></p>
  <p>
    <a href="docs/Guide_Enseignant_Magic_Sand.pdf">📘 Guide Enseignant (PDF)</a> •
    <a href="docs/Pions_ArUco_Magic_Sand.pdf">🎲 Planche Pions ArUco (PDF A4)</a> •
    <a href="docs/HARDWARE_SETUP.md">🔌 Guide Matériel</a> •
    <a href="CREDITS.md">❤️ Crédits</a>
  </p>
  <img src="assets/branding/cover.jpg" alt="Magic Sand v2 en classe" width="100%" style="border-radius:12px;" />
</div>

<br />

Réécriture moderne, multiplateforme (**macOS**, **Windows**, **Linux**) et **ultra-simple à utiliser** du projet [Magic-Sand](https://github.com/thomwolf/Magic-Sand) (bac à sable en réalité augmentée avec **Kinect Xbox 360** et vidéoprojecteur).

> **Objectif** : permettre à une enseignante (sans connaissances informatiques) de brancher le matériel sur son Mac en classe, de double-cliquer sur l'application et d'animer ses séances de géographie et de sciences avec ses élèves en toute autonomie.

---

## Installation rapide (macOS & Linux — 1 commande)

Ouvrez le **Terminal** et collez cette commande (installe `Magic Sand.app` directement dans *Applications* sur Mac **sans aucun blocage dans les Réglages Système**) :

```bash
curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash
```

- **Désinstaller** : fermez Magic Sand (`⌘Q`) et glissez simplement l'app à la Corbeille, ou lancez :
  ```bash
  curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash -s -- --uninstall
  ```
- **Téléchargement manuel** : disponible dans [GitHub Releases](https://github.com/Forestierr/magic-sand/releases) (`.dmg` macOS Apple Silicon / Intel, `.tar.gz` Linux, `.exe` Windows).

---

## Fonctionnalités

- **Application desktop native (macOS / Windows / Linux)** : plus besoin de navigateur ! Une fenêtre native pour le **Tableau de bord** (4 onglets compacts sans scroll : *Paysage*, *Jeux*, *ArUco*, *Avancé*) et une seconde fenêtre native pour le **Projecteur** qui s'ouvre **automatiquement en plein écran sur le vidéoprojecteur** dès qu'un 2ᵉ écran est détecté. Fermer la fenêtre (`⌘Q`) arrête tout proprement.
- **Topographie temps réel (60 FPS WebGL2) & Coupe 2D en direct** :
  - Rendu fluide avec courbes de niveau majeures/mineures, relief ombré 3D et 5 thèmes visuels (*Topographie Magic-Sand*, *Sable naturel*, *Volcan & Lave*, *Banquise & Océan*, et **Monde Vivant** : hiérarchie urbaine dynamique *Hameau → Bourg → Grande Ville*, routes optimisées avec embranchements en T et cols de montagne en lacets, petit train de vallée articulé, ferries maritimes, troupeaux, écume côtière, fumées alpines, trafic intelligent face aux crues, alerte **`INONDÉ`** et déploiement de véhicules de secours).
  - **Profil topographique 2D en direct (coupe A → B)** : glissez les points `A` et `B` sur la carte (ligne lumineuse projetable directement sur le sable), observez en temps réel la coupe colorée d'altitude (échelle réelle `mm` ou `1 cm = 100 / 250 / 500 m`, `Min / Max / Δh / Pente max`) et survolez la courbe pour repérer le point exact sur le relief !
- **Pions tangibles ArUco (`DICT_4X4_50`, 100 % Rust sans OpenCV)** : imprimez [docs/Pions_ArUco_Magic_Sand.pdf](docs/Pions_ArUco_Magic_Sand.pdf), collez sur des cubes (~5 cm) et posez-les dans le bac !
  - `0–5` : **Village / Ville** *(ancre un village dans Monde Vivant et y connecte routes & trafic)*
  - `6–7` : **Port / Phare** *(faisceau lumineux orientable en tournant le cube + attraction des voiliers & ferries)*
  - `8–9` : **Source d'eau** *(source permanente à l'emplacement du cube)*
  - `10` : **Nuage** *(pluie localisée continue)*
  - `11` : **Girouette** *(oriente en direct la direction du vent, des nuages météo et des fumées)*
  - *(+ simulateur virtuel à manipulation directe : glisser-déposer depuis la palette, déplacement libre sur la carte, poignée de rotation 360° / molette et suppression en 1 clic)*
- **Pensé pour la salle de classe** :
  - **Binaire 100 % autonome** embarquant l'interface web, les palettes XML et les cartes d'îles.
  - **Tableau de bord à 3 voyants** (Kinect / Projecteur / Calibration), bouton **Pause (écran noir)**, curseur rapide **Niveau de l'eau**, **contrôle motorisé de l'inclinaison de la Kinect** (`-27°` à `+27°`, réappliqué automatiquement à chaque reconnexion USB), aide intégrée et **sauvegarde atomique automatique**.
  - **Assistant de calibration guidé en 4 étapes** en français : écran blanc, tracé de la zone du bac, mesure du sol plat (plan de base + plafond anti-mains), et alignement projecteur (**calibration automatique par 4 cibles lumineuses** ou **4 poignées jaunes** avec homographie projective exacte).
  - **Mode Bac virtuel intégré** : pour tester, préparer ou démontrer l'application sans Kinect branchée.
- **Les 3 jeux éducatifs de `Magic-Sand` + Addon Pluie & Rivières** :
  - 🐟 **Les Animaux et leurs Mamans** *(touche `M`)* : creuser des rivières et bâtir des ponts de sable pour réunir les poissons et les lapins avec leurs mamans.
  - 🦈 **Les Animaux du bac — 2 Joueurs** *(touches `1` à `4`)* : bac partagé en deux camps, 4 niveaux de difficulté, bancs de poissons, requins chasseurs, lapins, scores *Nourriture + Peaux* et chronomètre.
  - 🏝️ **Façonne une Île** : 9 îles officielles (*Australie, Groenland, Islande, Madagascar, Sicile, Crète, Royaume-Uni, Bornholm, Ærø*), **rotation automatique (±45°, 360° ou fixe)**, bouton `↻ 90°`, mise à l'échelle automatique par surface, contour projeté sur le sable, carte d'écart (vert/rouge/jaune), score DICE en direct et records sauvegardés.
  - 🌧️ **Addon Pluie & Rivières** : simulation d'écoulement d'eau temps réel ultra-légère (rivières, lacs, barrages), **nuages météo mobiles** (évaporation sur la mer → pluie sur les reliefs), **nuage sous la main** (`13..38 cm`), **sources de montagne** permanentes, *Averse* ciblée et **Crue progressive** depuis les sommets.

---

## Architecture du dépôt

```text
magic-sand-v2/
├── Cargo.toml                         # Workspace Rust principal (v2.2.0)
├── install.sh                         # Installateur / désinstallateur 1 ligne (macOS & Linux)
├── README.md                          # Ce fichier
├── CREDITS.md                         # Crédits détaillés des projets d'origine
├── LICENSE                            # Licence GNU GPL v2 ou ultérieure
├── docs/
│   ├── Guide_Enseignant_Magic_Sand.pdf # Guide PDF imprimable et illustré pour la classe
│   ├── Pions_ArUco_Magic_Sand.pdf     # Planche A4 imprimable des 12 pions ArUco (IDs 0–11)
│   ├── GUIDE_ENSEIGNANT.md            # Version Markdown du guide enseignant
│   ├── ARCHITECTURE.md                # Architecture technique
│   ├── HARDWARE_SETUP.md              # Guide matériel (Kinect 1414/1473, udev, macOS, Windows)
│   └── ROADMAP.md                     # Feuille de route
├── scripts/
│   ├── 51-kinect.rules                # Règles udev Linux (accès USB sans root)
│   ├── setup-linux-fedora.sh          # Installation dépendances Fedora
│   ├── setup-linux-debian.sh          # Installation dépendances Ubuntu/Debian
│   ├── setup-macos.sh                 # Installation dépendances macOS (Homebrew)
│   ├── package-macos.sh               # Empaquetage Magic Sand.app + .dmg (avec libfreenect & libusb)
│   ├── package-linux.sh               # Empaquetage archive autonome Linux
│   ├── generate-guide-pdf.py          # Script de génération du guide PDF enseignant
│   └── generate-aruco-sheet.py        # Script de génération de la planche PDF ArUco A4
├── crates/
│   ├── kinect-freenect/               # Wrapper Rust sûr autour de libfreenect (capture + moteur)
│   ├── sand-core/                     # Filtrage, plan, calibration, palettes, ArUco 4×4, 3 jeux, eau, Monde Vivant
│   └── magic-sand-app/                # App autonome modulaire (app, pipeline, commands, server, native_ui)
├── tools/
│   └── kinect-test/                   # Outil CLI de diagnostic & capture PNG (RGB + Profondeur)
├── app/web/                           # Interface enseignant (4 onglets + Coupe 2D) & projecteur WebGL2
└── assets/                            # Palettes XML, icônes (.icns / .ico)
```

---

## Démarrage rapide (Développement)

### Prérequis
- **Matériel** : Kinect Xbox 360 modèle **1414** (recommandé) ou **1473**, avec son bloc secteur **12 V** et son câble USB.
- **Logiciels** : [Rust](https://rustup.rs/) (1.92+), `libfreenect`, `libusb-1.0` (et `webkit2gtk-4.1` sur Linux pour les fenêtres natives).

### 1. Installer les dépendances (selon votre OS)
- **Fedora** : `./scripts/setup-linux-fedora.sh` *(puis rebranchez la Kinect)*
- **Ubuntu / Debian** : `./scripts/setup-linux-debian.sh` *(puis rebranchez la Kinect)*
- **macOS** : `./scripts/setup-macos.sh`

### 2. Lancer l'application
```bash
cargo run --release -p magic-sand-app
```
La fenêtre native **Magic Sand — Tableau de bord** s'ouvre automatiquement (et le bouton **Ouvrir le Projecteur** ouvre une 2ᵉ fenêtre native, directement en plein écran sur le vidéoprojecteur si un 2ᵉ écran est branché).
- Sans Kinect branchée (mode bac virtuel) : `cargo run --release -p magic-sand-app -- --mock`
- Ouvrir dans le navigateur web plutôt qu'en fenêtre native : `cargo run --release -p magic-sand-app -- --browser`
- Compiler sur Linux sans `webkit2gtk` : `cargo run --release -p magic-sand-app --no-default-features --features freenect`
- Test rapide de capture brute Kinect (PNG) : `cargo run -p kinect-test`

---

## Empaquetage (macOS `.dmg`, Linux `.tar.gz` & CI GitHub Actions)

- **macOS** (génère `dist/Magic Sand.app` + `dist/Magic-Sand-v2-macos-*.dmg` avec `libfreenect`, `libusb` et le guide PDF intégrés) :
  ```bash
  ./scripts/package-macos.sh
  ```
- **Linux** (génère `dist/magic-sand-v2-linux-*.tar.gz` avec lanceur `.desktop`, `udev` et guide PDF) :
  ```bash
  ./scripts/package-linux.sh
  ```
- **GitHub Actions** : le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) compile et empaquette automatiquement **macOS (Apple Silicon + Intel `.dmg`)**, **Linux** et **Windows** à chaque tag `v*` ou déclenchement manuel (*Actions → Run workflow*).

---

## Crédits & Licence

Ce projet est basé sur les travaux open-source suivants (voir [CREDITS.md](CREDITS.md) pour le détail complet) :
- **[Magic-Sand](https://github.com/thomwolf/Magic-Sand)** par **Thomas Wolf** et **Rasmus R. Paulsen** (algorithmes, palettes de couleurs, icônes, jeux *Animaux & Mamans*, *Sandimals 2 joueurs* et *Shape an Island* avec ses 9 îles de référence).
- **[SARndbox (Augmented Reality Sandbox)](https://arsandbox.ucdavis.edu)** par **Oliver Kreylos** (UC Davis) — filtrage de profondeur et rendu des courbes de niveau.
- **[ofxKinectProjectorToolkit](https://github.com/genekogan/ofxKinectProjectorToolkit)** par **Gene Kogan** — calibration projective Kinect/projecteur.
- **[OpenKinect / libfreenect](https://github.com/OpenKinect/libfreenect)** — pilote libre pour la Kinect Xbox 360.

Distribué sous licence **GNU GPL v2.0 ou ultérieure** (voir [LICENSE](LICENSE)).
