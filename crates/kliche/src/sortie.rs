// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fin d'une capture : image finale (masques + annotations), fichier horodaté sans dialogue, presse-papiers,
//! historique (texte des zones masquées jamais gardé), étape ajoutée à la procédure en cours.

use std::path::{Path, PathBuf};

use kliche_core::annot::{Calque, Forme};
use kliche_core::historique::{Entree, Historique};
use kliche_core::image::{Rect, Rgba};
use kliche_core::masque::{LigneOcr, MotOcr, Regles};
use kliche_core::nommage::{self, Source};
use kliche_core::reglages::Reglages;

/// Ce qui est connu de la capture au moment de la terminer.
pub struct Capture<'a> {
    pub image: &'a Rgba,
    pub source: Source,
    /// Titre de la fenêtre capturée (mode fenêtre).
    pub fenetre: &'a str,
    pub calque: &'a Calque,
    /// Masques automatiques retenus (rectangles de l'image).
    pub masques: &'a [Rect],
    /// Lignes lues par l'OCR (si la lecture a eu lieu).
    pub lignes: Option<&'a [LigneOcr]>,
}

#[derive(Debug)]
pub struct Finale {
    pub image: Rgba,
    pub png: Vec<u8>,
    pub chemin: Option<PathBuf>,
    pub entree: Option<Entree>,
}

/// Rectangles cachés de l'image finale : masques automatiques + bandeaux + flous (un flou n'est pas un masque
/// sûr, mais le texte flouté n'est pas gardé non plus dans l'historique).
pub fn zones_cachees(c: &Capture) -> Vec<Rect> {
    let mut v = c.masques.to_vec();
    for a in &c.calque.items {
        if let Forme::Bandeau { rect } | Forme::Flou { rect } = a.forme {
            v.push(rect);
        }
    }
    v
}

/// Texte gardé dans l'historique : mots touchés par une zone cachée remplacés par `▇▇▇`, puis données
/// sensibles repérées par les règles remplacées aussi.
pub fn texte_pour_historique(lignes: &[LigneOcr], cachees: &[Rect], regles: &Regles) -> String {
    let filtrees: Vec<LigneOcr> = lignes
        .iter()
        .map(|l| LigneOcr {
            mots: l
                .mots
                .iter()
                .map(|m| {
                    if cachees.iter().any(|z| z.intersect(&m.rect).is_some()) {
                        MotOcr { texte: "▇▇▇".into(), rect: m.rect }
                    } else {
                        m.clone()
                    }
                })
                .collect(),
        })
        .collect();
    kliche_ocr::texte_masque(&filtrees, regles)
}

/// Titre de fenêtre avec les données sensibles remplacées par `▇▇▇` (règles et liste actives).
pub fn masquer_titre(titre: &str, regles: &Regles) -> String {
    let mut out = String::new();
    let mut i = 0;
    for tr in kliche_core::masque::detecter(titre, regles) {
        out.push_str(&titre[i..tr.debut]);
        out.push_str("▇▇▇");
        i = tr.fin;
    }
    out.push_str(&titre[i..]);
    out
}

/// Image finale, fichier (si `reglages.enregistrer`), entrée d'historique. Le presse-papiers est à part
/// ([`copier`]) : il appartient à l'interface (le contenu doit rester servi tant que l'appli tourne).
pub fn finaliser(c: &Capture, reglages: &Reglages, dossier: &Path, hist: Option<&Historique>) -> Result<Finale, String> {
    let image = kliche_core::annot::rendre(c.image, c.calque, c.masques, reglages.couleur_masque);
    let png = image.to_png()?;
    let maintenant = chrono::Local::now().naive_local();
    let mut chemin = None;
    let mut entree = None;
    if reglages.enregistrer {
        let nom = nommage::appliquer_modele(&reglages.modele_nom, maintenant, c.source);
        let p = nommage::creer_exclusif(dossier, &nom, "png", &png).map_err(|e| format!("{} : {e}", dossier.display()))?;
        let texte = c.lignes.map(|l| texte_pour_historique(l, &zones_cachees(c), &reglages.regles)).unwrap_or_default();
        let e = Entree {
            id: kliche_core::historique::nouvel_id(),
            fichier: p.clone(),
            date: maintenant.format("%Y-%m-%dT%H:%M:%S").to_string(),
            source: c.source,
            // le titre (onglet avec une adresse, « root@192.0.2.5: ~ ») suit les mêmes règles que l'image
            fenetre: masquer_titre(c.fenetre, &reglages.regles),
            largeur: image.w,
            hauteur: image.h,
            texte,
            masques: (c.masques.len() + c.calque.items.iter().filter(|a| matches!(a.forme, Forme::Bandeau { .. })).count()) as u32,
        };
        if let Some(h) = hist {
            h.ajouter(e.clone()).map_err(|err| format!("{} : {err}", h.chemin().display()))?;
        }
        chemin = Some(p);
        entree = Some(e);
    }
    Ok(Finale { image, png, chemin, entree })
}

