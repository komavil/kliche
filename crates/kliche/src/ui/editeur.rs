// SPDX-License-Identifier: AGPL-3.0-or-later
//! Éditeur d'une capture : annotations (flèche, cadre, étape numérotée, texte, flou, bandeau), masques automatiques
//! proposés par l'OCR (chacun activable), zoom, annuler / rétablir.
//!
//! L'aperçu est le **rendu même du fichier final** (`annot::rendre` : masques, flous, bandeaux puis formes) ; la
//! texture n'est refaite que lorsque le calque ou les masques changent. Pendant un tracé, la forme en cours est
//! esquissée par-dessus, puis ajoutée au calque au relâchement.

use std::sync::Arc;

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect as RectE, RichText, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use kliche_core::annot::{self, Annotation, Calque, Forme, PALETTE};
use kliche_core::i18n::tr;
use kliche_core::image::{Rect, Rgba};
use kliche_core::masque::{Genre, LigneOcr, MotOcr, Regles, Zone};
use kliche_core::nommage::Source;
use kliche_core::tf;

use super::geometrie::{Cadre, Projection, zoom_autour};
use super::{composants, theme, vignettes};
use crate::ocr_tache::Reponse;

/// Outils de l'éditeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outil {
    Selection,
    Fleche,
    Cadre,
    Etape,
    Texte,
    Flou,
    Bandeau,
}

impl Outil {
    pub const TOUS: [Outil; 7] = [Outil::Selection, Outil::Fleche, Outil::Cadre, Outil::Etape, Outil::Texte, Outil::Flou, Outil::Bandeau];

    pub fn libelle(self) -> &'static str {
        match self {
            Outil::Selection => tr("Sélection", "Select"),
            Outil::Fleche => tr("Flèche", "Arrow"),
            Outil::Cadre => tr("Cadre", "Box"),
            Outil::Etape => tr("Étape", "Step"),
            Outil::Texte => tr("Texte", "Text"),
            Outil::Flou => tr("Flou", "Blur"),
            Outil::Bandeau => tr("Bandeau", "Redact"),
        }
    }

    /// Touche qui choisit l'outil (sans modificateur, hors saisie de texte).
    pub fn touche(self) -> Key {
        match self {
            Outil::Selection => Key::V,
            Outil::Fleche => Key::A,
            Outil::Cadre => Key::R,
            Outil::Etape => Key::N,
            Outil::Texte => Key::T,
            Outil::Flou => Key::B,
            Outil::Bandeau => Key::M,
        }
    }

    pub fn aide(self) -> &'static str {
        match self {
            Outil::Selection => {
                tr("Choisir une annotation, la déplacer ; Suppr la retire", "Pick an annotation, move it; Delete removes it")
            }
            Outil::Fleche => tr("Glisser du départ vers la pointe", "Drag from the tail to the tip"),
            Outil::Cadre => tr("Glisser pour encadrer", "Drag to draw a box"),
            Outil::Etape => tr("Cliquer : numéro suivant (1, 2, 3…)", "Click: next number (1, 2, 3…)"),
            Outil::Texte => tr("Cliquer puis écrire ; Entrée valide", "Click then type; Enter confirms"),
            Outil::Flou => tr("Glisser : flou visuel (pas un masque sûr)", "Drag: visual blur (not a safe mask)"),
            Outil::Bandeau => tr("Glisser : aplat opaque, masque sûr", "Drag: opaque block, safe mask"),
        }
    }
}

/// État de la lecture du texte (masques automatiques).
#[derive(Debug, Clone, PartialEq)]
pub enum EtatOcr {
    /// Masquage automatique désactivé dans les réglages.
    Desactive,
    EnCours,
    Fait,
    SansModeles,
    Erreur(String),
}

/// Masque automatique proposé et son état (coché = recouvert).
#[derive(Debug, Clone, PartialEq)]
pub struct Masque {
    pub zone: Zone,
    pub actif: bool,
}

/// Ce que l'éditeur demande à l'appli.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Copier + enregistrer (fichier horodaté, historique).
    Valider,
    /// Valider et ajouter l'étape à la procédure.
    Procedure,
    /// Écrire l'image finale à ce chemin.
    EnregistrerSous(std::path::PathBuf),
    CopierTexte,
    /// Abandonner la capture (confirmation demandée par l'appli s'il y a des annotations).
    Annuler,
    ObtenirModeles,
    /// Relancer la lecture du texte (modèles arrivés).
    RelancerOcr,
}

/// Ce que l'appli donne à l'éditeur à chaque image.
pub struct Contexte<'a> {
    pub couleur_masque: [u8; 4],
    pub regles: &'a Regles,
    /// Téléchargement des modèles en cours : octets reçus / total.
    pub telechargement: Option<(u64, u64)>,
    pub erreur_telechargement: Option<&'a str>,
    /// Dossier proposé pour « Enregistrer sous ».
    pub dossier: &'a std::path::Path,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Geste {
    Aucun,
    Trace((f32, f32), (f32, f32)),
    Deplace(usize, (f32, f32)),
    Pan,
}

