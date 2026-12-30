// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cœur de kliche : tout ce qui ne touche ni l'écran ni l'interface, testé sans bureau.
//!
//! - [`i18n`] : langue de l'interface (français / anglais) ;
//! - [`image`] : image RGBA, découpe, pixellisation, aplat, PNG ;
//! - [`nommage`] : noms de fichiers horodatés, sans dialogue ni écrasement ;
//! - [`masque`] : règles de masquage (IP, e-mails, jetons, secrets, hôtes d'une liste) appliquées au texte OCR ;
//! - [`annot`] : annotations (flèche, cadre, numéro d'étape, texte, flou, bandeau) et leur rendu dans l'image ;
//! - [`historique`] : index des captures et recherche ;
//! - [`procedure`] : étapes numérotées exportées en Markdown ou en HTML autonome ;
//! - [`reglages`] : réglages de l'utilisateur (un fichier JSON, valeurs contrôlées au chargement) ;
//! - [`maj`] : logique de la mise à jour depuis les releases GitHub (versions, fichiers, empreintes).

pub mod annot;
pub mod historique;
pub mod i18n;
pub mod image;
pub mod maj;
pub mod masque;
pub mod nommage;
pub mod procedure;
pub mod reglages;

/// Version de kliche (Cargo.toml de l'espace de travail).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Ouvre un fichier **neuf** pour l'écrire : échoue s'il existe déjà (aucun lien symbolique suivi, aucun fichier
/// d'un tiers écrasé) ; sous Unix, droits `0600` (données personnelles : captures, historique, réglages).
pub fn creer_fichier_prive(chemin: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(chemin)
}

/// Crée un dossier (et ses parents) ; sous Unix, le dernier niveau créé par kliche est en `0700`.
pub fn creer_dossier_prive(chemin: &std::path::Path) -> std::io::Result<()> {
    if chemin.is_dir() {
        return Ok(());
    }
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(chemin)
}

/// Écrit un fichier sans jamais laisser de fichier à moitié écrit : fichier temporaire voisin créé de façon
/// exclusive (un `.part` laissé par un tiers, lien symbolique compris, est d'abord retiré, jamais suivi), droits
/// `0600` sous Unix, puis renommage.
pub fn ecrire_atomique(chemin: &std::path::Path, donnees: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = chemin.as_os_str().to_os_string();
    tmp.push(".part");
    let tmp = std::path::PathBuf::from(tmp);
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let res = creer_fichier_prive(&tmp).and_then(|mut f| f.write_all(donnees).and_then(|_| f.sync_all()));
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, chemin).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecriture_atomique_ne_suit_pas_un_lien() {
        let d = tempfile::tempdir().unwrap();
        let cible = d.path().join("reglages.json");
        let victime = d.path().join("victime.txt");
        std::fs::write(&victime, b"intact").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&victime, d.path().join("reglages.json.part")).unwrap();
        ecrire_atomique(&cible, b"{}").unwrap();
        assert_eq!(std::fs::read(&victime).unwrap(), b"intact");
        assert_eq!(std::fs::read(&cible).unwrap(), b"{}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&cible).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn dossier_prive() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a/b");
        creer_dossier_prive(&p).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }
}
