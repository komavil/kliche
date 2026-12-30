// SPDX-License-Identifier: AGPL-3.0-or-later
//! Noms de fichiers horodatés, sans boîte de dialogue et sans jamais écraser une capture existante.
//!
//! Modèle par défaut : `kliche_%Y-%m-%d_%H-%M-%S` (heure locale), extension `.png`. Variables acceptées dans le
//! modèle : `%Y %m %d %H %M %S` (date et heure), `%f` (millisecondes), `%s` (source : zone, fenetre, ecran).
//! Tout autre caractère que lettres ASCII, chiffres, `-`, `_` et `.` est remplacé par `_` (aucun séparateur de
//! dossier, aucun nom réservé de Windows).

use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDateTime, Timelike};

pub const MODELE_DEFAUT: &str = "kliche_%Y-%m-%d_%H-%M-%S";

/// Ce qui a été capturé (sert au nom du fichier et à l'historique).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Zone,
    Fenetre,
    Ecran,
    /// Image ouverte depuis un fichier ou le presse-papiers.
    Import,
}

impl Source {
    pub fn code(self) -> &'static str {
        match self {
            Source::Zone => "zone",
            Source::Fenetre => "fenetre",
            Source::Ecran => "ecran",
            Source::Import => "import",
        }
    }
}

/// Applique le modèle à une date. Résultat nettoyé, jamais vide, au plus 120 caractères.
pub fn appliquer_modele(modele: &str, quand: NaiveDateTime, source: Source) -> String {
    let mut out = String::new();
    let mut it = modele.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('Y') => out.push_str(&format!("{:04}", quand.year())),
            Some('m') => out.push_str(&format!("{:02}", quand.month())),
            Some('d') => out.push_str(&format!("{:02}", quand.day())),
            Some('H') => out.push_str(&format!("{:02}", quand.hour())),
            Some('M') => out.push_str(&format!("{:02}", quand.minute())),
            Some('S') => out.push_str(&format!("{:02}", quand.second())),
            Some('f') => out.push_str(&format!("{:03}", quand.nanosecond() / 1_000_000 % 1000)),
            Some('s') => out.push_str(source.code()),
            Some('%') => out.push('%'),
            Some(o) => {
                out.push('%');
                out.push(o);
            }
            None => out.push('%'),
        }
    }
    nettoyer(&out)
}

/// Nom de fichier sûr : caractères permis seulement, pas de point en tête, pas de nom réservé Windows.
pub fn nettoyer(nom: &str) -> String {
    let mut s: String =
        nom.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).take(120).collect();
    while s.starts_with('.') {
        s.remove(0);
    }
    while s.ends_with('.') {
        s.pop();
    }
    if s.is_empty() {
        s = "kliche".into();
    }
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVES: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4",
        "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVES.contains(&base.as_str()) {
        s.insert(0, '_');
    }
    s
}

/// Premier chemin libre `dossier/<nom>.<ext>`, puis `<nom>-2.<ext>`, `<nom>-3.<ext>`… (jamais d'écrasement).
pub fn chemin_libre(dossier: &Path, nom: &str, ext: &str) -> PathBuf {
    let p = dossier.join(format!("{nom}.{ext}"));
    if !p.exists() {
        return p;
    }
    (2..).map(|i| dossier.join(format!("{nom}-{i}.{ext}"))).find(|p| !p.exists()).expect("suite infinie")
}

/// Crée le fichier de façon exclusive (échoue s'il existe déjà) : deux captures dans la même seconde, ou deux
/// processus, n'écrivent jamais le même fichier.
pub fn creer_exclusif(dossier: &Path, nom: &str, ext: &str, donnees: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    crate::creer_dossier_prive(dossier)?;
    for _ in 0..1000 {
        let p = chemin_libre(dossier, nom, ext);
        match crate::creer_fichier_prive(&p) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(donnees).and_then(|_| f.sync_all()) {
                    drop(f);
                    let _ = std::fs::remove_file(&p);
                    return Err(e);
                }
                return Ok(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("aucun nom libre"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn t() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_milli_opt(9, 5, 7, 42).unwrap()
    }

    #[test]
    fn modele_defaut() {
        assert_eq!(appliquer_modele(MODELE_DEFAUT, t(), Source::Zone), "kliche_2026-12-28_09-05-07");
        assert_eq!(appliquer_modele("%s-%H%M%S.%f", t(), Source::Fenetre), "fenetre-090507.042");
        assert_eq!(appliquer_modele("100%%", t(), Source::Ecran), "100_");
        assert_eq!(appliquer_modele("a%q%", t(), Source::Ecran), "a_q_");
    }

    #[test]
    fn nettoyage() {
        assert_eq!(nettoyer("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(nettoyer("a/b\\c:d*e?"), "a_b_c_d_e_");
        assert_eq!(nettoyer("..."), "kliche");
        assert_eq!(nettoyer("CON"), "_CON");
        assert_eq!(nettoyer("lpt1.txt"), "_lpt1.txt");
        assert_eq!(nettoyer("capture é"), "capture__");
        assert_eq!(nettoyer(&"x".repeat(500)).len(), 120);
    }

    #[test]
    fn jamais_d_ecrasement() {
        let d = tempfile::tempdir().unwrap();
        let a = creer_exclusif(d.path(), "c", "png", b"1").unwrap();
        let b = creer_exclusif(d.path(), "c", "png", b"2").unwrap();
        let c = creer_exclusif(d.path(), "c", "png", b"3").unwrap();
        assert_eq!(a.file_name().unwrap(), "c.png");
        assert_eq!(b.file_name().unwrap(), "c-2.png");
        assert_eq!(c.file_name().unwrap(), "c-3.png");
        assert_eq!(std::fs::read(&a).unwrap(), b"1");
    }
}
