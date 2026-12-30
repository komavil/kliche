// SPDX-License-Identifier: AGPL-3.0-or-later
//! Géométrie de l'interface, sans dessin (testée seule) :
//!
//! - [`Projection`] : passage des points de l'écran (unités egui, mise à l'échelle comprise) aux pixels d'une
//!   image affichée, et retour ; la surcouche et l'éditeur s'en servent, quel que soit `pixels_per_point` ;
//! - [`Cadre`] : rectangle de sélection en pixels de l'image (glisser, déplacer, poignées, conversion bornée) ;
//! - [`position_loupe`] : où poser la loupe sans sortir de l'écran ;
//! - [`zoom_autour`] : zoom de l'éditeur qui garde fixe le point sous le pointeur.

use egui::{Pos2, Rect as RectE, Vec2, pos2, vec2};
use kliche_core::image::Rect;

/// Image affichée à l'écran : coin haut gauche (points) et échelle (points par pixel de l'image), par axe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    pub origine: Pos2,
    pub ex: f32,
    pub ey: f32,
}

impl Projection {
    /// L'image (`w` × `h` pixels) remplit exactement `zone` (surcouche plein écran).
    pub fn couvrant(zone: RectE, w: u32, h: u32) -> Projection {
        Projection { origine: zone.min, ex: zone.width() / w.max(1) as f32, ey: zone.height() / h.max(1) as f32 }
    }

    /// L'image est ajustée dans `zone`, centrée, proportions gardées, jamais agrandie au-delà de `max_echelle`.
    pub fn ajustee(zone: RectE, w: u32, h: u32, max_echelle: f32) -> Projection {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let e = (zone.width() / w).min(zone.height() / h).min(max_echelle).max(0.01);
        let taille = vec2(w * e, h * e);
        Projection { origine: zone.center() - taille / 2.0, ex: e, ey: e }
    }

    /// Point de l'écran -> pixel de l'image (flottant, non borné).
    pub fn vers_image(&self, p: Pos2) -> (f32, f32) {
        ((p.x - self.origine.x) / self.ex, (p.y - self.origine.y) / self.ey)
    }

    /// Pixel de l'image -> point de l'écran.
    pub fn vers_ecran(&self, p: (f32, f32)) -> Pos2 {
        pos2(self.origine.x + p.0 * self.ex, self.origine.y + p.1 * self.ey)
    }

    /// Rectangle de l'image -> rectangle de l'écran.
    pub fn rect_vers_ecran(&self, r: Rect) -> RectE {
        RectE::from_min_max(self.vers_ecran((r.x as f32, r.y as f32)), self.vers_ecran((r.right() as f32, r.bottom() as f32)))
    }

    /// Cadre de l'image -> rectangle de l'écran.
    pub fn cadre_vers_ecran(&self, c: &Cadre) -> RectE {
        RectE::from_min_max(self.vers_ecran((c.x0, c.y0)), self.vers_ecran((c.x1, c.y1)))
    }

    /// Une longueur en points vaut combien de pixels de l'image (tolérances des poignées).
    pub fn points_en_pixels(&self, l: f32) -> f32 {
        l / self.ex.max(1e-3)
    }

    /// Rectangle occupé par toute l'image à l'écran.
    pub fn etendue(&self, w: u32, h: u32) -> RectE {
        RectE::from_min_size(self.origine, vec2(w as f32 * self.ex, h as f32 * self.ey))
    }
}

