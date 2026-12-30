// SPDX-License-Identifier: AGPL-3.0-or-later
//! Capture de l'écran de kliche.
//!
//! Principe (X11 et Windows) : **figer le bureau** en une image (tous les écrans), avec la liste des écrans, des
//! fenêtres visibles (de la plus haute à la plus basse) et la position du pointeur. La sélection d'une zone,
//! d'une fenêtre ou d'un écran se fait ensuite dans cette image figée : un menu ouvert, une info-bulle ou un
//! survol restent sur la capture, et le rectangle d'une fenêtre est celui de son cadre visible, **sans ombre ni
//! bordure invisible** (Windows : `DWMWA_EXTENDED_FRAME_BOUNDS` ; X11 : `_NET_FRAME_EXTENTS` du gestionnaire de
//! fenêtres, moins `_GTK_FRAME_EXTENTS` des fenêtres qui dessinent leur propre ombre).
//!
//! Wayland : une appli n'a pas le droit de lire l'écran ; seul le portail `org.freedesktop.portal.Screenshot`
//! le peut, avec l'accord de l'utilisateur selon le bureau. [`portail`] demande une capture (non interactive :
//! tous les écrans ; interactive : l'outil du bureau propose écran, fenêtre ou zone). La liste des fenêtres
//! n'existe pas sous Wayland.

use kliche_core::image::{Rect, Rgba};

#[cfg(target_os = "linux")]
mod portail;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

/// Un écran, en pixels du bureau.
#[derive(Debug, Clone, PartialEq)]
pub struct Ecran {
    pub nom: String,
    pub rect: Rect,
    pub principal: bool,
}

/// Une fenêtre visible, en pixels du bureau (cadre visible, sans ombre).
#[derive(Debug, Clone, PartialEq)]
pub struct Fenetre {
    pub titre: String,
    pub rect: Rect,
}

/// Bureau figé.
#[derive(Debug, Clone)]
pub struct Bureau {
    /// Tous les écrans ; le pixel (0, 0) de l'image est le point `origine` du bureau.
    pub image: Rgba,
    pub origine: (i32, i32),
    pub ecrans: Vec<Ecran>,
    /// De la plus haute à la plus basse (ordre d'empilement).
    pub fenetres: Vec<Fenetre>,
    /// Pointeur, en pixels du bureau.
    pub curseur: (i32, i32),
}

impl Bureau {
    /// Rectangle du bureau `r` en coordonnées de l'image.
    pub fn vers_image(&self, r: Rect) -> Rect {
        Rect::new(r.x - self.origine.0, r.y - self.origine.1, r.w, r.h)
    }

    /// Fenêtre la plus haute sous le point (pixels du bureau).
    pub fn fenetre_sous(&self, p: (i32, i32)) -> Option<&Fenetre> {
        self.fenetres.iter().find(|f| f.rect.contains(p.0, p.1))
    }

    /// Écran sous le point, sinon l'écran principal, sinon le premier.
    pub fn ecran_sous(&self, p: (i32, i32)) -> Option<&Ecran> {
        self.ecrans.iter().find(|e| e.rect.contains(p.0, p.1)).or_else(|| self.ecrans.iter().find(|e| e.principal)).or(self.ecrans.first())
    }

    /// Partie de l'image pour un rectangle du bureau.
    pub fn decouper(&self, r: Rect) -> Option<Rgba> {
        self.image.crop(self.vers_image(r))
    }
}

/// Système d'affichage en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affichage {
    Windows,
    X11,
    Wayland,
    Inconnu,
}

/// Décide du système d'affichage d'après les variables de session (Wayland prime : sous XWayland, une appli X11
/// ne voit que les fenêtres X11, le reste de l'écran est noir).
pub fn affichage_selon(os: &str, wayland_display: Option<&str>, session: Option<&str>, display: Option<&str>) -> Affichage {
    let plein = |v: Option<&str>| v.is_some_and(|s| !s.trim().is_empty());
    match os {
        "windows" => Affichage::Windows,
        "linux" if plein(wayland_display) || session.is_some_and(|s| s.eq_ignore_ascii_case("wayland")) => Affichage::Wayland,
        "linux" if plein(display) => Affichage::X11,
        _ => Affichage::Inconnu,
    }
}

pub fn affichage() -> Affichage {
    let v = |k: &str| std::env::var(k).ok();
    affichage_selon(std::env::consts::OS, v("WAYLAND_DISPLAY").as_deref(), v("XDG_SESSION_TYPE").as_deref(), v("DISPLAY").as_deref())
}

