// SPDX-License-Identifier: AGPL-3.0-or-later
//! Page « Administration › À propos » : logo, version, auteurs, licence, code source, slogan, et **mise à jour au
//! clic** (même déroulé que kconnect) : tant que l'utilisateur n'a pas répondu, aucune requête et une question de
//! consentement ; bouton Rechercher ; notes de version ; installation selon le mode (installateur, zip portable,
//! paquet .deb : commande apt copiable ou pkexec).

use egui::{RichText, Stroke, Ui, pos2, vec2};
use kliche_core::i18n::{self, tr};
use kliche_core::maj::{self, Mode};
use kliche_core::tf;

use super::{App, composants, liens, theme};
use crate::reseau::Etape;

pub struct Textes {
    pub desc: &'static str,
    pub auteurs: &'static str,
    pub slogan: &'static str,
    pub slogan_detail: &'static str,
}

pub const FR: Textes = Textes {
    desc: "Capture d'écran rapide : zone, fenêtre, écran ; annotations ; masquage automatique des données sensibles ; procédures.",
    auteurs: "Gregory Roche et Claude Code",
    slogan: "L'intelligence artificielle est formidable, ne lui faites pas confiance.",
    slogan_detail: "kliche a été écrit avec l'aide d'une IA : malgré tous ses talents, elle se trompe parfois, exactement comme les humains. Relisez vos captures avant de les envoyer.",
};

pub const EN: Textes = Textes {
    desc: "Fast screenshots: area, window, screen; annotations; automatic masking of sensitive data; procedures.",
    auteurs: "Gregory Roche and Claude Code",
    slogan: "Artificial intelligence is amazing — don't trust it.",
    slogan_detail: "kliche was written with the help of an AI: for all its talents, it sometimes gets things wrong, exactly like humans do. Check your captures before sending them.",
};

/// Textes de la langue courante.
pub fn textes() -> &'static Textes {
    if i18n::is_en() { &EN } else { &FR }
}

