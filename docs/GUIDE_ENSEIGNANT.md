# Guide Enseignant — Magic Sand v2 (Utilisation en classe)

Bienvenue dans **Magic Sand** ! Ce guide explique en 2 minutes comment démarrer le bac à sable magique avec vos élèves.

---

## 1. Brancher le matériel

1. Branchez la **prise électrique (12 V)** de la Kinect *(le voyant vert de la Kinect doit s'allumer)*.
2. Branchez le **câble USB** de la Kinect sur le Mac *(avec un adaptateur USB-C → USB-A direct si votre Mac n'a que des ports USB-C)*.
3. Branchez le **vidéoprojecteur** sur le Mac et vérifiez dans *Réglages Système → Moniteurs* qu'il est en mode **Écran étendu** (et non en recopie vidéo).

---

## 2. Installer et démarrer l'application

- **Première installation sur Mac (1 seule commande, sans passer par les Réglages)** : ouvrez *Terminal* et collez :
  ```bash
  curl -fsSL https://raw.githubusercontent.com/Forestierr/magic-sand/main/install.sh | bash
  ```
- **Lancer Magic Sand** : double-cliquez sur l'icône **Magic Sand** dans vos *Applications*.
  La fenêtre **Tableau de bord Magic Sand** s'ouvre directement (sans passer par le navigateur).
- Vérifiez les 3 voyants en haut :
  - 🟢 **Kinect 1414** : la caméra fonctionne.
  - Cliquez sur **« Ouvrir le Projecteur ↗ »** (ou `⌘P`) : si le vidéoprojecteur est branché en écran étendu, la fenêtre **Projecteur** s'ouvre **automatiquement en plein écran dessus** → le voyant passe au vert 🟢 **Projecteur connecté** *(sinon appuyez sur **`F`** ou double-cliquez pour basculer le plein écran)*.
  - 🟢 **Bac calibré** : vos réglages précédents sont rechargés automatiquement !

---

## 3. Si c'est la première installation (ou si le bac a bougé)

Cliquez sur **« Assistant de calibration »** en haut de l'écran et suivez simplement les 4 étapes affichées en français :

1. **Projecteur** : vérifiez que la lumière blanche couvre tout le bac.
2. **Zone du bac** : tracez un rectangle à la souris autour de l'intérieur du bac.
3. **Sol plat** : aplatissez le sable, retirez vos mains, et cliquez sur **« Mesurer le sol plat »**.
4. **Alignement** : cliquez sur **« Calibration auto (4 cibles) »** (3 secondes) ou ajustez les 4 poignées jaunes sur les coins du bac.

Tout est **sauvegardé automatiquement** : demain, vous n'aurez plus besoin de recalibrer !

---

## 4. Pendant la séance avec les élèves

- **⏸ Pause (Noir)** (ou touche **`Espace`**) : coupe immédiatement la lumière sur le bac quand vous expliquez une consigne aux élèves.
- **▶ Lancer (Topo)** : reprend la projection.
- **Niveau de l'eau** : faites glisser le curseur pour faire monter ou descendre la mer (pratique si les élèves ont déplacé beaucoup de sable).
- **Thème visuel (onglet 🎨 Paysage)** : changez l'ambiance en 1 clic (*Topographie*, *Sable naturel*, *Volcan & Lave*, *Banquise*, et **Monde Vivant** avec forêts, villages côtiers/alpins reliés par routes de montagne et ponts, ports, champs, moulins, véhicules, voiliers et oiseaux). En cas de forte pluie ou de crue, les villages touchés affichent une alerte **`⚠️ INONDÉ`** (sans disparaître) : idéal pour inviter les élèves à creuser un canal de dérivation ou monter une digue !
- **📈 Coupe topographique 2D en direct (A → B)** : cliquez sur **« 📈 Coupe 2D »** au-dessus de la carte pour afficher en temps réel le profil d'altitude entre deux points `A` et `B` (déplaçables à la souris, avec projection lumineuse `A → B` sur le sable et choix d'échelle pédagogique `mm` ou `1 cm = 100 / 250 / 500 m`). Parfait pour faire comprendre le lien entre **courbes de niveau** et **pente réelle**.
- **Inclinaison de la Kinect (onglet ⚙️ Avancé)** : dans *Kinect & Moteur*, ajustez l'angle motorisé de la caméra (`-27°` à `+27°`) directement depuis le tableau de bord.
- **Quitter** : en fin de séance, fermez simplement la fenêtre principale (`⌘Q` sur Mac) ou cliquez sur le bouton rouge **« Quitter »** en haut à droite. Les deux fenêtres se ferment proprement.

---

## 5. Les 3 jeux, l'addon Pluie & les pions ArUco en classe

- **🐟 Animaux & Mamans** *(onglet 🎮 Jeux ou touche `M`)* : une Maman Poisson (dans l'eau) et une Maman Lapin (sur terre) apparaissent. Les élèves creusent des rivières et bâtissent des ponts de sable pour aider les petits à rejoindre leur maman (ils deviennent arc-en-ciel !).
- **🦈 Animaux 2 Joueurs** *(touches `1` à `4`)* : le bac est divisé en deux moitiés (Joueur 1 / Joueur 2). Attirez les poissons (nourriture) et les lapins (peaux) de votre côté tout en évitant les requins !
- **🏝️ Façonne une Île** : les élèves modèlent une île du monde (Australie, Islande, Madagascar, Groenland, Crète, Sicile, Royaume-Uni, Bornholm, Ærø) en suivant le contour lumineux projeté sur le sable (vert = parfait, rouge = creuser, jaune = ajouter). La détection suit automatiquement l'orientation de l'île (`Auto ±45°`, `360°`, ou rotation manuelle `↻ 90°`) et s'adapte à sa taille.
- **🌧️ Pluie & Rivières** *(onglet 🎨 Paysage)* : activez l'écoulement d'eau pour observer le cycle de l'eau en direct : **Nuages & précipitations mobiles** (se chargent sur la mer et pleuvent sur les montagnes), **Nuage sous la main** (main tenue à 15–30 cm au-dessus du sable), **Sources de montagne** permanentes, **Averse** ou **Crue** progressive depuis les sommets !
- **🎲 Pions tangibles ArUco** *(onglet 🎲 ArUco — planche imprimable `docs/Pions_ArUco_Magic_Sand.pdf`)* : collez les codes 4×4 imprimés sur des cubes en bois (~5 cm) et posez-les dans le bac :
  - **IDs 0 à 5** : **Village** *(ancre un village dans Monde Vivant ; les routes et voitures s'y connectent automatiquement)*
  - **IDs 6 et 7** : **Port / Phare** *(faisceau orientable en tournant le cube + attire les voiliers)*
  - **IDs 8 et 9** : **Source d'eau** *(fait jaillir une source continue exactement où le cube est posé)*
  - **ID 10** : **Nuage** *(pluie locale permanente au-dessus du pion)*
  - **ID 11** : **Girouette** *(oriente la direction du vent qui pousse les nuages météo)*
  - *(Dans l'onglet 🎲 ArUco, vous pouvez aussi régler le décalage RGB ↔ Profondeur en regardant l'onglet Caméra RGB, ou tester virtuellement avec « Poser au clic ».)*

