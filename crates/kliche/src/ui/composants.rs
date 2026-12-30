// SPDX-License-Identifier: AGPL-3.0-or-later
//! Composants communs : titres de page, cartes, boutons principal / secondaire / danger, icônes vectorielles
//! (dessinées : les polices embarquées d'egui n'ont pas d'icônes fiables), pastilles.

use egui::{Color32, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use super::theme;

/// Titre de page et sous-titre.
pub fn titre_page(ui: &mut Ui, titre: &str, sous_titre: &str) {
    ui.label(RichText::new(titre).size(22.0).strong().color(theme::texte()));
    if !sous_titre.is_empty() {
        ui.add(egui::Label::new(RichText::new(sous_titre).size(13.5).color(theme::texte_doux())).wrap());
    }
    ui.add_space(10.0);
}

/// Carte (fond, bord doux, coins arrondis).
pub fn carte<R>(ui: &mut Ui, contenu: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(theme::carte())
        .stroke(Stroke::new(1.0, theme::bord_doux()))
        .inner_margin(16.0)
        .corner_radius(4.0)
        .show(ui, contenu)
}

/// Bouton principal (fond violet, texte blanc en gras).
pub fn bouton_principal(ui: &mut Ui, texte: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(texte).color(Color32::WHITE).strong()).fill(theme::principal()).min_size(vec2(0.0, 30.0)))
}

/// Bouton principal désactivable.
pub fn bouton_principal_si(ui: &mut Ui, actif: bool, texte: &str) -> Response {
    ui.add_enabled(
        actif,
        egui::Button::new(RichText::new(texte).color(Color32::WHITE).strong()).fill(theme::principal()).min_size(vec2(0.0, 30.0)),
    )
}

/// Bouton secondaire (fond neutre).
pub fn bouton(ui: &mut Ui, texte: &str) -> Response {
    ui.add(egui::Button::new(texte).min_size(vec2(0.0, 30.0)))
}

/// Bouton de suppression (fond rouge, texte blanc).
pub fn bouton_danger(ui: &mut Ui, texte: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(texte).color(Color32::WHITE).strong()).fill(theme::danger()).min_size(vec2(0.0, 30.0)))
}

/// Pastille de raccourci clavier (`Ctrl+Shift+1`).
pub fn touche(ui: &mut Ui, texte: &str) {
    egui::Frame::new()
        .fill(theme::carte_hi())
        .stroke(Stroke::new(1.0, theme::bord_doux()))
        .corner_radius(3.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(texte).monospace().size(12.0).color(theme::texte()));
        });
}

/// Message d'état vide (rien à montrer), centré dans une carte.
pub fn etat_vide(ui: &mut Ui, titre: &str, texte: &str) {
    carte(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(titre).size(16.0).strong());
            ui.add(egui::Label::new(RichText::new(texte).color(theme::texte_doux())).wrap());
            ui.add_space(10.0);
        });
    });
}

/// Icônes de l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icone {
    Zone,
    Fenetre,
    Ecran,
    MemeZone,
    Historique,
    Procedure,
    Ports,
    Reglages,
    Apropos,
    Editeur,
}

/// Réserve un carré de `cote` points et y dessine l'icône.
pub fn icone(ui: &mut Ui, i: Icone, cote: f32, c: Color32) -> Response {
    let (r, p) = ui.allocate_painter(vec2(cote, cote), Sense::hover());
    dessiner_icone(&p, r.rect, i, c);
    r
}