impl App {
    pub(crate) fn page_apropos(&mut self, ui: &mut Ui) {
        let t = textes();
        let mut lien: Option<String> = None;
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width().min(820.0));
            ui.horizontal(|ui| {
                if let Some(l) = self.logo(true) {
                    ui.add(egui::Image::new((l.id(), vec2(72.0, 72.0))));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("kliche").size(28.0).strong());
                    ui.add(egui::Label::new(RichText::new(t.desc).size(13.5).color(theme::texte_doux())).wrap());
                });
            });
            ui.add_space(12.0);
            egui::Grid::new("apropos").num_columns(2).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
                ui.label(RichText::new(tr("Version", "Version")).color(theme::texte_doux()));
                ui.label(RichText::new(kliche_core::VERSION).monospace());
                ui.end_row();
                ui.label(RichText::new(tr("Auteurs", "Authors")).color(theme::texte_doux()));
                ui.label(t.auteurs);
                ui.end_row();
                ui.label(RichText::new(tr("Licence", "License")).color(theme::texte_doux()));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(liens::LICENCE).monospace());
                    if ui.link(tr("texte de la licence", "license text")).on_hover_text(liens::URL_LICENCE).clicked() {
                        lien = Some(liens::URL_LICENCE.into());
                    }
                });
                ui.end_row();
                ui.label(RichText::new(tr("Code source", "Source code")).color(theme::texte_doux()));
                if ui.link(liens::URL_SOURCE).clicked() {
                    lien = Some(liens::URL_SOURCE.into());
                }
                ui.end_row();
            });
            ui.add_space(14.0);
            // slogan en citation, filet d'accent à gauche
            let haut = ui.cursor().min;
            let rep = ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    let cite = if i18n::is_en() { format!("\u{201c}{}\u{201d}", t.slogan) } else { format!("« {} »", t.slogan) };
                    ui.add(egui::Label::new(RichText::new(cite).size(15.0).italics()).wrap());
                    ui.add(egui::Label::new(RichText::new(t.slogan_detail).size(13.0).color(theme::texte_doux())).wrap());
                });
            });
            let bas = rep.response.rect.bottom();
            ui.painter().line_segment([pos2(haut.x + 2.0, haut.y), pos2(haut.x + 2.0, bas)], Stroke::new(3.0, theme::accent()));
        });
        ui.add_space(14.0);
        self.section_maj(ui, &mut lien);
        if let Some(u) = lien
            && let Err(e) = liens::ouvrir(&u)
        {
            self.toast(tf!("{u} : {e}", "{u}: {e}"), true);
        }
    }

    fn section_maj(&mut self, ui: &mut Ui, lien: &mut Option<String>) {
        let ctx = ui.ctx().clone();
        let (etape, release, erreur) = match self.maj.etat.lock() {
            Ok(s) => (s.etape.clone(), s.release.clone(), s.erreur.clone()),
            Err(_) => (Etape::Repos, None, None),
        };
        let occupe = self.maj.occupe();
        let mode = self.mode_maj;
        theme::section(ui, tr("Mise à jour", "Updates"));
        ui.add_space(4.0);
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width().min(820.0));
            if self.reglages.maj_auto.is_none() {
                ui.add(
                    egui::Label::new(RichText::new(tr(
                        "Rechercher les nouvelles versions de kliche sur GitHub au démarrage puis toutes les 24 h ? Seule l'adresse api.github.com est contactée, aucune donnée n'est envoyée.",
                        "Check GitHub for new kliche versions at startup and every 24 hours? Only api.github.com is contacted, no data is sent.",
                    )))
                    .wrap(),
                );
                ui.horizontal(|ui| {
                    if composants::bouton_principal(ui, tr("Oui, au démarrage puis toutes les 24 h", "Yes, at startup and every 24 hours"))
                        .clicked()
                    {
                        self.reglages.maj_auto = Some(true);
                        self.sauver_reglages();
                    }
                    if composants::bouton(ui, tr("Non, au clic seulement", "No, on click only")).clicked() {
                        self.reglages.maj_auto = Some(false);
                        self.sauver_reglages();
                    }
                });
                ui.add_space(8.0);
                ui.separator();
            }
            egui::Grid::new("maj").num_columns(2).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
                ui.label(RichText::new(tr("Version installée", "Installed version")).color(theme::texte_doux()));
                ui.label(RichText::new(maj::VERSION).monospace());
                ui.end_row();
                ui.label(RichText::new(tr("Installation", "Installation")).color(theme::texte_doux()));
                ui.label(mode.label());
                ui.end_row();
                ui.label(RichText::new(tr("Dernière version", "Latest version")).color(theme::texte_doux()));
                match &release {
                    Some(r) if r.published.is_empty() => ui.label(RichText::new(&r.version).monospace()),
                    Some(r) => ui.label(RichText::new(tf!("{} (publiée le {})", "{} (released {})", r.version, r.published)).monospace()),
                    None => ui.label(
                        RichText::new(tr("inconnue : « Rechercher maintenant »", "unknown: “Check now”")).color(theme::texte_doux()),
                    ),
                };
                ui.end_row();
                ui.label(RichText::new(tr("Dernière recherche", "Last check")).color(theme::texte_doux()));
                let txt = self
                    .reglages
                    .maj_vue
                    .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                    .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| tr("jamais", "never").to_string());
                ui.label(txt);
                ui.end_row();
            });
            ui.add_space(8.0);
            if self.reglages.maj_auto.is_some() {
                let mut auto = self.reglages.maj_auto == Some(true);
                if ui
                    .checkbox(
                        &mut auto,
                        tr(
                            "Rechercher automatiquement au démarrage puis toutes les 24 h",
                            "Check automatically at startup and every 24 hours",
                        ),
                    )
                    .changed()
                {
                    self.reglages.maj_auto = Some(auto);
                    self.sauver_reglages();
                }
            }
            ui.label(
                RichText::new(tr(
                    "Sans recherche automatique, kliche ne contacte GitHub que sur « Rechercher maintenant ». En-tête User-Agent : kliche/<version>, rien d'autre.",
                    "Without automatic checks, kliche only contacts GitHub on “Check now”. User-Agent header: kliche/<version>, nothing else.",
                ))
                .size(12.0)
                .color(theme::texte_doux()),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!occupe, egui::Button::new(tr("Rechercher maintenant", "Check now")).min_size(vec2(0.0, 30.0))).clicked()
                {
                    let c = ctx.clone();
                    self.maj.rechercher(move || c.request_repaint());
                }
                if etape == Etape::Recherche {
                    ui.spinner();
                    ui.label(tr("Recherche…", "Checking…"));
                }
                if let Some(r) = &release
                    && ui.link(tr("Page de la version sur GitHub", "Release page on GitHub")).on_hover_text(&r.page).clicked()
                {
                    *lien = Some(r.page.clone());
                }
            });
            if let Some(e) = &erreur {
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(e).color(theme::erreur())).wrap());
            }
        });

        if let Some(r) = &release {
            ui.add_space(12.0);
            let plus_recente = maj::newer(&r.version, maj::VERSION);
            composants::carte(ui, |ui| {
                ui.set_width(ui.available_width().min(820.0));
                if !plus_recente {
                    ui.label(RichText::new(tf!("kliche {} est à jour.", "kliche {} is up to date.", maj::VERSION)).color(theme::ok()));
                } else {
                    ui.label(RichText::new(tf!("kliche {} est disponible", "kliche {} is available", r.version)).size(17.0).strong());
                    ui.add_space(6.0);
                    self.actions_maj(ui, &ctx, r, mode, &etape, occupe, lien);
                }
                if !r.notes.trim().is_empty() {
                    ui.add_space(10.0);
                    theme::section(ui, tr("Notes de version", "Release notes"));
                    egui::ScrollArea::vertical()
                        .id_salt("maj-notes")
                        .max_height(300.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| notes(ui, &r.notes));
                }
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn actions_maj(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        r: &maj::Release,
        mode: Mode,
        etape: &Etape,
        occupe: bool,
        lien: &mut Option<String>,
    ) {
        let fichier = maj::asset_name(mode, &r.version).and_then(|n| r.asset(&n).cloned());
        let Some(fichier) = fichier.filter(|_| mode != Mode::Manual) else {
            ui.add(
                egui::Label::new(tr(
                    "Cette copie de kliche n'a pas été installée par le paquet .deb, l'installateur ou le zip portable : téléchargez le fichier de votre système sur la page de la version.",
                    "This copy of kliche was not installed from the .deb package, the installer or the portable zip: download the file for your system from the release page.",
                ))
                .wrap(),
            );
            if ui.button(tr("Ouvrir la page de la version", "Open the release page")).clicked() {
                *lien = Some(r.page.clone());
            }
            return;
        };
        let comment = match mode {
            Mode::WindowsInstalled => tr(
                "L'installateur est téléchargé, vérifié puis lancé en mode silencieux ; kliche se ferme et la nouvelle version démarre.",
                "The installer is downloaded, checked and run silently; kliche closes and the new version starts.",
            ),
            Mode::WindowsPortable => tr(
                "Le zip portable est téléchargé, vérifié puis déplié dans le dossier de kliche.exe ; le dossier kliche-data (réglages, historique) n'est pas touché. kliche redémarre.",
                "The portable zip is downloaded, checked and unpacked into the kliche.exe folder; the kliche-data folder (settings, history) is left untouched. kliche restarts.",
            ),
            _ => tr(
                "Le paquet .deb est téléchargé et vérifié ; il s'installe ensuite par apt (droits administrateur). Réglages et historique sont gardés.",
                "The .deb package is downloaded and checked; it is then installed by apt (administrator rights). Settings and history are kept.",
            ),
        };
        ui.add(egui::Label::new(RichText::new(comment).color(theme::texte_doux())).wrap());
        ui.label(
            RichText::new(tf!(
                "Fichier : {} ({:.1} Mo) ; empreinte SHA-256 comparée à SHA256SUMS de la release avant installation.",
                "File: {} ({:.1} MB); SHA-256 compared with the release SHA256SUMS before installing.",
                fichier.name,
                fichier.size as f64 / 1e6
            ))
            .size(12.0)
            .color(theme::texte_doux()),
        );
        ui.add_space(6.0);
        match etape {
            Etape::Telechargement => {
                let recu = self.maj.recu.load(std::sync::atomic::Ordering::Relaxed) as f32;
                let total = fichier.size.max(1) as f32;
                ui.add(egui::ProgressBar::new((recu / total).min(1.0)).show_percentage().text(tf!(
                    "Téléchargement… {:.1} / {:.1} Mo",
                    "Downloading… {:.1} / {:.1} MB",
                    recu / 1e6,
                    total / 1e6
                )));
            }
            Etape::Installation => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Installation…", "Installing…"));
                });
            }
            Etape::Pret(deb) => {
                ui.label(
                    RichText::new(tr("Paquet téléchargé et vérifié. Pour l'installer :", "Package downloaded and checked. To install it:"))
                        .color(theme::ok()),
                );
                let cmd = maj::apt_command(deb);
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(&cmd).monospace()).wrap());
                    if ui.button(tr("Copier la commande", "Copy the command")).clicked() {
                        ctx.copy_text(cmd.clone());
                        self.toast(tr("Commande copiée", "Command copied"), false);
                    }
                });
                if programme_present("pkexec")
                    && composants::bouton_principal_si(ui, !occupe, tr("Installer maintenant (pkexec)", "Install now (pkexec)"))
                        .on_hover_text("pkexec apt-get install -y …")
                        .clicked()
                {
                    let c = ctx.clone();
                    self.maj.pkexec(move || c.request_repaint(), deb.clone());
                }
            }
            Etape::Installe => {
                ui.label(
                    RichText::new(tf!(
                        "kliche {} est installé. Relancez kliche pour l'utiliser.",
                        "kliche {} is installed. Restart kliche to use it.",
                        r.version
                    ))
                    .color(theme::ok()),
                );
                if composants::bouton_principal(ui, tr("Relancer kliche", "Restart kliche")).clicked() {
                    match crate::reseau::relancer(std::path::Path::new("/usr/bin/kliche")) {
                        Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.toast(e, true),
                    }
                }
            }
            Etape::Repos | Etape::Recherche => {
                let libelle = match mode {
                    Mode::Deb(_) => tr("Télécharger et vérifier", "Download and check"),
                    _ => tr("Télécharger et installer", "Download and install"),
                };
                if composants::bouton_principal_si(ui, !occupe, libelle).clicked() {
                    let c = ctx.clone();
                    self.maj.installer(move || c.request_repaint(), mode, self.chemins.mises_a_jour());
                }
            }
        }
    }
}

