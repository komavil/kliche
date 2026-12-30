// SPDX-License-Identifier: AGPL-3.0-or-later
//! kliche — capture d'écran rapide (zone, fenêtre, écran), annotations, masquage automatique, procédures.
//!
//! Point d'entrée : ligne de commande (`--zone`, `--fenetre`, `--ecran`, `--meme-zone`, `--aide`, `--version`) ;
//! Linux : une seule instance (la demande est passée à celle qui tourne par la prise locale) ; Windows : DPI par
//! écran ; puis l'interface egui avec la demande de départ.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;
use std::sync::{Arc, OnceLock};

use kliche::chemins::Chemins;
use kliche::demande::{self, Commande, Demande};
use kliche::ui;
use kliche_core::i18n;
use kliche_core::reglages::Reglages;

struct Kliche(ui::App);

impl eframe::App for Kliche {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.logique(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.frame(ui);
    }
}

fn main() -> ExitCode {
    let chemins = Chemins::detecter();
    let reglages = Reglages::charger(&chemins.reglages());
    ui::appliquer_langue(reglages.langue);
    let demande = match demande::lire_arguments(std::env::args().skip(1)) {
        Commande::Aide => {
            print!("{}", demande::aide(i18n::is_en()));
            return ExitCode::SUCCESS;
        }
        Commande::Version => {
            println!("kliche {}", kliche_core::VERSION);
            return ExitCode::SUCCESS;
        }
        Commande::Erreur(a) => {
            eprintln!("{}", kliche_core::tf!("kliche : option inconnue « {a} »\n", "kliche: unknown option “{a}”\n"));
            eprint!("{}", demande::aide(i18n::is_en()));
            return ExitCode::from(2);
        }
        Commande::Lancer(d) => d,
    };

    // Linux : la prise est prise tout de suite, avant toute fenêtre, et reste ouverte (fil d'écoute) ; si une
    // instance la tient déjà, elle reçoit la demande et cette copie s'arrête
    let (tx, rx) = std::sync::mpsc::channel::<Demande>();
    let contexte: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
    #[cfg(unix)]
    {
        let prise = kliche::ipc::chemin_prise(std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from), &chemins.donnees);
        let c = contexte.clone();
        match kliche::ipc::ecouter(&prise, tx.clone(), move || {
            if let Some(c) = c.get() {
                c.request_repaint();
            }
        }) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => match kliche::ipc::envoyer(&prise, demande) {
                Ok(true) => return ExitCode::SUCCESS,
                Ok(false) => eprintln!("kliche : {} : {e}", prise.display()),
                Err(e2) => eprintln!("kliche : {} : {e2}", prise.display()),
            },
            Err(e) => eprintln!("kliche : {} : {e}", prise.display()),
        }
    }

    #[cfg(windows)]
    // SAFETY : appel simple de l'API Win32, au tout début du processus, avant toute fenêtre
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    kliche_core::maj::cleanup_old_files();
    if chemins.portable {
        // mode portable : caches des pilotes graphiques sur la clé, jamais dans le profil
        let cache = chemins.donnees.join("cache");
        let _ = std::fs::create_dir_all(&cache);
        // SAFETY : au début de main, avant la création d'autres fils
        unsafe {
            std::env::set_var("MESA_SHADER_CACHE_DIR", &cache);
            std::env::set_var("__GL_SHADER_DISK_CACHE_PATH", &cache);
        }
    }

    let icone = eframe::icon_data::from_png_bytes(include_bytes!("../../../docs/logo/png/kliche-256.png")).ok();
    let mut vp = egui::ViewportBuilder::default()
        .with_title("kliche")
        .with_app_id("kliche")
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([960.0, 600.0]);
    if let Some(i) = icone {
        vp = vp.with_icon(i);
    }
    let options = eframe::NativeOptions { viewport: vp, persist_window: false, persistence_path: None, ..Default::default() };
    let r = eframe::run_native(
        "kliche",
        options,
        Box::new(move |cc| {
            // thème posé avant la première image (pas d'éclair), thème du bureau Linux lu puis surveillé
            ui::theme::surveiller_bureau(cc.egui_ctx.clone());
            ui::theme::appliquer(&cc.egui_ctx, ui::theme::resoudre(reglages.theme, cc.egui_ctx.system_theme()));
            let _ = contexte.set(cc.egui_ctx.clone());
            let app = ui::App::nouveau(chemins, reglages, tx, rx, demande, &cc.egui_ctx, ui::Options { systeme: true });
            Ok(Box::new(Kliche(app)))
        }),
    );
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kliche : {e}");
            ExitCode::FAILURE
        }
    }
}