/// Fige le bureau (Windows, X11). Sous Wayland : erreur, utiliser [`portail`].
pub fn figer() -> Result<Bureau, String> {
    match affichage() {
        #[cfg(windows)]
        Affichage::Windows => windows::figer(),
        #[cfg(target_os = "linux")]
        Affichage::X11 => x11::figer(),
        Affichage::Wayland => Err("Wayland : capture par le portail du bureau".into()),
        a => Err(format!("affichage non pris en charge : {a:?}")),
    }
}

/// Wayland : capture par le portail `org.freedesktop.portal.Screenshot`. `interactif` : l'outil du bureau
/// propose écran, fenêtre ou zone. Peut afficher une demande d'autorisation (selon le bureau).
pub fn portail(interactif: bool) -> Result<Rgba, String> {
    #[cfg(target_os = "linux")]
    {
        portail::capture(interactif)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = interactif;
        Err("portail de capture : Linux seulement".into())
    }
}

/// Retire de la liste les fenêtres trop petites pour être choisies et bornent les autres à l'image.
pub fn nettoyer_fenetres(fenetres: Vec<Fenetre>, bureau: Rect) -> Vec<Fenetre> {
    fenetres
        .into_iter()
        .filter_map(|f| {
            let r = f.rect.intersect(&bureau)?;
            (r.w >= 8 && r.h >= 8).then_some(Fenetre { titre: f.titre.chars().filter(|c| !c.is_control()).take(300).collect(), rect: r })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bureau() -> Bureau {
        Bureau {
            image: Rgba::new(300, 100, [0, 0, 0, 255]),
            origine: (-100, 0),
            ecrans: vec![
                Ecran { nom: "G".into(), rect: Rect::new(-100, 0, 100, 100), principal: false },
                Ecran { nom: "P".into(), rect: Rect::new(0, 0, 200, 100), principal: true },
            ],
            fenetres: vec![
                Fenetre { titre: "haute".into(), rect: Rect::new(10, 10, 50, 50) },
                Fenetre { titre: "basse".into(), rect: Rect::new(0, 0, 150, 90) },
            ],
            curseur: (20, 20),
        }
    }

    #[test]
    fn selection_dans_le_bureau() {
        let b = bureau();
        assert_eq!(b.fenetre_sous((20, 20)).unwrap().titre, "haute");
        assert_eq!(b.fenetre_sous((100, 20)).unwrap().titre, "basse");
        assert!(b.fenetre_sous((-50, 20)).is_none());
        assert_eq!(b.ecran_sous((-50, 5)).unwrap().nom, "G");
        assert_eq!(b.ecran_sous((5000, 5)).unwrap().nom, "P");
        assert_eq!(b.vers_image(Rect::new(0, 0, 10, 10)), Rect::new(100, 0, 10, 10));
        assert_eq!(b.decouper(Rect::new(-100, 0, 100, 100)).unwrap().w, 100);
    }

    #[test]
    fn choix_de_l_affichage() {
        assert_eq!(affichage_selon("windows", None, None, None), Affichage::Windows);
        assert_eq!(affichage_selon("linux", Some("wayland-0"), None, Some(":0")), Affichage::Wayland);
        assert_eq!(affichage_selon("linux", None, Some("wayland"), Some(":0")), Affichage::Wayland);
        assert_eq!(affichage_selon("linux", Some(""), Some("x11"), Some(":1")), Affichage::X11);
        assert_eq!(affichage_selon("linux", None, None, None), Affichage::Inconnu);
    }

    #[test]
    fn fenetres_nettoyees() {
        let v = nettoyer_fenetres(
            vec![
                Fenetre { titre: "a\u{1b}[31m".into(), rect: Rect::new(-10, -10, 100, 100) },
                Fenetre { titre: "minuscule".into(), rect: Rect::new(0, 0, 4, 4) },
                Fenetre { titre: "hors".into(), rect: Rect::new(5000, 0, 100, 100) },
            ],
            Rect::new(0, 0, 1920, 1080),
        );
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].rect, Rect::new(0, 0, 90, 90));
        assert_eq!(v[0].titre, "a[31m");
    }

    /// Essai réel sur un bureau (X11 ou Windows), lancé à la main :
    /// `KLICHE_SORTIE=/chemin/bureau.png cargo test -p kliche-capture -- --ignored`.
    #[test]
    #[ignore]
    fn essai_reel_figer() {
        let t = std::time::Instant::now();
        let b = figer().unwrap();
        eprintln!("{}x{} en {:?}, curseur {:?}", b.image.w, b.image.h, t.elapsed(), b.curseur);
        for e in &b.ecrans {
            eprintln!("écran {e:?}");
        }
        for f in &b.fenetres {
            eprintln!("fenêtre {:?} {:?}", f.titre, f.rect);
        }
        if let Ok(p) = std::env::var("KLICHE_SORTIE") {
            std::fs::write(p, b.image.to_png().unwrap()).unwrap();
        }
    }
}
