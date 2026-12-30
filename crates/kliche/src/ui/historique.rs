// SPDX-License-Identifier: AGPL-3.0-or-later
//! Page « Historique » : grille de vignettes, recherche (texte lu, nom, fenêtre, `source:`, `date:`), ouvrir,
//! annoter à nouveau, copier, ouvrir le dossier, retirer (avec confirmation qui rappelle le nom du fichier).

use std::sync::Arc;

use egui::{RichText, Stroke, Ui, vec2};
use kliche_core::historique::Entree;
use kliche_core::i18n::tr;
use kliche_core::image::Rgba;
use kliche_core::nommage::Source;
use kliche_core::tf;

use super::composants;
use super::editeur::{Editeur, EtatOcr};
use super::{App, Confirmation, Vue, garde, liens, theme};

/// Nombre de captures montrées au plus.
const MAX_MONTREES: usize = 200;

/// Libellé d'une source.
pub fn libelle_source(s: Source) -> &'static str {
    match s {
        Source::Zone => tr("zone", "area"),
        Source::Fenetre => tr("fenêtre", "window"),
        Source::Ecran => tr("écran", "screen"),
        Source::Import => tr("image", "image"),
    }
}

enum Geste {
    Ouvrir(Entree),
    Annoter(Entree),
    Copier(Entree),
    Dossier,
    Retirer(Entree),
}