/// Notes de version (Markdown simple) : titres, puces, paragraphes ; gras et code retirés.
fn notes(ui: &mut Ui, texte: &str) {
    for b in blocs(texte) {
        match b {
            Bloc::Titre(h) => {
                ui.add_space(4.0);
                ui.label(RichText::new(h).strong());
            }
            Bloc::Puce(p) => {
                ui.horizontal_top(|ui| {
                    ui.label("•");
                    ui.add(egui::Label::new(p).wrap());
                });
            }
            Bloc::Texte(p) => {
                ui.add(egui::Label::new(p).wrap());
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Bloc {
    Titre(String),
    Puce(String),
    Texte(String),
}

fn blocs(texte: &str) -> Vec<Bloc> {
    let net = |t: &str| t.replace("**", "").replace('`', "").trim().to_string();
    let mut out: Vec<Bloc> = vec![];
    for ligne in texte.lines() {
        let l = ligne.trim_end();
        let t = l.trim_start();
        if t.is_empty() {
            out.push(Bloc::Texte(String::new()));
        } else if let Some(h) = t.strip_prefix("### ").or_else(|| t.strip_prefix("## ")).or_else(|| t.strip_prefix("# ")) {
            out.push(Bloc::Titre(net(h)));
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            out.push(Bloc::Puce(net(b)));
        } else {
            match out.last_mut() {
                Some(Bloc::Puce(p)) if l.starts_with(' ') => {
                    p.push(' ');
                    p.push_str(&net(t));
                }
                Some(Bloc::Texte(p)) if !p.is_empty() => {
                    p.push(' ');
                    p.push_str(&net(t));
                }
                _ => out.push(Bloc::Texte(net(t))),
            }
        }
    }
    out.retain(|b| !matches!(b, Bloc::Texte(t) if t.is_empty()));
    out
}

fn programme_present(nom: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(nom).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textes_exacts() {
        assert_eq!(FR.auteurs, "Gregory Roche et Claude Code");
        assert_eq!(EN.auteurs, "Gregory Roche and Claude Code");
        assert_eq!(FR.slogan, "L'intelligence artificielle est formidable, ne lui faites pas confiance.");
        assert!(FR.slogan_detail.starts_with("kliche a été écrit avec l'aide d'une IA"));
        assert!(EN.slogan_detail.starts_with("kliche was written with the help of an AI"));
    }

    #[test]
    fn notes_recollees() {
        let b = blocs("kliche 0.0.2 : **gras**\nsuite\n\n### Ajouté\n- Loupe,\n  ligne coupée\n- `deux`\n");
        assert_eq!(
            b,
            [
                Bloc::Texte("kliche 0.0.2 : gras suite".into()),
                Bloc::Titre("Ajouté".into()),
                Bloc::Puce("Loupe, ligne coupée".into()),
                Bloc::Puce("deux".into())
            ]
        );
    }
}
