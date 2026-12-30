// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mise à jour de kliche depuis les releases GitHub (`komavil/kliche`) : partie sans réseau ni interface,
//! testée ici (versions SemVer 2.0, lecture de la release, choix du fichier, `SHA256SUMS`, dépliage du zip
//! portable). Même fonctionnement que kconnect et kom :
//!
//! - **jamais de requête sans accord** : `Reglages::maj_auto` vaut `None` tant que l'utilisateur n'a pas répondu ;
//!   `Some(true)` = au démarrage puis toutes les 24 h, `Some(false)` = au clic sur « Rechercher » seulement ;
//! - fichier choisi selon l'installation ([`Mode`]), empreinte SHA-256 comparée à `SHA256SUMS` de la même release
//!   avant toute installation, et **`SHA256SUMS` signé** (minisign, Ed25519) par la clé de publication de kliche,
//!   dont la clé publique est intégrée au binaire ([`CLE_PUBLICATION`]) : signature absente, fausse, d'une autre
//!   clé ou d'une autre version = installation refusée ; adresses limitées à `github.com/komavil/kliche/releases/download/…` ;
//! - Windows installé : `kliche-<v>-windows-x64-setup.exe /S` ; Windows portable : le `.zip` est déplié sans
//!   jamais toucher à `kliche-data/` ; Linux : `.deb`, commande `sudo apt install …` proposée ou `pkexec`.
//!
//! La partie réseau (HTTPS, redirections bornées aux hôtes de GitHub) est dans l'appli (`kliche/src/maj_reseau.rs`).

use std::io::Read;
use std::path::{Path, PathBuf};

pub const VERSION: &str = crate::VERSION;
pub const REPO: &str = "komavil/kliche";
pub const API_LATEST: &str = "https://api.github.com/repos/komavil/kliche/releases/latest";
pub const DOWNLOAD_PREFIX: &str = "https://github.com/komavil/kliche/releases/download/";
/// Plus gros fichier accepté (kliche vise moins de 30 Mo modèles OCR compris).
pub const MAX_SIZE: u64 = 200 * 1024 * 1024;
/// Clé publique minisign de publication (fichier `cle-publication.pub` à la racine du dépôt, intégré à la
/// construction). Sans clé dans ce fichier, aucune mise à jour ne peut être installée par l'appli.
pub const CLE_PUBLICATION: &str = include_str!("../../../cle-publication.pub");
/// Signature de `SHA256SUMS` jointe à chaque release.
pub const NOM_SIGNATURE: &str = "SHA256SUMS.minisig";
/// Intervalle des recherches automatiques.
pub const INTERVAL_SECS: i64 = 24 * 3600;
/// Hôtes autorisés pendant les redirections (API, page des fichiers, stockage des fichiers de GitHub).
pub const HOSTS: [&str; 4] = ["api.github.com", "github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];

/// Façon dont kliche tourne : décide du fichier téléchargé et de l'installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Windows, installé par `setup.exe` (`%LOCALAPPDATA%\Programs\kliche`).
    WindowsInstalled,
    /// Windows, zip portable (dossier `kliche-data/` à côté de l'exécutable).
    WindowsPortable,
    /// Linux, paquet `.deb` (`/usr/bin/kliche`) ; architecture Debian (`amd64`, `arm64`).
    Deb(&'static str),
    /// Autre cas (compilé depuis les sources, binaire déplacé…) : lien vers la page de la version seulement.
    Manual,
}

impl Mode {
    pub fn label(self) -> &'static str {
        use crate::i18n::tr;
        match self {
            Mode::WindowsInstalled => tr("Windows, installé (setup.exe)", "Windows, installed (setup.exe)"),
            Mode::WindowsPortable => tr("Windows, portable (.zip)", "Windows, portable (.zip)"),
            Mode::Deb("arm64") => tr("Linux, paquet .deb (arm64)", "Linux, .deb package (arm64)"),
            Mode::Deb(_) => tr("Linux, paquet .deb (amd64)", "Linux, .deb package (amd64)"),
            Mode::Manual => tr("autre (installation manuelle)", "other (manual install)"),
        }
    }
}

