// SPDX-License-Identifier: AGPL-3.0-or-later
//! Une seule instance : la première écoute sur une prise locale, les suivantes (`kliche --zone` lié à un
//! raccourci du bureau) lui envoient leur demande et s'arrêtent.
//!
//! Linux : prise Unix `$XDG_RUNTIME_DIR/kliche/ctl.sock` (dossier `0700` créé par kliche, `XDG_RUNTIME_DIR` est
//! propre à l'utilisateur) ; message = un mot sur une ligne (voir [`Demande::mot`]), 32 octets au plus, tout autre
//! contenu est ignoré. Windows : pas de prise (raccourcis globaux natifs) ; une seconde instance capture
//! elle-même.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use crate::demande::Demande;

/// Chemin de la prise (Linux).
pub fn chemin_prise(runtime: Option<PathBuf>, repli: &std::path::Path) -> PathBuf {
    runtime.filter(|p| p.is_absolute()).unwrap_or_else(|| repli.to_path_buf()).join("kliche").join("ctl.sock")
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};

    /// Identifiant de l'utilisateur courant : propriétaire de `/proc/self` (Linux). Inconnu = `None`.
    fn uid_courant() -> Option<u32> {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").map(|m| m.uid()).ok()
    }

    /// Envoie la demande à l'instance qui tourne. `Ok(true)` = reçue ; `Ok(false)` = aucune instance.
    pub fn envoyer(prise: &std::path::Path, d: Demande) -> std::io::Result<bool> {
        match UnixStream::connect(prise) {
            Ok(mut s) => {
                s.set_write_timeout(Some(std::time::Duration::from_secs(2)))?;
                s.write_all(format!("{}\n", d.mot()).as_bytes())?;
                Ok(true)
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Écoute (fil dédié) ; chaque demande valide part dans `tx`, puis `reveil` est appelé.
    pub fn ecouter(prise: &std::path::Path, tx: Sender<Demande>, reveil: impl Fn() + Send + Sync + 'static) -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let reveil = std::sync::Arc::new(reveil);
        let dir = prise.parent().ok_or_else(|| std::io::Error::other("prise sans dossier"))?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        // le dossier doit être un vrai dossier (pas un lien) qui nous appartient, sinon on n'y touche pas
        let m = std::fs::symlink_metadata(dir)?;
        if !m.file_type().is_dir() || uid_courant().is_some_and(|u| u != m.uid()) {
            return Err(std::io::Error::other(format!("{} : dossier refusé (lien ou autre propriétaire)", dir.display())));
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        // prise laissée par une instance arrêtée brutalement : personne n'y répond, on la remplace
        if prise.exists() && UnixStream::connect(prise).is_err() {
            std::fs::remove_file(prise)?;
        }
        let l = UnixListener::bind(prise)?;
        std::fs::set_permissions(prise, std::fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new().name("kliche-ipc".into()).spawn(move || {
            for c in l.incoming().flatten() {
                // un fil par connexion, lecture bornée à 300 ms : une connexion muette ne bloque pas les autres
                let tx = tx.clone();
                let reveil = reveil.clone();
                let _ = std::thread::Builder::new().name("kliche-ipc-c".into()).spawn(move || {
                    let _ = c.set_read_timeout(Some(std::time::Duration::from_millis(300)));
                    let mut buf = [0u8; 32];
                    let mut n = 0;
                    let mut c = c;
                    while n < buf.len() {
                        match c.read(&mut buf[n..]) {
                            Ok(0) | Err(_) => break,
                            Ok(k) => n += k,
                        }
                        if buf[..n].contains(&b'\n') {
                            break;
                        }
                    }
                    let texte = String::from_utf8_lossy(&buf[..n]);
                    if let Some(d) = texte.lines().next().and_then(Demande::depuis_mot)
                        && tx.send(d).is_ok()
                    {
                        reveil();
                    }
                });
            }
        })?;
        Ok(())
    }
}

#[cfg(not(unix))]
mod imp {
    use super::*;

    pub fn envoyer(_prise: &std::path::Path, _d: Demande) -> std::io::Result<bool> {
        Ok(false)
    }

    pub fn ecouter(_prise: &std::path::Path, _tx: Sender<Demande>, _reveil: impl Fn() + Send + Sync + 'static) -> std::io::Result<()> {
        Ok(())
    }
}

pub use imp::{ecouter, envoyer};

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_et_prise_orpheline() {
        let d = tempfile::tempdir().unwrap();
        let prise = chemin_prise(Some(d.path().to_path_buf()), d.path());
        assert!(!envoyer(&prise, Demande::Zone).unwrap(), "aucune instance");
        // prise orpheline (fichier sans écouteur)
        std::fs::create_dir_all(prise.parent().unwrap()).unwrap();
        std::fs::write(&prise, b"").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        ecouter(&prise, tx, || {}).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(prise.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(envoyer(&prise, Demande::Fenetre).unwrap());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), Demande::Fenetre);
        // connexion muette : ne bloque pas la suivante
        let _muette = std::os::unix::net::UnixStream::connect(&prise).unwrap();
        let t = std::time::Instant::now();
        assert!(envoyer(&prise, Demande::Zone).unwrap());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), Demande::Zone);
        assert!(t.elapsed() < std::time::Duration::from_millis(250), "{:?}", t.elapsed());
        // message invalide ignoré, le suivant passe
        let mut s = std::os::unix::net::UnixStream::connect(&prise).unwrap();
        std::io::Write::write_all(&mut s, b"rm -rf /\n").unwrap();
        drop(s);
        assert!(envoyer(&prise, Demande::Ecran).unwrap());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), Demande::Ecran);
    }

    #[test]
    fn dossier_lien_refuse() {
        let d = tempfile::tempdir().unwrap();
        let vise = d.path().join("vise");
        std::fs::create_dir(&vise).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&vise, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink(&vise, d.path().join("kliche")).unwrap();
        let prise = chemin_prise(Some(d.path().to_path_buf()), d.path());
        let (tx, _rx) = std::sync::mpsc::channel();
        assert!(ecouter(&prise, tx, || {}).is_err());
        assert_eq!(std::fs::metadata(&vise).unwrap().permissions().mode() & 0o777, 0o755, "droits du dossier visé inchangés");
    }

    #[test]
    fn chemin() {
        assert_eq!(
            chemin_prise(Some("/run/user/1000".into()), std::path::Path::new("/d")),
            PathBuf::from("/run/user/1000/kliche/ctl.sock")
        );
        assert_eq!(chemin_prise(Some("relatif".into()), std::path::Path::new("/d")), PathBuf::from("/d/kliche/ctl.sock"));
    }
}