/// Copie l'image dans le presse-papiers.
pub fn copier(cb: &mut arboard::Clipboard, img: &Rgba) -> Result<(), String> {
    cb.set_image(arboard::ImageData { width: img.w as usize, height: img.h as usize, bytes: std::borrow::Cow::Borrowed(&img.data) })
        .map_err(|e| e.to_string())
}

/// Copie un texte dans le presse-papiers (« copier le texte » de la capture).
pub fn copier_texte(cb: &mut arboard::Clipboard, t: &str) -> Result<(), String> {
    cb.set_text(t.to_string()).map_err(|e| e.to_string())
}

/// Rétention : purge l'historique selon `reglages.retention_jours` (0 = jamais).
pub fn appliquer_retention(reglages: &Reglages, hist: &Historique, dossier: &Path) -> std::io::Result<usize> {
    if reglages.retention_jours == 0 {
        return Ok(0);
    }
    let limite = (chrono::Local::now() - chrono::Duration::days(reglages.retention_jours as i64)).format("%Y-%m-%d").to_string();
    hist.purger_avant(&limite, dossier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kliche_core::annot::Annotation;

    fn mot(t: &str, x: i32) -> MotOcr {
        MotOcr { texte: t.into(), rect: Rect::new(x, 0, 40, 10) }
    }

    #[test]
    fn historique_sans_donnees_cachees() {
        let l = vec![LigneOcr { mots: vec![mot("client", 0), mot("Dupont", 50), mot("ip", 100), mot("192.0.2.1", 150)] }];
        // « Dupont » sous un bandeau manuel, l'IP repérée par les règles
        let t = texte_pour_historique(&l, &[Rect::new(55, 2, 10, 5)], &Regles::default());
        assert_eq!(t, "client ▇▇▇ ip ▇▇▇");
    }

    #[test]
    fn finaliser_ecrit_fichier_et_historique() {
        let d = tempfile::tempdir().unwrap();
        let img = Rgba::new(40, 20, [255, 255, 255, 255]);
        let mut calque = Calque::default();
        calque.ajouter(Annotation { forme: Forme::Bandeau { rect: Rect::new(0, 0, 5, 5) }, couleur: [0, 0, 0, 255], epaisseur: 1.0 });
        let lignes = vec![LigneOcr { mots: vec![mot("mdp:", 10), mot("secret123", 20)] }];
        let c = Capture {
            image: &img,
            source: Source::Zone,
            fenetre: "",
            calque: &calque,
            masques: &[Rect::new(20, 0, 10, 10)],
            lignes: Some(&lignes),
        };
        let r = Reglages { modele_nom: "essai_%s".into(), ..Reglages::default() };
        let h = Historique::ouvrir(d.path());
        let f = finaliser(&c, &r, &d.path().join("captures"), Some(&h)).unwrap();
        let p = f.chemin.unwrap();
        assert_eq!(p.file_name().unwrap(), "essai_zone.png");
        assert_eq!(Rgba::from_png(&std::fs::read(&p).unwrap()).unwrap().pixel(25, 5), [17, 17, 17, 255], "masque opaque");
        let e = &h.toutes()[0];
        assert_eq!(e.masques, 2);
        assert!(!e.texte.contains("secret123"), "{}", e.texte);
        // deuxième capture même seconde, même nom : jamais d'écrasement
        let f2 = finaliser(&c, &r, &d.path().join("captures"), Some(&h)).unwrap();
        assert_eq!(f2.chemin.unwrap().file_name().unwrap(), "essai_zone-2.png");
    }

    #[test]
    fn titre_masque() {
        assert_eq!(masquer_titre("root@192.0.2.5: ~", &Regles::default()), "root@▇▇▇: ~");
        assert_eq!(masquer_titre("Boîte de jean.dupont@exemple.fr", &Regles::default()), "Boîte de ▇▇▇");
    }

    #[test]
    fn sans_enregistrement() {
        let d = tempfile::tempdir().unwrap();
        let img = Rgba::new(4, 4, [255; 4]);
        let c = Capture { image: &img, source: Source::Ecran, fenetre: "", calque: &Calque::default(), masques: &[], lignes: None };
        let r = Reglages { enregistrer: false, ..Reglages::default() };
        let f = finaliser(&c, &r, d.path(), None).unwrap();
        assert!(f.chemin.is_none() && f.entree.is_none());
        assert_eq!(&f.png[1..4], b"PNG");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }
}