/// Architecture Debian de ce binaire.
pub fn deb_arch() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("amd64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

/// Mode d'après le système, l'exécutable, le mode portable et le dossier d'installation par utilisateur.
pub fn detect_mode(os: &str, exe: &Path, portable: bool, local_app_data: Option<&Path>) -> Mode {
    match os {
        "windows" if portable => Mode::WindowsPortable,
        "windows" => {
            // chemins Windows lus comme du texte (la détection est testée aussi sous Linux)
            let e = exe.to_string_lossy();
            let parent = e.rfind(['\\', '/']).map(|i| &e[..i]);
            let installed = local_app_data.map(|d| format!("{}\\Programs\\kliche", d.to_string_lossy().trim_end_matches(['\\', '/'])));
            match (parent, installed) {
                (Some(p), Some(i)) if same_dir(p, &i) => Mode::WindowsInstalled,
                _ => Mode::Manual,
            }
        }
        "linux" if !portable && exe == Path::new("/usr/bin/kliche") => deb_arch().map(Mode::Deb).unwrap_or(Mode::Manual),
        _ => Mode::Manual,
    }
}

fn same_dir(a: &str, b: &str) -> bool {
    let n = |p: &str| p.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

/// Mode de ce processus.
pub fn current_mode(portable: bool) -> Mode {
    let exe = std::env::current_exe().ok().map(|p| std::fs::canonicalize(&p).unwrap_or(p)).unwrap_or_default();
    let lad = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    detect_mode(std::env::consts::OS, &exe, portable, lad.as_deref())
}

/// Nom du fichier de la release pour ce mode (noms de `scripts/package.sh`).
pub fn asset_name(mode: Mode, version: &str) -> Option<String> {
    match mode {
        Mode::WindowsInstalled => Some(format!("kliche-{version}-windows-x64-setup.exe")),
        Mode::WindowsPortable => Some(format!("kliche-{version}-windows-x64-portable.zip")),
        Mode::Deb(arch) => Some(format!("kliche_{version}_{arch}.deb")),
        Mode::Manual => None,
    }
}

/// Version SemVer 2.0 : trois nombres + identifiants de pré-version (métadonnées de construction `+…` ignorées).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub core: [u64; 3],
    pub pre: Vec<String>,
}

/// `v1.2.3`, `1.2.3-beta.1`, `1.2.3+build` ; `1.2` est lu 1.2.0. `None` si illisible.
pub fn parse_semver(v: &str) -> Option<SemVer> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?;
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let nums: Vec<u64> = core
        .split('.')
        .map(|x| if x.is_empty() || x.len() > 9 || !x.bytes().all(|b| b.is_ascii_digit()) { None } else { x.parse().ok() })
        .collect::<Option<_>>()?;
    if nums.is_empty() || nums.len() > 3 {
        return None;
    }
    let mut c = [0u64; 3];
    c[..nums.len()].copy_from_slice(&nums);
    let pre = match pre {
        Some(p) => {
            let ids: Vec<String> = p.split('.').map(String::from).collect();
            if ids.iter().any(|i| i.is_empty() || !i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
                return None;
            }
            ids
        }
        None => vec![],
    };
    Some(SemVer { core: c, pre })
}

/// Ordre SemVer 2.0 des pré-versions (§ 11) : sans pré-version > avec ; identifiants comparés un à un, les
/// numériques en nombres, numérique < alphanumérique ; à égalité, plus d'identifiants = plus récent.
fn cmp_pre(a: &[String], b: &[String]) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return Equal,
        (true, false) => return Greater,
        (false, true) => return Less,
        _ => {}
    }
    for (x, y) in a.iter().zip(b) {
        let o = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(p), Ok(q)) => p.cmp(&q),
            (Ok(_), Err(_)) => Less,
            (Err(_), Ok(_)) => Greater,
            _ => x.cmp(y),
        };
        if o != Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// `a` est-elle strictement plus récente que `b` ? SemVer 2.0 complet : `1.0.0` > `1.0.0-beta.1`,