/// Dessine une icône dans `r` (trait de 1,5 point, cadre de 24 unités).
pub fn dessiner_icone(p: &egui::Painter, r: Rect, i: Icone, c: Color32) {
    let s = r.width() / 24.0;
    let q = |x: f32, y: f32| pos2(r.min.x + x * s, r.min.y + y * s);
    let st = Stroke::new((1.6 * s).max(1.2), c);
    let rr = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(q(x0, y0), q(x1, y1));
    match i {
        Icone::Zone => {
            // coins de sélection en équerre (le signe du logo)
            for (a, b, d) in [
                ((3.0, 9.0), (3.0, 3.0), (9.0, 3.0)),
                ((15.0, 3.0), (21.0, 3.0), (21.0, 9.0)),
                ((21.0, 15.0), (21.0, 21.0), (15.0, 21.0)),
                ((9.0, 21.0), (3.0, 21.0), (3.0, 15.0)),
            ] {
                p.add(Shape::line(vec![q(a.0, a.1), q(b.0, b.1), q(d.0, d.1)], st));
            }
            p.rect_filled(rr(7.0, 8.0, 17.0, 16.0), 1.0, c.gamma_multiply(0.45));
        }
        Icone::Fenetre => {
            p.rect_stroke(rr(3.0, 4.0, 21.0, 20.0), 2.0 * s, st, StrokeKind::Middle);
            p.line_segment([q(3.0, 8.5), q(21.0, 8.5)], st);
            for x in [6.0, 8.5] {
                p.circle_filled(q(x, 6.3), 0.9 * s, c);
            }
        }
        Icone::Ecran => {
            p.rect_stroke(rr(2.5, 4.0, 21.5, 16.5), 1.5 * s, st, StrokeKind::Middle);
            p.line_segment([q(12.0, 16.5), q(12.0, 20.0)], st);
            p.line_segment([q(8.0, 20.0), q(16.0, 20.0)], st);
        }
        Icone::MemeZone => {
            p.rect_stroke(rr(3.0, 3.0, 15.0, 13.0), 1.0 * s, Stroke::new(st.width, c.gamma_multiply(0.8)), StrokeKind::Middle);
            // flèche circulaire « à nouveau »
            let centre = q(15.0, 15.0);
            let pts: Vec<Pos2> = (0..=16)
                .map(|k| {
                    let a = std::f32::consts::PI * (0.15 + 1.45 * k as f32 / 16.0);
                    centre + vec2(6.0 * s * a.cos(), 6.0 * s * a.sin())
                })
                .collect();
            let fin = *pts.last().unwrap_or(&centre);
            p.add(Shape::line(pts, st));
            p.add(Shape::convex_polygon(
                vec![fin + vec2(-3.2 * s, -0.6 * s), fin + vec2(2.6 * s, -2.4 * s), fin + vec2(0.4 * s, 3.0 * s)],
                c,
                Stroke::NONE,
            ));
        }
        Icone::Historique => {
            p.circle_stroke(q(12.0, 12.0), 8.5 * s, st);
            p.line_segment([q(12.0, 7.0), q(12.0, 12.0)], st);
            p.line_segment([q(12.0, 12.0), q(15.5, 14.5)], st);
        }
        Icone::Procedure => {
            for (k, y) in [6.0f32, 12.0, 18.0].iter().enumerate() {
                p.circle_filled(q(5.0, *y), 2.0 * s, c);
                p.line_segment([q(9.5, *y), q(if k == 1 { 17.0 } else { 20.0 }, *y)], st);
            }
        }
        Icone::Ports => {
            p.rect_stroke(rr(3.0, 6.0, 21.0, 18.0), 1.5 * s, st, StrokeKind::Middle);
            for x in [7.0, 10.5, 14.0, 17.5] {
                p.line_segment([q(x, 10.0), q(x, 14.0)], st);
            }
        }
        Icone::Reglages => {
            let c0 = q(12.0, 12.0);
            for k in 0..8 {
                let a = std::f32::consts::TAU * k as f32 / 8.0;
                p.line_segment(
                    [c0 + vec2(6.5 * s * a.cos(), 6.5 * s * a.sin()), c0 + vec2(9.5 * s * a.cos(), 9.5 * s * a.sin())],
                    Stroke::new(st.width * 1.6, c),
                );
            }
            p.circle_stroke(c0, 6.0 * s, st);
            p.circle_stroke(c0, 2.4 * s, st);
        }
        Icone::Apropos => {
            p.circle_stroke(q(12.0, 12.0), 8.5 * s, st);
            p.line_segment([q(12.0, 10.5), q(12.0, 16.5)], st);
            p.circle_filled(q(12.0, 7.6), 1.1 * s, c);
        }
        Icone::Editeur => {
            p.add(Shape::line(vec![q(4.0, 20.0), q(5.0, 15.5), q(16.0, 4.5), q(19.5, 8.0), q(8.5, 19.0), q(4.0, 20.0)], st));
            p.line_segment([q(14.0, 6.5), q(17.5, 10.0)], st);
        }
    }
}

/// Pastille ronde avec un nombre (étapes de la procédure, numéros).
pub fn pastille(ui: &mut Ui, n: usize) {
    let (r, p) = ui.allocate_painter(vec2(26.0, 26.0), Sense::hover());
    p.circle_filled(r.rect.center(), 12.0, theme::principal());
    p.text(r.rect.center(), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(13.0), Color32::WHITE);
}

/// Avertissement en gras (couleur d'alerte).
pub fn avertissement(ui: &mut Ui, texte: &str) {
    ui.add(egui::Label::new(RichText::new(texte).strong().color(theme::alerte())).wrap());
}
