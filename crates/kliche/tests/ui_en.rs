// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fenêtre principale en anglais (headless, egui_kittest). Un seul binaire par langue (langue globale).

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kliche::chemins::Chemins;
use kliche::demande::Demande;
use kliche::ui::{App, Options, Vue};
use kliche_core::reglages::{Langue, Reglages};

fn appli(dir: &std::path::Path) -> Harness<'static, App> {
    let chemins = Chemins { config: dir.join("config"), donnees: dir.join("donnees"), portable: true, images: Some(dir.join("images")) };
    let reglages = Reglages { langue: Langue::En, maj_auto: None, ..Default::default() };
    let (tx, rx) = std::sync::mpsc::channel();
    let app = App::nouveau(chemins, reglages, tx, rx, Demande::Ouvrir, &egui::Context::default(), Options { systeme: false });
    Harness::builder().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app)
}

#[test]
fn navigation_et_pages_en_anglais() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = appli(tmp.path());
    h.step();
    for l in ["Capture", "Procedure", "Ports", "Settings", "About"] {
        assert!(h.query_all_by_label(l).count() >= 1, "{l}");
    }
    for l in ["Area", "Window", "Screen", "Same area"] {
        assert!(h.query_all_by_label_contains(&format!("{l} (Ctrl+Shift+")).count() == 1, "{l}");
    }
    assert!(h.query_by_label("Réglages").is_none(), "texte français oublié");

    h.get_by_label("Settings").click();
    h.run();
    assert_eq!(h.state().vue, Vue::Reglages);
    for l in ["General", "Shortcuts", "Masking"] {
        assert!(h.query_all_by_label(l).count() >= 1, "{l}");
    }

    h.get_by_label("About").click();
    h.run();
    h.get_by_label("Gregory Roche and Claude Code");
    h.get_by_label("Yes, at startup and every 24 hours").click();
    h.run();
    assert_eq!(h.state().reglages.maj_auto, Some(true));
}
