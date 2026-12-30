// SPDX-License-Identifier: AGPL-3.0-or-later
//! Surcouche de sélection : fenêtre sans décoration, au-dessus de tout, qui couvre l'écran et montre le bureau figé
//! assombri.
//!
//! - **Zone** : glisser un rectangle (dimensions en direct, réticule et loupe), poignées pour l'ajuster, glisser
//!   l'intérieur pour le déplacer ; un clic sans glisser prend la fenêtre sous le pointeur comme zone ; Entrée,
//!   double-clic ou « Valider » capture ; Échap ou clic droit annule.
//! - **Fenêtre** : la fenêtre sous le pointeur est surlignée (cadre visible, sans ombre), un clic la capture.
//!
//! Linux : la surcouche passe en plein écran sur l'écran du pointeur (le gestionnaire de fenêtres la place
//! au-dessus des panneaux et lui donne le clavier). Windows : elle couvre tout le bureau virtuel. Les coordonnées
//! passent par [`Projection`] : ce qui est montré est exactement ce qui est découpé, quelle que soit la mise à
//! l'échelle. Couleurs fixes (la surcouche montre le bureau, pas l'interface), lisibles sur fond sombre.

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect as RectE, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, pos2, vec2,
};
use kliche_capture::Bureau;
use kliche_core::i18n::tr;
use kliche_core::image::Rect;
use kliche_core::tf;

use super::geometrie::{Cadre, Poignee, Projection, poignee_sous, position_loupe, tirer};
use super::vignettes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Zone,
    Fenetre,
}

