// SPDX-License-Identifier: AGPL-3.0-or-later
//! Les deux seuls accès réseau de kliche, **toujours à la demande ou avec l'accord de l'utilisateur** :
//!
//! 1. mise à jour : `api.github.com` (dernière release de `komavil/kliche`), puis le fichier et
//!    `SHA256SUMS` sur `github.com` / hôtes de fichiers de GitHub ; signature minisign de `SHA256SUMS` puis empreinte vérifiées avant installation ;
//! 2. modèles OCR (recours si l'installation ne les contient pas) : `ocrs-models.s3-accelerate.amazonaws.com`,
//!    empreintes SHA-256 figées dans `kliche-ocr`.
//!
//! HTTPS seulement (ureq + rustls/ring, racines webpki), redirections suivies à la main et bornées à la liste des
//! hôtes de chaque usage (5 au plus), taille bornée, en-tête `User-Agent: kliche/<version>` et rien d'autre sur
//! l'utilisateur. La logique sans réseau (versions, fichiers, sommes, zip) est dans `kliche_core::maj`, testée.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kliche_core::i18n::tr;
use kliche_core::maj::{self, Asset, Mode, Release};
use kliche_core::tf;

// ring : même fournisseur que kconnect (sans post-quantique, accepté pour un GET public de fichiers signés par SHA-256)
#[allow(deprecated)]
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(format!("kliche/{}", kliche_core::VERSION))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into()
}

/// Hôte d'une adresse `https://hôte[:port]/…` (`None` si l'adresse n'est pas en HTTPS).
pub fn hote(url: &str) -> Option<&str> {
    let reste = url.strip_prefix("https://")?;
    let fin = reste.find(['/', '?', '#']).unwrap_or(reste.len());
    let h = &reste[..fin];
    if h.contains('@') {
        return None;
    }
    // port 443 seulement (implicite ou écrit)
    match h.split_once(':') {
        Some((n, "443")) => Some(n),
        Some(_) => None,
        None => Some(h),
    }
}

/// GET avec redirections bornées à `autorise`, progression et taille maximale.
pub fn get(url: &str, autorise: &dyn Fn(&str) -> bool, progression: Option<&AtomicU64>, limite: u64) -> Result<Vec<u8>, String> {
    let a = agent();
    let mut url = url.to_string();
    for _ in 0..6 {
        if !hote(&url).is_some_and(autorise) {
            return Err(tf!("adresse refusée : {url}", "address refused: {url}"));
        }
        let accept = if url == maj::API_LATEST { "application/vnd.github+json" } else { "application/octet-stream" };
        let r = a.get(&url).header("Accept", accept).call().map_err(|e| e.to_string())?;
        let s = r.status().as_u16();
        if (300..400).contains(&s) {
            let loc = r.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("redirection sans adresse")?;
            url = loc.to_string();
            continue;
        }
        if !(200..300).contains(&s) {
            return Err(tf!("{url} : HTTP {s}", "{url}: HTTP {s}"));
        }
        let mut lecteur = r.into_body().into_with_config().limit(limite + 1).reader();
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = lecteur.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            if out.len() as u64 > limite {
                return Err(tr("fichier trop gros", "file too large").into());
            }
            if let Some(p) = progression {
                p.store(out.len() as u64, Ordering::Relaxed);
            }
        }
        return Ok(out);
    }
    Err(tr("trop de redirections", "too many redirects").into())
}

fn hote_github(h: &str) -> bool {
    maj::HOSTS.contains(&h)
}

// ------------------------------------------------------------------------------------------ mise à jour ---

pub fn derniere_version() -> Result<Release, String> {
    let body = get(maj::API_LATEST, &hote_github, None, 4 * 1024 * 1024)?;
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    maj::parse_release(&v).ok_or_else(|| tr("réponse GitHub inattendue", "unexpected GitHub reply").into())
}

