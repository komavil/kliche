// SPDX-License-Identifier: AGPL-3.0-or-later
//! Thèmes clair et sombre de kliche, style console d'administration, accent violet du logo.
//!
//! Le réglage `Reglages::theme` choisit : `Auto` suit le thème du système (annoncé par eframe/winit et suivi en
//! direct ; sous X11, lu sur le bureau Linux par [`surveiller_bureau`] ; système muet = sombre), `Clair` et `Sombre`
//! l'imposent. Les couleurs sont des fonctions qui rendent la valeur du thème actif. Contraste du texte sur ses fonds
//! ≥ 4,5:1 dans les deux thèmes (contrôlé par les tests), aucun gris foncé sur fond sombre.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};
use kliche_core::reglages::Theme;

static SOMBRE: AtomicBool = AtomicBool::new(true);
/// Thème lu sur le bureau Linux quand winit n'en annonce pas (X11) : 0 = inconnu, 1 = clair, 2 = sombre.
static BUREAU: AtomicU8 = AtomicU8::new(0);

/// Le thème actif est-il le sombre ?
pub fn est_sombre() -> bool {
    SOMBRE.load(Ordering::Relaxed)
}

/// Thème à afficher pour un réglage et le thème annoncé par le système (winit, sinon le bureau Linux ;
/// inconnu = sombre).
pub fn resoudre(choix: Theme, systeme: Option<egui::Theme>) -> bool {
    match choix {
        Theme::Sombre => true,
        Theme::Clair => false,
        Theme::Auto => systeme.or_else(bureau) != Some(egui::Theme::Light),
    }
}

fn bureau() -> Option<egui::Theme> {
    match BUREAU.load(Ordering::Relaxed) {
        1 => Some(egui::Theme::Light),
        2 => Some(egui::Theme::Dark),
        _ => None,
    }
}

/// Interprète les réglages du bureau : schéma de couleurs freedesktop (`prefer-dark` / `prefer-light`), sinon nom
/// du thème GTK (GNOME) ou XSettings (Xfce) : « dark » dans le nom = sombre, autre nom = clair.
pub fn theme_bureau(schema: Option<&str>, nom_theme: Option<&str>) -> Option<egui::Theme> {
    let cs = schema.map(|v| v.trim().trim_matches('\'').to_ascii_lowercase());
    match cs.as_deref() {
        Some("prefer-dark") => return Some(egui::Theme::Dark),
        Some("prefer-light") => return Some(egui::Theme::Light),
        _ => {}
    }
    let n = nom_theme.map(|v| v.trim().trim_matches('\'').to_ascii_lowercase()).filter(|v| !v.is_empty())?;
    Some(if n.contains("dark") { egui::Theme::Dark } else { egui::Theme::Light })
}

/// Linux : winit n'annonce pas le thème sous X11. Un fil relit les réglages du bureau toutes les 2 s
/// (`gsettings`, puis `xfconf-query` pour Xfce) et redemande une image quand ils changent (suivi en direct).
#[cfg(target_os = "linux")]
pub fn surveiller_bureau(ctx: egui::Context) {
    fn lire(prog: &str, args: &[&str]) -> Option<String> {
        let o = std::process::Command::new(prog).args(args).stderr(std::process::Stdio::null()).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }
    fn mesure() -> Option<egui::Theme> {
        let cs = lire("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]);
        let nom = lire("xfconf-query", &["-c", "xsettings", "-p", "/Net/ThemeName"])
            .or_else(|| lire("gsettings", &["get", "org.gnome.desktop.interface", "gtk-theme"]));
        theme_bureau(cs.as_deref(), nom.as_deref())
    }
    fn code() -> u8 {
        match mesure() {
            Some(egui::Theme::Light) => 1,
            Some(egui::Theme::Dark) => 2,
            None => 0,
        }
    }
    // première lecture avant la première image (pas d'éclair), puis surveillance
    BUREAU.store(code(), Ordering::Relaxed);
    let _ = std::thread::Builder::new().name("kliche-theme".into()).spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let v = code();
            if BUREAU.swap(v, Ordering::Relaxed) != v {
                ctx.request_repaint();
            }
        }
    });
}

