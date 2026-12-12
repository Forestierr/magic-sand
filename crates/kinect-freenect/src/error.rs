use std::fmt;

/// Erreurs possibles lors de la communication avec la Kinect via libfreenect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KinectError {
    /// Le support natif `libfreenect` n'a pas été compilé (feature `freenect` désactivée).
    FreenectDisabled,
    /// Impossible d'initialiser le contexte `libfreenect` (souvent un problème libusb).
    InitFailed(i32),
    /// Aucune Kinect Xbox 360 détectée sur le bus USB.
    NoDeviceFound,
    /// L'index demandé dépasse le nombre de Kinects branchées.
    InvalidDeviceIndex { requested: usize, available: usize },
    /// Échec à l'ouverture USB (souvent : règle udev manquante sous Linux ou Kinect déjà utilisée).
    OpenFailed { index: usize, code: i32 },
    /// Mode vidéo ou profondeur non supporté.
    UnsupportedMode(&'static str),
    /// Erreur lors de la configuration ou du démarrage d'un flux.
    StreamError { operation: &'static str, code: i32 },
    /// Délai dépassé avant réception d'une image complète (vérifier l'alimentation secteur 12V).
    Timeout {
        got_rgb: usize,
        got_depth: usize,
    },
}

impl fmt::Display for KinectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FreenectDisabled => write!(
                f,
                "Le support libfreenect est désactivé dans cette compilation (activez la feature 'freenect')."
            ),
            Self::InitFailed(code) => write!(
                f,
                "Impossible d'initialiser libfreenect (code {code}). Vérifiez que libusb est disponible."
            ),
            Self::NoDeviceFound => write!(
                f,
                "Aucune Kinect Xbox 360 détectée. Vérifiez le câble USB ET le bloc d'alimentation secteur 12V."
            ),
            Self::InvalidDeviceIndex {
                requested,
                available,
            } => write!(
                f,
                "Kinect #{requested} introuvable ({available} Kinect(s) détectée(s))."
            ),
            Self::OpenFailed { index, code } => write!(
                f,
                "Impossible d'ouvrir la Kinect #{index} (code {code}). Sous Linux, vérifiez les règles udev (scripts/51-kinect.rules) et rebranchez la Kinect."
            ),
            Self::UnsupportedMode(mode) => {
                write!(f, "Mode Kinect non supporté par libfreenect : {mode}.")
            }
            Self::StreamError { operation, code } => {
                write!(f, "Erreur Kinect pendant '{operation}' (code {code}).")
            }
            Self::Timeout { got_rgb, got_depth } => write!(
                f,
                "Délai d'attente dépassé (images reçues : RGB={got_rgb}, Profondeur={got_depth}). Vérifiez que la Kinect est bien alimentée sur secteur (LED allumée) et sur un port USB direct."
            ),
        }
    }
}

impl std::error::Error for KinectError {}