/// Fin de la sélection.
#[derive(Debug, Clone, PartialEq)]
pub enum Issue {
    Annulee,
    /// Zone choisie, en pixels du bureau.
    Zone(Rect),
    /// Fenêtre choisie : cadre en pixels du bureau et titre.
    Fenetre(Rect, String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Geste {
    Aucun,
    Trace((f32, f32)),
    Deplace((f32, f32), Cadre),
    Tire(Poignee),
}

pub struct Surcouche {
    pub mode: Mode,
    bureau: Bureau,
    /// Partie du bureau montrée (pixels du bureau).
    ecran: Rect,
    plein_ecran: bool,
    texture: Option<TextureHandle>,
    selection: Option<Cadre>,
    geste: Geste,
}

/// Taille d'un côté de la loupe (points) et nombre de pixels montrés par côté.
const LOUPE: f32 = 132.0;
const LOUPE_PX: f32 = 15.0;

impl Surcouche {
    /// `plein_ecran` : Linux (écran du pointeur seulement) ; sinon tout le bureau.
    pub fn nouvelle(mode: Mode, bureau: Bureau, plein_ecran: bool) -> Surcouche {
        let tout = Rect::new(bureau.origine.0, bureau.origine.1, bureau.image.w, bureau.image.h);
        let ecran = if plein_ecran {
            bureau.ecran_sous(bureau.curseur).map(|e| e.rect).and_then(|r| r.intersect(&tout)).unwrap_or(tout)
        } else {
            tout
        };
        Surcouche { mode, bureau, ecran, plein_ecran, texture: None, selection: None, geste: Geste::Aucun }
    }

    pub fn bureau(&self) -> &Bureau {
        &self.bureau
    }

    /// Montre la surcouche (une image) ; `echelle` = pixels par point de l'écran, pour placer la fenêtre.
    pub fn afficher(&mut self, ctx: &egui::Context, echelle: f32) -> Option<Issue> {
        if self.texture.is_none() {
            let img = self.bureau.decouper(self.ecran).unwrap_or_else(|| self.bureau.image.clone());
            self.texture = Some(vignettes::texture(ctx, "kliche-surcouche", &img, TextureOptions::NEAREST));
        }
        let e = echelle.max(0.25);
        let mut b = egui::ViewportBuilder::default()
            .with_title(tr("kliche — sélection", "kliche — selection"))
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_position(pos2(self.ecran.x as f32 / e, self.ecran.y as f32 / e))
            .with_inner_size(vec2(self.ecran.w as f32 / e, self.ecran.h as f32 / e));
        if self.plein_ecran {
            b = b.with_fullscreen(true);
        }
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("kliche-surcouche"), b, |ui, _| self.contenu(ui))
    }

    fn contenu(&mut self, ui: &mut egui::Ui) -> Option<Issue> {
        let zone = ui.ctx().content_rect();
        let (w, h) = (self.ecran.w, self.ecran.h);
        let proj = Projection::couvrant(zone, w, h);
        let resp = ui.interact(zone, egui::Id::unique("kliche-surcouche-fond"), Sense::click_and_drag());
        let painter = ui.painter().clone();
        if let Some(t) = &self.texture {
            painter.image(t.id(), zone, RectE::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        let pointeur = ui.ctx().pointer_latest_pos();
        let pi = pointeur.map(|p| proj.vers_image(p));
        let mut issue = None;

        if ui.input(|i| i.key_pressed(Key::Escape)) {
            return Some(Issue::Annulee);
        }

        match self.mode {
            Mode::Fenetre => {
                let sous = pi.and_then(|p| self.fenetre_sous(p)).map(|(r, t)| (r, t.to_string()));
                let voile = Color32::from_black_alpha(110);
                match &sous {
                    Some((r, titre)) => {
                        let re = proj.rect_vers_ecran(self.vers_vue(*r)).intersect(zone);
                        voile_autour(&painter, zone, re, voile);
                        painter.rect_stroke(re, 0.0, Stroke::new(3.0, couleur_cadre()), StrokeKind::Inside);
                        let t =
                            if titre.trim().is_empty() { tr("Fenêtre sans titre", "Untitled window").to_string() } else { titre.clone() };
                        etiquette(
                            &painter,
                            re.left_top() + vec2(6.0, 6.0),
                            &tf!("{t} — {} × {}", "{t} — {} × {}", r.w, r.h),
                            Align2::LEFT_TOP,
                        );
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    None => {
                        painter.rect_filled(zone, 0.0, voile);
                    }
                }
                if resp.clicked()
                    && let Some((r, t)) = sous
                {
                    issue = Some(Issue::Fenetre(r, t));
                }
                if resp.secondary_clicked() {
                    issue = Some(Issue::Annulee);
                }
                let aide = if self.bureau.fenetres.is_empty() {
                    tr("Aucune fenêtre connue sur ce bureau · Échap : annuler", "No window known on this desktop · Esc: cancel")
                } else {
                    tr("Cliquez sur une fenêtre pour la capturer · Échap : annuler", "Click a window to capture it · Esc: cancel")
                };
                bandeau_aide(&painter, zone, aide);
            }
            Mode::Zone => {
                issue = self.zone(ui, &resp, &painter, zone, proj, pointeur, pi);
            }
        }
        issue
    }

    #[allow(clippy::too_many_arguments)]
    fn zone(
        &mut self,
        ui: &mut egui::Ui,
        resp: &egui::Response,
        painter: &egui::Painter,
        zone: RectE,
        proj: Projection,
        pointeur: Option<Pos2>,
        pi: Option<(f32, f32)>,
    ) -> Option<Issue> {
        let (w, h) = (self.ecran.w, self.ecran.h);
        let tol = proj.points_en_pixels(9.0);
        let borne = |p: (f32, f32)| (p.0.clamp(0.0, w as f32), p.1.clamp(0.0, h as f32));

        // gestes de la souris
        // point d'appui réel (le glisser n'est reconnu qu'après quelques pixels de mouvement)
        if resp.drag_started()
            && let Some(p) = ui_appui(resp).map(|p| borne(proj.vers_image(p)))
        {
            self.geste = match self.selection {
                Some(s) => match poignee_sous(&s, p, tol) {
                    Some(hd) => Geste::Tire(hd),
                    None if s.contient(p) => Geste::Deplace(p, s),
                    None => Geste::Trace(p),
                },
                None => Geste::Trace(p),
            };
            if matches!(self.geste, Geste::Trace(_)) {
                self.selection = None;
            }
        }
        if resp.dragged()
            && let Some(p) = pi.map(borne)
        {
            match self.geste {
                Geste::Trace(a) => self.selection = Some(Cadre::entre(a, p)),
                Geste::Deplace(depart, c0) => self.selection = Some(c0.deplacer((p.0 - depart.0, p.1 - depart.1), w, h)),
                Geste::Tire(hd) => {
                    if let Some(s) = self.selection {
                        self.selection = Some(tirer(&s, hd, p));
                    }
                }
                Geste::Aucun => {}
            }
        }
        let mut clic_simple = resp.clicked();
        if resp.drag_stopped() {
            if matches!(self.geste, Geste::Trace(_)) && self.selection.is_none_or(|s| s.largeur() < 3.0 || s.hauteur() < 3.0) {
                // glissé de moins de 3 pixels : c'est un clic
                self.selection = None;
                clic_simple = true;
            }
            self.geste = Geste::Aucun;
        }
        if clic_simple
            && self.geste == Geste::Aucun
            && let Some(p) = pi
            && self.selection.is_none_or(|s| !s.contient(p))
        {
            // clic sans glisser : la fenêtre sous le pointeur devient la zone (ajustable ensuite)
            self.selection =
                self.fenetre_sous(p).and_then(|(r, _)| self.vers_vue(r).intersect(&Rect::new(0, 0, w, h))).map(Cadre::depuis_rect);
        }
        let mut issue = None;
        if resp.double_clicked() && self.selection.is_some_and(|s| pi.is_some_and(|p| s.contient(p))) {
            issue = self.valider();
        }
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            issue = self.valider();
        }
        if resp.secondary_clicked() {
            if self.selection.is_some() {
                self.selection = None;
            } else {
                issue = Some(Issue::Annulee);
            }
        }

        // pointeur
        let icone = match (self.selection, pi) {
            (_, _) if matches!(self.geste, Geste::Deplace(..)) => CursorIcon::Grabbing,
            (_, _) if matches!(self.geste, Geste::Tire(_)) => match self.geste {
                Geste::Tire(hd) => hd.curseur(),
                _ => CursorIcon::Crosshair,
            },
            (Some(s), Some(p)) => match poignee_sous(&s, p, tol) {
                Some(hd) => hd.curseur(),
                None if s.contient(p) => CursorIcon::Grab,
                None => CursorIcon::Crosshair,
            },
            _ => CursorIcon::Crosshair,
        };
        ui.ctx().set_cursor_icon(icone);

        // dessin : voile, sélection, poignées, dimensions
        let voile = Color32::from_black_alpha(120);
        match self.selection {
            Some(s) => {
                let re = proj.cadre_vers_ecran(&s);
                voile_autour(painter, zone, re, voile);
                painter.rect_stroke(re, 0.0, Stroke::new(1.5, couleur_cadre()), StrokeKind::Outside);
                let r = s.vers_rect(w, h).unwrap_or_default();
                let texte = format!("{} × {}", r.w, r.h);
                let au_dessus = re.top() > zone.top() + 30.0;
                let pos = if au_dessus { re.left_top() + vec2(0.0, -6.0) } else { re.left_top() + vec2(6.0, 6.0) };
                etiquette(painter, pos, &texte, if au_dessus { Align2::LEFT_BOTTOM } else { Align2::LEFT_TOP });
                if self.geste == Geste::Aucun || matches!(self.geste, Geste::Tire(_)) {
                    for hd in Poignee::TOUTES {
                        let c = proj.vers_ecran(hd.position(&s));
                        let q = RectE::from_center_size(c, vec2(9.0, 9.0));
                        painter.rect_filled(q, 1.0, Color32::WHITE);
                        painter.rect_stroke(q, 1.0, Stroke::new(1.5, Color32::from_rgb(0x6d, 0x52, 0xd9)), StrokeKind::Inside);
                    }
                }
                if self.geste == Geste::Aucun && r.w > 0 {
                    issue = issue.or_else(|| self.boutons(ui, zone, re));
                }
            }
            None => {
                painter.rect_filled(zone, 0.0, voile);
            }
        }

        // réticule et loupe tant qu'aucune zone n'est posée, et pendant le tracé ou l'ajustement
        let precis = self.selection.is_none() || matches!(self.geste, Geste::Trace(_) | Geste::Tire(_));
        if precis && let (Some(p), Some(q)) = (pointeur, pi) {
            if self.selection.is_none() {
                let st = Stroke::new(1.0, Color32::from_white_alpha(150));
                painter.line_segment([pos2(zone.left(), p.y), pos2(zone.right(), p.y)], st);
                painter.line_segment([pos2(p.x, zone.top()), pos2(p.x, zone.bottom())], st);
            }
            self.loupe(painter, zone, p, borne(q));
        }

        let aide = match self.selection {
            None => tr(
                "Glissez pour choisir une zone · clic : la fenêtre sous le pointeur · Échap : annuler",
                "Drag to select an area · click: the window under the pointer · Esc: cancel",
            ),
            Some(_) => tr(
                "Entrée ou double-clic : capturer · poignées : ajuster · clic droit : recommencer · Échap : annuler",
                "Enter or double-click: capture · handles: adjust · right-click: start over · Esc: cancel",
            ),
        };
        bandeau_aide(painter, zone, aide);
        issue
    }

    /// Boutons « Capturer » / « Annuler » sous la sélection (au-dessus si elle touche le bas de l'écran).
    fn boutons(&mut self, ui: &mut egui::Ui, zone: RectE, re: RectE) -> Option<Issue> {
        let taille = vec2(212.0, 30.0);
        let mut coin = pos2(re.right() - taille.x, re.bottom() + 8.0);
        if coin.y + taille.y > zone.bottom() - 4.0 {
            coin.y = (re.bottom() - taille.y - 8.0).max(zone.top() + 4.0);
        }
        coin.x = coin.x.clamp(zone.left() + 4.0, zone.right() - taille.x - 4.0);
        let r = RectE::from_min_size(coin, taille);
        let mut issue = None;
        ui.painter().rect_filled(r.expand(3.0), 4.0, Color32::from_rgb(0x16, 0x22, 0x2a));
        let (g, d) = r.split_left_right_at_fraction(0.55);
        let ok = egui::Button::new(egui::RichText::new(tr("Capturer", "Capture")).color(Color32::WHITE).strong())
            .fill(Color32::from_rgb(0x6d, 0x52, 0xd9));
        if ui.put(g.shrink2(vec2(2.0, 0.0)), ok).on_hover_text(tr("Entrée ou double-clic", "Enter or double-click")).clicked() {
            issue = self.valider();
        }
        let non =
            egui::Button::new(egui::RichText::new(tr("Annuler", "Cancel")).color(Color32::WHITE)).fill(Color32::from_rgb(0x2c, 0x41, 0x4b));
        if ui.put(d.shrink2(vec2(2.0, 0.0)), non).on_hover_text(tr("Échap", "Esc")).clicked() {
            issue = Some(Issue::Annulee);
        }
        issue
    }

    fn valider(&self) -> Option<Issue> {
        let r = self.selection?.vers_rect(self.ecran.w, self.ecran.h)?;
        Some(Issue::Zone(Rect::new(r.x + self.ecran.x, r.y + self.ecran.y, r.w, r.h)))
    }

    /// Fenêtre sous un point de la vue (pixels de la vue) : cadre en pixels du bureau et titre.
    fn fenetre_sous(&self, p: (f32, f32)) -> Option<(Rect, &str)> {
        let d = (self.ecran.x + p.0 as i32, self.ecran.y + p.1 as i32);
        self.bureau.fenetre_sous(d).map(|f| (f.rect, f.titre.as_str()))
    }

    /// Rectangle du bureau -> pixels de la vue.
    fn vers_vue(&self, r: Rect) -> Rect {
        Rect::new(r.x - self.ecran.x, r.y - self.ecran.y, r.w, r.h)
    }

    fn loupe(&self, painter: &egui::Painter, zone: RectE, p: Pos2, q: (f32, f32)) {
        let Some(t) = &self.texture else { return };
        let (w, h) = (self.ecran.w as f32, self.ecran.h as f32);
        let haut = position_loupe(p, vec2(LOUPE, LOUPE + 22.0), zone);
        let cadre = RectE::from_min_size(haut, vec2(LOUPE, LOUPE));
        let (cx, cy) = (q.0.floor(), q.1.floor());
        let demi = (LOUPE_PX / 2.0).floor();
        let uv = RectE::from_min_max(pos2((cx - demi) / w, (cy - demi) / h), pos2((cx + demi + 1.0) / w, (cy + demi + 1.0) / h));
        painter.rect_filled(cadre.expand(2.0), 3.0, Color32::from_rgb(0x0d, 0x12, 0x16));
        painter.image(t.id(), cadre, uv, Color32::WHITE);
        let cote = LOUPE / LOUPE_PX;
        let centre = RectE::from_min_size(cadre.min + vec2(demi * cote, demi * cote), vec2(cote, cote));
        painter.rect_stroke(centre, 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
        painter.rect_stroke(centre.expand(1.5), 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
        painter.rect_stroke(cadre, 3.0, Stroke::new(1.5, couleur_cadre()), StrokeKind::Outside);
        let texte = format!("{}, {}", self.ecran.x + cx as i32, self.ecran.y + cy as i32);
        let bas = RectE::from_min_size(pos2(cadre.left(), cadre.bottom() + 2.0), vec2(LOUPE, 20.0));
        painter.rect_filled(bas, 3.0, Color32::from_rgb(0x0d, 0x12, 0x16));
        painter.text(bas.center(), Align2::CENTER_CENTER, texte, FontId::monospace(12.0), Color32::WHITE);
    }
}

/// Violet clair du logo, lisible sur une image sombre comme claire (cadre doublé de noir par le voile).
fn couleur_cadre() -> Color32 {
    Color32::from_rgb(0xb7, 0xa5, 0xf7)
}

/// Point où le bouton a été enfoncé, sinon position courante.
pub(crate) fn ui_appui(resp: &egui::Response) -> Option<Pos2> {
    resp.ctx.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
}

/// Assombrit tout `zone` sauf `trou`.
fn voile_autour(painter: &egui::Painter, zone: RectE, trou: RectE, c: Color32) {
    let t = trou.intersect(zone);
    if !t.is_positive() {
        painter.rect_filled(zone, 0.0, c);
        return;
    }
    painter.rect_filled(RectE::from_min_max(zone.min, pos2(zone.max.x, t.min.y)), 0.0, c);
    painter.rect_filled(RectE::from_min_max(pos2(zone.min.x, t.max.y), zone.max), 0.0, c);
    painter.rect_filled(RectE::from_min_max(pos2(zone.min.x, t.min.y), pos2(t.min.x, t.max.y)), 0.0, c);
    painter.rect_filled(RectE::from_min_max(pos2(t.max.x, t.min.y), pos2(zone.max.x, t.max.y)), 0.0, c);
}

/// Petite étiquette sombre (texte blanc ≥ 12 px).
fn etiquette(painter: &egui::Painter, pos: Pos2, texte: &str, ancre: Align2) {
    let g = painter.layout_no_wrap(texte.to_string(), FontId::proportional(13.0), Color32::WHITE);
    let r = ancre.anchor_size(pos, g.size() + vec2(12.0, 6.0));
    painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(13, 18, 22, 230));
    painter.galley(r.min + vec2(6.0, 3.0), g, Color32::WHITE);
}

/// Consigne en haut au centre de l'écran.
fn bandeau_aide(painter: &egui::Painter, zone: RectE, texte: &str) {
    let g = painter.layout_no_wrap(texte.to_string(), FontId::proportional(14.0), Color32::WHITE);
    let r = Align2::CENTER_TOP.anchor_size(pos2(zone.center().x, zone.top() + 14.0), g.size() + vec2(24.0, 12.0));
    painter.rect_filled(r, 6.0, Color32::from_rgba_unmultiplied(13, 18, 22, 235));
    painter.rect_stroke(r, 6.0, Stroke::new(1.0, Color32::from_rgb(0x8a, 0x6c, 0xf0)), StrokeKind::Inside);
    painter.galley(r.min + vec2(12.0, 6.0), g, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kliche_capture::{Ecran, Fenetre};
    use kliche_core::image::Rgba;

    fn bureau() -> Bureau {
        Bureau {
            image: Rgba::new(3000, 1000, [0, 0, 0, 255]),
            origine: (-1000, 0),
            ecrans: vec![
                Ecran { nom: "gauche".into(), rect: Rect::new(-1000, 0, 1000, 800), principal: false },
                Ecran { nom: "principal".into(), rect: Rect::new(0, 0, 2000, 1000), principal: true },
            ],
            fenetres: vec![Fenetre { titre: "Terminal".into(), rect: Rect::new(100, 50, 400, 300) }],
            curseur: (500, 500),
        }
    }

    #[test]
    fn ecran_du_pointeur_et_validation_en_pixels_du_bureau() {
        let mut s = Surcouche::nouvelle(Mode::Zone, bureau(), true);
        assert_eq!(s.ecran, Rect::new(0, 0, 2000, 1000));
        s.selection = Some(Cadre::entre((10.0, 20.0), (110.0, 70.0)));
        assert_eq!(s.valider(), Some(Issue::Zone(Rect::new(10, 20, 100, 50))));
        // écran de gauche : origine négative du bureau
        let mut b = bureau();
        b.curseur = (-500, 100);
        let mut s = Surcouche::nouvelle(Mode::Zone, b, true);
        assert_eq!(s.ecran, Rect::new(-1000, 0, 1000, 800));
        s.selection = Some(Cadre::entre((0.0, 0.0), (50.0, 50.0)));
        assert_eq!(s.valider(), Some(Issue::Zone(Rect::new(-1000, 0, 50, 50))));
        // tout le bureau (Windows)
        let s = Surcouche::nouvelle(Mode::Fenetre, bureau(), false);
        assert_eq!(s.ecran, Rect::new(-1000, 0, 3000, 1000));
        assert_eq!(s.fenetre_sous((1150.0, 100.0)).map(|f| f.1), Some("Terminal"));
        assert_eq!(s.vers_vue(Rect::new(100, 50, 400, 300)), Rect::new(1100, 50, 400, 300));
    }

    #[test]
    fn selection_vide_non_validee() {
        let mut s = Surcouche::nouvelle(Mode::Zone, bureau(), true);
        assert_eq!(s.valider(), None);
        s.selection = Some(Cadre::entre((5000.0, 0.0), (6000.0, 10.0)));
        assert_eq!(s.valider(), None);
    }
}
