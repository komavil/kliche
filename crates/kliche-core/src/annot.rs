// SPDX-License-Identifier: AGPL-3.0-or-later
//! Annotations d'une capture et leur rendu dans l'image finale.
//!
//! Formes : flèche, cadre, numéro d'étape (1, 2, 3… s'incrémente seul et se renumérote quand on en retire un),
//! texte, flou (effet visuel) et bandeau (aplat opaque : masque sûr). Les coordonnées sont en pixels de l'image.
//! Le rendu passe par `tiny-skia` (formes lissées) et `ab_glyph` (texte, police Hack embarquée par egui).
//!
//! Ordre du rendu : flous, puis bandeaux et masques automatiques (rien ne transparaît sous un masque, même pas
//! une forme dessinée par-dessus), puis flèches, cadres, numéros et textes.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::image::{Rect, Rgba};

pub type Point = (f32, f32);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Forme {
    Fleche { de: Point, a: Point },
    Cadre { rect: Rect },
    Etape { centre: Point, numero: u32 },
    Texte { pos: Point, texte: String },
    Flou { rect: Rect },
    Bandeau { rect: Rect },
}

/// Une annotation : forme, couleur (RGBA) et épaisseur du trait en pixels (taille des numéros et du texte).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Annotation {
    pub forme: Forme,
    pub couleur: [u8; 4],
    pub epaisseur: f32,
}

/// Couleurs proposées (contraste ≥ 3:1 sur blanc et sur noir pour le rouge, l'orange et le violet ; noir et blanc
/// pour les fonds clairs ou sombres).
pub const PALETTE: [[u8; 4]; 6] =
    [[230, 57, 70, 255], [247, 127, 0, 255], [255, 214, 10, 255], [46, 196, 182, 255], [138, 108, 240, 255], [17, 17, 17, 255]];

/// Taille maximale d'un texte d'annotation (caractères).
pub const MAX_TEXTE: usize = 500;

/// Pile des annotations d'une capture, avec annulation et rétablissement.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Calque {
    pub items: Vec<Annotation>,
    #[serde(skip)]
    defaits: Vec<Annotation>,
}

impl Calque {
    /// Numéro de la prochaine étape : le plus grand numéro posé + 1 (1 s'il n'y en a pas).
    pub fn prochain_numero(&self) -> u32 {
        self.items
            .iter()
            .filter_map(|a| match a.forme {
                Forme::Etape { numero, .. } => Some(numero),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1
    }

    pub fn ajouter(&mut self, mut a: Annotation) {
        if let Forme::Texte { texte, .. } = &mut a.forme {
            *texte = texte.chars().filter(|c| !c.is_control() || *c == '\n').take(MAX_TEXTE).collect();
        }
        a.epaisseur = a.epaisseur.clamp(1.0, 40.0);
        self.items.push(a);
        self.defaits.clear();
    }

    /// Pose un numéro d'étape au prochain numéro.
    pub fn ajouter_etape(&mut self, centre: Point, couleur: [u8; 4], epaisseur: f32) -> u32 {
        let numero = self.prochain_numero();
        self.ajouter(Annotation { forme: Forme::Etape { centre, numero }, couleur, epaisseur });
        numero
    }

    pub fn annuler(&mut self) -> bool {
        match self.items.pop() {
            Some(a) => {
                self.defaits.push(a);
                true
            }
            None => false,
        }
    }

    pub fn retablir(&mut self) -> bool {
        match self.defaits.pop() {
            Some(a) => {
                self.items.push(a);
                true
            }
            None => false,
        }
    }

    pub fn peut_retablir(&self) -> bool {
        !self.defaits.is_empty()
    }

    /// Retire l'annotation `i` ; les numéros d'étape restants sont renumérotés 1, 2, 3… dans l'ordre de pose.
    pub fn supprimer(&mut self, i: usize) -> Option<Annotation> {
        (i < self.items.len()).then(|| {
            let a = self.items.remove(i);
            self.renumeroter();
            self.defaits.clear();
            a
        })
    }

    pub fn renumeroter(&mut self) {
        let mut n = 0;
        for a in &mut self.items {
            if let Forme::Etape { numero, .. } = &mut a.forme {
                n += 1;
                *numero = n;
            }
        }
    }

    /// Annotation sous le point (la plus récente d'abord), pour la sélectionner ou la retirer.
    pub fn sous(&self, p: Point) -> Option<usize> {
        self.items.iter().rposition(|a| touche(a, p))
    }
}

fn dist_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    let (x, y) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - x).powi(2) + (p.1 - y).powi(2)).sqrt()
}