impl App {
    pub(crate) fn page_historique(&mut self, ui: &mut Ui) {
        composants::titre_page(
            ui,
            tr("Historique", "History"),
            tr(
                "Chaque capture enregistrée, avec le texte lu dedans (zones masquées jamais gardées).",
                "Every saved capture, with the text read in it (masked areas never kept).",
            ),
        );
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.recherche)
                    .desired_width((ui.available_width() - 120.0).min(560.0))
                    .hint_text(tr("Mots, source:zone|fenetre|ecran, date:2026-12", "Words, source:area|window|screen, date:2026-12")),
            );
            if r.changed() {
                self.oublier_cache_historique();
            }
            if !self.recherche.is_empty() && ui.button(tr("Effacer", "Clear")).clicked() {
                self.recherche.clear();
            }
        });
        ui.label(
            RichText::new(tr(
                "Recherche sans accents ni casse ; tous les mots doivent être présents. Exemples : « erreur source:fenetre », « date:2026-12-28 ».",
                "Search ignores accents and case; every word must match. Examples: “error source:window”, “date:2026-12-28”.",
            ))
            .size(12.0)
            .color(theme::texte_doux()),
        );
        ui.add_space(10.0);

        let entrees = self.entrees(MAX_MONTREES);
        if entrees.is_empty() {
            if self.recherche.trim().is_empty() {
                composants::etat_vide(
                    ui,
                    tr("Historique vide", "Empty history"),
                    tr("Les captures enregistrées apparaîtront ici.", "Saved captures will show up here."),
                );
            } else {
                composants::etat_vide(
                    ui,
                    tr("Aucun résultat", "No result"),
                    &tf!("Rien ne correspond à « {} ».", "Nothing matches “{}”.", self.recherche.trim()),
                );
            }
            return;
        }
        ui.label(RichText::new(tf!("{} capture(s)", "{} capture(s)", entrees.len())).color(theme::texte_doux()));
        ui.add_space(4.0);

        let ecart = 12.0;
        let largeur = ui.available_width();
        let min_carte = 230.0;
        let n = ((largeur + ecart) / (min_carte + ecart)).floor().max(1.0) as usize;
        let w = ((largeur - ecart * (n as f32 - 1.0)) / n as f32).floor();
        let mut geste = None;
        for ligne in entrees.chunks(n) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = ecart;
                for e in ligne {
                    ui.allocate_ui_with_layout(vec2(w, 260.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(w);
                        if let Some(g) = self.carte_entree(ui, e, w) {
                            geste = Some(g);
                        }
                    });
                }
            });
            ui.add_space(ecart);
        }
        if let Some(g) = geste {
            self.geste_historique(g);
        }
    }

    fn carte_entree(&mut self, ui: &mut Ui, e: &Entree, w: f32) -> Option<Geste> {
        let mut geste = None;
        egui::Frame::new().fill(theme::carte()).stroke(Stroke::new(1.0, theme::bord_doux())).corner_radius(4.0).inner_margin(8.0).show(
            ui,
            |ui| {
                ui.set_width(w - 18.0);
                let hauteur = (w - 18.0) * 0.56;
                let (r, p) = ui.allocate_painter(vec2(w - 18.0, hauteur), egui::Sense::click());
                p.rect_filled(r.rect, 3.0, theme::panneau());
                match self.vignettes.obtenir(&e.fichier) {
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
                    None => {
                        p.text(r.rect.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(16.0), theme::texte_doux());
                    }
                }
                if r.on_hover_text(tr("Double-clic : ouvrir l'image", "Double-click: open the image")).double_clicked() {
                    geste = Some(Geste::Ouvrir(e.clone()));
                }
                ui.add_space(4.0);
                let nom = super::nom_fichier(&e.fichier);
                ui.add(egui::Label::new(RichText::new(&nom).strong().size(13.0)).truncate()).on_hover_text(e.fichier.display().to_string());
                let mut details = format!("{} · {} · {} × {}", e.date.replace('T', " "), libelle_source(e.source), e.largeur, e.hauteur);
                if e.masques > 0 {
                    details.push_str(&tf!(" · {} masque(s)", " · {} mask(s)", e.masques));
                }
                ui.label(RichText::new(details).size(12.0).color(theme::texte_doux()));
                if !e.fenetre.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&e.fenetre).size(12.0).color(theme::texte_doux())).truncate());
                }
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.small_button(tr("Ouvrir", "Open")).clicked() {
                        geste = Some(Geste::Ouvrir(e.clone()));
                    }
                    if ui
                        .small_button(tr("Annoter", "Annotate"))
                        .on_hover_text(tr("Ouvrir dans l'éditeur (nouvelle capture)", "Open in the editor (new capture)"))
                        .clicked()
                    {
                        geste = Some(Geste::Annoter(e.clone()));
                    }
                    if ui
                        .small_button(tr("Copier", "Copy"))
                        .on_hover_text(tr("Copier l'image dans le presse-papiers", "Copy the image to the clipboard"))
                        .clicked()
                    {
                        geste = Some(Geste::Copier(e.clone()));
                    }
                    if ui.small_button(tr("Dossier", "Folder")).clicked() {
                        geste = Some(Geste::Dossier);
                    }
                    let b = egui::Button::new(RichText::new(tr("Retirer", "Remove")).size(12.0).color(theme::erreur())).small();
                    if ui.add(b).clicked() {
                        geste = Some(Geste::Retirer(e.clone()));
                    }
                });
            },
        );
        geste
    }

    fn geste_historique(&mut self, g: Geste) {
        match g {
            // seulement un .png ordinaire sous le dossier des captures (l'historique est un fichier modifiable)
            Geste::Ouvrir(e) => match garde::fichier_capture(&e.fichier, &self.dossier_captures()) {
                Ok(f) => {
                    if let Err(err) = liens::ouvrir(&f.display().to_string()) {
                        self.toast(tf!("{} : {err}", "{}: {err}", f.display()), true);
                    }
                }
                Err(err) => self.toast(err, true),
            },
            // le dossier des captures, jamais un dossier lu dans l'historique
            Geste::Dossier => {
                let d = self.dossier_captures();
                if let Err(err) = liens::ouvrir(&d.display().to_string()) {
                    self.toast(tf!("{} : {err}", "{}: {err}", d.display()), true);
                }
            }
            Geste::Copier(e) => match lire(&e, &self.dossier_captures()) {
                Ok(img) => match self.copier_image(&img) {
                    Ok(()) => self.toast(tf!("Copiée : {}", "Copied: {}", super::nom_fichier(&e.fichier)), false),
                    Err(err) => self.toast(err, true),
                },
                Err(err) => self.toast(err, true),
            },
            Geste::Annoter(e) => {
                if self.editeur.as_ref().is_some_and(|ed| !ed.calque.items.is_empty()) {
                    self.vue = Vue::Editeur;
                    self.toast(
                        tr(
                            "Terminez ou annulez d'abord la capture ouverte dans l'éditeur.",
                            "First finish or cancel the capture open in the editor.",
                        ),
                        true,
                    );
                    return;
                }
                match lire(&e, &self.dossier_captures()) {
                    Ok(img) => {
                        // image déjà masquée et annotée : pas de nouvelle lecture du texte
                        self.editeur = Some(Editeur::nouveau(Arc::new(img), Source::Import, e.fenetre.clone(), EtatOcr::Desactive, 0));
                        self.vue = Vue::Editeur;
                    }
                    Err(err) => self.toast(err, true),
                }
            }
            Geste::Retirer(e) => {
                self.confirmation =
                    Some(Confirmation::RetirerEntree { id: e.id.clone(), fichier: e.fichier.clone(), supprimer_fichier: true });
            }
        }
    }
}

fn lire(e: &Entree, dossier: &std::path::Path) -> Result<Rgba, String> {
    let f = garde::fichier_capture(&e.fichier, dossier)?;
    let b = std::fs::read(&f).map_err(|err| format!("{} : {err}", e.fichier.display()))?;
    Rgba::from_png(&b).map_err(|err| format!("{} : {err}", e.fichier.display()))
}