/// `1.0.0-beta.11` > `1.0.0-beta.2` (comme kom et kabel). Version illisible = jamais plus récente.
pub fn newer(a: &str, b: &str) -> bool {
    match (parse_semver(a), parse_semver(b)) {
        (Some(x), Some(y)) => x.core.cmp(&y.core).then_with(|| cmp_pre(&x.pre, &y.pre)) == std::cmp::Ordering::Greater,
        (Some(_), None) => true,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// Dernière version publiée (réponse de `releases/latest`, contrôlée).
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub published: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

pub fn is_safe_name(n: &str) -> bool {
    !n.is_empty() && n.len() < 200 && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) && !n.starts_with('.')
}

/// Lit la réponse JSON de l'API GitHub. Refuse un numéro de version mal formé, une page hors de github.com et
/// ignore les fichiers dont l'adresse n'est pas celle des releases de kliche.
pub fn parse_release(json: &serde_json::Value) -> Option<Release> {
    let version = json.get("tag_name")?.as_str()?.trim_start_matches(['v', 'V']).to_string();
    let parts: Vec<&str> = version.split(['.', '-']).collect();
    let ok = parts.len() >= 3
        && parts[..3].iter().all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
        && is_safe_name(&version);
    let page = json.get("html_url")?.as_str()?.to_string();
    if !ok || !page.starts_with(&format!("https://github.com/{REPO}/releases/")) {
        return None;
    }
    let notes = json.get("body").and_then(|b| b.as_str()).unwrap_or("").chars().take(20_000).collect();
    let published = json.get("published_at").and_then(|b| b.as_str()).unwrap_or("").chars().take(10).collect();
    let assets = json
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let name = x.get("name")?.as_str()?.to_string();
                    let url = x.get("browser_download_url")?.as_str()?.to_string();
                    let size = x.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                    (is_safe_name(&name) && url == format!("{DOWNLOAD_PREFIX}v{version}/{name}")).then_some(Asset { name, url, size })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Release { version, notes, page, published, assets })
}

/// Clé publique (base64) d'un fichier `.pub` de minisign : lignes vides, `#…` et `untrusted comment:` ignorées.
pub fn cle_de(fichier: &str) -> Option<&str> {
    fichier.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("untrusted comment:"))
}

/// Pourquoi la signature de `SHA256SUMS` est refusée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusSignature {
    /// Cette version de kliche a été construite sans clé de publication.
    CleAbsente,
    /// Signature absente de la release.
    SignatureAbsente,
    /// Signature illisible, fausse ou d'une autre clé.
    Invalide,
    /// Signature valide, mais pour une autre version (rejeu d'un ancien `SHA256SUMS`).
    AutreVersion,
}

impl RefusSignature {
    pub fn texte(&self) -> String {
        match self {
            RefusSignature::CleAbsente => crate::i18n::tr(
                "cette version de kliche ne contient pas de clé de publication : installation refusée, téléchargez la nouvelle version depuis sa page",
                "this kliche build has no release key: install refused, download the new version from its page",
            )
            .into(),
            RefusSignature::SignatureAbsente => crate::i18n::tr(
                "signature SHA256SUMS.minisig absente de la release : installation refusée",
                "SHA256SUMS.minisig signature missing from the release: install refused",
            )
            .into(),
            RefusSignature::Invalide => crate::i18n::tr(
                "signature de SHA256SUMS fausse ou d'une autre clé : installation refusée",
                "SHA256SUMS signature invalid or from another key: install refused",
            )
            .into(),
            RefusSignature::AutreVersion => crate::i18n::tr(
                "SHA256SUMS signé pour une autre version : installation refusée",
                "SHA256SUMS signed for another version: install refused",
            )
            .into(),
        }
    }
}

/// Vérifie la signature minisign de `SHA256SUMS` avec la clé `cle` (contenu d'un fichier `.pub`). Seules les
/// signatures pré-hachées (BLAKE2b, minisign ≥ 0.8) sont acceptées ; le commentaire de confiance (signé) doit
/// commencer par `kliche <version>` : un ancien `SHA256SUMS` signé ne peut pas être rejoué sous une autre version.
pub fn verifier_signature(sums: &[u8], signature: Option<&str>, cle: &str, version: &str) -> Result<(), RefusSignature> {
    let b64 = cle_de(cle).ok_or(RefusSignature::CleAbsente)?;
    let pk = minisign_verify::PublicKey::from_base64(b64).map_err(|_| RefusSignature::CleAbsente)?;
    let signature = signature.ok_or(RefusSignature::SignatureAbsente)?;
    let sig = minisign_verify::Signature::decode(signature).map_err(|_| RefusSignature::Invalide)?;
    pk.verify(sums, &sig, false).map_err(|_| RefusSignature::Invalide)?;
    let mut mots = sig.trusted_comment().split_whitespace();
    if mots.next() != Some("kliche") || mots.next() != Some(version) {
        return Err(RefusSignature::AutreVersion);
    }
    Ok(())
}

