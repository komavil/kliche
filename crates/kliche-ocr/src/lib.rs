// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lecture locale du texte d'une capture (OCR) avec **ocrs** (moteur Rust pur, exécuté par **rten**).
//!
//! - Rien ne sort de la machine : aucune requête pendant la lecture.
//! - Modèles hors du binaire (12,2 Mo) : `text-detection.onnx` (2,50 Mo) et `text-recognition.onnx` (9,71 Mo),
//!   ceux que télécharge l'outil officiel `ocrs-cli` 0.14 (relevés le 2026-12-28, empreintes figées ici) ;
//!   licence des modèles CC-BY-SA-4.0 (données séparées du programme, distribuées avec leur attribution).
//!   Les fichiers `.rten` du dépôt Hugging Face `robertknight/ocrs` ont été essayés : anciens points de
//!   contrôle, texte très mal lu, écartés. L'auteur prévient que ces adresses peuvent changer : les modèles
//!   sont donc livrés avec kliche (installateur, zip, paquet) ; le téléchargement depuis l'appli n'est qu'un
//!   recours. Ils sont cherchés dans `modeles/` à côté de
//!   l'exécutable (installateur, zip portable, paquet), puis dans `modeles/` du dossier des données (téléchargés
//!   par l'appli sur demande). **L'empreinte SHA-256 de chaque fichier est contrôlée avant chargement** : un
//!   modèle modifié n'est jamais lu (le format de modèle est du code d'entrée non fiable pour le moteur).
//! - Alphabet latin seulement (limite d'ocrs 0.14), suffisant pour les IP, e-mails, jetons et noms d'hôtes.

use std::path::{Path, PathBuf};

use kliche_core::image::{Rect, Rgba};
use kliche_core::masque::{LigneOcr, MotOcr};
use ocrs::{ImageSource, OcrEngine, OcrEngineParams, TextItem};

/// Un modèle attendu : nom du fichier local, adresse de téléchargement (révision figée), taille, SHA-256.
pub struct Modele {
    pub fichier: &'static str,
    pub url: &'static str,
    pub taille: u64,
    pub sha256: &'static str,
}

pub const DETECTION: Modele = Modele {
    fichier: "text-detection.onnx",
    url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx",
    taille: 2_499_479,
    sha256: "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
};

pub const RECONNAISSANCE: Modele = Modele {
    fichier: "text-recognition.onnx",
    url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx",
    taille: 9_713_177,
    sha256: "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
};

pub const MODELES: [&Modele; 2] = [&DETECTION, &RECONNAISSANCE];

/// Hôte permis pendant le téléchargement des modèles (pas de redirection attendue). L'empreinte SHA-256 figée
/// reste le contrôle qui compte ; l'hôte borne seulement les redirections.
pub fn hote_modele_autorise(h: &str) -> bool {
    h.eq_ignore_ascii_case("ocrs-models.s3-accelerate.amazonaws.com")
}

/// Dossiers où chercher les modèles, dans l'ordre.
pub fn dossiers_modeles(exe: Option<&Path>, donnees: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(d) = exe.and_then(Path::parent) {
        v.push(d.join("modeles"));
        // paquet .deb : /usr/bin/kliche -> /usr/share/kliche/modeles
        if d == Path::new("/usr/bin") {
            v.push(PathBuf::from("/usr/share/kliche/modeles"));
        }
    }
    v.push(donnees.join("modeles"));
    v
}

/// Contenu d'un modèle s'il est présent et conforme (taille et SHA-256).
pub fn lire_modele(dossier: &Path, m: &Modele) -> Result<Vec<u8>, String> {
    let p = dossier.join(m.fichier);
    let meta = std::fs::metadata(&p).map_err(|e| format!("{} : {e}", p.display()))?;
    if meta.len() != m.taille {
        return Err(format!("{} : taille {} au lieu de {}", p.display(), meta.len(), m.taille));
    }
    let data = std::fs::read(&p).map_err(|e| format!("{} : {e}", p.display()))?;
    let h = kliche_core::maj::sha256_hex(&data);
    if h != m.sha256 {
        return Err(format!("{} : empreinte SHA-256 différente, fichier ignoré", p.display()));
    }
    Ok(data)
}