fn touche(a: &Annotation, p: Point) -> bool {
    let marge = a.epaisseur.max(4.0) + 3.0;
    match &a.forme {
        Forme::Fleche { de, a: b } => dist_segment(p, *de, *b) <= marge,
        Forme::Cadre { rect } => {
            let (x0, y0, x1, y1) = (rect.x as f32, rect.y as f32, rect.right() as f32, rect.bottom() as f32);
            [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))]
                .iter()
                .any(|(u, v)| dist_segment(p, *u, *v) <= marge)
        }
        Forme::Etape { centre, .. } => ((p.0 - centre.0).powi(2) + (p.1 - centre.1).powi(2)).sqrt() <= rayon_etape(a.epaisseur) + 2.0,
        Forme::Texte { pos, texte } => {
            let (w, h) = taille_texte(texte, taille_police(a.epaisseur));
            p.0 >= pos.0 - 4.0 && p.0 <= pos.0 + w + 4.0 && p.1 >= pos.1 - 4.0 && p.1 <= pos.1 + h + 4.0
        }
        Forme::Flou { rect } | Forme::Bandeau { rect } => rect.contains(p.0 as i32, p.1 as i32),
    }
}

/// Rayon d'une pastille d'étape pour une épaisseur de trait.
pub fn rayon_etape(ep: f32) -> f32 {
    10.0 + ep * 2.5
}

/// Taille de la police d'un texte pour une épaisseur de trait.
pub fn taille_police(ep: f32) -> f32 {
    14.0 + ep * 3.0
}

fn police() -> FontRef<'static> {
    FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).expect("police Hack embarquée")
}

/// Largeur et hauteur d'un texte (plusieurs lignes possibles) à la taille `px`.
pub fn taille_texte(texte: &str, px: f32) -> (f32, f32) {
    let f = police();
    let s = f.as_scaled(PxScale::from(px));
    let w = texte.lines().map(|l| l.chars().map(|c| s.h_advance(f.glyph_id(c))).sum::<f32>()).fold(0.0, f32::max);
    let n = texte.lines().count().max(1) as f32;
    (w, n * s.height())
}

/// Couleur lisible sur `c` (noir ou blanc, selon la luminance relative WCAG).
pub fn encre_sur(c: [u8; 4]) -> [u8; 4] {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let l = 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
    // contraste avec le blanc (1.05 / (l + 0.05)) contre contraste avec le noir ((l + 0.05) / 0.05)
    if 1.05 / (l + 0.05) >= (l + 0.05) / 0.05 { [255, 255, 255, 255] } else { [17, 17, 17, 255] }
}