#[cfg(not(target_os = "linux"))]
pub fn surveiller_bureau(_ctx: egui::Context) {}

macro_rules! couleur {
    ($(#[$m:meta])* $nom:ident, $sombre:expr, $clair:expr) => {
        $(#[$m])*
        pub fn $nom() -> Color32 {
            let (s, c): ([u8; 3], [u8; 3]) = ($sombre, $clair);
            let v = if est_sombre() { s } else { c };
            Color32::from_rgb(v[0], v[1], v[2])
        }
    };
}

couleur!(
    /// Barre du haut.
    entete,
    [0x0d, 0x12, 0x16],
    [0xdf, 0xe5, 0xea]
);
couleur!(
    /// Menu de gauche.
    nav,
    [0x16, 0x22, 0x2a],
    [0xe9, 0xee, 0xf2]
);
couleur!(
    /// Zone de contenu.
    panneau,
    [0x1b, 0x2a, 0x32],
    [0xf5, 0xf7, 0xf9]
);
couleur!(
    /// Cartes posées sur la zone de contenu.
    carte,
    [0x22, 0x34, 0x3d],
    [0xff, 0xff, 0xff]
);
couleur!(
    /// Boutons secondaires, lignes paires.
    carte_hi,
    [0x2c, 0x41, 0x4b],
    [0xe6, 0xeb, 0xef]
);
couleur!(
    /// Élément sélectionné ou survolé.
    choisi,
    [0x3a, 0x32, 0x60],
    [0xe4, 0xdc, 0xfb]
);
couleur!(
    /// Accent en trait et en texte (liens, filets) : violet du logo, éclairci en sombre, foncé en clair.
    accent,
    [0xb7, 0xa5, 0xf7],
    [0x5b, 0x43, 0xb0]
);
couleur!(
    /// Fond des boutons principaux (texte blanc par-dessus).
    principal,
    [0x6d, 0x52, 0xd9],
    [0x5b, 0x43, 0xb0]
);
couleur!(
    /// Fond des boutons principaux survolés (texte blanc par-dessus).
    principal_survol,
    [0x76, 0x5a, 0xe0],
    [0x4b, 0x36, 0x96]
);
couleur!(texte, [0xea, 0xee, 0xf1], [0x14, 0x21, 0x2b]);
couleur!(texte_doux, [0xb3, 0xc0, 0xc8], [0x44, 0x53, 0x5f]);
couleur!(ok, [0x6f, 0xd0, 0x7a], [0x1d, 0x75, 0x31]);
couleur!(alerte, [0xf2, 0xc0, 0x4c], [0x8a, 0x5a, 0x00]);
couleur!(erreur, [0xf5, 0x8a, 0x7f], [0xb3, 0x26, 0x1e]);
couleur!(bord, [0x5f, 0x7a, 0x87], [0x7d, 0x8d, 0x99]);
couleur!(bord_doux, [0x33, 0x49, 0x55], [0xc8, 0xd2, 0xd9]);
couleur!(
    /// Fond des champs de saisie.
    champ,
    [0x11, 0x1b, 0x21],
    [0xff, 0xff, 0xff]
);
couleur!(
    /// Fond des boutons de suppression (texte blanc par-dessus).
    danger,
    [0xb3, 0x26, 0x1e],
    [0xb3, 0x26, 0x1e]
);

/// Pose le thème (`sombre`) et les tailles de police sur le contexte egui (police ≥ 12 px partout).
pub fn appliquer(ctx: &egui::Context, sombre: bool) {
    SOMBRE.store(sombre, Ordering::Relaxed);
    ctx.set_theme(if sombre { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if sombre { Visuals::dark() } else { Visuals::light() };
    v.override_text_color = Some(texte());
    v.panel_fill = panneau();
    v.window_fill = carte();
    v.extreme_bg_color = champ();
    v.text_edit_bg_color = Some(champ());
    v.faint_bg_color = if sombre { carte_hi() } else { nav() };
    v.hyperlink_color = accent();
    v.selection.bg_fill = choisi();
    v.selection.stroke = Stroke::new(1.0, accent());
    v.window_stroke = Stroke::new(1.0, bord());
    v.window_corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(4);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(3);
        w.fg_stroke.color = texte();
    }
    v.widgets.noninteractive.bg_fill = carte();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, bord_doux());
    v.widgets.inactive.bg_fill = carte_hi();
    v.widgets.inactive.weak_bg_fill = carte_hi();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, bord_doux());
    v.widgets.hovered.bg_fill = choisi();
    v.widgets.hovered.weak_bg_fill = choisi();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent());
    v.widgets.active.bg_fill = choisi();
    v.widgets.active.weak_bg_fill = choisi();
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent());
    v.widgets.open.weak_bg_fill = choisi();
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(20.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace));
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.interact_size.y = 24.0;
    });
}