/// Empreinte SHA-256 (hex minuscule) de `name` dans un fichier `SHA256SUMS` (`<hex>  <nom>` ou `<hex> *<nom>`).
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (h, n) = l.trim().split_once(char::is_whitespace)?;
        let n = n.trim_start().trim_start_matches('*');
        (n == name && h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------------ zip portable ---

/// Fichiers d'un `.zip` (méthodes « stocké » et « deflate », CRC vérifié) : (chemin relatif sans le dossier de
/// tête, contenu). Refuse les chemins absolus, `..`, les lecteurs Windows et le zip64.
pub fn zip_entries(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16_at = |o: usize| zip.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or("zip tronqué");
    let u32_at = |o: usize| zip.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or("zip tronqué");
    let start = zip.len().saturating_sub(22 + 65_535);
    let eocd = (start..zip.len().saturating_sub(21))
        .rev()
        .find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("zip : fin de répertoire absente")?;
    let count = u16_at(eocd + 10)?;
    let mut p = u32_at(eocd + 16)? as usize;
    let mut out = Vec::with_capacity(count);
    let mut total = 0u64;
    for _ in 0..count {
        if u32_at(p)? != 0x0201_4b50 {
            return Err("zip : répertoire central illisible".into());
        }
        let method = u16_at(p + 10)?;
        let crc = u32_at(p + 16)?;
        let csize = u32_at(p + 20)?;
        let usize_ = u32_at(p + 24)?;
        let (nlen, xlen, clen) = (u16_at(p + 28)?, u16_at(p + 30)?, u16_at(p + 32)?);
        let local = u32_at(p + 42)? as usize;
        let name = String::from_utf8_lossy(zip.get(p + 46..p + 46 + nlen).ok_or("zip tronqué")?).replace('\\', "/");
        p += 46 + nlen + xlen + clen;
        if csize == u32::MAX || usize_ == u32::MAX || local == u32::MAX as usize {
            return Err("zip64 non pris en charge".into());
        }
        if name.ends_with('/') {
            continue;
        }
        let rel = safe_rel(&name).ok_or_else(|| format!("zip : chemin refusé : {name}"))?;
        total += usize_ as u64;
        if total > MAX_SIZE {
            return Err("zip : contenu trop gros".into());
        }
        if u32_at(local)? != 0x0403_4b50 {
            return Err("zip : en-tête local illisible".into());
        }
        let data_at = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let raw = zip.get(data_at..data_at + csize as usize).ok_or("zip tronqué")?;
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::with_capacity(usize_ as usize);
                flate2::read::DeflateDecoder::new(raw).take(usize_ as u64 + 1).read_to_end(&mut v).map_err(|e| format!("zip : {e}"))?;
                v
            }
            m => return Err(format!("zip : méthode {m} non prise en charge")),
        };
        let mut h = flate2::Crc::new();
        h.update(&data);
        if data.len() != usize_ as usize || h.sum() != crc {
            return Err(format!("zip : {name} corrompu"));
        }
        if let Some(rel) = rel {
            out.push((rel, data));
        }
    }
    Ok(out)
}

/// Chemin relatif sûr, sans le dossier de tête du zip (`kliche-<v>-windows-x64-portable/`).
/// `None` = chemin refusé ; `Some(None)` = le dossier de tête lui-même (ignoré).
fn safe_rel(name: &str) -> Option<Option<String>> {
    if name.starts_with('/') || name.contains(':') {
        return None;
    }
    let parts: Vec<&str> = name.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    if parts.contains(&"..") {
        return None;
    }
    match parts.as_slice() {
        [] | [_] => Some(None),
        [_, rest @ ..] => Some(Some(rest.join("/"))),
    }
}

