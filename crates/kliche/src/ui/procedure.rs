// SPDX-License-Identifier: AGPL-3.0-or-later
//! Page « Procédure » : mode procédure (chaque capture devient une étape), titre, étapes numérotées avec légende
//! éditable, monter / descendre / retirer, export Markdown ou HTML autonome dans le dossier des captures.

use egui::{RichText, Stroke, Ui, vec2};
use kliche_core::i18n::{self, tr};
use kliche_core::nommage;
use kliche_core::procedure::{MAX_LEGENDE, MAX_TITRE};
use kliche_core::tf;

use super::{App, Confirmation, composants, liens, theme};

enum Geste {
    Monter(usize),
    Descendre(usize),
    Retirer(usize),
}

/// Nom de fichier des exports pour un titre (`procedure_AAAA-MM-JJ` sans titre).
pub fn nom_export(titre: &str, date: &str) -> String {
    let t = titre.trim();
    if t.is_empty() {
        nommage::nettoyer(&format!("procedure_{date}"))
    } else {
        nommage::nettoyer(&kliche_core::historique::plier(t).replace(' ', "-"))
    }
}

impl App {
    pub(crate) fn page_procedure(&mut self, ui: &mut Ui) {
        composants::titre_page(
            ui,
            tr("Procédure", "Procedure"),
            tr(
                "Des étapes numérotées (image + légende) exportées en Markdown ou en page HTML autonome, à envoyer telle quelle.",
                "Numbered steps (image + caption) exported to Markdown or to a standalone HTML page, ready to send.",
            ),
        );
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui.checkbox(&mut self.procedure_active, RichText::new(tr("Mode procédure", "Procedure mode")).strong()).changed()
                    && self.procedure_active
                {
                    self.toast(
                        tr(
                            "Mode procédure : chaque capture validée devient une étape.",
                            "Procedure mode: each confirmed capture becomes a step.",
                        ),
                        false,
                    );
                }
                ui.label(
                    RichText::new(tr(
                        "chaque capture validée ajoute une étape (sinon : bouton « Ajouter à la procédure » de l'éditeur)",
                        "each confirmed capture adds a step (otherwise: the editor's “Add to procedure” button)",
                    ))
                    .color(theme::texte_doux()),
                );
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(tr("Titre", "Title"));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.procedure.titre)
                        .char_limit(MAX_TITRE)
                        .desired_width((ui.available_width() - 160.0).min(520.0))
                        .hint_text(tr("Ex. : Créer un partage SMB", "E.g.: Create an SMB share")),
                );
                if r.lost_focus() || (r.changed() && !r.has_focus()) {
                    self.sauver_procedure();
                }
                ui.label(RichText::new(&self.procedure.date).color(theme::texte_doux()));
            });
        });
        ui.add_space(12.0);

        let n = self.procedure.etapes.len();
        ui.horizontal(|ui| {
            let actif = n > 0;
            if composants::bouton_principal_si(ui, actif, tr("Exporter en HTML", "Export to HTML"))
                .on_hover_text(tr("Une seule page, images incluses, thème clair / sombre", "One page, images included, light / dark theme"))
                .clicked()
            {
                self.exporter(true);
            }
            if ui
                .add_enabled(actif, egui::Button::new(tr("Exporter en Markdown", "Export to Markdown")).min_size(vec2(0.0, 30.0)))
                .on_hover_text(tr("Fichier .md + dossier d'images", ".md file + images folder"))
                .clicked()
            {
                self.exporter(false);
            }
            if let Some(p) = self.dernier_export.clone() {
                if ui.button(tr("Ouvrir l'export", "Open the export")).on_hover_text(p.display().to_string()).clicked()
                    && let Err(e) = liens::ouvrir(&p.display().to_string())
                {
                    self.toast(tf!("{} : {e}", "{}: {e}", p.display()), true);
                }
                if ui.button(tr("Ouvrir le dossier", "Open the folder")).clicked() {
                    let d = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    if let Err(e) = liens::ouvrir(&d) {
                        self.toast(tf!("{d} : {e}", "{d}: {e}"), true);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(n > 0 || !self.procedure.titre.is_empty(), egui::Button::new(tr("Nouvelle procédure", "New procedure")))
                    .clicked()
                {
                    self.confirmation = Some(Confirmation::NouvelleProcedure);
                }
            });
        });
        ui.add_space(10.0);

        if n == 0 {
            composants::etat_vide(
                ui,
                tr("Aucune étape", "No step yet"),
                tr(
                    "Activez le mode procédure puis capturez, ou utilisez « Ajouter à la procédure » dans l'éditeur.",
                    "Turn procedure mode on then capture, or use “Add to procedure” in the editor.",
                ),
            );
            return;
        }
        let mut geste = None;
        let mut change = false;
        for i in 0..n {
            egui::Frame::new()
                .fill(theme::carte())
                .stroke(Stroke::new(1.0, theme::bord_doux()))
                .corner_radius(4.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        composants::pastille(ui, i + 1);
                        let fichier = self.procedure.etapes[i].image.clone();
                        let (r, p) = ui.allocate_painter(vec2(200.0, 120.0), egui::Sense::hover());
                        p.rect_filled(r.rect, 3.0, theme::panneau());
                        match self.vignettes.obtenir(&fichier) {
                            Some(Some(t)) => {
                                let s = t.resolution_vec2();
                                let k = (r.rect.width() / s.x).min(r.rect.height() / s.y);
                                p.image(
                                    t.id(),
                                    egui::Rect::from_center_size(r.rect.center(), s * k),
                                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                    egui::Color32::WHITE,
                                );
                            }
                            Some(None) => {
                                p.text(
                                    r.rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    tr("Fichier introuvable", "File not found"),
                                    egui::FontId::proportional(13.0),
                                    theme::erreur(),
                                );
                            }
                            None => {}
                        }
                        r.on_hover_text(fichier.display().to_string());
                        ui.vertical(|ui| {
                            ui.label(RichText::new(tf!("Étape {}", "Step {}", i + 1)).strong());
                            let largeur = (ui.available_width() - 150.0).max(200.0);
                            let r = ui.add(
                                egui::TextEdit::multiline(&mut self.procedure.etapes[i].legende)
                                    .char_limit(MAX_LEGENDE)
                                    .desired_rows(3)
                                    .desired_width(largeur)
                                    .hint_text(tr("Légende : ce qu'il faut faire à cette étape", "Caption: what to do at this step")),
                            );
                            if r.lost_focus() {
                                change = true;
                            }
                            ui.label(RichText::new(super::nom_fichier(&fichier)).size(12.0).color(theme::texte_doux()));
                        });
                        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                            if ui.add_enabled(i > 0, egui::Button::new(tr("Monter", "Move up"))).clicked() {
                                geste = Some(Geste::Monter(i));
                            }
                            if ui.add_enabled(i + 1 < n, egui::Button::new(tr("Descendre", "Move down"))).clicked() {
                                geste = Some(Geste::Descendre(i));
                            }
                            if ui.add(egui::Button::new(RichText::new(tr("Retirer", "Remove")).color(theme::erreur()))).clicked() {
                                geste = Some(Geste::Retirer(i));
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }
        match geste {
            Some(Geste::Monter(i)) => {
                self.procedure.deplacer(i, i - 1);
                change = true;
            }
            Some(Geste::Descendre(i)) => {
                self.procedure.deplacer(i, i + 1);
                change = true;
            }
            Some(Geste::Retirer(i)) => self.confirmation = Some(Confirmation::RetirerEtape(i)),
            None => {}
        }
        if change {
            self.sauver_procedure();
        }
    }

    /// Exporte la procédure dans le dossier des captures (HTML autonome ou Markdown).
    pub fn exporter(&mut self, html: bool) {
        self.sauver_procedure();
        let dossier = self.dossier_captures();
        let nom = nom_export(&self.procedure.titre, &self.procedure.date);
        let lang = i18n::lang();
        let r = if html {
            let p = dossier.join(format!("{nom}.html"));
            std::fs::create_dir_all(&dossier).map_err(|e| e.to_string()).and_then(|_| self.procedure.exporter_html(&p, lang)).map(|_| p)
        } else {
            self.procedure.exporter_markdown(&dossier, &nom, lang)
        };
        match r {
            Ok(p) => {
                self.toast(tf!("Exportée : {}", "Exported: {}", super::nom_fichier(&p)), false);
                self.dernier_export = Some(p);
            }
            Err(e) => self.toast(tf!("Export impossible : {e}", "Export failed: {e}"), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_d_export() {
        assert_eq!(nom_export("", "2026-12-28"), "procedure_2026-12-28");
        assert_eq!(nom_export("Créer un partage SMB", "x"), "creer-un-partage-smb");
        assert!(!nom_export("../../etc/passwd", "x").starts_with('.'));
        assert!(!nom_export("a/b\\c", "x").contains(['/', '\\']));
    }
}