pub struct Editeur {
    pub image: Arc<Rgba>,
    pub source: Source,
    pub fenetre: String,
    pub calque: Calque,
    pub masques: Vec<Masque>,
    pub lignes: Option<Vec<LigneOcr>>,
    pub ocr: EtatOcr,
    pub ocr_id: u64,
    pub outil: Outil,
    pub couleur: [u8; 4],
    pub epaisseur: f32,
    pub selection: Option<usize>,
    texture: Option<TextureHandle>,
    version: u64,
    version_rendue: Option<u64>,
    vue: Option<Projection>,
    geste: Geste,
    texte: Option<((f32, f32), String)>,
    survol_masque: Option<usize>,
    pub chemin_sous: String,
    sous_ouvert: bool,
    centrer_au_prochain: bool,
    /// Bandeau en gras au-dessus de l'image (ex. masquage automatique non fait).
    pub avertissement: Option<String>,
}

impl Editeur {
    pub fn nouveau(image: Arc<Rgba>, source: Source, fenetre: String, ocr: EtatOcr, ocr_id: u64) -> Editeur {
        Editeur {
            image,
            source,
            fenetre,
            calque: Calque::default(),
            masques: vec![],
            lignes: None,
            ocr,
            ocr_id,
            outil: Outil::Fleche,
            couleur: PALETTE[0],
            epaisseur: 4.0,
            selection: None,
            texture: None,
            version: 0,
            version_rendue: None,
            vue: None,
            geste: Geste::Aucun,
            texte: None,
            survol_masque: None,
            chemin_sous: String::new(),
            sous_ouvert: false,
            centrer_au_prochain: false,
            avertissement: None,
        }
    }

    fn change(&mut self) {
        self.version += 1;
    }

    /// Réponse de l'OCR pour cette capture.
    pub fn recevoir_ocr(&mut self, r: Reponse, regles: &Regles) {
        match r {
            Reponse::Lignes(_, l) => {
                self.masques =
                    kliche_core::masque::zones_a_masquer(&l, regles, 3).into_iter().map(|zone| Masque { zone, actif: true }).collect();
                self.lignes = Some(l);
                self.ocr = EtatOcr::Fait;
            }
            Reponse::SansModeles(_) => self.ocr = EtatOcr::SansModeles,
            Reponse::Erreur(_, e) => self.ocr = EtatOcr::Erreur(e),
        }
        self.change();
    }

    /// Rectangles des masques cochés.
    pub fn masques_actifs(&self) -> Vec<Rect> {
        self.masques.iter().filter(|m| m.actif).map(|m| m.zone.rect).collect()
    }