fn paint(c: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

/// Image finale : capture + masques automatiques (`masques`, aplats opaques de couleur `couleur_masque`) +
/// annotations. L'image d'origine n'est pas modifiée.
pub fn rendre(img: &Rgba, calque: &Calque, masques: &[Rect], couleur_masque: [u8; 4]) -> Rgba {
    let mut out = img.clone();
    for a in &calque.items {
        if let Forme::Flou { rect } = a.forme {
            out.blur(rect, (a.epaisseur * 2.0).max(6.0) as u32);
        }
    }
    let opaque = [couleur_masque[0], couleur_masque[1], couleur_masque[2], 255];
    for r in masques {
        out.fill(*r, opaque);
    }
    for a in &calque.items {
        if let Forme::Bandeau { rect } = a.forme {
            out.fill(rect, [a.couleur[0], a.couleur[1], a.couleur[2], 255]);
        }
    }
    let vecteurs: Vec<&Annotation> =
        calque.items.iter().filter(|a| !matches!(a.forme, Forme::Flou { .. } | Forme::Bandeau { .. })).collect();
    if vecteurs.is_empty() {
        return out;
    }
    let Some(mut pm) = Pixmap::new(out.w, out.h) else { return out };
    // tiny-skia travaille en prémultiplié ; une capture est opaque, la conversion reste exacte
    for (d, s) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(out.data.as_chunks::<4>().0) {
        let a = s[3] as u16;
        d[0] = (s[0] as u16 * a / 255) as u8;
        d[1] = (s[1] as u16 * a / 255) as u8;
        d[2] = (s[2] as u16 * a / 255) as u8;
        d[3] = s[3];
    }
    for a in vecteurs {
        dessiner(&mut pm, a);
    }
    for (d, s) in out.data.as_chunks_mut::<4>().0.iter_mut().zip(pm.data().as_chunks::<4>().0) {
        let a = s[3] as u16;
        let demul = |c: u8| (c as u16 * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
        *d = [demul(s[0]), demul(s[1]), demul(s[2]), s[3]];
    }
    out
}

fn dessiner(pm: &mut Pixmap, a: &Annotation) {
    let ep = a.epaisseur;
    let stroke = Stroke { width: ep, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    match &a.forme {
        Forme::Fleche { de, a: b } => {
            let (dx, dy) = (b.0 - de.0, b.1 - de.1);
            let l = (dx * dx + dy * dy).sqrt();
            if l < 1.0 {
                return;
            }
            let (ux, uy) = (dx / l, dy / l);
            let tete = (ep * 4.0 + 8.0).min(l);
            let base = (b.0 - ux * tete * 0.8, b.1 - uy * tete * 0.8);
            let mut pb = PathBuilder::new();
            pb.move_to(de.0, de.1);
            pb.line_to(base.0, base.1);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(a.couleur), &stroke, Transform::identity(), None);
            }
            let (px, py) = (-uy, ux);
            let larg = tete * 0.55;
            let mut pb = PathBuilder::new();
            pb.move_to(b.0, b.1);
            pb.line_to(b.0 - ux * tete + px * larg, b.1 - uy * tete + py * larg);
            pb.line_to(b.0 - ux * tete - px * larg, b.1 - uy * tete - py * larg);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint(a.couleur), FillRule::Winding, Transform::identity(), None);
            }
        }
        Forme::Cadre { rect } => {
            if let Some(r) = tiny_skia::Rect::from_xywh(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32) {
                let p = PathBuilder::from_rect(r);
                let s = Stroke { line_join: LineJoin::Miter, ..stroke };
                pm.stroke_path(&p, &paint(a.couleur), &s, Transform::identity(), None);
            }
        }
        Forme::Etape { centre, numero } => {
            let r = rayon_etape(ep);
            if let Some(p) = PathBuilder::from_circle(centre.0, centre.1, r) {
                pm.fill_path(&p, &paint(a.couleur), FillRule::Winding, Transform::identity(), None);
                let anneau = Stroke { width: (r * 0.12).max(1.5), ..Stroke::default() };
                pm.stroke_path(&p, &paint(encre_sur(a.couleur)), &anneau, Transform::identity(), None);
            }
            let t = numero.to_string();
            let px = r * if t.len() > 1 { 1.0 } else { 1.25 };
            let (w, h) = taille_texte(&t, px);
            texte(pm, &t, (centre.0 - w / 2.0, centre.1 - h / 2.0), px, encre_sur(a.couleur));
        }
        Forme::Texte { pos, texte: t } => {
            let px = taille_police(ep);
            let (w, h) = taille_texte(t, px);
            let fond = encre_sur(a.couleur);
            if let Some(r) = tiny_skia::Rect::from_xywh(pos.0 - 6.0, pos.1 - 4.0, w + 12.0, h + 8.0) {
                let p = PathBuilder::from_rect(r);
                pm.fill_path(&p, &paint([fond[0], fond[1], fond[2], 220]), FillRule::Winding, Transform::identity(), None);
            }
            texte(pm, t, *pos, px, a.couleur);
        }
        Forme::Flou { .. } | Forme::Bandeau { .. } => {}
    }
}