/// Rectangle de sélection en pixels de l'image, toujours normalisé (`x0 <= x1`, `y0 <= y1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cadre {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Cadre {
    /// Cadre tendu entre deux points dans n'importe quel sens.
    pub fn entre(a: (f32, f32), b: (f32, f32)) -> Cadre {
        Cadre { x0: a.0.min(b.0), y0: a.1.min(b.1), x1: a.0.max(b.0), y1: a.1.max(b.1) }
    }

    pub fn depuis_rect(r: Rect) -> Cadre {
        Cadre { x0: r.x as f32, y0: r.y as f32, x1: r.right() as f32, y1: r.bottom() as f32 }
    }

    pub fn largeur(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn hauteur(&self) -> f32 {
        self.y1 - self.y0
    }

    pub fn contient(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x0 && p.0 <= self.x1 && p.1 >= self.y0 && p.1 <= self.y1
    }

    /// Ramène le cadre dans l'image (`w` × `h`).
    pub fn borne(&self, w: u32, h: u32) -> Cadre {
        let (w, h) = (w as f32, h as f32);
        Cadre { x0: self.x0.clamp(0.0, w), y0: self.y0.clamp(0.0, h), x1: self.x1.clamp(0.0, w), y1: self.y1.clamp(0.0, h) }
    }

    /// Déplace le cadre de `d` pixels sans le faire sortir de l'image ni changer sa taille.
    pub fn deplacer(&self, d: (f32, f32), w: u32, h: u32) -> Cadre {
        let (lw, lh) = (self.largeur(), self.hauteur());
        let x0 = (self.x0 + d.0).clamp(0.0, (w as f32 - lw).max(0.0));
        let y0 = (self.y0 + d.1).clamp(0.0, (h as f32 - lh).max(0.0));
        Cadre { x0, y0, x1: x0 + lw, y1: y0 + lh }
    }

    /// Rectangle de pixels entiers dans l'image (`None` s'il est vide une fois borné).
    pub fn vers_rect(&self, w: u32, h: u32) -> Option<Rect> {
        let c = self.borne(w, h);
        let (x0, y0, x1, y1) = (c.x0.round() as i32, c.y0.round() as i32, c.x1.round() as i32, c.y1.round() as i32);
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32))
    }
}

/// Poignée de redimensionnement d'un cadre (coins et milieux des côtés).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poignee {
    HautGauche,
    Haut,
    HautDroite,
    Droite,
    BasDroite,
    Bas,
    BasGauche,
    Gauche,
}

impl Poignee {
    pub const TOUTES: [Poignee; 8] = [
        Poignee::HautGauche,
        Poignee::Haut,
        Poignee::HautDroite,
        Poignee::Droite,
        Poignee::BasDroite,
        Poignee::Bas,
        Poignee::BasGauche,
        Poignee::Gauche,
    ];

    /// Position de la poignée sur le cadre (pixels de l'image).
    pub fn position(self, c: &Cadre) -> (f32, f32) {
        let (mx, my) = ((c.x0 + c.x1) / 2.0, (c.y0 + c.y1) / 2.0);
        match self {
            Poignee::HautGauche => (c.x0, c.y0),
            Poignee::Haut => (mx, c.y0),
            Poignee::HautDroite => (c.x1, c.y0),
            Poignee::Droite => (c.x1, my),
            Poignee::BasDroite => (c.x1, c.y1),
            Poignee::Bas => (mx, c.y1),
            Poignee::BasGauche => (c.x0, c.y1),
            Poignee::Gauche => (c.x0, my),
        }
    }

    /// Pointeur de souris à montrer au survol.
    pub fn curseur(self) -> egui::CursorIcon {
        use egui::CursorIcon as C;
        match self {
            Poignee::HautGauche | Poignee::BasDroite => C::ResizeNwSe,
            Poignee::HautDroite | Poignee::BasGauche => C::ResizeNeSw,
            Poignee::Haut | Poignee::Bas => C::ResizeVertical,
            Poignee::Gauche | Poignee::Droite => C::ResizeHorizontal,
        }
    }
}

/// Poignée sous le point `p` (pixels de l'image), à `tolerance` pixels près ; la plus proche si plusieurs.
pub fn poignee_sous(c: &Cadre, p: (f32, f32), tolerance: f32) -> Option<Poignee> {
    Poignee::TOUTES
        .iter()
        .map(|h| {
            let q = h.position(c);
            (*h, (q.0 - p.0).abs().max((q.1 - p.1).abs()))
        })
        .filter(|(_, d)| *d <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(h, _)| h)
}

