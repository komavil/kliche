// SPDX-License-Identifier: AGPL-3.0-or-later
//! Page « Infrastructure › Ports » : les seuls flux réseau de kliche (tous sortants, HTTPS, à la demande) et
//! l'absence de port en écoute. Liste copiable pour un administrateur de pare-feu.

use egui::{RichText, Stroke, Ui, vec2};
use kliche_core::i18n::tr;

use super::{App, composants, theme};

/// Une ligne du tableau : sens, destination, port, protocole, quand.
pub struct Flux {
    pub sens: &'static str,
    pub destination: &'static str,
    pub port: &'static str,
    pub proto: &'static str,
    pub quand: &'static str,
}

/// Flux réseau de kliche (langue courante).
pub fn flux() -> [Flux; 2] {
    [
        Flux {
            sens: tr("Sortant", "Outbound"),
            destination: "api.github.com, github.com, objects.githubusercontent.com, release-assets.githubusercontent.com",
            port: "443",
            proto: "TCP (HTTPS)",
            quand: tr(
                "Mise à jour : au clic sur « Rechercher », ou au démarrage puis toutes les 24 h si vous l'avez accepté",
                "Update: on “Check” click, or at startup then every 24 hours if you agreed",
            ),
        },
        Flux {
            sens: tr("Sortant", "Outbound"),
            destination: "ocrs-models.s3-accelerate.amazonaws.com",
            port: "443",
            proto: "TCP (HTTPS)",
            quand: tr(
                "Modèles de lecture du texte (12,2 Mo) : au clic sur « Obtenir les modèles », une seule fois",
                "Text reading models (12.2 MB): on “Get the models” click, once",
            ),
        },
    ]
}

/// Liste texte à copier.
pub fn liste_copiable() -> String {
    let mut s = String::new();
    for f in flux() {
        s.push_str(&format!("{} | {} | {} | {}\n", f.sens, f.destination, f.port, f.proto));
    }
    s.push_str(tr("Aucun port en écoute réseau.\n", "No listening network port.\n"));
    s
}

impl App {
    pub(crate) fn page_ports(&mut self, ui: &mut Ui) {
        composants::titre_page(
            ui,
            tr("Ports", "Ports"),
            tr(
                "kliche ne contacte Internet qu'à votre demande, en HTTPS, et n'ouvre aucun port.",
                "kliche only reaches the Internet when you ask, over HTTPS, and opens no port.",
            ),
        );
        ui.horizontal(|ui| {
            theme::section(ui, tr("Flux réseau", "Network flows"));
            if ui.small_button(tr("Copier la liste", "Copy the list")).clicked() {
                ui.ctx().copy_text(liste_copiable());
                self.toast(tr("Liste copiée", "List copied"), false);
            }
        });
        ui.add_space(4.0);
        egui::Frame::new().fill(theme::carte()).stroke(Stroke::new(1.0, theme::bord_doux())).corner_radius(4.0).inner_margin(12.0).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                let large = (ui.available_width() - 330.0).max(260.0);
                egui::Grid::new("ports").striped(true).num_columns(4).spacing(vec2(16.0, 8.0)).min_col_width(60.0).show(ui, |ui| {
                    for t in [tr("Sens", "Direction"), tr("Destination", "Destination"), tr("Port", "Port"), tr("Protocole", "Protocol")] {
                        ui.label(RichText::new(t).strong().size(13.0));
                    }
                    ui.end_row();
                    for f in flux() {
                        ui.label(f.sens);
                        ui.vertical(|ui| {
                            ui.set_max_width(large);
                            ui.add(egui::Label::new(RichText::new(f.destination).monospace()).wrap());
                            ui.add(egui::Label::new(RichText::new(f.quand).size(12.0).color(theme::texte_doux())).wrap());
                        });
                        ui.label(RichText::new(f.port).monospace());
                        ui.label(RichText::new(f.proto).monospace());
                        ui.end_row();
                    }
                });
            },
        );
        ui.add_space(12.0);
        theme::section(ui, tr("En écoute", "Listening"));
        ui.add_space(4.0);
        composants::carte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("Aucun port réseau en écoute.", "No network port listening.")).strong().color(theme::ok()));
            ui.add(
                egui::Label::new(
                    RichText::new(tr(
                        "Linux : une prise Unix locale ($XDG_RUNTIME_DIR/kliche/ctl.sock, droits 0600) reçoit les demandes de « kliche --zone » (même session) ; elle n'est pas joignable par le réseau. Windows : aucune prise.",
                        "Linux: a local Unix socket ($XDG_RUNTIME_DIR/kliche/ctl.sock, mode 0600) receives “kliche --zone” requests from the same session; it cannot be reached over the network. Windows: no socket.",
                    ))
                    .color(theme::texte_doux()),
                )
                .wrap(),
            );
        });
        ui.add_space(12.0);
        theme::section(ui, tr("Notes", "Notes"));
        for n in [
            tr(
                "Aucune donnée de l'utilisateur n'est envoyée : en-tête User-Agent « kliche/<version> » seulement.",
                "No user data is sent: “kliche/<version>” User-Agent header only.",
            ),
            tr(
                "Fichiers contrôlés avant usage : SHA-256 de la release (SHA256SUMS), empreintes figées des modèles.",
                "Files checked before use: release SHA-256 (SHA256SUMS), fixed model checksums.",
            ),
            tr(
                "Lecture du texte (OCR) et masquage : entièrement sur ce poste.",
                "Text reading (OCR) and masking: entirely on this computer.",
            ),
        ] {
            ui.add(egui::Label::new(format!("• {n}")).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flux_complets_et_sans_port_entrant() {
        let l = liste_copiable();
        for f in flux() {
            assert_eq!(f.port, "443");
            assert!(l.contains(f.destination));
        }
        for h in kliche_core::maj::HOSTS {
            assert!(l.contains(h), "{h}");
        }
        assert!(kliche_ocr::hote_modele_autorise("ocrs-models.s3-accelerate.amazonaws.com"));
        assert!(l.contains("ocrs-models.s3-accelerate.amazonaws.com"));
    }
}
