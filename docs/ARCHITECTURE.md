# Architecture technique — Magic Sand v2

## Principes directeurs

1. **Un seul driver Kinect pour les 3 OS** : `libfreenect` + `libusb-1.0` (espace utilisateur sur macOS/Linux, WinUSB sur Windows).
2. **Séparation stricte matériel / logique / interface** :
   - `crates/kinect-freenect` : couche bas niveau FFI C vers `libfreenect`, exposant une API Rust sûre (`Result`, RAII `Drop`, gestion propre de la mémoire).
   - `crates/sand-core` : traitement indépendant du matériel (filtrage temporel/spatial/anti-trous, calibration 3D→2D, simulateur de bac virtuel, palettes de couleurs).
   - `tools/kinect-test` : outil CLI autonome de diagnostic et capture rapide (sans interface graphique lourde).
   - `app/` *(à venir)* : application desktop **Tauri v2** composée de :
     - **Fenêtre 1 (Écran prof / Mac)** : interface simple en français (voyants d'état, assistant de calibration, choix des thèmes et modes de classe).
     - **Fenêtre 2 (Écran projecteur)** : canvas plein écran **WebGL2** à 60 FPS (shaders topographiques, courbes de niveau, simulation d'eau, jeux).

## Flux de données cible

```mermaid
flowchart LR
    K["Kinect Xbox 360 (1414)"] -->|USB 2.0 Isochrone| F["crates/kinect-freenect (libfreenect)"]
    F -->|RGB + Depth 640x480 30 FPS| C["crates/sand-core (Filtrage + Calibration)"]
    S["Simulateur Virtuel (sans Kinect)"] -.->|Mode test| C
    C -->|Profondeur filtrée + État| T["Backend Tauri (Rust)"]
    T -->|UI / Contrôles| W1["Fenêtre 1 : Écran Enseignant"]
    T -->|Texture Depth + Uniforms| W2["Fenêtre 2 : Projecteur WebGL2 (60 FPS)"]
```

## Détails d'implémentation de `kinect-freenect`

- **Sous-périphériques** : ouverture de `FREENECT_DEVICE_CAMERA | FREENECT_DEVICE_MOTOR` par défaut avec repli automatique sur `FREENECT_DEVICE_CAMERA` seul (assure la compatibilité des modèles 1414 et 1473).
- **Format profondeur par défaut** : `FREENECT_DEPTH_REGISTERED` (`640×480`, `u16` en millimètres, aligné sur l'image RGB). C'est ce mode qui simplifie grandement la calibration caméra/projecteur.
- **Format couleur** : `FREENECT_VIDEO_RGB` (`640×480`, 3 octets par pixel `R, G, B`).
- **Zéro dépendance fragile** : les bindings C (`ffi.rs`) sont écrits manuellement pour les ~20 symboles utilisés de `libfreenect.h` (pas de dépendance à `clang`/`bindgen` au build).

## Packaging final (macOS / Windows / Linux)

L'objectif pour la distribution finale :
- **macOS** : `.dmg` contenant un `.app` Universal (Intel + Apple Silicon) embarquant `libfreenect.dylib` et `libusb-1.0.dylib` dans `Contents/Frameworks/` (zéro installation de dépendances pour l'enseignante).
- **Linux** : `.AppImage` / `.deb` avec règle `udev` incluse.
- **Windows** : `.msi` / `.exe` avec installation guidée du driver WinUSB.
