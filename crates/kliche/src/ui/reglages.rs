// SPDX-License-Identifier: AGPL-3.0-or-later
//! Page « Administration › Réglages », un onglet par fonction : Général, Raccourcis, Masquage, Historique.
//! Chaque changement est enregistré tout de suite (fichier `reglages.json`).

use egui::{RichText, Ui, vec2};
use kliche_capture::Affichage;
use kliche_core::i18n::tr;
use kliche_core::masque::Genre;
use kliche_core::nommage::{self, Source};
use kliche_core::tf;

use super::{App, Confirmation, Onglet, composants, liens, theme};
use crate::demande::Demande;

/// Libellé d'une demande.
pub fn libelle_demande(d: Demande) -> &'static str {
    match d {
        Demande::Zone => tr("Zone", "Area"),
        Demande::Fenetre => tr("Fenêtre", "Window"),
        Demande::Ecran => tr("Écran", "Screen"),
        Demande::MemeZone => tr("Même zone", "Same area"),
        Demande::Ouvrir => tr("Ouvrir kliche", "Open kliche"),
    }
}

impl App {
    pub(crate) fn page_reglages(&mut self, ui: &mut Ui) {
        composants::titre_page(ui, tr("Réglages", "Settings"), tr("Enregistrés dès qu'ils changent.", "Saved as soon as they change."));
        ui.horizontal(|ui| {
            for (o, t) in [
                (Onglet::General, tr("Général", "General")),
                (Onglet::Raccourcis, tr("Raccourcis", "Shortcuts")),
                (Onglet::Masquage, tr("Masquage", "Masking")),
                (Onglet::Historique, tr("Historique", "History")),
            ] {
                let choisi = self.onglet == o;
                let r = ui.add(
                    egui::Button::new(RichText::new(t).size(14.0).color(if choisi { theme::texte() } else { theme::texte_doux() }))
                        .frame(false)
                        .min_size(vec2(0.0, 30.0)),
                );
                if choisi {
                    let rr = r.rect;
                    ui.painter().line_segment([rr.left_bottom(), rr.right_bottom()], egui::Stroke::new(2.5, theme::accent()));
                }
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, choisi, t));
                if r.clicked() {
                    self.onglet = o;
                }
                ui.add_space(8.0);
            }
        });
        ui.separator();
        ui.add_space(8.0);
        match self.onglet {
            Onglet::General => self.onglet_general(ui),
            Onglet::Raccourcis => self.onglet_raccourcis(ui),
            Onglet::Masquage => self.onglet_masquage(ui),
            Onglet::Historique => self.onglet_historique(ui),
        }
    }

    fn onglet_general(&mut self, ui: &mut Ui) {
        let mut change = false;
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, tr("Dossier des captures", "Captures folder"));
            let defaut = self.reglages.dossier_captures(self.chemins.images.as_deref(), &self.chemins.donnees);
            let mut texte = self.reglages.dossier.display().to_string();
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut texte)
                        .desired_width((ui.available_width() - 260.0).max(240.0))
                        .hint_text(defaut.display().to_string()),
                );
                if r.changed() {
                    let p = std::path::PathBuf::from(texte.trim());
                    // un dossier relatif serait imprévisible : vide = dossier par défaut
                    self.reglages.dossier = if p.is_absolute() { p } else { std::path::PathBuf::new() };
                    change = true;
                }
                if ui.button(tr("Ouvrir le dossier", "Open the folder")).clicked() {
                    let d = self.dossier_captures();
                    let _ = std::fs::create_dir_all(&d);
                    if let Err(e) = liens::ouvrir(&d.display().to_string()) {
                        self.toast(tf!("{} : {e}", "{}: {e}", d.display()), true);
                    }
                }
            });
            ui.label(
                RichText::new(tf!("Vide : {}. Chemin absolu seulement.", "Empty: {}. Absolute path only.", defaut.display()))
                    .size(12.0)
                    .color(theme::texte_doux()),
            );
            ui.add_space(10.0);
            theme::section(ui, tr("Nom des fichiers", "File names"));
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.reglages.modele_nom)
                        .char_limit(120)
                        .desired_width(320.0)
                        .hint_text(nommage::MODELE_DEFAUT),
                );
                if r.changed() {
                    change = true;
                }
                if ui.button(tr("Par défaut", "Default")).clicked() {
                    self.reglages.modele_nom = nommage::MODELE_DEFAUT.into();
                    change = true;
                }
            });
            let apercu = nommage::appliquer_modele(&self.reglages.modele_nom, chrono::Local::now().naive_local(), Source::Zone);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Aperçu :", "Preview:")).color(theme::texte_doux()));
                ui.label(RichText::new(format!("{apercu}.png")).monospace().color(theme::accent()));
            });
            ui.label(
                RichText::new(tr(
                    "%Y %m %d %H %M %S : date et heure · %f : millisecondes · %s : source (zone, fenetre, ecran). Jamais d'écrasement : -2, -3… si le nom existe.",
                    "%Y %m %d %H %M %S: date and time · %f: milliseconds · %s: source (zone, fenetre, ecran). Never overwritten: -2, -3… if the name exists.",
                ))
                .size(12.0)
                .color(theme::texte_doux()),
            );
            ui.add_space(10.0);
            theme::section(ui, tr("Après la capture", "After the capture"));
            change |= ui
                .checkbox(&mut self.reglages.presse_papiers, tr("Copier l'image dans le presse-papiers", "Copy the image to the clipboard"))
                .changed();
            change |= ui
                .checkbox(
                    &mut self.reglages.enregistrer,
                    tr("Enregistrer le fichier, sans aucune question", "Save the file, no questions asked"),
                )
                .changed();
            change |= ui
                .checkbox(
                    &mut self.reglages.ouvrir_editeur,
                    tr(
                        "Ouvrir l'éditeur d'annotations (sinon : mode express, copie + fichier aussitôt)",
                        "Open the annotation editor (otherwise: express mode, copy + file at once)",
                    ),
                )
                .changed();
            if !self.reglages.enregistrer && !self.reglages.presse_papiers {
                composants::avertissement(
                    ui,
                    tr(
                        "Ni copie ni fichier : une capture validée ne sera gardée nulle part.",
                        "No copy nor file: a confirmed capture will be kept nowhere.",
                    ),
                );
            }
        });
        if change {
            self.reglages.controler();
            self.sauver_reglages();
            self.oublier_cache_historique();
        }
    }

    fn onglet_raccourcis(&mut self, ui: &mut Ui) {
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.affichage == Affichage::Wayland {
                theme::section(ui, tr("Wayland : raccourcis du bureau", "Wayland: desktop shortcuts"));
                if let Some(r) = &self.raccourcis_indispo {
                    ui.add(egui::Label::new(RichText::new(r).strong().color(theme::alerte())).wrap());
                }
                ui.add(
                    egui::Label::new(tr(
                        "GNOME : Paramètres › Clavier › Raccourcis personnalisés. KDE : Configuration › Raccourcis › Ajouter une commande. Si kliche tourne déjà, la demande lui est transmise aussitôt.",
                        "GNOME: Settings › Keyboard › Custom Shortcuts. KDE: System Settings › Shortcuts › Add Command. If kliche is already running, the request is handed to it at once.",
                    ))
                    .wrap(),
                );
                ui.add_space(6.0);
                egui::Grid::new("cmd-wayland").num_columns(3).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                    for (d, cmd) in [
                        (Demande::Zone, "kliche --zone"),
                        (Demande::Fenetre, "kliche --fenetre"),
                        (Demande::Ecran, "kliche --ecran"),
                        (Demande::MemeZone, "kliche --meme-zone"),
                    ] {
                        ui.label(libelle_demande(d));
                        ui.label(RichText::new(cmd).monospace());
                        if ui.small_button(tr("Copier", "Copy")).clicked() {
                            ui.ctx().copy_text(cmd.into());
                            self.toast(tf!("Commande copiée : {cmd}", "Command copied: {cmd}"), false);
                        }
                        ui.end_row();
                    }
                });
                return;
            }
            theme::section(ui, tr("Raccourcis globaux", "Global shortcuts"));
            ui.label(
                RichText::new(tr(
                    "Format : Ctrl+Shift+1, Alt+PrintScreen, Super+Shift+S… (modificateurs Ctrl, Alt, Shift, Super). Vide = aucun raccourci.",
                    "Format: Ctrl+Shift+1, Alt+PrintScreen, Super+Shift+S… (modifiers Ctrl, Alt, Shift, Super). Empty = no shortcut.",
                ))
                .size(12.5)
                .color(theme::texte_doux()),
            );
            ui.add_space(6.0);
            let mut change = false;
            egui::Grid::new("raccourcis").num_columns(3).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                let r = &mut self.reglages.raccourcis;
                for (d, champ) in [
                    (Demande::Zone, &mut r.zone),
                    (Demande::Fenetre, &mut r.fenetre),
                    (Demande::Ecran, &mut r.ecran),
                    (Demande::MemeZone, &mut r.meme_zone),
                ] {
                    let nom = ui.label(libelle_demande(d));
                    if ui
                        .add(egui::TextEdit::singleline(champ).char_limit(60).desired_width(200.0).font(egui::TextStyle::Monospace))
                        .labelled_by(nom.id)
                        .changed()
                    {
                        change = true;
                    }
                    match self.erreurs_raccourcis.iter().find(|(e, _)| *e == d) {
                        Some((_, err)) => ui.label(RichText::new(tf!("refusé : {err}", "refused: {err}")).color(theme::erreur())),
                        None => ui.label(""),
                    };
                    ui.end_row();
                }
            });
            if change {
                self.sauver_reglages();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if composants::bouton_principal(ui, tr("Appliquer les raccourcis", "Apply the shortcuts")).clicked() {
                    self.poser_raccourcis();
                    if self.erreurs_raccourcis.is_empty() && self.raccourcis_indispo.is_none() {
                        self.toast(tr("Raccourcis posés", "Shortcuts set"), false);
                    }
                }
                if ui.button(tr("Valeurs par défaut", "Defaults")).clicked() {
                    self.reglages.raccourcis = Default::default();
                    self.sauver_reglages();
                    self.poser_raccourcis();
                }
            });
            if let Some(r) = &self.raccourcis_indispo {
                ui.add(egui::Label::new(RichText::new(r).color(theme::erreur())).wrap());
            }
        });
    }

    fn onglet_masquage(&mut self, ui: &mut Ui) {
        let mut change = false;
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            change |= ui
                .checkbox(
                    &mut self.reglages.masquage_auto,
                    RichText::new(tr("Proposer les masques automatiques à chaque capture", "Suggest automatic masks on every capture"))
                        .strong(),
                )
                .changed();
            ui.label(
                RichText::new(tr(
                    "Le texte est lu sur ce poste ; chaque donnée repérée est recouverte d'un aplat opaque (rien ne reste de l'original), décochable dans l'éditeur.",
                    "The text is read on this computer; each detected item is covered by an opaque block (nothing of the original remains), and can be unticked in the editor.",
                ))
                .size(12.5)
                .color(theme::texte_doux()),
            );
            ui.add_space(8.0);
            theme::section(ui, tr("Données repérées", "Detected data"));
            let r = &mut self.reglages.regles;
            egui::Grid::new("regles").num_columns(2).spacing(vec2(24.0, 4.0)).show(ui, |ui| {
                let mut cases = [
                    (&mut r.ipv4, Genre::Ipv4),
                    (&mut r.ipv6, Genre::Ipv6),
                    (&mut r.mac, Genre::Mac),
                    (&mut r.email, Genre::Email),
                    (&mut r.jetons, Genre::Jeton),
                    (&mut r.secrets, Genre::Secret),
                    (&mut r.entropie, Genre::Entropie),
                ];
                for (k, (v, g)) in cases.iter_mut().enumerate() {
                    change |= ui.checkbox(v, g.libelle()).changed();
                    if k % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(8.0);
            theme::section(ui, tr("Hôtes et mots à masquer", "Hosts and words to mask"));
            let mut texte = self.reglages.regles.liste.join("\n");
            if ui
                .add(
                    egui::TextEdit::multiline(&mut texte)
                        .desired_rows(4)
                        .desired_width(420.0)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("srv-01\n*.exemple.fr"),
                )
                .changed()
            {
                self.reglages.regles.liste = texte.lines().map(String::from).collect();
                change = true;
            }
            ui.label(
                RichText::new(tr(
                    "Un par ligne. *.exemple.fr : le domaine et ses sous-domaines ; srv-01 : ce nom et son nom complet. Casse ignorée.",
                    "One per line. *.example.com: the domain and its subdomains; srv-01: this name and its full name. Case ignored.",
                ))
                .size(12.0)
                .color(theme::texte_doux()),
            );
            ui.add_space(8.0);
            theme::section(ui, tr("Couleur des masques", "Mask colour"));
            ui.horizontal(|ui| {
                let c = self.reglages.couleur_masque;
                let mut col = egui::Color32::from_rgb(c[0], c[1], c[2]);
                if ui.color_edit_button_srgba(&mut col).changed() {
                    self.reglages.couleur_masque = [col.r(), col.g(), col.b(), 255];
                    change = true;
                }
                ui.label(RichText::new(tr("toujours opaque", "always opaque")).color(theme::texte_doux()));
            });
        });
        ui.add_space(12.0);
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, tr("Modèles de lecture du texte", "Text reading models"));
            if self.modeles_ok {
                ui.label(
                    RichText::new(tr("Présents et vérifiés (empreintes SHA-256).", "Present and verified (SHA-256 checksums)."))
                        .color(theme::ok()),
                );
            } else {
                composants::avertissement(
                    ui,
                    tr("Absents : le masquage automatique ne repère rien.", "Missing: automatic masking finds nothing."),
                );
                ui.label(
                    RichText::new(tf!(
                        "Ils seront rangés dans {} (12,2 Mo, téléchargés une fois depuis ocrs-models.s3-accelerate.amazonaws.com).",
                        "They will be stored in {} (12.2 MB, downloaded once from ocrs-models.s3-accelerate.amazonaws.com).",
                        self.chemins.modeles().display()
                    ))
                    .size(12.5)
                    .color(theme::texte_doux()),
                );
                if self.telechargement.en_cours {
                    let recu = self.telechargement.recu.load(std::sync::atomic::Ordering::Relaxed) as f32;
                    ui.add(egui::ProgressBar::new((recu / App::taille_modeles().max(1) as f32).min(1.0)).show_percentage());
                } else if composants::bouton_principal(ui, tr("Obtenir les modèles (12,2 Mo)", "Get the models (12.2 MB)")).clicked() {
                    self.obtenir_modeles();
                }
                if let Some(e) = &self.telechargement.erreur {
                    ui.add(egui::Label::new(RichText::new(e).color(theme::erreur())).wrap());
                }
            }
        });
        if change {
            self.reglages.controler();
            self.sauver_reglages();
        }
    }

    fn onglet_historique(&mut self, ui: &mut Ui) {
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, tr("Rétention", "Retention"));
            ui.horizontal(|ui| {
                ui.label(tr("Garder les captures", "Keep captures for"));
                if ui.add(egui::DragValue::new(&mut self.reglages.retention_jours).range(0..=3650).speed(1.0)).changed() {
                    self.sauver_reglages();
                }
                ui.label(tr("jour(s) ; 0 = toujours", "day(s); 0 = forever"));
            });
            ui.label(
                RichText::new(tr(
                    "Appliquée au démarrage : les captures plus anciennes sont retirées de l'historique et leurs fichiers supprimés (seulement dans le dossier des captures).",
                    "Applied at startup: older captures are removed from the history and their files deleted (only inside the captures folder).",
                ))
                .size(12.5)
                .color(theme::texte_doux()),
            );
            ui.add_space(6.0);
            if ui.add_enabled(self.reglages.retention_jours > 0, egui::Button::new(tr("Appliquer maintenant…", "Apply now…"))).clicked()
            {
                self.confirmation = Some(Confirmation::PurgerHistorique);
            }
            ui.add_space(10.0);
            theme::section(ui, tr("Fichiers", "Files"));
            ui.label(tf!("Index : {}", "Index: {}", self.hist.chemin().display()));
            ui.label(tf!("Réglages : {}", "Settings: {}", self.chemins.reglages().display()));
            if self.chemins.portable {
                ui.label(
                    RichText::new(tr(
                        "Mode portable : tout est rangé dans kliche-data à côté de l'exécutable.",
                        "Portable mode: everything is stored in kliche-data next to the executable.",
                    ))
                    .color(theme::accent()),
                );
            }
        });
    }
}