/// Déplie le zip portable dans `dir` (dossier de `kliche.exe`). Les fichiers sous `kliche-data/` ne sont
/// jamais écrits (données de l'utilisateur), sauf s'ils n'existent pas encore. Un fichier remplacé est d'abord
/// renommé en `<nom>.old` (Windows autorise le renommage d'un exécutable lancé) ; en cas d'erreur tout est remis
/// en place. Renvoie les fichiers écrits.
pub fn apply_portable(dir: &Path, entries: &[(String, Vec<u8>)]) -> Result<Vec<String>, String> {
    let mut moved: Vec<PathBuf> = vec![];
    let mut written: Vec<String> = vec![];
    let res = (|| {
        for (rel, data) in entries {
            let target = dir.join(rel);
            let data_dir = est_dossier_donnees(rel);
            if data_dir && target.exists() {
                continue;
            }
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p).map_err(|e| format!("{} : {e}", p.display()))?;
            }
            if target.exists() {
                let old = old_path(&target);
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&target, &old).map_err(|e| format!("{} : {e}", target.display()))?;
                moved.push(target.clone());
            }
            std::fs::write(&target, data).map_err(|e| format!("{} : {e}", target.display()))?;
            written.push(rel.clone());
        }
        Ok::<(), String>(())
    })();
    if let Err(e) = res {
        for rel in &written {
            let _ = std::fs::remove_file(dir.join(rel));
        }
        for t in moved {
            let _ = std::fs::rename(old_path(&t), &t);
        }
        return Err(e);
    }
    Ok(written)
}

/// Le chemin relatif est-il sous `kliche-data/` ? Comparaison à la manière de Windows : casse ignorée, points
/// et espaces finaux de chaque élément ignorés (`KLICHE-DATA./x` = `kliche-data/x`).
fn est_dossier_donnees(rel: &str) -> bool {
    rel.split('/').next().is_some_and(|tete| tete.trim_end_matches(['.', ' ']).eq_ignore_ascii_case("kliche-data"))
}

pub fn old_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

