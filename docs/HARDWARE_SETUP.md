# Guide matériel — Kinect Xbox 360 & Projecteur

## 1. La Kinect Xbox 360 (Modèle 1414 vs 1473)

- **Modèle 1414** *(le vôtre)* : modèle original Xbox 360. Supporté à 100 % nativement par `libfreenect` (caméra RGB, capteur de profondeur IR, moteur d'inclinaison, LED).
- **Modèle 1473** : révision ultérieure. La caméra RGB et la profondeur fonctionnent directement ; le moteur/micro nécessitent parfois un firmware supplémentaire (notre code ouvre la caméra en priorité pour éviter tout blocage).

### Points essentiels au branchement
1. **Alimentation secteur 12 V obligatoire** : le port USB seul ne suffit pas à alimenter la caméra et le projecteur infrarouge. Si la LED de la Kinect ne s'allume pas, vérifiez l'adaptateur secteur.
2. **USB 2.0 isochrone** :
   - Sur **PC Linux / Windows** : privilégiez un port USB directement sur la carte mère.
   - Sur **Mac récent (USB-C / Apple Silicon)** : utilisez un **adaptateur simple USB-C → USB-A** plutôt qu'un hub USB multi-ports bas de gamme (certains hubs perturbent les transferts isochrones de la Kinect).

---

## 2. Configuration par système d'exploitation

### Linux (Fedora)

Exécutez le script fourni :
```bash
./scripts/setup-linux-fedora.sh
```

Ce script effectue deux actions :
1. Installe `libfreenect`, `libfreenect-devel` et `libusb1-devel`.
2. Copie `scripts/51-kinect.rules` dans `/etc/udev/rules.d/` et recharge `udev` pour que votre utilisateur puisse accéder à la Kinect sans `sudo`.

Vérification que la Kinect est bien vue par le noyau :
```bash
lsusb | grep -i microsoft
```
Vous devez voir 3 périphériques (pour la 1414) :
- `045e:02ae` — Xbox NUI Camera
- `045e:02b0` — Xbox NUI Motor
- `045e:02ad` — Xbox NUI Audio

### Linux (Ubuntu / Debian)
```bash
./scripts/setup-linux-debian.sh
```

### macOS (développement)
```bash
./scripts/setup-macos.sh
```
*(Pour l'utilisateur final sur Mac, `libfreenect.dylib` et `libusb-1.0.dylib` seront directement intégrés dans le bundle `.app`.)*

### Windows
Sous Windows, `libfreenect` nécessite que les périphériques USB de la Kinect utilisent le driver **WinUSB** (installable via [Zadig](https://zadig.akeo.ie/) en développement, et automatisé via `libwdi` dans l'installeur final).

---

## 3. Positionnement physique (Bac à sable)

Recommandations issues de l'expérience Magic-Sand / SARndbox :
- **Hauteur de la Kinect** : entre **80 cm et 120 cm** au-dessus de la surface moyenne du sable (la Kinect 360 ne mesure pas en dessous de ~50 cm).
- **Projecteur** : placé au plus près de la Kinect, orienté verticalement vers le bac, de manière à couvrir toute la surface du sable.
- **Éclairage de la salle** : éviter la lumière directe du soleil sur le sable (les rayons IR du soleil aveuglent le capteur infrarouge de la Kinect). L'éclairage artificiel classique (LED / néons de classe) ne pose aucun problème.
