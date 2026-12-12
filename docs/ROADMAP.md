# Feuille de route (Roadmap) — Magic Sand v2

## Phase 0 — Socle & Capture Kinect (terminée)
- [x] Structure propre du dépôt Rust workspace + documentation
- [x] Scripts d'installation (Fedora, Debian/Ubuntu, macOS) + règles `udev`
- [x] Crate `kinect-freenect` (FFI sûr vers `libfreenect`)
- [x] Outil CLI `kinect-test` (capture image RGB + image de profondeur colorisée & 16 bits + mode `--mock`)
- [x] Validation matérielle sur la Kinect 1414 réelle (RGB + profondeur enregistrée 640×480 en 0,83 s)

## Phase 1 — Traitement & Rendu Topographique (terminée)
- [x] Flux continu `KinectStream` (thread dédié + reconnexion auto + compteur FPS)
- [x] Portage du filtre temporel + spatial + inpainting + gradients de `Magic-Sand-old` dans `sand-core`
- [x] Ajustement du plan de base par moindres carrés (`BasePlane`) + solveur DLT 3D→2D
- [x] Simulateur de bac à sable virtuel interactif (sculpter / creuser sans Kinect)
- [x] Application temps réel 2 fenêtres (Contrôle Enseignant `/` + Projecteur plein écran WebGL2 `/projector`)
- [x] Shaders **WebGL2** : rendu topographique, courbes de niveau majeures/mineures, relief ombré 3D, palettes XML `Magic-Sand-old` + thèmes classe, mire 4 coins déplaçables

## Phase 2 — Calibration & UX « Salle de classe » (V1 utilisable à l'école)
- [ ] Assistant de calibration pas-à-pas en français (zone du bac + calibration projecteur/Kinect + secours manuel 4 coins)
- [ ] Sauvegarde automatique de la calibration
- [ ] Tableau de bord 3 voyants (Kinect / Projecteur / Calibration) + messages d'aide en français
- [ ] Bouton « Pause / Écran noir » et curseur rapide « Niveau de l'eau »
- [ ] Build automatisé & packaging `.dmg` macOS (Universal Intel + Apple Silicon) embarquant `libfreenect` + `libusb`

## Phase 3 — Modes pédagogiques & Jeux (V2)
- [ ] Thèmes visuels variés (Terre, Volcan/Lave, Banquise, Désert, Mars)
- [ ] Simulation dynamique d'eau / pluie sur GPU (bassins versants, barrages)
- [ ] Portage et traduction en français des jeux de `Magic-Sand-old` (*Animaux du bac*, *Reproduis une île/pays*)