/// Au démarrage (Windows seulement) : supprime les `kliche*.old` laissés par une mise à jour dans le dossier de
/// l'exécutable. Ailleurs : rien (aucun fichier d'un autre programme n'est touché).
pub fn cleanup_old_files() {
    if !cfg!(windows) {
        return;
    }
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) else { return };
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n.starts_with("kliche") && n.ends_with(".old") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Commande de mise à jour à copier sous Linux.
pub fn apt_command(deb: &Path) -> String {
    format!("sudo apt install '{}'", deb.display().to_string().replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_alpha() {
        assert!(newer("0.0.1", "0.0.1-alpha"));
        assert!(newer("0.0.2-alpha", "0.0.1-alpha"));
        assert!(newer("0.0.2-alpha", "0.0.1"));
        assert!(!newer("0.0.1-alpha", "0.0.1-alpha"));
    }
    use serde_json::json;

    #[test]
    fn versions() {
        assert!(newer("0.2.10", "0.2.9"));
        assert!(newer("v0.3.0", "0.2.6"));
        assert!(!newer("0.2.6", "0.2.6"));
        assert!(!newer("0.2.5", "0.2.6"));
        assert!(!newer("0.2.6-beta.1", "0.2.6"));
        assert!(newer("1.0", "0.9.9"));
    }

    /// Régression : la version finale était vue égale à sa pré-version (suffixe ignoré), donc jamais proposée
    /// à qui avait installé la pré-version.
    #[test]
    fn versions_semver_pre_versions() {
        assert!(newer("1.0.0", "1.0.0-beta.1"), "version finale > pré-version");
        assert!(newer("v0.2.7", "0.2.7-rc.1"));
        assert!(!newer("1.0.0-beta.1", "1.0.0"));
        assert!(newer("1.0.0-beta.2", "1.0.0-beta.1"));
        assert!(newer("1.0.0-beta.11", "1.0.0-beta.2"), "identifiants numériques comparés en nombres");
        assert!(newer("1.0.0-rc.1", "1.0.0-beta.9"));
        assert!(newer("1.0.0-alpha.1", "1.0.0-alpha"), "plus d'identifiants = plus récent");
        assert!(newer("1.0.0-alpha.beta", "1.0.0-alpha.1"), "alphanumérique > numérique");
        assert!(!newer("1.0.0+build.5", "1.0.0"), "métadonnées de construction ignorées");
        assert!(!newer("latest", "0.2.6"));
        assert!(newer("0.2.7", "illisible"));
        assert_eq!(parse_semver("1.2.3-beta..1"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
        assert_eq!(parse_semver("0.2.6-beta.1").unwrap(), SemVer { core: [0, 2, 6], pre: vec!["beta".into(), "1".into()] });
    }

    #[test]
    fn choix_du_fichier() {
        assert_eq!(asset_name(Mode::WindowsInstalled, "0.2.7").unwrap(), "kliche-0.2.7-windows-x64-setup.exe");
        assert_eq!(asset_name(Mode::WindowsPortable, "0.2.7").unwrap(), "kliche-0.2.7-windows-x64-portable.zip");
        assert_eq!(asset_name(Mode::Deb("amd64"), "0.2.7").unwrap(), "kliche_0.2.7_amd64.deb");
        assert_eq!(asset_name(Mode::Deb("arm64"), "0.2.7").unwrap(), "kliche_0.2.7_arm64.deb");
        assert_eq!(asset_name(Mode::Manual, "0.2.7"), None);
    }

    #[test]
    fn detection_du_mode() {
        let lad = Path::new(r"C:\Users\u\AppData\Local");
        assert_eq!(
            detect_mode("windows", Path::new(r"C:\Users\u\AppData\Local\Programs\kliche\kliche.exe"), false, Some(lad)),
            Mode::WindowsInstalled
        );
        assert_eq!(detect_mode("windows", Path::new(r"E:\kliche\kliche.exe"), true, Some(lad)), Mode::WindowsPortable);
        assert_eq!(detect_mode("windows", Path::new(r"E:\outils\kliche.exe"), false, Some(lad)), Mode::Manual);
        if let Some(a) = deb_arch() {
            assert_eq!(detect_mode("linux", Path::new("/usr/bin/kliche"), false, None), Mode::Deb(a));
        }
        assert_eq!(detect_mode("linux", Path::new("/home/u/kliche/target/release/kliche"), false, None), Mode::Manual);
        assert_eq!(detect_mode("linux", Path::new("/usr/bin/kliche"), true, None), Mode::Manual);
    }

    fn reponse() -> serde_json::Value {
        let dl = |n: &str| format!("https://github.com/komavil/kliche/releases/download/v0.2.7/{n}");
        json!({
            "tag_name": "v0.2.7",
            "html_url": "https://github.com/komavil/kliche/releases/tag/v0.2.7",
            "published_at": "2027-01-10T08:00:00Z",
            "body": "## Added\n- update section",
            "assets": [
                {"name": "kliche_0.2.7_amd64.deb", "browser_download_url": dl("kliche_0.2.7_amd64.deb"), "size": 11},
                {"name": "SHA256SUMS", "browser_download_url": dl("SHA256SUMS"), "size": 5},
                {"name": "evil.exe", "browser_download_url": "https://example.org/evil.exe", "size": 1},
                {"name": "../x", "browser_download_url": dl("../x"), "size": 1}
            ]
        })
    }

    #[test]
    fn lecture_de_la_release() {
        let r = parse_release(&reponse()).unwrap();
        assert_eq!(r.version, "0.2.7");
        assert_eq!(r.published, "2027-01-10");
        assert!(r.notes.contains("update section"));
        let noms: Vec<&str> = r.assets.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(noms, ["kliche_0.2.7_amd64.deb", "SHA256SUMS"], "fichiers hors des releases de kliche ignorés");
        let mut bad = reponse();
        bad["tag_name"] = json!("v0.2.7; rm -rf /");
        assert!(parse_release(&bad).is_none());
        let mut bad = reponse();
        bad["html_url"] = json!("https://example.org/");
        assert!(parse_release(&bad).is_none());
    }

    #[test]
    fn sha256sums() {
        let h = sha256_hex(b"abc");
        assert_eq!(h, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let sums = format!("{h}  kliche_0.2.7_amd64.deb\n{}  *kliche-0.2.7-windows-x64-setup.exe\n", "A".repeat(64));
        assert_eq!(sum_for(&sums, "kliche_0.2.7_amd64.deb").unwrap(), h);
        assert_eq!(sum_for(&sums, "kliche-0.2.7-windows-x64-setup.exe").unwrap(), "a".repeat(64));
        assert_eq!(sum_for(&sums, "kliche_0.2.7_arm64.deb"), None);
        assert_eq!(sum_for("zz  x\n", "x"), None);
    }

    /// Zip « stocké » minimal (tests ; le zip publié est en deflate, lu par la même fonction).
    fn zip_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut cd) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let mut h = flate2::Crc::new();
            h.update(data);
            let off = out.len() as u32;
            let n = name.as_bytes();
            out.extend_from_slice(&[0x50, 0x4b, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            for v in [h.sum(), data.len() as u32, data.len() as u32] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&(n.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(n);
            out.extend_from_slice(data);
            cd.extend_from_slice(&[0x50, 0x4b, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            for v in [h.sum(), data.len() as u32, data.len() as u32] {
                cd.extend_from_slice(&v.to_le_bytes());
            }
            cd.extend_from_slice(&(n.len() as u16).to_le_bytes());
            cd.extend_from_slice(&[0; 12]);
            cd.extend_from_slice(&off.to_le_bytes());
            cd.extend_from_slice(n);
        }
        let cd_off = out.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&[0x50, 0x4b, 5, 6, 0, 0, 0, 0]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn zip_portable_garde_les_donnees() {
        let z = zip_stored(&[
            ("kliche-0.2.7-windows-x64-portable/kliche.exe", b"NEW-EXE"),
            ("kliche-0.2.7-windows-x64-portable/LICENSE.txt", b"NEW-DLL"),
            ("kliche-0.2.7-windows-x64-portable/kliche-data/README.txt", b"NEW-README"),
            ("kliche-0.2.7-windows-x64-portable/kliche-data/connections.json", b"{}"),
        ]);
        let entries = zip_entries(&z).unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].0, "kliche.exe");
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("kliche.exe"), b"OLD-EXE").unwrap();
        std::fs::create_dir_all(d.path().join("kliche-data")).unwrap();
        std::fs::write(d.path().join("kliche-data/connections.json"), b"MES CONNEXIONS").unwrap();
        let w = apply_portable(d.path(), &entries).unwrap();
        assert_eq!(w, ["kliche.exe", "LICENSE.txt", "kliche-data/README.txt"]);
        assert_eq!(std::fs::read(d.path().join("kliche.exe")).unwrap(), b"NEW-EXE");
        assert_eq!(std::fs::read(d.path().join("kliche.exe.old")).unwrap(), b"OLD-EXE");
        assert_eq!(
            std::fs::read(d.path().join("kliche-data/connections.json")).unwrap(),
            b"MES CONNEXIONS",
            "données de l'utilisateur intactes"
        );
    }

    #[test]
    fn dossier_donnees_a_la_maniere_de_windows() {
        assert!(est_dossier_donnees("kliche-data/reglages.json"));
        assert!(est_dossier_donnees("KLICHE-DATA/reglages.json"));
        assert!(est_dossier_donnees("kliche-data./historique.jsonl"));
        assert!(est_dossier_donnees("kliche-data /x"));
        assert!(est_dossier_donnees("kliche-data"));
        assert!(!est_dossier_donnees("kliche.exe"));
        assert!(!est_dossier_donnees("modeles/kliche-data"));
    }

    #[test]
    fn zip_refuse_les_chemins_dangereux() {
        for bad in ["top/../../evil.exe", "/etc/passwd", "top/C:/x.exe", "top/a/../../b"] {
            let z = zip_stored(&[(bad, b"x")]);
            assert!(zip_entries(&z).is_err(), "{bad} accepté");
        }
        let mut z = zip_stored(&[("top/kliche.exe", b"abcdef")]);
        let i = z.windows(6).position(|w| w == b"abcdef").unwrap();
        z[i] = b'X';
        assert!(zip_entries(&z).unwrap_err().contains("corrompu"));
    }

    #[test]
    fn retour_arriere_si_erreur() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("kliche.exe"), b"OLD").unwrap();
        // « bloc » est un fichier : le dossier « bloc/ » ne peut pas être créé -> tout est remis en place
        std::fs::write(d.path().join("bloc"), b"").unwrap();
        let entries = vec![("kliche.exe".to_string(), b"NEW".to_vec()), ("bloc/LICENSE.txt".to_string(), b"DLL".to_vec())];
        assert!(apply_portable(d.path(), &entries).is_err());
        assert_eq!(std::fs::read(d.path().join("kliche.exe")).unwrap(), b"OLD");
        assert!(!d.path().join("kliche.exe.old").exists());
    }

    #[test]
    fn commande_apt() {
        assert_eq!(
            apt_command(Path::new("/home/u/.local/share/kliche/updates/kliche_0.2.7_amd64.deb")),
            "sudo apt install '/home/u/.local/share/kliche/updates/kliche_0.2.7_amd64.deb'"
        );
        assert_eq!(apt_command(Path::new("/tmp/l'x.deb")), "sudo apt install '/tmp/l'\\''x.deb'");
    }

    // Clé et signatures de **test jetables** (clé privée générée pour ces essais puis jetée, jamais une clé de
    // publication) : format minisign, Ed25519 sur BLAKE2b-512.
    const PK_TEST: &str = "untrusted comment: clé de test jetable\nRWQKxVPZf9Xdgl6Jpq3qJ027bj/hml4YkuDUWmKMQFM55bIW9j3xfAX1\n";
    const PK_AUTRE: &str = "RWT/b8RXxQ0Hmsjh/aSA40yeEFcm2NNmIja7hTFmjdF/lCg4vklju5EW";
    const SUMS_TEST: &[u8] = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  kliche_0.2.1_amd64.deb\n";
    const SIG_TEST: &str = "untrusted comment: signature de test jetable
RUQKxVPZf9Xdgqz1ungqfq/TAXWALg41n/Dt1bRETOzGj/m43DWrQ/O9DUn3xWuX5L9lbh+eYwzOueoNyYyX9iRc/1loQgtzgg4=
trusted comment: kliche 0.2.1 SHA256SUMS
2pO+MQnoIG3FguKAqBV5JDS9QF+yYrjp8EVeKLyI3E69WAq2E6inAaX4lZDZEezGGSUi2f1MGWSXIwsvZrYUDQ==
";
    const SIG_ANCIENNE: &str = "untrusted comment: signature de test jetable
RUQKxVPZf9Xdgqz1ungqfq/TAXWALg41n/Dt1bRETOzGj/m43DWrQ/O9DUn3xWuX5L9lbh+eYwzOueoNyYyX9iRc/1loQgtzgg4=
trusted comment: kliche 0.1.9 SHA256SUMS
BV4YIqJ9+vYw+h2FWXtxBu9NKfxOlhRRDXz00OY57z2jgGmu7KgHppLWD8ejiVb2P7gnXpXzRrScOSPOQpAoDg==
";

    #[test]
    fn signature_de_sha256sums() {
        assert_eq!(verifier_signature(SUMS_TEST, Some(SIG_TEST), PK_TEST, "0.2.1"), Ok(()));
        // contenu modifié d'un octet
        let mut faux = SUMS_TEST.to_vec();
        faux[0] = b'1';
        assert_eq!(verifier_signature(&faux, Some(SIG_TEST), PK_TEST, "0.2.1"), Err(RefusSignature::Invalide));
        // autre clé, signature absente, illisible
        assert_eq!(verifier_signature(SUMS_TEST, Some(SIG_TEST), PK_AUTRE, "0.2.1"), Err(RefusSignature::Invalide));
        assert_eq!(verifier_signature(SUMS_TEST, None, PK_TEST, "0.2.1"), Err(RefusSignature::SignatureAbsente));
        assert_eq!(verifier_signature(SUMS_TEST, Some("n'importe quoi"), PK_TEST, "0.2.1"), Err(RefusSignature::Invalide));
        // commentaire de confiance modifié (non signé ainsi) : refus
        let tc = SIG_TEST.replace("kliche 0.2.1", "kliche 0.2.2");
        assert_eq!(verifier_signature(SUMS_TEST, Some(&tc), PK_TEST, "0.2.2"), Err(RefusSignature::Invalide));
        // ancien SHA256SUMS signé, rejoué sous une autre version
        assert_eq!(verifier_signature(SUMS_TEST, Some(SIG_ANCIENNE), PK_TEST, "0.2.1"), Err(RefusSignature::AutreVersion));
        assert_eq!(verifier_signature(SUMS_TEST, Some(SIG_TEST), PK_TEST, "0.2.10"), Err(RefusSignature::AutreVersion));
        // version construite sans clé
        let sans = "# Clé publique minisign de publication de kliche.\n# rien\n";
        assert_eq!(verifier_signature(SUMS_TEST, Some(SIG_TEST), sans, "0.2.1"), Err(RefusSignature::CleAbsente));
    }

    #[test]
    fn cle_de_publication_integree() {
        // le fichier du dépôt est lisible : soit sans clé (refus de toute installation), soit une clé minisign
        match cle_de(CLE_PUBLICATION) {
            None => assert_eq!(verifier_signature(b"x", Some(SIG_TEST), CLE_PUBLICATION, "0.2.1"), Err(RefusSignature::CleAbsente)),
            Some(k) => assert!(minisign_verify::PublicKey::from_base64(k).is_ok(), "cle-publication.pub : clé minisign illisible"),
        }
    }
}
