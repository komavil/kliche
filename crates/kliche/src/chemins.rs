// SPDX-License-Identifier: AGPL-3.0-or-later
//! Dossiers de kliche.
//!
//! - Installé : réglages dans le dossier de configuration de l'utilisateur (`~/.config/kliche`,
//!   `%APPDATA%\kliche\config`), données (historique, procédures, modèles OCR téléchargés, mises à jour) dans le
//!   dossier de données (`~/.local/share/kliche`, `%APPDATA%\kliche\data`) ;
//! - **portable** : si un dossier `kliche-data/` existe à côté de l'exécutable, tout y est rangé (clé USB) ;
//! - captures : `Images/kliche` de l'utilisateur, ou le dossier choisi dans les réglages.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Chemins {
    pub config: PathBuf,
    pub donnees: PathBuf,
    pub portable: bool,
    /// Dossier Images de l'utilisateur, s'il est connu.
    pub images: Option<PathBuf>,
}

impl Chemins {
    /// Dossiers pour un exécutable donné (`exe`) ; `systeme` = dossiers de l'utilisateur annoncés par le système
    /// (configuration, données, images).
    pub fn pour(exe: Option<&Path>, systeme: Option<(PathBuf, PathBuf)>, images: Option<PathBuf>) -> Chemins {
        if let Some(p) = exe.and_then(Path::parent).map(|d| d.join("kliche-data")).filter(|p| p.is_dir()) {
            // portable : tout reste sur le support, captures comprises (`kliche-data/captures`), jamais le dossier
            // Images du poste
            return Chemins { config: p.clone(), donnees: p, portable: true, images: None };
        }
        // dossiers de l'utilisateur inconnus (pas de HOME) : jamais le dossier temporaire partagé (un autre compte
        // pourrait y préparer les fichiers) ; `kliche-data/` à côté de l'exécutable, comme en mode portable
        let (config, donnees) = systeme.unwrap_or_else(|| {
            let d = exe.and_then(Path::parent).map(|d| d.join("kliche-data")).unwrap_or_else(|| PathBuf::from("kliche-data"));
            (d.clone(), d)
        });
        Chemins { config, donnees, portable: false, images }
    }

    pub fn detecter() -> Chemins {
        let exe = std::env::current_exe().ok();
        let pd = directories::ProjectDirs::from("", "", "kliche");
        let systeme = pd.map(|p| (p.config_dir().to_path_buf(), p.data_dir().to_path_buf()));
        let images = directories::UserDirs::new().and_then(|u| u.picture_dir().map(Path::to_path_buf));
        Chemins::pour(exe.as_deref(), systeme, images)
    }

    pub fn reglages(&self) -> PathBuf {
        self.config.join("reglages.json")
    }

    /// Procédure en cours (mode procédure).
    pub fn procedure(&self) -> PathBuf {
        self.donnees.join("procedure-en-cours.json")
    }

    /// Modèles OCR téléchargés par l'appli.
    pub fn modeles(&self) -> PathBuf {
        self.donnees.join("modeles")
    }

    /// Fichiers de mise à jour téléchargés.
    pub fn mises_a_jour(&self) -> PathBuf {
        self.donnees.join("mises-a-jour")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installe_et_portable() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("kliche");
        let sys = Some((PathBuf::from("/c"), PathBuf::from("/d")));
        let c = Chemins::pour(Some(&exe), sys.clone(), Some("/home/u/Images".into()));
        assert!(!c.portable);
        assert_eq!(c.reglages(), PathBuf::from("/c/reglages.json"));
        assert_eq!(c.modeles(), PathBuf::from("/d/modeles"));
        std::fs::create_dir(d.path().join("kliche-data")).unwrap();
        let c = Chemins::pour(Some(&exe), sys, Some("/home/u/Images".into()));
        assert!(c.portable);
        assert_eq!(c.reglages(), d.path().join("kliche-data/reglages.json"));
        let r = kliche_core::reglages::Reglages::default();
        assert_eq!(r.dossier_captures(c.images.as_deref(), &c.donnees), d.path().join("kliche-data/captures"));
    }

    #[test]
    fn jamais_le_dossier_temporaire_partage() {
        let c = Chemins::pour(Some(std::path::Path::new("/opt/kliche/kliche")), None, None);
        assert_eq!(c.donnees, PathBuf::from("/opt/kliche/kliche-data"));
        assert!(!c.config.starts_with(std::env::temp_dir()));
    }
}
