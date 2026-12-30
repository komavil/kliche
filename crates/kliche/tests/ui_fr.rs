// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fenêtre principale en français (headless, egui_kittest). La langue est globale au processus : l'anglais est
//! dans `ui_en.rs`.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kliche::chemins::Chemins;
use kliche::demande::Demande;
use kliche::ui::{App, Options, Vue};
use kliche_core::reglages::{Langue, Reglages};

fn appli(dir: &std::path::Path) -> Harness<'static, App> {
    let chemins = Chemins { config: dir.join("config"), donnees: dir.join("donnees"), portable: true, images: Some(dir.join("images")) };
    let reglages = Reglages { langue: Langue::Fr, maj_auto: None, ..Default::default() };
    let (tx, rx) = std::sync::mpsc::channel();
    let app = App::nouveau(chemins, reglages, tx, rx, Demande::Ouvrir, &egui::Context::default(), Options { systeme: false });
    Harness::builder().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app)
}

#[test]
fn navigation_et_pages_en_francais() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = appli(tmp.path());
    h.step();
    // menu de gauche, dans l'ordre de la charte
    for l in ["Capturer", "Procédure", "Ports", "Réglages", "À propos"] {
        assert!(h.query_all_by_label(l).count() >= 1, "{l}");
    }
    // tableau de bord : les quatre gestes et leurs raccourcis
    for l in ["Zone", "Fenêtre", "Écran", "Même zone"] {
        assert!(h.query_all_by_label_contains(&format!("{l} (Ctrl+Shift+")).count() == 1, "{l}");
    }
    h.get_by_label("Zone (Ctrl+Shift+1)");

    h.get_by_label("Ports").click();
    h.run();
    assert_eq!(h.state().vue, Vue::Ports);
    h.get_by_label("ocrs-models.s3-accelerate.amazonaws.com");
    h.get_by_label("Aucun port réseau en écoute.");

    h.get_by_label("Réglages").click();
    h.run();
    for l in ["Général", "Raccourcis", "Masquage"] {
        assert!(h.query_all_by_label(l).count() >= 1, "{l}");
    }
    h.get_by_label("Masquage").click();
    h.run();
    h.get_by_label("Proposer les masques automatiques à chaque capture");

    h.get_by_label("À propos").click();
    h.run();
    h.get_by_label("Gregory Roche et Claude Code");
    h.get_by_label("https://github.com/komavil/kliche");
    // aucune recherche de mise à jour sans accord : question posée
    h.get_by_label("Non, au clic seulement").click();
    h.run();
    assert_eq!(h.state().reglages.maj_auto, Some(false));
    assert!(h.query_by_label("Non, au clic seulement").is_none());

    // procédure vide puis historique vide
    h.get_by_label("Procédure").click();
    h.run();
    assert_eq!(h.state().vue, Vue::Procedure);
}