    /// Texte lu, mots recouverts (masques cochés, bandeaux, flous) remplacés par `▇▇▇`.
    pub fn texte_visible(&self) -> String {
        let Some(l) = &self.lignes else { return String::new() };
        let mut cachees = self.masques_actifs();
        for a in &self.calque.items {
            if let Forme::Bandeau { rect } | Forme::Flou { rect } = a.forme {
                cachees.push(rect);
            }
        }
        let filtrees: Vec<LigneOcr> = l
            .iter()
            .map(|ligne| LigneOcr {
                mots: ligne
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
        kliche_ocr::texte(&filtrees)
    }

    /// Coche ou décoche tous les masques.
    pub fn tout_masquer(&mut self, actif: bool) {
        for m in &mut self.masques {
            m.actif = actif;
        }
        self.change();
    }

    pub fn annuler(&mut self) {
        if self.calque.annuler() {
            self.selection = None;
            self.change();
        }
    }

    pub fn retablir(&mut self) {
        if self.calque.retablir() {
            self.change();
        }
    }

    pub fn supprimer_selection(&mut self) {
        if let Some(i) = self.selection.take()
            && self.calque.supprimer(i).is_some()
        {
            self.change();
        }
    }

    /// Ajoute une annotation (bornée à l'image) et passe la version.
    pub fn ajouter(&mut self, forme: Forme) {
        self.calque.ajouter(Annotation { forme, couleur: self.couleur, epaisseur: self.epaisseur });
        self.selection = None;
        self.change();
    }

    /// Image de l'aperçu (même rendu que le fichier).
    pub fn rendu(&self, couleur_masque: [u8; 4]) -> Rgba {
        annot::rendre(&self.image, &self.calque, &self.masques_actifs(), couleur_masque)
    }

    /// Dessine l'éditeur et renvoie l'action demandée.
    pub fn afficher(&mut self, ui: &mut Ui, cx: &Contexte) -> Option<Action> {
        let mut action = None;
        if self.version_rendue != Some(self.version) || self.texture.is_none() {
            let img = self.rendu(cx.couleur_masque);
            match &mut self.texture {
                Some(t) if t.resolution() == [img.w as usize, img.h as usize] => t.set(vignettes::en_couleur(&img), TextureOptions::LINEAR),
                _ => self.texture = Some(vignettes::texture(ui.ctx(), "kliche-editeur", &img, TextureOptions::LINEAR)),
            }
            self.version_rendue = Some(self.version);
        }
        if self.chemin_sous.is_empty() {
            self.chemin_sous =
                cx.dossier.join(format!("kliche-{}.png", chrono::Local::now().format("%Y-%m-%d_%H-%M-%S"))).display().to_string();
        }

        // barre d'outils
        egui::Panel::top("editeur-outils").frame(egui::Frame::new().fill(theme::nav()).inner_margin(egui::Margin::symmetric(10, 6))).show(
            ui,
            |ui| {
                self.barre_outils(ui);
            },
        );
        if let Some(t) = &self.avertissement {
            egui::Panel::top("editeur-avertissement")
                .frame(egui::Frame::new().fill(theme::carte()).inner_margin(egui::Margin::symmetric(12, 8)))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(t).strong().size(14.0).color(theme::alerte())).wrap());
                });
        }
        // barre d'actions
        egui::Panel::bottom("editeur-actions")
            .frame(egui::Frame::new().fill(theme::nav()).inner_margin(egui::Margin::symmetric(12, 8)))
            .show(ui, |ui| {
                if let Some(a) = self.barre_actions(ui) {
                    action = Some(a);
                }
            });
        // masques
        egui::Panel::right("editeur-masques")
            .exact_size(300.0)
            .frame(egui::Frame::new().fill(theme::panneau()).inner_margin(12.0).stroke(Stroke::new(1.0, theme::bord_doux())))
            .show(ui, |ui| {
                if let Some(a) = self.panneau_masques(ui, cx) {
                    action = Some(a);
                }
            });
        // capture
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::entete())).show(ui, |ui| {
            self.toile(ui);
        });

        // raccourcis clavier (hors saisie)
        let saisie = ui.ctx().memory(|m| m.focused().is_some()) || self.texte.is_some();
        if !saisie {
            let (z, y, sup, entree, copie, echap) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::COMMAND, Key::Z),
                    i.consume_key(Modifiers::COMMAND, Key::Y) || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
                    i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                    i.key_pressed(Key::Enter),
                    i.consume_key(Modifiers::COMMAND, Key::C),
                    i.key_pressed(Key::Escape),
                )
            });
            if z {
                self.annuler();
            }
            if y {
                self.retablir();
            }
            if sup {
                self.supprimer_selection();
            }
            if entree || copie {
                action = Some(Action::Valider);
            }
            if echap {
                action = Some(Action::Annuler);
            }
            let outil = ui.input(|i| if i.modifiers.any() { None } else { Outil::TOUS.into_iter().find(|o| i.key_pressed(o.touche())) });
            if let Some(o) = outil {
                self.outil = o;
            }
        }
        action
    }

    fn barre_outils(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for o in Outil::TOUS {
                let choisi = self.outil == o;
                let (r, p) = ui.allocate_painter(vec2(34.0, 30.0), Sense::click());
                let fond = if choisi {
                    theme::choisi()
                } else if r.hovered() {
                    theme::carte_hi()
                } else {
                    Color32::TRANSPARENT
                };
                p.rect_filled(r.rect, 4.0, fond);
                if choisi {
                    p.rect_stroke(r.rect, 4.0, Stroke::new(1.5, theme::accent()), StrokeKind::Inside);
                }
                icone_outil(&p, r.rect.shrink(6.0), o, if choisi { theme::accent() } else { theme::texte() });
                let infobulle = format!("{} ({}) — {}", o.libelle(), o.touche().name(), o.aide());
                let r = r.on_hover_text(infobulle);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, choisi, o.libelle()));
                if r.clicked() {
                    self.outil = o;
                    self.selection = None;
                }
            }
            ui.separator();
            for c in PALETTE {
                let (r, p) = ui.allocate_painter(vec2(22.0, 22.0), Sense::click());
                let col = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
                p.circle_filled(r.rect.center(), 9.0, col);
                p.circle_stroke(r.rect.center(), 9.0, Stroke::new(1.0, theme::bord()));
                if self.couleur == c {
                    p.circle_stroke(r.rect.center(), 11.0, Stroke::new(2.0, theme::accent()));
                }
                if r.on_hover_text(tr("Couleur des annotations", "Annotation colour")).clicked() {
                    self.couleur = c;
                    self.appliquer_a_selection(|a| a.couleur = c);
                }
            }
            ui.separator();
            ui.label(RichText::new(tr("Épaisseur", "Width")).color(theme::texte_doux()));
            let mut e = self.epaisseur;
            if ui.add(egui::Slider::new(&mut e, 1.0..=12.0).step_by(1.0).show_value(true)).changed() {
                self.epaisseur = e;
                self.appliquer_a_selection(|a| a.epaisseur = e);
            }
            ui.separator();
            if ui.add_enabled(!self.calque.items.is_empty(), egui::Button::new(tr("Annuler", "Undo"))).on_hover_text("Ctrl+Z").clicked() {
                self.annuler();
            }
            if ui.add_enabled(self.calque.peut_retablir(), egui::Button::new(tr("Rétablir", "Redo"))).on_hover_text("Ctrl+Y").clicked() {
                self.retablir();
            }
            if ui
                .add_enabled(self.selection.is_some(), egui::Button::new(tr("Retirer", "Remove")))
                .on_hover_text(tr("Suppr", "Delete"))
                .clicked()
            {
                self.supprimer_selection();
            }
        });
    }

    /// Applique un changement de couleur ou d'épaisseur à l'annotation sélectionnée.
    fn appliquer_a_selection(&mut self, f: impl FnOnce(&mut Annotation)) {
        if let Some(a) = self.selection.and_then(|i| self.calque.items.get_mut(i)) {
            f(a);
            a.epaisseur = a.epaisseur.clamp(1.0, 40.0);
            self.change();
        }
    }

    fn barre_actions(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            let zoom = self.vue.map(|v| v.ex * ui.ctx().pixels_per_point());
            let source = match self.source {
                Source::Zone => tr("Zone", "Area"),
                Source::Fenetre => tr("Fenêtre", "Window"),
                Source::Ecran => tr("Écran", "Screen"),
                Source::Import => tr("Image", "Image"),
            };
            ui.label(RichText::new(format!("{source} · {} × {}", self.image.w, self.image.h)).color(theme::texte_doux()));
            if ui.button(tr("Ajuster", "Fit")).on_hover_text(tr("Toute l'image dans la fenêtre", "Whole image in the window")).clicked() {
                self.vue = None;
            }
            if ui
                .button("100 %")
                .on_hover_text(tr(
                    "Un pixel de l'image par pixel de l'écran ; molette : zoom",
                    "One image pixel per screen pixel; wheel: zoom",
                ))
                .clicked()
            {
                self.vue = Some(Projection {
                    origine: pos2(0.0, 0.0),
                    ex: 1.0 / ui.ctx().pixels_per_point(),
                    ey: 1.0 / ui.ctx().pixels_per_point(),
                });
                self.centrer_au_prochain = true;
            }
            if let Some(z) = zoom {
                ui.label(RichText::new(format!("{:.0} %", z * 100.0)).color(theme::texte_doux()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if composants::bouton_principal(ui, tr("Copier + enregistrer", "Copy + save"))
                    .on_hover_text(tr("Entrée ou Ctrl+C", "Enter or Ctrl+C"))
                    .clicked()
                {
                    action = Some(Action::Valider);
                }
                if composants::bouton(ui, tr("Ajouter à la procédure", "Add to procedure"))
                    .on_hover_text(tr(
                        "Enregistre la capture et l'ajoute comme étape numérotée",
                        "Saves the capture and adds it as a numbered step",
                    ))
                    .clicked()
                {
                    action = Some(Action::Procedure);
                }
                if composants::bouton(ui, tr("Enregistrer sous…", "Save as…")).clicked() {
                    self.sous_ouvert = !self.sous_ouvert;
                }
                if composants::bouton(ui, tr("Annuler", "Cancel"))
                    .on_hover_text(tr("Échap : abandonner cette capture", "Esc: discard this capture"))
                    .clicked()
                {
                    action = Some(Action::Annuler);
                }
            });
        });
        if self.sous_ouvert {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let nom = ui.label(tr("Fichier PNG (chemin absolu) :", "PNG file (absolute path):"));
                let w = (ui.available_width() - 220.0).max(200.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.chemin_sous).desired_width(w)).labelled_by(nom.id);
                let ok = ui.button(tr("Enregistrer", "Save")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                if ok {
                    let mut p = std::path::PathBuf::from(self.chemin_sous.trim());
                    if p.extension().is_none() {
                        p.set_extension("png");
                    }
                    action = Some(Action::EnregistrerSous(p));
                }
                if ui.button(tr("Fermer", "Close")).clicked() {
                    self.sous_ouvert = false;
                }
            });
        }
        action
    }

    fn panneau_masques(&mut self, ui: &mut Ui, cx: &Contexte) -> Option<Action> {
        let mut action = None;
        theme::section(ui, tr("Masques automatiques", "Automatic masks"));
        ui.add_space(4.0);
        self.survol_masque = None;
        match self.ocr.clone() {
            EtatOcr::Desactive => {
                ui.add(
                    egui::Label::new(
                        RichText::new(tr(
                            "Masquage automatique désactivé (Réglages › Masquage).",
                            "Automatic masking is off (Settings › Masking).",
                        ))
                        .color(theme::texte_doux()),
                    )
                    .wrap(),
                );
            }
            EtatOcr::EnCours => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Lecture du texte (sur ce poste)…", "Reading the text (on this computer)…"));
                });
            }
            EtatOcr::SansModeles => {
                composants::avertissement(
                    ui,
                    tr(
                        "Modèles de lecture du texte absents : aucune donnée sensible n'est repérée.",
                        "Text reading models missing: no sensitive data is detected.",
                    ),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(tr(
                            "Les modèles (12,2 Mo) se téléchargent une fois depuis ocrs-models.s3-accelerate.amazonaws.com, empreintes contrôlées. Rien n'est envoyé.",
                            "The models (12.2 MB) are downloaded once from ocrs-models.s3-accelerate.amazonaws.com, checksums verified. Nothing is sent.",
                        ))
                        .size(12.5)
                        .color(theme::texte_doux()),
                    )
                    .wrap(),
                );
                match cx.telechargement {
                    Some((recu, total)) => {
                        ui.add(egui::ProgressBar::new((recu as f32 / total.max(1) as f32).min(1.0)).show_percentage());
                    }
                    None => {
                        if composants::bouton_principal(ui, tr("Obtenir les modèles (12,2 Mo)", "Get the models (12.2 MB)")).clicked() {
                            action = Some(Action::ObtenirModeles);
                        }
                    }
                }
                if let Some(e) = cx.erreur_telechargement {
                    ui.add(egui::Label::new(RichText::new(e).color(theme::erreur())).wrap());
                }
            }
            EtatOcr::Erreur(e) => {
                ui.add(
                    egui::Label::new(
                        RichText::new(tf!("Lecture du texte impossible : {e}", "Text reading failed: {e}")).color(theme::erreur()),
                    )
                    .wrap(),
                );
                if ui.button(tr("Réessayer", "Retry")).clicked() {
                    action = Some(Action::RelancerOcr);
                }
            }
            EtatOcr::Fait => {
                if self.masques.is_empty() {
                    ui.label(RichText::new(tr("Aucune donnée sensible repérée.", "No sensitive data found.")).color(theme::ok()));
                } else {
                    let n = self.masques.iter().filter(|m| m.actif).count();
                    ui.label(tf!("{n} masque(s) sur {} proposé(s)", "{n} of {} suggested mask(s) on", self.masques.len()));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Tout masquer", "Mask all")).clicked() {
                            self.tout_masquer(true);
                        }
                        if ui.button(tr("Rien", "None")).clicked() {
                            self.tout_masquer(false);
                        }
                    });
                    ui.add_space(4.0);
                    let mut change = false;
                    egui::ScrollArea::vertical().id_salt("masques").max_height((ui.available_height() - 90.0).max(120.0)).show(ui, |ui| {
                        let mut genres: Vec<Genre> = vec![];
                        for m in &self.masques {
                            if !genres.contains(&m.zone.genre) {
                                genres.push(m.zone.genre);
                            }
                        }
                        for g in genres {
                            ui.add_space(4.0);
                            ui.label(RichText::new(g.libelle()).strong().size(13.0));
                            for (i, m) in self.masques.iter_mut().enumerate().filter(|(_, m)| m.zone.genre == g) {
                                let texte: String = m.zone.texte.chars().take(40).collect();
                                let r = ui.checkbox(&mut m.actif, RichText::new(texte).monospace().size(12.5));
                                if r.changed() {
                                    change = true;
                                }
                                if r.hovered() {
                                    self.survol_masque = Some(i);
                                }
                            }
                        }
                    });
                    if change {
                        self.change();
                    }
                }
                ui.add_space(8.0);
                if ui
                    .add_enabled(
                        self.lignes.as_ref().is_some_and(|l| !l.is_empty()),
                        egui::Button::new(tr("Copier le texte", "Copy the text")),
                    )
                    .on_hover_text(tr(
                        "Texte lu dans la capture, zones masquées remplacées par ▇▇▇",
                        "Text read from the capture, masked areas replaced by ▇▇▇",
                    ))
                    .clicked()
                {
                    action = Some(Action::CopierTexte);
                }
            }
        }
        ui.add_space(12.0);
        ui.separator();
        theme::section(ui, tr("Outil", "Tool"));
        ui.label(RichText::new(self.outil.libelle()).strong());
        ui.add(egui::Label::new(RichText::new(self.outil.aide()).size(12.5).color(theme::texte_doux())).wrap());
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Molette : zoom · bouton du milieu : déplacer la vue · Ctrl+Z / Ctrl+Y : annuler / rétablir",
                    "Wheel: zoom · middle button: pan · Ctrl+Z / Ctrl+Y: undo / redo",
                ))
                .size(12.0)
                .color(theme::texte_doux()),
            )
            .wrap(),
        );
        action
    }

    fn toile(&mut self, ui: &mut Ui) {
        let zone = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(zone, Sense::click_and_drag());
        let (w, h) = (self.image.w, self.image.h);
        let ppp = ui.ctx().pixels_per_point();
        let ajustee = Projection::ajustee(zone.shrink(16.0), w, h, 1.0 / ppp);
        let mut proj = self.vue.unwrap_or(ajustee);
        if self.centrer_au_prochain {
            let taille = vec2(w as f32 * proj.ex, h as f32 * proj.ey);
            proj.origine = if taille.x <= zone.width() && taille.y <= zone.height() {
                zone.center() - taille / 2.0
            } else {
                zone.min + vec2(8.0, 8.0)
            };
            self.vue = Some(proj);
            self.centrer_au_prochain = false;
        }
        // zoom à la molette, déplacement au bouton du milieu
        if resp.hovered() {
            let (defil, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let f = if zoom != 1.0 { zoom } else { (defil * 0.0025).exp() };
            if (f - 1.0).abs() > 1e-4
                && let Some(p) = resp.hover_pos()
            {
                proj = zoom_autour(proj, p, f, 0.02, 8.0);
                self.vue = Some(proj);
            }
        }
        if resp.dragged_by(PointerButton::Middle) {
            proj.origine += resp.drag_delta();
            self.vue = Some(proj);
            self.geste = Geste::Pan;
        }
        let painter = ui.painter_at(zone);
        let etendue = proj.etendue(w, h);
        painter.rect_filled(etendue.expand(1.0), 0.0, theme::bord());
        if let Some(t) = &self.texture {
            painter.image(t.id(), etendue, RectE::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        // masques proposés non cochés : contour pointillé ; masque survolé dans la liste : surligné
        for (i, m) in self.masques.iter().enumerate() {
            let r = proj.rect_vers_ecran(m.zone.rect);
            if self.survol_masque == Some(i) {
                painter.rect_stroke(r.expand(2.0), 2.0, Stroke::new(3.0, Color32::from_rgb(0xff, 0xd6, 0x0a)), StrokeKind::Outside);
            } else if !m.actif {
                pointilles(&painter, r, Color32::from_rgb(0xff, 0xd6, 0x0a));
            }
        }
        // sélection
        if let Some(a) = self.selection.and_then(|i| self.calque.items.get(i)) {
            let (x0, y0, x1, y1) = bornes(a);
            let r = RectE::from_min_max(proj.vers_ecran((x0, y0)), proj.vers_ecran((x1, y1))).expand(4.0);
            pointilles(&painter, r, theme::accent());
        }

        let pi = resp.hover_pos().or(resp.interact_pointer_pos()).map(|p| proj.vers_image(p));
        let dedans = |p: (f32, f32)| (p.0.clamp(0.0, w as f32), p.1.clamp(0.0, h as f32));

        // texte en cours de saisie
        if let Some((pos, mut t)) = self.texte.take() {
            let ecran = proj.vers_ecran(pos);
            let mut fini = None;
            egui::Area::new(egui::Id::unique("editeur-texte")).fixed_pos(ecran).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let r = ui.add(
                        egui::TextEdit::multiline(&mut t)
                            .desired_rows(1)
                            .desired_width(260.0)
                            .hint_text(tr("Texte… (Entrée : valider)", "Text… (Enter: confirm)")),
                    );
                    r.request_focus();
                    let (entree, maj, echap) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift, i.key_pressed(Key::Escape)));
                    if entree && !maj {
                        fini = Some(true);
                    } else if echap {
                        fini = Some(false);
                    }
                });
            });
            match fini {
                Some(true) => {
                    let propre = t.trim_end_matches('\n').trim().to_string();
                    if !propre.is_empty() {
                        self.ajouter(Forme::Texte { pos, texte: propre });
                    }
                }
                Some(false) => {}
                None => self.texte = Some((pos, t)),
            }
        }

        // gestes de l'outil
        if resp.drag_started_by(PointerButton::Primary)
            && let Some(p) = super::surcouche::ui_appui(&resp).map(|p| dedans(proj.vers_image(p)))
        {
            self.geste = match self.outil {
                Outil::Selection => match self.calque.sous(p) {
                    Some(i) => {
                        self.selection = Some(i);
                        Geste::Deplace(i, p)
                    }
                    None => {
                        self.selection = None;
                        Geste::Aucun
                    }
                },
                Outil::Fleche | Outil::Cadre | Outil::Flou | Outil::Bandeau => Geste::Trace(p, p),
                Outil::Etape | Outil::Texte => Geste::Aucun,
            };
        }
        if resp.dragged_by(PointerButton::Primary)
            && let Some(p) = pi.map(dedans)
        {
            match self.geste {
                Geste::Trace(a, _) => self.geste = Geste::Trace(a, p),
                Geste::Deplace(i, avant) => {
                    if let Some(a) = self.calque.items.get_mut(i) {
                        deplacer(&mut a.forme, (p.0 - avant.0, p.1 - avant.1));
                        self.geste = Geste::Deplace(i, p);
                        self.change();
                    }
                }
                _ => {}
            }
        }
        if resp.drag_stopped() {
            if let Geste::Trace(a, b) = self.geste {
                let c = Cadre::entre(a, b);
                match self.outil {
                    Outil::Fleche if ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() >= 6.0 => {
                        self.ajouter(Forme::Fleche { de: a, a: b })
                    }
                    Outil::Cadre | Outil::Flou | Outil::Bandeau => {
                        if let Some(rect) = c.vers_rect(w, h).filter(|r| r.w >= 3 && r.h >= 3) {
                            self.ajouter(match self.outil {
                                Outil::Cadre => Forme::Cadre { rect },
                                Outil::Flou => Forme::Flou { rect },
                                _ => Forme::Bandeau { rect },
                            });
                        }
                    }
                    _ => {}
                }
            }
            self.geste = Geste::Aucun;
        }
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos().map(|p| proj.vers_image(p))
            && p.0 >= 0.0
            && p.1 >= 0.0
            && p.0 < w as f32
            && p.1 < h as f32
        {
            match self.outil {
                Outil::Etape => {
                    self.calque.ajouter_etape(p, self.couleur, self.epaisseur);
                    self.selection = None;
                    self.change();
                }
                Outil::Texte => self.texte = Some((p, String::new())),
                Outil::Selection => self.selection = self.calque.sous(p),
                _ => {}
            }
        }

        // esquisse de la forme en cours (le rendu exact arrive au relâchement)
        if let Geste::Trace(a, b) = self.geste {
            let col = Color32::from_rgba_unmultiplied(self.couleur[0], self.couleur[1], self.couleur[2], 255);
            let ep = (self.epaisseur * proj.ex).max(1.0);
            let (pa, pb) = (proj.vers_ecran(a), proj.vers_ecran(b));
            match self.outil {
                Outil::Fleche => {
                    painter.line_segment([pa, pb], Stroke::new(ep, col));
                    let d = (pb - pa).normalized();
                    let n = vec2(-d.y, d.x);
                    let tete = (self.epaisseur * 4.0 + 8.0) * proj.ex;
                    painter.add(Shape::convex_polygon(
                        vec![pb, pb - d * tete + n * tete * 0.55, pb - d * tete - n * tete * 0.55],
                        col,
                        Stroke::NONE,
                    ));
                }
                Outil::Cadre => {
                    painter.rect_stroke(RectE::from_two_pos(pa, pb), 0.0, Stroke::new(ep, col), StrokeKind::Middle);
                }
                Outil::Bandeau => {
                    painter.rect_filled(RectE::from_two_pos(pa, pb), 0.0, col);
                }
                Outil::Flou => {
                    painter.rect_filled(RectE::from_two_pos(pa, pb), 0.0, Color32::from_white_alpha(70));
                    pointilles(&painter, RectE::from_two_pos(pa, pb), theme::accent());
                }
                _ => {}
            }
        }
        // aperçu du numéro suivant sous le pointeur
        if self.outil == Outil::Etape
            && self.geste == Geste::Aucun
            && let Some(p) = resp.hover_pos()
        {
            let col = Color32::from_rgba_unmultiplied(self.couleur[0], self.couleur[1], self.couleur[2], 150);
            let r = annot::rayon_etape(self.epaisseur) * proj.ex;
            painter.circle_filled(p, r, col);
            painter.text(
                p,
                Align2::CENTER_CENTER,
                self.calque.prochain_numero().to_string(),
                FontId::proportional((r * 1.1).max(12.0)),
                Color32::WHITE,
            );
        }

        let icone = match self.outil {
            _ if self.geste == Geste::Pan => CursorIcon::Grabbing,
            Outil::Selection => match pi.and_then(|p| self.calque.sous(p)) {
                Some(_) => CursorIcon::Move,
                None => CursorIcon::Default,
            },
            Outil::Texte => CursorIcon::Text,
            _ => CursorIcon::Crosshair,
        };
        if resp.hovered() {
            ui.ctx().set_cursor_icon(icone);
        }
    }
}