/// Écrit `t` (plusieurs lignes) avec son coin haut gauche en `pos`, par mélange alpha dans la pixmap.
fn texte(pm: &mut Pixmap, t: &str, pos: Point, px: f32, c: [u8; 4]) {
    let f = police();
    let s = f.as_scaled(PxScale::from(px));
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for (n, ligne) in t.lines().enumerate() {
        let mut x = pos.0;
        let base = pos.1 + s.ascent() + n as f32 * s.height();
        for ch in ligne.chars() {
            let id = f.glyph_id(ch);
            let g = id.with_scale_and_position(PxScale::from(px), ab_glyph::point(x, base));
            x += s.h_advance(id);
            let Some(o) = f.outline_glyph(g) else { continue };
            let b = o.px_bounds();
            o.draw(|gx, gy, cov| {
                let (px_x, px_y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px_x < 0 || px_y < 0 || px_x >= w || px_y >= h {
                    return;
                }
                let i = (px_y as usize * w as usize + px_x as usize) * 4;
                let a = (cov.clamp(0.0, 1.0) * c[3] as f32 / 255.0).clamp(0.0, 1.0);
                for k in 0..3 {
                    let src = c[k] as f32 * a;
                    data[i + k] = (src + data[i + k] as f32 * (1.0 - a)).round().min(255.0) as u8;
                }
                data[i + 3] = (a * 255.0 + data[i + 3] as f32 * (1.0 - a)).round().min(255.0) as u8;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUGE: [u8; 4] = [230, 57, 70, 255];

    fn blanc(w: u32, h: u32) -> Rgba {
        Rgba::new(w, h, [255, 255, 255, 255])
    }

    #[test]
    fn numeros_auto_et_renumerotation() {
        let mut c = Calque::default();
        assert_eq!(c.ajouter_etape((10.0, 10.0), ROUGE, 3.0), 1);
        assert_eq!(c.ajouter_etape((50.0, 10.0), ROUGE, 3.0), 2);
        assert_eq!(c.ajouter_etape((90.0, 10.0), ROUGE, 3.0), 3);
        c.supprimer(1);
        let n: Vec<u32> =
            c.items.iter().filter_map(|a| if let Forme::Etape { numero, .. } = a.forme { Some(numero) } else { None }).collect();
        assert_eq!(n, vec![1, 2]);
        assert_eq!(c.prochain_numero(), 3);
    }

    #[test]
    fn annuler_retablir() {
        let mut c = Calque::default();
        c.ajouter(Annotation { forme: Forme::Cadre { rect: Rect::new(1, 1, 5, 5) }, couleur: ROUGE, epaisseur: 2.0 });
        assert!(c.annuler());
        assert!(c.items.is_empty() && c.peut_retablir());
        assert!(c.retablir());
        assert_eq!(c.items.len(), 1);
        assert!(!c.annuler() || c.items.is_empty());
        // un ajout après une annulation vide la pile de rétablissement
        c.ajouter_etape((0.0, 0.0), ROUGE, 2.0);
        assert!(!c.peut_retablir());
    }

    #[test]
    fn texte_nettoye_et_borne() {
        let mut c = Calque::default();
        let long = format!("a\u{7}b\n{}", "x".repeat(2000));
        c.ajouter(Annotation { forme: Forme::Texte { pos: (0.0, 0.0), texte: long }, couleur: ROUGE, epaisseur: 99.0 });
        let Forme::Texte { texte, .. } = &c.items[0].forme else { panic!() };
        assert!(texte.starts_with("ab\n"));
        assert_eq!(texte.chars().count(), MAX_TEXTE);
        assert_eq!(c.items[0].epaisseur, 40.0);
    }

    #[test]
    fn selection_sous_le_point() {
        let mut c = Calque::default();
        c.ajouter(Annotation { forme: Forme::Fleche { de: (0.0, 0.0), a: (100.0, 0.0) }, couleur: ROUGE, epaisseur: 3.0 });
        c.ajouter(Annotation { forme: Forme::Cadre { rect: Rect::new(10, 10, 50, 50) }, couleur: ROUGE, epaisseur: 3.0 });
        assert_eq!(c.sous((50.0, 2.0)), Some(0));
        assert_eq!(c.sous((10.0, 30.0)), Some(1));
        assert_eq!(c.sous((35.0, 35.0)), None);
    }

    #[test]
    fn rendu_des_formes() {
        let img = blanc(200, 120);
        let mut c = Calque::default();
        c.ajouter(Annotation { forme: Forme::Cadre { rect: Rect::new(10, 10, 60, 40) }, couleur: ROUGE, epaisseur: 4.0 });
        c.ajouter(Annotation { forme: Forme::Fleche { de: (100.0, 100.0), a: (180.0, 20.0) }, couleur: ROUGE, epaisseur: 4.0 });
        c.ajouter_etape((150.0, 90.0), ROUGE, 3.0);
        let out = rendre(&img, &c, &[], [0, 0, 0, 255]);
        assert_eq!(img.pixel(10, 30), [255, 255, 255, 255], "l'original ne change pas");
        assert_eq!(out.pixel(10, 30), ROUGE, "bord gauche du cadre");
        assert_eq!(out.pixel(40, 30), [255, 255, 255, 255], "intérieur du cadre intact");
        assert_eq!(out.pixel(140, 60), ROUGE, "milieu de la flèche");
        // pastille : fond rouge, chiffre à l'encre lisible sur le rouge (noire selon WCAG) au centre
        assert_eq!(out.pixel(150, 90 - 14), ROUGE);
        let encre = encre_sur(ROUGE);
        let chiffre = (140..160).flat_map(|x| (80..100).map(move |y| (x, y))).any(|(x, y)| out.pixel(x, y) == encre);
        assert!(chiffre, "chiffre visible");
    }

    #[test]
    fn masques_opaques_par_dessus_tout() {
        let mut img = blanc(50, 50);
        img.set_pixel(20, 20, [1, 2, 3, 255]);
        let mut c = Calque::default();
        c.ajouter(Annotation { forme: Forme::Flou { rect: Rect::new(0, 0, 50, 50) }, couleur: ROUGE, epaisseur: 3.0 });
        c.ajouter(Annotation { forme: Forme::Bandeau { rect: Rect::new(30, 30, 10, 10) }, couleur: [0, 0, 255, 128], epaisseur: 1.0 });
        let out = rendre(&img, &c, &[Rect::new(15, 15, 10, 10)], [0, 0, 0, 255]);
        for y in 15..25 {
            for x in 15..25 {
                assert_eq!(out.pixel(x, y), [0, 0, 0, 255]);
            }
        }
        assert_eq!(out.pixel(35, 35), [0, 0, 255, 255], "bandeau toujours opaque");
    }

    #[test]
    fn texte_rendu_et_encre() {
        let img = blanc(300, 80);
        let mut c = Calque::default();
        c.ajouter(Annotation { forme: Forme::Texte { pos: (10.0, 10.0), texte: "Étape OK".into() }, couleur: ROUGE, epaisseur: 3.0 });
        let out = rendre(&img, &c, &[], [0, 0, 0, 255]);
        let rouges = out.data.as_chunks::<4>().0.iter().filter(|p| p[0] > 180 && p[1] < 120).count();
        assert!(rouges > 50, "{rouges}");
        assert_eq!(encre_sur([255, 214, 10, 255]), [17, 17, 17, 255]);
        assert_eq!(encre_sur([17, 17, 17, 255]), [255, 255, 255, 255]);
        let (w, h) = taille_texte("ab\nabcd", 20.0);
        assert!(w > 30.0 && h >= 40.0, "{w} {h}");
    }

    #[test]
    fn serialisation() {
        let mut c = Calque::default();
        c.ajouter_etape((1.0, 2.0), ROUGE, 3.0);
        let j = serde_json::to_string(&c).unwrap();
        assert!(j.contains("\"type\":\"etape\""));
        let d: Calque = serde_json::from_str(&j).unwrap();
        assert_eq!(d.items, c.items);
    }
}
