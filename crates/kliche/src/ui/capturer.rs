// SPDX-License-Identifier: AGPL-3.0-or-later
//! Page « Capturer » (tableau de bord) : les quatre gestes et leurs raccourcis, réglages rapides, dernières captures.

use egui::{RichText, Sense, Stroke, Ui, vec2};
use kliche_capture::Affichage;
use kliche_core::i18n::tr;
use kliche_core::tf;

use super::composants::{self, Icone};
use super::{App, Vue, theme};
use crate::demande::Demande;

/// Les quatre gestes : demande, icône, libellé, description, option de ligne de commande.
pub fn gestes() -> [(Demande, Icone, &'static str, &'static str, &'static str); 4] {
    [
        (
            Demande::Zone,
            Icone::Zone,
            tr("Zone", "Area"),
            tr("Glisser un rectangle sur l'écran figé", "Drag a rectangle on the frozen screen"),
            "--zone",
        ),
        (
            Demande::Fenetre,
            Icone::Fenetre,
            tr("Fenêtre", "Window"),
            tr("Cliquer une fenêtre (sans ombre ni bordure)", "Click a window (no shadow nor border)"),
            "--fenetre",
        ),
        (
            Demande::Ecran,
            Icone::Ecran,
            tr("Écran", "Screen"),
            tr("L'écran sous le pointeur, tout de suite", "The screen under the pointer, right away"),
            "--ecran",
        ),
        (
            Demande::MemeZone,
            Icone::MemeZone,
            tr("Même zone", "Same area"),
            tr("La dernière zone, à nouveau", "The last area, again"),
            "--meme-zone",
        ),
    ]
}

impl App {
    /// Raccourci affiché pour un geste (Wayland : commande à lier dans le bureau).
    pub fn raccourci_de(&self, d: Demande) -> String {
        if self.affichage == Affichage::Wayland {
            let opt = gestes().iter().find(|g| g.0 == d).map(|g| g.4).unwrap_or("");
            return format!("kliche {opt}");
        }
        let r = &self.reglages.raccourcis;
        let t = match d {
            Demande::Zone => &r.zone,
            Demande::Fenetre => &r.fenetre,
            Demande::Ecran => &r.ecran,
            Demande::MemeZone => &r.meme_zone,
            Demande::Ouvrir => return String::new(),
        };
        if t.trim().is_empty() { tr("aucun raccourci", "no shortcut").to_string() } else { t.clone() }
    }

    pub(crate) fn page_capturer(&mut self, ui: &mut Ui) {
        composants::titre_page(
            ui,
            tr("Capturer", "Capture"),
            tr(
                "La capture part dans le presse-papiers et dans un fichier horodaté, sans aucune question.",
                "The capture goes to the clipboard and to a timestamped file, with no questions asked.",
            ),
        );
        // quatre gros boutons : 4 de front si la place le permet, sinon 2 × 2
        let largeur = ui.available_width();
        let par_ligne = if largeur >= 720.0 { 4 } else { 2 };
        let ecart = 12.0;
        let w = ((largeur - ecart * (par_ligne as f32 - 1.0)) / par_ligne as f32).floor();
        let mut demande = None;
        for ligne in gestes().chunks(par_ligne) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = ecart;
                for (d, i, titre, desc, _) in ligne {
                    let raccourci = self.raccourci_de(*d);
                    let (r, p) = ui.allocate_painter(vec2(w, 148.0), Sense::click());
                    let rect = r.rect;
                    let survol = r.hovered() || r.has_focus();
                    p.rect_filled(rect, 6.0, if survol { theme::choisi() } else { theme::carte() });
                    p.rect_stroke(
                        rect,
                        6.0,
                        Stroke::new(if survol { 1.5 } else { 1.0 }, if survol { theme::accent() } else { theme::bord_doux() }),
                        egui::StrokeKind::Inside,
                    );
                    composants::dessiner_icone(
                        &p,
                        egui::Rect::from_min_size(rect.min + vec2(18.0, 18.0), vec2(36.0, 36.0)),
                        *i,
                        theme::accent(),
                    );
                    p.text(
                        rect.min + vec2(18.0, 74.0),
                        egui::Align2::LEFT_CENTER,
                        *titre,
                        egui::FontId::proportional(18.0),
                        theme::texte(),
                    );
                    let g = p.layout(desc.to_string(), egui::FontId::proportional(12.5), theme::texte_doux(), w - 36.0);
                    p.galley(rect.min + vec2(18.0, 88.0), g, theme::texte_doux());
                    let gk = p.layout_no_wrap(raccourci.clone(), egui::FontId::monospace(12.0), theme::texte());
                    let kr = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - gk.size().x - 30.0, rect.top() + 18.0),
                        gk.size() + vec2(12.0, 6.0),
                    );
                    p.rect_filled(kr, 3.0, theme::carte_hi());
                    p.rect_stroke(kr, 3.0, Stroke::new(1.0, theme::bord_doux()), egui::StrokeKind::Inside);
                    p.galley(kr.min + vec2(6.0, 3.0), gk, theme::texte());
                    let nom = format!("{titre} ({raccourci})");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &nom));
                    if r.on_hover_text(tf!("{titre} — {raccourci}", "{titre} — {raccourci}")).clicked() {
                        demande = Some(*d);
                    }
                }
            });
            ui.add_space(ecart);
        }
        if let Some(d) = demande {
            self.demander(d);
        }

        if let Some(raison) = &self.raccourcis_indispo {
            ui.add(egui::Label::new(RichText::new(raison).color(theme::alerte()).strong()).wrap());
            if ui.link(tr("Voir Réglages › Raccourcis", "See Settings › Shortcuts")).clicked() {
                self.vue = Vue::Reglages;
                self.onglet = super::Onglet::Raccourcis;
            }
            ui.add_space(8.0);
        } else if !self.erreurs_raccourcis.is_empty() {
            composants::avertissement(
                ui,
                &tf!(
                    "{} raccourci(s) refusé(s) par le système : voir Réglages › Raccourcis.",
                    "{} shortcut(s) refused by the system: see Settings › Shortcuts.",
                    self.erreurs_raccourcis.len()
                ),
            );
            ui.add_space(8.0);
        }

        // réglages rapides
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, tr("Après la capture", "After the capture"));
            ui.add_space(4.0);
            let mut change = false;
            ui.horizontal_wrapped(|ui| {
                change |= ui
                    .checkbox(&mut self.reglages.ouvrir_editeur, tr("Ouvrir l'éditeur d'annotations", "Open the annotation editor"))
                    .changed();
                change |= ui
                    .checkbox(
                        &mut self.reglages.masquage_auto,
                        tr("Masquer automatiquement IP, e-mails, jetons", "Automatically mask IPs, e-mails, tokens"),
                    )
                    .changed();
                change |=
                    ui.checkbox(&mut self.reglages.presse_papiers, tr("Copier dans le presse-papiers", "Copy to the clipboard")).changed();
                change |= ui.checkbox(&mut self.reglages.enregistrer, tr("Enregistrer le fichier", "Save the file")).changed();
            });
            if change {
                self.sauver_reglages();
            }
            if self.procedure_active {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tf!(
                        "Mode procédure actif : chaque capture devient l'étape {}.",
                        "Procedure mode on: each capture becomes step {}.",
                        self.procedure.etapes.len() + 1
                    ))
                    .color(theme::accent())
                    .strong(),
                );
            }
        });
        ui.add_space(14.0);

        // dernières captures
        ui.horizontal(|ui| {
            theme::section(ui, tr("Dernières captures", "Latest captures"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.link(tr("Tout l'historique", "Whole history")).clicked() {
                    self.vue = Vue::Historique;
                }
            });
        });
        ui.add_space(4.0);
        let dernieres = self.dernieres(6);
        if dernieres.is_empty() {
            composants::etat_vide(
                ui,
                tr("Aucune capture pour l'instant", "No capture yet"),
                &tf!(
                    "Essayez {} pour une zone : vos captures apparaîtront ici.",
                    "Try {} for an area: your captures will show up here.",
                    self.raccourci_de(Demande::Zone)
                ),
            );
            return;
        }
        let cote = ((ui.available_width() - 5.0 * 10.0) / 6.0).clamp(110.0, 180.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for e in dernieres {
                let (r, p) = ui.allocate_painter(vec2(cote, cote * 0.68 + 22.0), Sense::click());
                let img = egui::Rect::from_min_size(r.rect.min, vec2(cote, cote * 0.68));
                p.rect_filled(img, 4.0, theme::carte());
                p.rect_stroke(
                    img,
                    4.0,
                    Stroke::new(1.0, if r.hovered() { theme::accent() } else { theme::bord_doux() }),
                    egui::StrokeKind::Inside,
                );
                if let Some(Some(t)) = self.vignettes.obtenir(&e.fichier) {
                    let s = t.resolution_vec2();
                    let k = ((img.width() - 8.0) / s.x).min((img.height() - 8.0) / s.y);
                    let rr = egui::Rect::from_center_size(img.center(), s * k);
                    p.image(t.id(), rr, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
                let nom = super::nom_fichier(&e.fichier);
                p.text(
                    egui::pos2(r.rect.left(), img.bottom() + 11.0),
                    egui::Align2::LEFT_CENTER,
                    e.date.replace('T', " "),
                    egui::FontId::proportional(12.0),
                    theme::texte_doux(),
                );
                if r.on_hover_text(&nom).clicked() {
                    self.recherche.clear();
                    self.vue = Vue::Historique;
                }
            }
        });
    }
}