/// Télécharge `SHA256SUMS` et sa signature (vérifiée avec la clé de publication intégrée), puis `asset`, compare
/// l'empreinte et écrit le fichier dans `dir`. Renvoie aussi les octets vérifiés : la suite s'en sert, sans relire
/// le fichier sur le disque (revue de sécurité 0.0.2, S2).
pub fn telecharger_verifie(rel: &Release, asset: &Asset, dir: &Path, progression: &AtomicU64) -> Result<(PathBuf, Vec<u8>), String> {
    // sans clé de publication intégrée : refus avant toute requête (revue 0.0.2, A8)
    if maj::cle_de(maj::CLE_PUBLICATION).is_none() {
        return Err(maj::RefusSignature::CleAbsente.texte());
    }
    // jamais une version plus ancienne ou égale, même si l'interface le demandait (revue 0.0.2, A8)
    if !maj::newer(&rel.version, kliche_core::VERSION) {
        return Err(tf!(
            "version {} pas plus récente que {} : installation refusée",
            "version {} not newer than {}: install refused",
            rel.version,
            kliche_core::VERSION
        ));
    }
    let sums_asset = rel.asset("SHA256SUMS").ok_or_else(|| {
        tr("SHA256SUMS absent de la release : installation refusée", "SHA256SUMS missing from the release: install refused").to_string()
    })?;
    let sums_octets = get(&sums_asset.url, &hote_github, None, 1024 * 1024)?;
    // signature minisign de SHA256SUMS (clé publique intégrée) : vérifiée avant de lire la moindre empreinte
    let signature = match rel.asset(maj::NOM_SIGNATURE) {
        Some(a) => Some(String::from_utf8_lossy(&get(&a.url, &hote_github, None, 4096)?).to_string()),
        None => None,
    };
    maj::verifier_signature(&sums_octets, signature.as_deref(), maj::CLE_PUBLICATION, &rel.version).map_err(|e| e.texte())?;
    let sums = String::from_utf8_lossy(&sums_octets).to_string();
    let voulu = maj::sum_for(&sums, &asset.name)
        .ok_or_else(|| tf!("{} absent de SHA256SUMS : installation refusée", "{} missing from SHA256SUMS: install refused", asset.name))?;
    let data = get(&asset.url, &hote_github, Some(progression), maj::MAX_SIZE)?;
    let lu = maj::sha256_hex(&data);
    if lu != voulu {
        return Err(tf!(
            "empreinte SHA-256 différente ({lu} au lieu de {voulu}) : fichier supprimé",
            "SHA-256 mismatch ({lu} instead of {voulu}): file discarded"
        ));
    }
    kliche_core::creer_dossier_prive(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let p = dir.join(&asset.name);
    kliche_core::ecrire_atomique(&p, &data).map_err(|e| format!("{} : {e}", p.display()))?;
    Ok((p, data))
}

/// Étape en cours (fil de fond -> interface).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Etape {
    #[default]
    Repos,
    Recherche,
    Telechargement,
    Installation,
    /// Fichier téléchargé et vérifié (Linux : commande à lancer).
    Pret(PathBuf),
    /// Installé ; relancer kliche pour utiliser la nouvelle version.
    Installe,
}

#[derive(Default)]
pub struct Etat {
    pub etape: Etape,
    pub release: Option<Release>,
    pub erreur: Option<String>,
    /// Horodatage de la dernière recherche réussie (à reporter dans les réglages).
    pub vue_le: Option<i64>,
    /// Nouvelle version lancée : l'interface doit se fermer.
    pub quitter: bool,
    /// Empreinte SHA-256 du fichier prêt (`Etape::Pret`), recontrôlée juste avant `pkexec`.
    pub empreinte: Option<String>,
}

/// Mise à jour en tâche de fond (même déroulé que kconnect).
#[derive(Clone, Default)]
pub struct MiseAJour {
    pub etat: Arc<Mutex<Etat>>,
    pub recu: Arc<AtomicU64>,
    occupe: Arc<AtomicBool>,
}

impl MiseAJour {
    pub fn occupe(&self) -> bool {
        self.occupe.load(Ordering::Relaxed)
    }

    fn lancer(&self, reveil: impl Fn() + Send + 'static, f: impl FnOnce(&MiseAJour) + Send + 'static) {
        if self.occupe.swap(true, Ordering::Relaxed) {
            return;
        }
        let moi = self.clone();
        let _ = std::thread::Builder::new().name("kliche-maj".into()).spawn(move || {
            f(&moi);
            moi.occupe.store(false, Ordering::Relaxed);
            reveil();
        });
    }

    fn poser(&self, f: impl FnOnce(&mut Etat)) {
        if let Ok(mut s) = self.etat.lock() {
            f(&mut s);
        }
    }

    /// Recherche la dernière version (clic de l'utilisateur, ou recherche automatique qu'il a acceptée).
    pub fn rechercher(&self, reveil: impl Fn() + Send + 'static) {
        self.poser(|s| {
            s.etape = Etape::Recherche;
            s.erreur = None;
        });
        self.lancer(reveil, |u| {
            let r = derniere_version();
            u.poser(|s| {
                s.etape = Etape::Repos;
                match r {
                    Ok(rel) => {
                        s.release = Some(rel);
                        s.vue_le = Some(chrono::Utc::now().timestamp());
                    }
                    Err(e) => s.erreur = Some(e),
                }
            });
        });
    }