/// Cadre après avoir tiré la poignée `h` jusqu'au point `p` (le cadre se retourne si on dépasse le côté opposé).
pub fn tirer(c: &Cadre, h: Poignee, p: (f32, f32)) -> Cadre {
    let (mut x0, mut y0, mut x1, mut y1) = (c.x0, c.y0, c.x1, c.y1);
    match h {
        Poignee::HautGauche => (x0, y0) = p,
        Poignee::Haut => y0 = p.1,
        Poignee::HautDroite => (x1, y0) = p,
        Poignee::Droite => x1 = p.0,
        Poignee::BasDroite => (x1, y1) = p,
        Poignee::Bas => y1 = p.1,
        Poignee::BasGauche => (x0, y1) = p,
        Poignee::Gauche => x0 = p.0,
    }
    Cadre::entre((x0, y0), (x1, y1))
}

/// Coin haut gauche d'une loupe de `taille` points près du pointeur, retournée vers la gauche ou le haut si elle
/// sortirait de `ecran`.
pub fn position_loupe(pointeur: Pos2, taille: Vec2, ecran: RectE) -> Pos2 {
    let ecart = 24.0;
    let x = if pointeur.x + ecart + taille.x <= ecran.max.x { pointeur.x + ecart } else { pointeur.x - ecart - taille.x };
    let y = if pointeur.y + ecart + taille.y <= ecran.max.y { pointeur.y + ecart } else { pointeur.y - ecart - taille.y };
    pos2(x.clamp(ecran.min.x, (ecran.max.x - taille.x).max(ecran.min.x)), y.clamp(ecran.min.y, (ecran.max.y - taille.y).max(ecran.min.y)))
}