/// Petit titre de section en majuscules (style console : « RACCOURCIS »).
pub fn section(ui: &mut egui::Ui, texte: &str) {
    ui.label(egui::RichText::new(texte.to_uppercase()).size(12.0).strong().color(texte_doux()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color32) -> f64 {
        let f = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    pub fn contraste(a: Color32, b: Color32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Texte, texte atténué, accent et couleurs d'état lisibles (≥ 4,5:1) sur tous les fonds, dans les deux thèmes ;
    /// texte blanc lisible sur les boutons principaux et de suppression.
    #[test]
    fn contrastes_des_deux_themes() {
        for sombre in [true, false] {
            SOMBRE.store(sombre, Ordering::Relaxed);
            for fond in [entete(), nav(), panneau(), carte(), carte_hi(), choisi(), champ()] {
                for (nom, t) in [("texte", texte()), ("atténué", texte_doux())] {
                    assert!(contraste(t, fond) >= 4.5, "{nom} {t:?} sur {fond:?} (sombre={sombre}) : {:.2}", contraste(t, fond));
                }
            }
            for fond in [panneau(), carte(), nav(), entete()] {
                for c in [accent(), ok(), alerte(), erreur()] {
                    assert!(contraste(c, fond) >= 4.5, "{c:?} sur {fond:?} (sombre={sombre}) : {:.2}", contraste(c, fond));
                }
            }
            for fond in [principal(), principal_survol(), danger()] {
                assert!(
                    contraste(Color32::WHITE, fond) >= 4.5,
                    "blanc sur {fond:?} (sombre={sombre}) : {:.2}",
                    contraste(Color32::WHITE, fond)
                );
            }
            // bords des champs et des cartes (WCAG 1.4.11 : ≥ 3:1 pour le bord fort)
            assert!(contraste(bord(), panneau()) >= 3.0);
        }
        SOMBRE.store(true, Ordering::Relaxed);
    }

    #[test]
    fn lecture_du_theme_du_bureau() {
        assert_eq!(theme_bureau(Some("'prefer-dark'"), Some("'Adwaita'")), Some(egui::Theme::Dark));
        assert_eq!(theme_bureau(Some("'prefer-light'"), Some("Adwaita-dark")), Some(egui::Theme::Light));
        assert_eq!(theme_bureau(Some("'default'"), Some("Xfce")), Some(egui::Theme::Light));
        assert_eq!(theme_bureau(Some("'default'"), Some("Greybird-dark")), Some(egui::Theme::Dark));
        assert_eq!(theme_bureau(None, None), None);
    }

    #[test]
    fn reglage_auto_suit_le_systeme() {
        assert!(resoudre(Theme::Auto, Some(egui::Theme::Dark)));
        assert!(!resoudre(Theme::Auto, Some(egui::Theme::Light)));
        assert!(!resoudre(Theme::Clair, Some(egui::Theme::Dark)));
        assert!(resoudre(Theme::Sombre, Some(egui::Theme::Light)));
    }
}
