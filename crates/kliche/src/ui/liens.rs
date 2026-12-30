// SPDX-License-Identifier: AGPL-3.0-or-later
//! Liens de l'interface (menu d'aide, À propos) et ouverture d'une adresse, d'un fichier ou d'un dossier avec
//! l'application par défaut du système (sans passer par un shell).

use kliche_core::i18n::tr;

pub const LICENCE: &str = "AGPL-3.0-or-later";
pub const URL_LICENCE: &str = "https://www.gnu.org/licenses/agpl-3.0.html";
pub const URL_SOURCE: &str = "https://github.com/komavil/kliche";

const AIDE_FR: [&str; 4] = [
    "https://kapsule.vstudy.eu/fr/kliche/",
    "https://kapsule.vstudy.eu/fr/kliche/prerequis/",
    "https://kapsule.vstudy.eu/fr/manuels/kliche/",
    "https://kapsule.vstudy.eu/fr/kliche/kb/",
];

const AIDE_EN: [&str; 4] = [
    "https://kapsule.vstudy.eu/en/kliche/",
    "https://kapsule.vstudy.eu/en/kliche/requirements/",
    "https://kapsule.vstudy.eu/en/manuals/kliche/",
    "https://kapsule.vstudy.eu/en/kliche/kb/",
];

/// Entrées du menu d'aide (libellé dans la langue courante, adresse dans la langue `en`).
pub fn liens_aide(en: bool) -> [(&'static str, &'static str); 4] {
    let u = if en { AIDE_EN } else { AIDE_FR };
    [
        (tr("Site web de l'appli", "App website"), u[0]),
        (tr("Prérequis", "Requirements"), u[1]),
        (tr("Documentation", "Documentation"), u[2]),
        ("KB", u[3]),
    ]
}

/// Ouvre une adresse, un fichier ou un dossier avec l'application par défaut.
pub fn ouvrir(cible: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    let prog = "explorer";
    #[cfg(not(windows))]
    let prog = "xdg-open";
    std::process::Command::new(prog).arg(cible).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liens_d_aide_fr_et_en() {
        let fr = liens_aide(false);
        let en = liens_aide(true);
        assert_eq!(fr.map(|l| l.1), AIDE_FR);
        assert_eq!(en.map(|l| l.1), AIDE_EN);
        for (f, e) in fr.iter().zip(en.iter()) {
            assert!(f.1.starts_with("https://kapsule.vstudy.eu/fr/") && f.1.ends_with('/'));
            assert!(e.1.starts_with("https://kapsule.vstudy.eu/en/") && e.1.ends_with('/'));
            assert!(f.1.contains("kliche") && e.1.contains("kliche"));
        }
        assert!(en[1].1.ends_with("/requirements/") && fr[1].1.ends_with("/prerequis/"));
        assert!(en[2].1.contains("/manuals/") && fr[2].1.contains("/manuels/"));
    }
}
