// SPDX-License-Identifier: AGPL-3.0-or-later
//! Wayland : capture par le portail `org.freedesktop.portal.Screenshot` (ashpd sur zbus, Rust pur, exécuteur
//! async-io bloqué par `pollster`). Le portail renvoie l'adresse `file://` d'une image PNG écrite par le bureau.
//! Le fichier est lu, borné en taille et décodé, puis **supprimé s'il a été créé pour cette demande** (fichier
//! ordinaire de l'utilisateur, modifié après l'envoi de la demande) : sinon l'original non masqué resterait à
//! côté de la version masquée (GNOME l'écrit dans le dossier Images). Un fichier plus ancien n'est jamais touché.

use ashpd::desktop::screenshot::Screenshot;
use kliche_core::image::Rgba;

/// Plus gros fichier lu (une image 16 384 × 16 384 non compressée).
const MAX_OCTETS: u64 = 1 << 30;

/// Chemin local d'une adresse `file://` (lettres `%XX` décodées). Refuse les autres schémas et les hôtes distants.
pub fn chemin_de_l_uri(uri: &str) -> Option<std::path::PathBuf> {
    let reste = uri.strip_prefix("file://")?;
    let chemin = if reste.starts_with('/') { reste } else { reste.strip_prefix("localhost")? };
    if !chemin.starts_with('/') {
        return None;
    }
    let b = chemin.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    use std::os::unix::ffi::OsStringExt;
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Le fichier a-t-il été écrit pour la demande envoyée à `depuis` (et appartient-il à l'utilisateur) ?
pub fn cree_pour_la_demande(meta: &std::fs::Metadata, depuis: std::time::SystemTime) -> bool {
    use std::os::unix::fs::MetadataExt;
    let moi = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();
    let marge = std::time::Duration::from_secs(2);
    meta.is_file() && moi.is_some_and(|u| u == meta.uid()) && meta.modified().is_ok_and(|m| m + marge >= depuis)
}

pub fn capture(interactif: bool) -> Result<Rgba, String> {
    let depuis = std::time::SystemTime::now();
    let uri = pollster::block_on(async {
        let r = Screenshot::request().interactive(interactif).modal(true).send().await.map_err(|e| format!("portail : {e}"))?;
        let s = r.response().map_err(|e| format!("portail : {e}"))?;
        Ok::<String, String>(s.uri().as_str().to_string())
    })?;
    let p = chemin_de_l_uri(&uri).ok_or_else(|| format!("portail : adresse inattendue {uri}"))?;
    let meta = std::fs::metadata(&p).map_err(|e| format!("{} : {e}", p.display()))?;
    if !meta.is_file() || meta.len() > MAX_OCTETS {
        return Err(format!("{} : fichier refusé", p.display()));
    }
    let png = std::fs::read(&p).map_err(|e| format!("{} : {e}", p.display()))?;
    let img = Rgba::from_png(&png);
    if cree_pour_la_demande(&meta, depuis) {
        let _ = std::fs::remove_file(&p);
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seul_le_fichier_de_la_demande_est_supprimable() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.png");
        std::fs::write(&p, b"x").unwrap();
        let m = std::fs::metadata(&p).unwrap();
        assert!(cree_pour_la_demande(&m, std::time::SystemTime::now()));
        let plus_tard = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        assert!(!cree_pour_la_demande(&m, plus_tard), "fichier plus ancien que la demande : gardé");
        assert!(!cree_pour_la_demande(&std::fs::metadata(d.path()).unwrap(), std::time::SystemTime::now()));
    }

    #[test]
    fn adresses_file() {
        assert_eq!(
            chemin_de_l_uri("file:///home/u/Images/Capture%20d%27%C3%A9cran.png").unwrap().to_str().unwrap(),
            "/home/u/Images/Capture d'écran.png"
        );
        assert_eq!(chemin_de_l_uri("file://localhost/tmp/a.png").unwrap().to_str().unwrap(), "/tmp/a.png");
        assert!(chemin_de_l_uri("file://serveur/partage/a.png").is_none());
        assert!(chemin_de_l_uri("https://exemple.fr/a.png").is_none());
        assert!(chemin_de_l_uri("file:///a%2").is_none());
    }
}