/// Bornes d'une annotation (pixels de l'image), pour la montrer sélectionnée.
fn bornes(a: &Annotation) -> (f32, f32, f32, f32) {
    match &a.forme {
        Forme::Fleche { de, a: b } => (de.0.min(b.0), de.1.min(b.1), de.0.max(b.0), de.1.max(b.1)),
        Forme::Cadre { rect } | Forme::Flou { rect } | Forme::Bandeau { rect } => {
            (rect.x as f32, rect.y as f32, rect.right() as f32, rect.bottom() as f32)
        }
        Forme::Etape { centre, .. } => {
            let r = annot::rayon_etape(a.epaisseur);
            (centre.0 - r, centre.1 - r, centre.0 + r, centre.1 + r)
        }
        Forme::Texte { pos, texte } => {
            let (w, h) = annot::taille_texte(texte, annot::taille_police(a.epaisseur));
            (pos.0, pos.1, pos.0 + w, pos.1 + h)
        }
    }
}

/// Déplace une forme de `d` pixels.
fn deplacer(f: &mut Forme, d: (f32, f32)) {
    let dr = |r: &mut Rect| {
        r.x += d.0.round() as i32;
        r.y += d.1.round() as i32;
    };
    match f {
        Forme::Fleche { de, a } => {
            *de = (de.0 + d.0, de.1 + d.1);
            *a = (a.0 + d.0, a.1 + d.1);
        }
        Forme::Cadre { rect } | Forme::Flou { rect } | Forme::Bandeau { rect } => dr(rect),
        Forme::Etape { centre, .. } => *centre = (centre.0 + d.0, centre.1 + d.1),
        Forme::Texte { pos, .. } => *pos = (pos.0 + d.0, pos.1 + d.1),
    }
}