/// Premier dossier qui contient les deux modèles conformes (taille **et** empreinte : une copie altérée dans un
/// dossier prioritaire ne masque pas une copie valide plus loin).
pub fn trouver_modeles(dossiers: &[PathBuf]) -> Option<PathBuf> {
    dossiers.iter().find(|d| MODELES.iter().all(|m| lire_modele(d, m).is_ok())).cloned()
}

/// Moteur OCR chargé (quelques dizaines de Mo de mémoire : à garder tant que l'appli tourne, à charger au
/// premier besoin).
pub struct Ocr {
    moteur: OcrEngine,
}

/// Plus grand côté envoyé à l'OCR : une capture plus grande est lue par bandes (pas de réduction, pour garder
/// les petits caractères lisibles).
const BANDE: u32 = 2_000;

impl Ocr {
    /// Charge les modèles du dossier (empreintes contrôlées).
    pub fn charger(dossier: &Path) -> Result<Ocr, String> {
        let det = rten::Model::load(lire_modele(dossier, &DETECTION)?).map_err(|e| format!("modèle de détection : {e}"))?;
        let rec = rten::Model::load(lire_modele(dossier, &RECONNAISSANCE)?).map_err(|e| format!("modèle de reconnaissance : {e}"))?;
        let moteur = OcrEngine::new(OcrEngineParams { detection_model: Some(det), recognition_model: Some(rec), ..Default::default() })
            .map_err(|e| format!("moteur OCR : {e}"))?;
        Ok(Ocr { moteur })
    }

    /// Lit les lignes de texte de l'image, avec le rectangle de chaque mot (pixels de l'image).
    pub fn lire(&self, img: &Rgba) -> Result<Vec<LigneOcr>, String> {
        let mut lignes = vec![];
        // bandes horizontales qui se chevauchent de 64 px (une ligne coupée par la bande est relue dans la suivante)
        let mut y = 0u32;
        loop {
            let h = BANDE.min(img.h - y);
            let bande = img.crop(Rect::new(0, y as i32, img.w, h)).ok_or("bande vide")?;
            for l in self.lire_bande(&bande)? {
                let mots: Vec<MotOcr> = l
                    .mots
                    .into_iter()
                    .map(|m| MotOcr { texte: m.texte, rect: Rect::new(m.rect.x, m.rect.y + y as i32, m.rect.w, m.rect.h) })
                    .collect();
                let deja = lignes.iter().any(|x: &LigneOcr| x.mots == mots);
                if !deja && !mots.is_empty() {
                    lignes.push(LigneOcr { mots });
                }
            }
            if y + h >= img.h {
                break;
            }
            y += h - 64;
        }
        Ok(lignes)
    }

    fn lire_bande(&self, img: &Rgba) -> Result<Vec<LigneOcr>, String> {
        let rgb = img.to_rgb();
        let src = ImageSource::from_bytes(&rgb, (img.w, img.h)).map_err(|e| format!("image : {e:?}"))?;
        let entree = self.moteur.prepare_input(src).map_err(|e| format!("OCR : {e}"))?;
        let mots = self.moteur.detect_words(&entree).map_err(|e| format!("OCR : {e}"))?;
        let lignes = self.moteur.find_text_lines(&entree, &mots);
        let textes = self.moteur.recognize_text(&entree, &lignes).map_err(|e| format!("OCR : {e}"))?;
        let mut out = vec![];
        for l in textes.iter().flatten() {
            let mots: Vec<MotOcr> = l
                .words()
                .map(|w| {
                    let r = w.bounding_rect();
                    MotOcr { texte: w.to_string(), rect: Rect::new(r.left(), r.top(), r.width().max(1) as u32, r.height().max(1) as u32) }
                })
                .filter(|m| !m.texte.trim().is_empty())
                .collect();
            if !mots.is_empty() {
                out.push(LigneOcr { mots });
            }
        }
        Ok(out)
    }
}