    /// Télécharge, vérifie et installe la mise à jour pour `mode`.
    pub fn installer(&self, reveil: impl Fn() + Send + 'static, mode: Mode, dir: PathBuf) {
        let Some(rel) = self.etat.lock().ok().and_then(|s| s.release.clone()) else { return };
        let Some(asset) = maj::asset_name(mode, &rel.version).and_then(|n| rel.asset(&n).cloned()) else {
            self.poser(|s| {
                s.erreur = Some(
                    tr("aucun fichier de cette release ne convient à cette installation", "no file of this release fits this installation")
                        .into(),
                )
            });
            return;
        };
        self.recu.store(0, Ordering::Relaxed);
        self.poser(|s| {
            s.etape = Etape::Telechargement;
            s.erreur = None;
        });
        self.lancer(reveil, move |u| {
            let mut empreinte = None;
            let r = telecharger_verifie(&rel, &asset, &dir, &u.recu).and_then(|(p, donnees)| {
                u.poser(|s| s.etape = Etape::Installation);
                // empreinte des octets vérifiés (pas du fichier relu) : recontrôlée avant pkexec
                empreinte = Some(maj::sha256_hex(&donnees));
                installer_fichier(mode, &p, &donnees)
            });
            u.poser(|s| match r {
                Ok(Fait::Pret(p)) => {
                    s.etape = Etape::Pret(p);
                    s.empreinte = empreinte;
                }
                Ok(Fait::Relance) => {
                    s.etape = Etape::Installe;
                    s.quitter = true;
                }
                Err(e) => {
                    s.etape = Etape::Repos;
                    s.erreur = Some(e);
                }
            });
        });
    }

    /// Linux : `pkexec apt-get install -y <deb>` (fenêtre d'authentification du système).
    pub fn pkexec(&self, reveil: impl Fn() + Send + 'static, deb: PathBuf) {
        self.poser(|s| {
            s.etape = Etape::Installation;
            s.erreur = None;
        });
        let attendue = self.etat.lock().ok().and_then(|s| s.empreinte.clone());
        self.lancer(reveil, move |u| {
            // le paquet a pu être remplacé depuis sa vérification : empreinte recontrôlée juste avant pkexec
            let lue = std::fs::read(&deb).ok().map(|d| maj::sha256_hex(&d));
            if attendue.is_none() || lue != attendue {
                u.poser(|s| {
                    s.etape = Etape::Repos;
                    s.erreur = Some(
                        tr(
                            "paquet modifié depuis sa vérification : installation refusée",
                            "package changed since it was checked: install refused",
                        )
                        .into(),
                    );
                });
                return;
            }
            let r = std::process::Command::new(PKEXEC).args(commande_pkexec(&deb)).output();
            u.poser(|s| match r {
                Ok(o) if o.status.success() => s.etape = Etape::Installe,
                Ok(o) => {
                    s.etape = Etape::Pret(deb.clone());
                    let err = String::from_utf8_lossy(&o.stderr);
                    let der = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
                    s.erreur = Some(tf!("pkexec apt-get : code {} {der}", "pkexec apt-get: code {} {der}", o.status.code().unwrap_or(-1)));
                }
                Err(e) => {
                    s.etape = Etape::Pret(deb.clone());
                    s.erreur = Some(format!("pkexec : {e}"));
                }
            });
        });
    }
}

/// `pkexec` et `apt-get` par leur chemin absolu : jamais résolus par le `PATH` de l'utilisateur (un faux `pkexec`
/// placé dans `~/.local/bin` pourrait sinon demander le mot de passe de l'administrateur).
pub const PKEXEC: &str = "/usr/bin/pkexec";
pub const APT_GET: &str = "/usr/bin/apt-get";

/// Arguments de `pkexec` pour installer `deb`.
pub fn commande_pkexec(deb: &Path) -> Vec<std::ffi::OsString> {
    vec![APT_GET.into(), "install".into(), "-y".into(), deb.as_os_str().to_os_string()]
}

enum Fait {
    Pret(PathBuf),
    Relance,
}