/// Rectangle en pointillés.
fn pointilles(p: &egui::Painter, r: RectE, c: Color32) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(Shape::dashed_line(&pts, Stroke::new(1.5, c), 5.0, 4.0));
}

/// Icône d'un outil.
fn icone_outil(p: &egui::Painter, r: RectE, o: Outil, c: Color32) {
    let s = r.width() / 24.0;
    let q = |x: f32, y: f32| pos2(r.min.x + x * s, r.min.y + y * s);
    let st = Stroke::new(1.8 * s.max(0.8), c);
    match o {
        Outil::Selection => {
            p.add(Shape::convex_polygon(vec![q(5.0, 3.0), q(19.0, 13.0), q(12.5, 14.0), q(9.0, 20.5)], Color32::TRANSPARENT, st));
        }
        Outil::Fleche => {
            p.line_segment([q(4.0, 20.0), q(16.5, 7.5)], st);
            p.add(Shape::convex_polygon(vec![q(20.0, 4.0), q(18.5, 12.5), q(11.5, 5.5)], c, Stroke::NONE));
        }
        Outil::Cadre => {
            p.rect_stroke(RectE::from_min_max(q(3.5, 5.5), q(20.5, 18.5)), 1.0, st, StrokeKind::Middle);
        }
        Outil::Etape => {
            p.circle_filled(q(12.0, 12.0), 9.0 * s, c);
            p.text(
                q(12.0, 12.2),
                Align2::CENTER_CENTER,
                "1",
                FontId::proportional(13.0 * s.max(0.8)),
                if c == theme::accent() { theme::nav() } else { theme::panneau() },
            );
        }
        Outil::Texte => {
            p.line_segment([q(5.0, 5.0), q(19.0, 5.0)], st);
            p.line_segment([q(12.0, 5.0), q(12.0, 20.0)], st);
            p.line_segment([q(9.0, 20.0), q(15.0, 20.0)], st);
        }
        Outil::Flou => {
            for (k, x) in [5.0f32, 9.0, 13.0, 17.0].iter().enumerate() {
                for (m, y) in [5.0f32, 9.0, 13.0, 17.0].iter().enumerate() {
                    let a = if (k + m) % 2 == 0 { 1.0 } else { 0.4 };
                    p.rect_filled(RectE::from_min_size(q(*x, *y), vec2(3.6 * s, 3.6 * s)), 0.5, c.gamma_multiply(a));
                }
            }
        }
        Outil::Bandeau => {
            p.rect_filled(RectE::from_min_max(q(3.0, 8.5), q(21.0, 15.5)), 1.0, c);
            p.line_segment([q(3.0, 5.0), q(14.0, 5.0)], Stroke::new(st.width * 0.7, c.gamma_multiply(0.6)));
            p.line_segment([q(3.0, 19.0), q(17.0, 19.0)], Stroke::new(st.width * 0.7, c.gamma_multiply(0.6)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editeur() -> Editeur {
        Editeur::nouveau(Arc::new(Rgba::new(200, 100, [255; 4])), Source::Zone, String::new(), EtatOcr::EnCours, 3)
    }

    fn mot(t: &str, x: i32) -> MotOcr {
        MotOcr { texte: t.into(), rect: Rect::new(x, 10, 40, 12) }
    }

    #[test]
    fn masques_de_l_ocr_et_texte_visible() {
        let mut e = editeur();
        let l = vec![LigneOcr { mots: vec![mot("serveur", 0), mot("192.0.2.10", 50), mot("ok", 100)] }];
        e.recevoir_ocr(Reponse::Lignes(3, l), &Regles::default());
        assert_eq!(e.ocr, EtatOcr::Fait);
        assert_eq!(e.masques.len(), 1);
        assert_eq!(e.masques[0].zone.genre, Genre::Ipv4);
        assert_eq!(e.masques_actifs().len(), 1);
        assert_eq!(e.texte_visible(), "serveur ▇▇▇ ok");
        // masque décoché : le texte réapparaît ; bandeau manuel : caché
        e.tout_masquer(false);
        assert!(e.masques_actifs().is_empty());
        assert_eq!(e.texte_visible(), "serveur 192.0.2.10 ok");
        e.ajouter(Forme::Bandeau { rect: Rect::new(100, 10, 10, 10) });
        assert_eq!(e.texte_visible(), "serveur 192.0.2.10 ▇▇▇");
        // le rendu recouvre le masque coché d'un aplat opaque
        e.tout_masquer(true);
        let r = e.rendu([17, 17, 17, 255]);
        let z = e.masques[0].zone.rect;
        assert_eq!(r.pixel((z.x + 2) as u32, (z.y + 2) as u32), [17, 17, 17, 255]);
    }

    #[test]
    fn sans_modeles_et_erreur() {
        let mut e = editeur();
        e.recevoir_ocr(Reponse::SansModeles(3), &Regles::default());
        assert_eq!(e.ocr, EtatOcr::SansModeles);
        e.recevoir_ocr(Reponse::Erreur(3, "x".into()), &Regles::default());
        assert_eq!(e.ocr, EtatOcr::Erreur("x".into()));
        assert_eq!(e.texte_visible(), "");
    }

    #[test]
    fn annuler_retablir_supprimer_et_deplacer() {
        let mut e = editeur();
        e.ajouter(Forme::Cadre { rect: Rect::new(10, 10, 20, 20) });
        e.calque.ajouter_etape((50.0, 50.0), PALETTE[0], 4.0);
        e.calque.ajouter_etape((80.0, 50.0), PALETTE[0], 4.0);
        assert_eq!(e.calque.items.len(), 3);
        e.annuler();
        assert_eq!(e.calque.items.len(), 2);
        e.retablir();
        assert_eq!(e.calque.items.len(), 3);
        e.selection = Some(1);
        e.supprimer_selection();
        assert!(matches!(e.calque.items[1].forme, Forme::Etape { numero: 1, .. }), "renumérotée");
        let mut f = Forme::Cadre { rect: Rect::new(10, 10, 20, 20) };
        deplacer(&mut f, (5.4, -3.0));
        assert_eq!(f, Forme::Cadre { rect: Rect::new(15, 7, 20, 20) });
        let mut f = Forme::Fleche { de: (0.0, 0.0), a: (10.0, 10.0) };
        deplacer(&mut f, (1.0, 2.0));
        assert_eq!(f, Forme::Fleche { de: (1.0, 2.0), a: (11.0, 12.0) });
        let a = Annotation { forme: Forme::Etape { centre: (50.0, 50.0), numero: 1 }, couleur: PALETTE[0], epaisseur: 4.0 };
        let (x0, _, x1, _) = bornes(&a);
        assert_eq!(x1 - x0, 2.0 * annot::rayon_etape(4.0));
    }

    #[test]
    fn touches_des_outils_distinctes() {
        for (i, a) in Outil::TOUS.iter().enumerate() {
            for b in &Outil::TOUS[i + 1..] {
                assert_ne!(a.touche(), b.touche(), "{a:?} {b:?}");
            }
        }
    }
}
