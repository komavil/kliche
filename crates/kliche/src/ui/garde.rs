// SPDX-License-Identifier: AGPL-3.0-or-later
//! Garde-fous de l'interface, sans dessin (testés) : sortie express seulement après masquage, chemin
//! « Enregistrer sous », fichiers de l'historique ouverts seulement sous le dossier des captures.

use std::path::{Path, PathBuf};

use kliche_core::i18n::tr;
use kliche_core::tf;

/// Mode express : une capture ne sort (fichier, presse-papiers, procédure) que si le masquage automatique est
/// désactivé ou si la lecture du texte a rendu ses lignes. Modèles absents, erreur ou lecture non terminée :
/// rien ne sort, la capture part dans l'éditeur (échec fermé).
pub fn sortie_express_permise(masquage_auto: bool, lignes_recues: bool) -> bool {
    !masquage_auto || lignes_recues
}

/// Chemin saisi dans « Enregistrer sous » : absolu, extension `.png` (ajoutée si absente, toute autre refusée).
pub fn chemin_enregistrer_sous(texte: &str) -> Result<PathBuf, String> {
    let t = texte.trim();
    if t.is_empty() {
        return Err(tr("Chemin vide.", "Empty path.").into());
    }
    if est_unc(t) {
        return Err(tr("Chemins réseau (\\\\serveur, \\\\?\\) refusés.", "Network paths (\\\\server, \\\\?\\) refused.").into());
    }
    let mut p = PathBuf::from(t);
    if !p.is_absolute() {
        return Err(tr(
            "Chemin absolu seulement (ex. /home/moi/Images/capture.png).",
            "Absolute path only (e.g. /home/me/Pictures/capture.png).",
        )
        .into());
    }
    if p.file_name().is_none() || t.ends_with('/') || t.ends_with('\\') {
        return Err(tr("Nom de fichier manquant.", "File name missing.").into());
    }
    match p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()) {
        Some(e) if e == "png" => {}
        Some(e) => {
            return Err(tf!("Extension « .{e} » refusée : kliche enregistre en .png.", "Extension “.{e}” refused: kliche saves as .png."));
        }
        None => {
            p.set_extension("png");
        }
    }
    Ok(p)
}

/// Fichier de l'historique à ouvrir ou relire : fichier ordinaire `.png` dont le chemin canonique est sous le
/// dossier des captures (liens et `..` résolus). Chemins réseau refusés. Renvoie le chemin canonique.
pub fn fichier_capture(fichier: &Path, dossier: &Path) -> Result<PathBuf, String> {
    let refus = || tf!("{} : hors du dossier des captures, refusé.", "{}: outside the captures folder, refused.", fichier.display());
    if est_unc(&fichier.to_string_lossy()) {
        return Err(refus());
    }
    let d = dossier.canonicalize().map_err(|e| format!("{} : {e}", dossier.display()))?;
    let f = fichier.canonicalize().map_err(|e| format!("{} : {e}", fichier.display()))?;
    if est_unc(&f.to_string_lossy()) && !est_unc(&d.to_string_lossy()) {
        return Err(refus());
    }
    if !f.starts_with(&d) || f == d {
        return Err(refus());
    }
    let m = std::fs::metadata(&f).map_err(|e| format!("{} : {e}", f.display()))?;
    if !m.is_file() || !f.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        return Err(tf!("{} : pas une image .png, refusé.", "{}: not a .png image, refused.", fichier.display()));
    }
    Ok(f)
}

/// `\\serveur\partage`, `\\?\…`, `//serveur/…`.
fn est_unc(t: &str) -> bool {
    t.starts_with("\\\\") || t.starts_with("//")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn express_echoue_ferme() {
        assert!(!sortie_express_permise(true, false), "masquage demandé sans lignes : rien ne sort");
        assert!(sortie_express_permise(true, true));
        assert!(sortie_express_permise(false, false));
        assert!(sortie_express_permise(false, true));
    }

    #[cfg(unix)]
    #[test]
    fn enregistrer_sous() {
        assert_eq!(chemin_enregistrer_sous(" /tmp/a ").unwrap(), PathBuf::from("/tmp/a.png"));
        assert_eq!(chemin_enregistrer_sous("/tmp/a.PNG").unwrap(), PathBuf::from("/tmp/a.PNG"));
        assert!(chemin_enregistrer_sous("a.png").is_err());
        assert!(chemin_enregistrer_sous("").is_err());
        assert!(chemin_enregistrer_sous("/tmp/a.jpg").is_err());
        assert!(chemin_enregistrer_sous("/tmp/").is_err());
        assert!(chemin_enregistrer_sous("//serveur/partage/a.png").is_err());
        assert!(chemin_enregistrer_sous("\\\\?\\C:\\a.png").is_err());
    }

    #[test]
    fn fichiers_de_l_historique() {
        let racine = tempfile::tempdir().unwrap();
        let dossier = racine.path().join("captures");
        std::fs::create_dir(&dossier).unwrap();
        let bon = dossier.join("a.png");
        std::fs::write(&bon, b"x").unwrap();
        assert!(fichier_capture(&bon, &dossier).is_ok());
        // hors du dossier, y compris par ..
        let dehors = racine.path().join("b.png");
        std::fs::write(&dehors, b"x").unwrap();
        assert!(fichier_capture(&dehors, &dossier).is_err());
        assert!(fichier_capture(&dossier.join("..").join("b.png"), &dossier).is_err());
        // pas un png, un dossier, absent
        let txt = dossier.join("c.desktop");
        std::fs::write(&txt, b"x").unwrap();
        assert!(fichier_capture(&txt, &dossier).is_err());
        std::fs::create_dir(dossier.join("d.png")).unwrap();
        assert!(fichier_capture(&dossier.join("d.png"), &dossier).is_err());
        assert!(fichier_capture(&dossier.join("absent.png"), &dossier).is_err());
        assert!(fichier_capture(Path::new("\\\\serveur\\x\\a.png"), &dossier).is_err());
        // lien symbolique sortant du dossier
        #[cfg(unix)]
        {
            let lien = dossier.join("lien.png");
            std::os::unix::fs::symlink(&dehors, &lien).unwrap();
            assert!(fichier_capture(&lien, &dossier).is_err());
        }
    }
}