fn installer_fichier(mode: Mode, p: &Path, donnees: &[u8]) -> Result<Fait, String> {
    match mode {
        Mode::Deb(_) => Ok(Fait::Pret(p.to_path_buf())),
        Mode::WindowsPortable => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("exe")?.to_path_buf();
            // zip déplié depuis les octets vérifiés en mémoire, jamais relu sur le disque
            let entrees = maj::zip_entries(donnees)?;
            if !entrees.iter().any(|(n, _)| n == "kliche.exe") {
                return Err("zip : kliche.exe absent".into());
            }
            maj::apply_portable(&dir, &entrees)?;
            relancer(&dir.join("kliche.exe"))?;
            Ok(Fait::Relance)
        }
        Mode::WindowsInstalled => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dir = exe.parent().ok_or("exe")?.to_path_buf();
            let cible = dir.join("kliche.exe");
            let ancien = maj::old_path(&cible);
            // installateur relu juste avant d'être lancé : remplacé depuis la vérification = refusé
            if std::fs::read(p).ok().map(|d| maj::sha256_hex(&d)) != Some(maj::sha256_hex(donnees)) {
                return Err(tr(
                    "installateur modifié depuis sa vérification : installation refusée",
                    "installer changed since it was checked: install refused",
                )
                .into());
            }
            let _ = std::fs::remove_file(&ancien);
            let deplace = std::fs::rename(&cible, &ancien).is_ok();
            let st = std::process::Command::new(p).arg("/S").status();
            let ok = matches!(&st, Ok(s) if s.success()) && cible.exists();
            if !ok {
                if deplace {
                    let _ = std::fs::remove_file(&cible);
                    let _ = std::fs::rename(&ancien, &cible);
                }
                return Err(match st {
                    Ok(s) => tf!("installateur : code {}", "installer: code {}", s.code().unwrap_or(-1)),
                    Err(e) => tf!("installateur : {e}", "installer: {e}"),
                });
            }
            relancer(&cible)?;
            Ok(Fait::Relance)
        }
        Mode::Manual => Err("mode manuel".into()),
    }
}

/// Lance `exe` (nouvelle version) ; l'interface se ferme ensuite.
pub fn relancer(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| tf!("relance de {} : {e}", "restarting {}: {e}", exe.display()))
}

// ------------------------------------------------------------------------------------------ modèles OCR ---

/// Télécharge les deux modèles OCR dans `dossier` (empreintes contrôlées avant écriture). Demandé par
/// l'utilisateur seulement (bouton « Obtenir les modèles », 12,2 Mo).
pub fn telecharger_modeles(dossier: &Path, progression: &AtomicU64) -> Result<(), String> {
    std::fs::create_dir_all(dossier).map_err(|e| format!("{} : {e}", dossier.display()))?;
    let mut deja = 0u64;
    for m in kliche_ocr::MODELES {
        if kliche_ocr::lire_modele(dossier, m).is_ok() {
            deja += m.taille;
            continue;
        }
        let p = AtomicU64::new(0);
        let data = get(m.url, &kliche_ocr::hote_modele_autorise, Some(&p), m.taille + 1)?;
        progression.store(deja + data.len() as u64, Ordering::Relaxed);
        if data.len() as u64 != m.taille || maj::sha256_hex(&data) != m.sha256 {
            return Err(tf!("{} : empreinte différente, fichier refusé", "{}: checksum mismatch, file refused", m.fichier));
        }
        kliche_core::ecrire_atomique(&dossier.join(m.fichier), &data).map_err(|e| e.to_string())?;
        deja += m.taille;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkexec_par_chemin_absolu() {
        assert!(Path::new(PKEXEC).is_absolute());
        let a = commande_pkexec(Path::new("/home/u/.local/share/kliche/mises-a-jour/kliche_0.0.2_amd64.deb"));
        assert_eq!(a[0], "/usr/bin/apt-get");
        assert!(Path::new(&a[0]).is_absolute());
        assert_eq!(&a[1..3], ["install", "-y"]);
        assert_eq!(a[3], "/home/u/.local/share/kliche/mises-a-jour/kliche_0.0.2_amd64.deb");
    }

    #[test]
    fn hotes() {
        assert_eq!(hote("https://api.github.com/repos/x"), Some("api.github.com"));
        assert_eq!(hote("https://github.com:443/a"), Some("github.com"));
        assert_eq!(hote("https://evil.example@github.com/a"), None);
        assert_eq!(hote("https://github.com:8443/a"), None);
        assert_eq!(hote("http://github.com/a"), None);
        assert!(hote_github("release-assets.githubusercontent.com"));
        assert!(!hote_github("githubusercontent.com.evil.example"));
    }

    #[test]
    fn adresse_hors_liste_refusee_sans_requete() {
        let e = get("https://example.org/x", &hote_github, None, 10).unwrap_err();
        assert!(e.contains("example.org"), "{e}");
        let e = get("http://github.com/x", &hote_github, None, 10).unwrap_err();
        assert!(e.contains("github.com"), "{e}");
    }

    /// Essai réel, lancé à la main (`cargo test -p kliche -- --ignored essai_reel`) : téléchargement des
    /// modèles OCR (12,2 Mo, empreintes vérifiées) dans un dossier temporaire.
    #[test]
    #[ignore]
    fn essai_reel_modeles() {
        let d = tempfile::tempdir().unwrap();
        let p = AtomicU64::new(0);
        telecharger_modeles(d.path(), &p).unwrap();
        assert!(kliche_ocr::trouver_modeles(&[d.path().to_path_buf()]).is_some());
    }
}
