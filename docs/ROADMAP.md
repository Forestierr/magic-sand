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

## Phase 2 — Calibration & UX « Salle de classe » (terminée)
- [x] Assistant de calibration pas-à-pas en français en 4 étapes (Projecteur, Zone du bac ROI, Sol plat + plafond anti-mains, Alignement auto 4 cibles lumineuses + secours 4 coins manuels)
- [x] Homographie projective exacte 3×3 en WebGL2 (zéro distorsion trapézoïdale)
- [x] Sauvegarde automatique dans le dossier de configuration standard de l'OS (`settings.json`)
- [x] Tableau de bord 3 voyants réels (Kinect / Projecteur connecté / Calibration) + aide rapide + bouton Quitter
- [x] Binaire autonome (interface web + palettes embarquées + ouverture automatique du navigateur)
- [x] Packaging automatisé : `scripts/package-macos.sh` (`.app`/`.dmg` embarquant `libfreenect` + `libusb`), `scripts/package-linux.sh`, workflow GitHub Actions multi-OS (`.github/workflows/release.yml`) et `docs/GUIDE_ENSEIGNANT.md`

## Phase 3 — Modes pédagogiques, Jeux & Addons (terminée)
- [x] Thèmes visuels variés (Topographie Magic-Sand, Sable naturel, Volcan & Lave, Banquise, Planète Mars)
- [x] Addon **Pluie & Écoulement d'eau** (simulation cellulaire temps réel, pluie continue, nuage sous la main, averse, séchage)
- [x] Jeu 1 : **Les Animaux et leurs Mamans** (Maman Poisson + Maman Lapin + bébés arc-en-ciel quand réunis)
- [x] Jeu 2 : **Les Animaux du bac — 2 Joueurs** (4 niveaux, poissons en banc, requins chasseurs, lapins, scores Nourriture + Peaux, chrono)
- [x] Jeu 3 : **Façonne une Île** (9 îles officielles de `Magic-Sand-old`, score DICE temps réel, contour projeté, carte d'écart vert/rouge/jaune, records persistés, mode chronométré & libre)