/// Zoom de `facteur` autour du point de l'écran `centre` : le pixel de l'image sous ce point ne bouge pas.
/// Échelle bornée entre `min` et `max`.
pub fn zoom_autour(p: Projection, centre: Pos2, facteur: f32, min: f32, max: f32) -> Projection {
    let e = (p.ex * facteur).clamp(min, max);
    let sous = p.vers_image(centre);
    Projection { origine: pos2(centre.x - sous.0 * e, centre.y - sous.1 * e), ex: e, ey: e }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surcouche_mise_a_l_echelle() {
        // écran 1920×1080 pixels affiché à 2 pixels par point : la fenêtre fait 960×540 points
        let p = Projection::couvrant(RectE::from_min_size(Pos2::ZERO, vec2(960.0, 540.0)), 1920, 1080);
        assert_eq!(p.vers_image(pos2(480.0, 270.0)), (960.0, 540.0));
        assert_eq!(p.vers_image(pos2(0.5, 0.0)), (1.0, 0.0));
        assert_eq!(p.vers_ecran((1920.0, 1080.0)), pos2(960.0, 540.0));
        // 1,25 : 1600×900 points pour 2000×1125 pixels, fenêtre décalée par le gestionnaire de fenêtres
        let p = Projection::couvrant(RectE::from_min_size(pos2(0.0, 27.0), vec2(1600.0, 900.0)), 2000, 1125);
        let (x, y) = p.vers_image(pos2(800.0, 477.0));
        assert!((x - 1000.0).abs() < 1e-3 && (y - 562.5).abs() < 1e-3, "{x} {y}");
        let r = p.rect_vers_ecran(Rect::new(0, 0, 2000, 1125));
        assert_eq!(r, RectE::from_min_size(pos2(0.0, 27.0), vec2(1600.0, 900.0)));
        assert!((p.points_en_pixels(8.0) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn ajustee_centree_sans_agrandir() {
        let z = RectE::from_min_size(Pos2::ZERO, vec2(1000.0, 500.0));
        let p = Projection::ajustee(z, 2000, 500, 1.0);
        assert_eq!((p.ex, p.ey), (0.5, 0.5));
        assert_eq!(p.origine, pos2(0.0, 125.0));
        let p = Projection::ajustee(z, 100, 50, 1.0);
        assert_eq!(p.ex, 1.0, "petite image : jamais agrandie");
        assert_eq!(p.origine, pos2(450.0, 225.0));
    }

    #[test]
    fn cadre_glisse_dans_tous_les_sens_et_borne() {
        let c = Cadre::entre((50.0, 80.0), (10.0, 20.0));
        assert_eq!(c, Cadre { x0: 10.0, y0: 20.0, x1: 50.0, y1: 80.0 });
        assert_eq!(c.vers_rect(1000, 1000), Some(Rect::new(10, 20, 40, 60)));
        // débordement de l'image : borné
        assert_eq!(Cadre::entre((-5.0, -5.0), (20.4, 10.6)).vers_rect(15, 100), Some(Rect::new(0, 0, 15, 11)));
        // vide après bornage
        assert_eq!(Cadre::entre((200.0, 0.0), (300.0, 10.0)).vers_rect(100, 100), None);
        assert_eq!(Cadre::entre((5.0, 5.0), (5.2, 9.0)).vers_rect(100, 100), None);
        assert_eq!(Cadre::depuis_rect(Rect::new(3, 4, 10, 20)).vers_rect(100, 100), Some(Rect::new(3, 4, 10, 20)));
    }

    #[test]
    fn cadre_deplace_reste_dans_l_image() {
        let c = Cadre::entre((10.0, 10.0), (60.0, 40.0));
        assert_eq!(c.deplacer((5.0, -3.0), 100, 100), Cadre::entre((15.0, 7.0), (65.0, 37.0)));
        assert_eq!(c.deplacer((500.0, -500.0), 100, 100), Cadre::entre((50.0, 0.0), (100.0, 30.0)));
    }

    #[test]
    fn poignees() {
        let c = Cadre::entre((100.0, 100.0), (300.0, 200.0));
        assert_eq!(poignee_sous(&c, (102.0, 97.0), 6.0), Some(Poignee::HautGauche));
        assert_eq!(poignee_sous(&c, (200.0, 203.0), 6.0), Some(Poignee::Bas));
        assert_eq!(poignee_sous(&c, (300.0, 150.0), 6.0), Some(Poignee::Droite));
        assert_eq!(poignee_sous(&c, (200.0, 150.0), 6.0), None, "milieu : déplacement, pas une poignée");
        assert_eq!(tirer(&c, Poignee::BasDroite, (350.0, 260.0)), Cadre::entre((100.0, 100.0), (350.0, 260.0)));
        assert_eq!(tirer(&c, Poignee::Gauche, (120.0, 999.0)), Cadre::entre((120.0, 100.0), (300.0, 200.0)));
        // tirée au-delà du côté opposé : le cadre se retourne, toujours normalisé
        assert_eq!(tirer(&c, Poignee::Haut, (0.0, 250.0)), Cadre::entre((100.0, 200.0), (300.0, 250.0)));
        for h in Poignee::TOUTES {
            assert_eq!(poignee_sous(&c, h.position(&c), 1.0), Some(h));
        }
    }

    #[test]
    fn loupe_dans_l_ecran() {
        let e = RectE::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        let t = vec2(140.0, 160.0);
        assert_eq!(position_loupe(pos2(100.0, 100.0), t, e), pos2(124.0, 124.0));
        assert_eq!(position_loupe(pos2(1900.0, 1070.0), t, e), pos2(1736.0, 886.0));
    }

    #[test]
    fn zoom_garde_le_point_sous_le_pointeur() {
        let p = Projection { origine: pos2(10.0, 20.0), ex: 0.5, ey: 0.5 };
        let c = pos2(300.0, 200.0);
        let avant = p.vers_image(c);
        let q = zoom_autour(p, c, 2.0, 0.05, 8.0);
        assert_eq!(q.ex, 1.0);
        let apres = q.vers_image(c);
        assert!((avant.0 - apres.0).abs() < 1e-3 && (avant.1 - apres.1).abs() < 1e-3);
        assert_eq!(zoom_autour(p, c, 1000.0, 0.05, 8.0).ex, 8.0);
    }
}