/// Texte simple des lignes (une ligne par ligne lue), pour « copier le texte » et l'historique.
pub fn texte(lignes: &[LigneOcr]) -> String {
    lignes.iter().map(|l| l.texte().0).collect::<Vec<_>>().join("\n")
}

/// Texte des lignes où les données masquées sont remplacées par `▇▇▇` (texte gardé dans l'historique).
pub fn texte_masque(lignes: &[LigneOcr], regles: &kliche_core::masque::Regles) -> String {
    lignes
        .iter()
        .map(|l| {
            let (t, _) = l.texte();
            let mut out = String::new();
            let mut i = 0;
            for tr in kliche_core::masque::detecter(&t, regles) {
                out.push_str(&t[i..tr.debut]);
                out.push_str("▇▇▇");
                i = tr.fin;
            }
            out.push_str(&t[i..]);
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dossiers_dans_l_ordre() {
        let d = dossiers_modeles(Some(Path::new("/opt/kliche/kliche")), Path::new("/home/u/.local/share/kliche"));
        assert_eq!(d, vec![PathBuf::from("/opt/kliche/modeles"), PathBuf::from("/home/u/.local/share/kliche/modeles")]);
        let d = dossiers_modeles(Some(Path::new("/usr/bin/kliche")), Path::new("/d"));
        assert_eq!(d[1], PathBuf::from("/usr/share/kliche/modeles"));
    }

    #[test]
    fn modele_altere_refuse() {
        let d = tempfile::tempdir().unwrap();
        assert!(lire_modele(d.path(), &DETECTION).is_err());
        std::fs::write(d.path().join(DETECTION.fichier), vec![0u8; DETECTION.taille as usize]).unwrap();
        let e = lire_modele(d.path(), &DETECTION).unwrap_err();
        assert!(e.contains("SHA-256"), "{e}");
        assert!(Ocr::charger(d.path()).is_err());
    }

    #[test]
    fn hotes_des_modeles() {
        assert!(hote_modele_autorise("ocrs-models.s3-accelerate.amazonaws.com"));
        assert!(!hote_modele_autorise("ocrs-models.s3-accelerate.amazonaws.com.evil.example"));
        assert!(!hote_modele_autorise("amazonaws.com"));
    }

    #[test]
    fn adresses_figees() {
        for m in MODELES {
            assert!(m.url.starts_with("https://ocrs-models.s3-accelerate.amazonaws.com/"));
            assert!(m.url.ends_with(m.fichier));
            assert_eq!(m.sha256.len(), 64);
        }
    }

    #[test]
    fn texte_masque_pour_l_historique() {
        let l = LigneOcr {
            mots: vec![
                MotOcr { texte: "ping".into(), rect: Rect::default() },
                MotOcr { texte: "192.0.2.3".into(), rect: Rect::default() },
                MotOcr { texte: "ok".into(), rect: Rect::default() },
            ],
        };
        assert_eq!(texte(std::slice::from_ref(&l)), "ping 192.0.2.3 ok");
        assert_eq!(texte_masque(&[l], &Default::default()), "ping ▇▇▇ ok");
    }

    /// Essai réel, lancé à la main quand les modèles sont présents :
    /// `KLICHE_MODELES=/chemin cargo test -p kliche-ocr -- --ignored`.
    #[test]
    #[ignore]
    fn essai_reel_ocr() {
        let dossier = PathBuf::from(std::env::var("KLICHE_MODELES").expect("KLICHE_MODELES"));
        let ocr = Ocr::charger(&dossier).unwrap();
        let png = std::fs::read(std::env::var("KLICHE_IMAGE").expect("KLICHE_IMAGE")).unwrap();
        let img = Rgba::from_png(&png).unwrap();
        let t = std::time::Instant::now();
        let lignes = ocr.lire(&img).unwrap();
        eprintln!("{} lignes en {:?}\n{}", lignes.len(), t.elapsed(), texte(&lignes));
        let z = kliche_core::masque::zones_a_masquer(&lignes, &Default::default(), 2);
        for z in z {
            eprintln!("{:?} {:?} {}", z.genre, z.rect, z.texte);
        }
    }
}
