// SPDX-License-Identifier: AGPL-3.0-or-later
//! Interface egui de kliche.
//!
//! Déroulé d'une capture (le cœur) : demande (raccourci global, prise locale, bouton) -> nos fenêtres cachées le
//! temps de figer le bureau -> bureau figé dans un fil ([`kliche_capture::figer`], ou le portail sous Wayland) ->
//! surcouche plein écran ([`surcouche`]) pour une zone ou une fenêtre, rien pour l'écran ou la même zone -> éditeur
//! ([`editeur`]) ou, en mode express, OCR borné puis fichier + presse-papiers + notification discrète.
//!
//! Fenêtre principale : barre du haut (logo + nom avec le menu d'aide, recherche dans l'historique, thème, langue),
//! menu de gauche (Capturer, Historique, Procédure, puis Infrastructure › Ports, puis Administration › Réglages,
//! À propos), zone de contenu, barre d'état.
//!
//! Quand la fenêtre est cachée, eframe n'appelle que [`App::logique`] : elle reçoit les demandes et les résultats
//! des fils, et redemande une image (`RequestPaintWhileHidden`) quand une surcouche ou une notification doit
//! s'afficher.

pub mod apropos;
pub mod capturer;
pub mod composants;
pub mod editeur;
pub mod garde;
pub mod geometrie;
pub mod historique;
pub mod liens;
pub mod ports;
pub mod procedure;
pub mod reglages;
pub mod surcouche;
pub mod theme;
pub mod vignettes;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, RichText, Sense, Stroke, TextureHandle, TextureOptions, Ui, ViewportCommand, vec2};
use kliche_capture::{Affichage, Bureau, Ecran};
use kliche_core::annot::Calque;
use kliche_core::historique::{Entree, Historique};
use kliche_core::i18n::{self, Lang, tr};
use kliche_core::image::{Rect, Rgba};
use kliche_core::masque::LigneOcr;
use kliche_core::nommage::Source;
use kliche_core::procedure::Procedure;
use kliche_core::reglages::{Langue, Reglages, Theme};
use kliche_core::{maj, tf};

use crate::chemins::Chemins;
use crate::demande::Demande;
use crate::ocr_tache::{Reponse, TacheOcr};
use crate::raccourcis::Raccourcis;
use crate::reseau::MiseAJour;
use crate::sortie;
use composants::Icone;
use editeur::{Action, Editeur, EtatOcr};
use surcouche::{Issue, Surcouche};

/// Logo (icône seule) pour fond clair et pour fond sombre.
const LOGO_CLAIR: &[u8] = include_bytes!("../../../../docs/logo/png/clair/kliche-64.png");
const LOGO_SOMBRE: &[u8] = include_bytes!("../../../../docs/logo/png/sombre/kliche-64.png");
const LOGO_GRAND_CLAIR: &[u8] = include_bytes!("../../../../docs/logo/png/clair/kliche-128.png");
const LOGO_GRAND_SOMBRE: &[u8] = include_bytes!("../../../../docs/logo/png/sombre/kliche-128.png");

/// Délai pour que la fenêtre cachée ait disparu de l'écran avant de figer le bureau.
const DELAI_CACHE: Duration = Duration::from_millis(300);

/// Sections de la fenêtre principale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vue {
    Capturer,
    Historique,
    Procedure,
    Ports,
    Reglages,
    Apropos,
    Editeur,
}

/// Onglets des réglages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Onglet {
    General,
    Raccourcis,
    Masquage,
    Historique,
}

/// Action destructive en attente de confirmation.
#[derive(Debug, Clone, PartialEq)]
pub enum Confirmation {
    RetirerEntree {
        id: String,
        fichier: PathBuf,
        supprimer_fichier: bool,
    },
    RetirerEtape(usize),
    NouvelleProcedure,
    AbandonnerCapture,
    PurgerHistorique,
    /// Sortie de l'éditeur pendant la lecture du texte : sans masque automatique.
    SansMasquage(Action),
    /// « Enregistrer sous » vers un fichier qui existe déjà.
    EcraserFichier(PathBuf),
}

/// Options de démarrage (les tests n'activent ni raccourcis globaux ni recherche de mise à jour).
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub systeme: bool,
}

enum EtatCapture {
    Repos,
    Fige { demande: Demande, rx: Receiver<Result<Bureau, String>> },
    Surcouche(Box<Surcouche>),
    Express { image: Arc<Rgba>, source: Source, fenetre: String, id: u64 },
}

struct Toast {
    texte: String,
    erreur: bool,
    depuis: Instant,
}

/// Notification discrète dans une petite fenêtre au-dessus du bureau (fenêtre principale cachée).
struct Notif {
    titre: String,
    texte: String,
    erreur: bool,
    depuis: Instant,
    /// Coin bas droit de l'écran (pixels du bureau).
    coin: (i32, i32),
    /// Masquage express en cours : reste affichée, un clic ouvre la capture dans l'éditeur.
    attente: bool,
}

/// Téléchargement des modèles OCR (au clic seulement).
#[derive(Default)]
pub struct Telechargement {
    pub recu: Arc<AtomicU64>,
    fin: Arc<Mutex<Option<Result<(), String>>>>,
    pub en_cours: bool,
    pub erreur: Option<String>,
}

pub struct App {
    pub chemins: Chemins,
    pub reglages: Reglages,
    pub hist: Historique,
    pub procedure: Procedure,
    /// Mode procédure : chaque capture validée ajoute une étape (session en cours).
    pub procedure_active: bool,
    pub vue: Vue,
    pub onglet: Onglet,
    pub recherche: String,
    pub confirmation: Option<Confirmation>,
    pub editeur: Option<Editeur>,
    pub erreurs_raccourcis: Vec<(Demande, String)>,
    /// Raccourcis globaux indisponibles (Wayland, gestionnaire refusé) : raison.
    pub raccourcis_indispo: Option<String>,
    pub affichage: Affichage,
    pub maj: MiseAJour,
    pub mode_maj: maj::Mode,
    pub telechargement: Telechargement,
    pub modeles_ok: bool,
    pub dernier_export: Option<PathBuf>,
    tx: Sender<Demande>,
    rx: Receiver<Demande>,
    raccourcis: Option<Raccourcis>,
    capture: EtatCapture,
    demande_initiale: Option<Demande>,
    images: u64,
    ocr: TacheOcr,
    ocr_compteur: u64,
    presse_papiers: Option<arboard::Clipboard>,
    toasts: Vec<Toast>,
    notif: Option<Notif>,
    /// Fenêtre principale cachée par kliche (capture en cours, ou démarrage par `kliche --zone`).
    fenetre_cachee: bool,
    /// Montrer la fenêtre principale à la fin de la capture.
    visible_avant: bool,
    /// Écran de la dernière capture (pixels du bureau), pour placer la notification.
    dernier_ecran: Option<Rect>,
    theme_pose: Option<bool>,
    logos: Option<[TextureHandle; 4]>,
    pub vignettes: vignettes::Vignettes,
    cache_hist: Option<(String, Vec<Entree>)>,
    maj_essai: Option<Instant>,
    menu_aide: MenuAide,
    dossiers_ocr: Vec<PathBuf>,
    options: Options,
    ctx: egui::Context,
}

#[derive(Default)]
struct MenuAide {
    ouvert: bool,
    quitte: Option<Instant>,
}

impl App {
    /// Crée l'interface. `tx`/`rx` : canal des demandes (raccourcis, prise locale) ; `initiale` : demande de la ligne
    /// de commande, traitée dès la deuxième image.
    pub fn nouveau(
        chemins: Chemins,
        reglages: Reglages,
        tx: Sender<Demande>,
        rx: Receiver<Demande>,
        initiale: Demande,
        ctx: &egui::Context,
        options: Options,
    ) -> App {
        appliquer_langue(reglages.langue);
        let hist = Historique::ouvrir(&chemins.donnees);
        let procedure = Procedure::charger(&chemins.procedure())
            .unwrap_or_else(|| Procedure::nouvelle("", &chrono::Local::now().format("%Y-%m-%d").to_string()));
        let exe = std::env::current_exe().ok();
        let dossiers_ocr = kliche_ocr::dossiers_modeles(exe.as_deref(), &chemins.donnees);
        let c1 = ctx.clone();
        let ocr = TacheOcr::lancer(dossiers_ocr.clone(), move || c1.request_repaint());
        let c2 = ctx.clone();
        let vignettes = vignettes::Vignettes::nouveau(move || c2.request_repaint());
        let affichage = kliche_capture::affichage();
        let mode_maj = maj::current_mode(chemins.portable);
        let mut app = App {
            modeles_ok: kliche_ocr::trouver_modeles(&dossiers_ocr).is_some(),
            chemins,
            reglages,
            hist,
            procedure,
            procedure_active: false,
            vue: Vue::Capturer,
            onglet: Onglet::General,
            recherche: String::new(),
            confirmation: None,
            editeur: None,
            erreurs_raccourcis: vec![],
            raccourcis_indispo: None,
            affichage,
            maj: MiseAJour::default(),
            mode_maj,
            telechargement: Telechargement::default(),
            dernier_export: None,
            tx,
            rx,
            raccourcis: None,
            capture: EtatCapture::Repos,
            demande_initiale: (initiale != Demande::Ouvrir).then_some(initiale),
            images: 0,
            ocr,
            ocr_compteur: 0,
            presse_papiers: None,
            toasts: vec![],
            notif: None,
            fenetre_cachee: false,
            visible_avant: true,
            dernier_ecran: None,
            theme_pose: None,
            logos: None,
            vignettes,
            cache_hist: None,
            maj_essai: None,
            menu_aide: MenuAide::default(),
            dossiers_ocr,
            options,
            ctx: ctx.clone(),
        };
        if options.systeme {
            app.poser_raccourcis();
            if let Err(e) = sortie::appliquer_retention(&app.reglages, &app.hist, &app.dossier_captures()) {
                app.toast(tf!("Rétention de l'historique : {e}", "History retention: {e}"), true);
            }
        }
        app
    }

    /// Dossier des captures effectif.
    pub fn dossier_captures(&self) -> PathBuf {
        self.reglages.dossier_captures(self.chemins.images.as_deref(), &self.chemins.donnees)
    }

    /// Enregistre les réglages (erreur montrée en toast).
    pub fn sauver_reglages(&mut self) {
        if let Err(e) = self.reglages.enregistrer(&self.chemins.reglages()) {
            self.toast(tf!("Réglages non enregistrés : {e}", "Settings not saved: {e}"), true);
        }
    }

    pub fn sauver_procedure(&mut self) {
        if let Err(e) = self.procedure.enregistrer(&self.chemins.procedure()) {
            self.toast(tf!("Procédure non enregistrée : {e}", "Procedure not saved: {e}"), true);
        }
    }

    /// Message discret en bas à droite de la fenêtre.
    pub fn toast(&mut self, texte: impl Into<String>, erreur: bool) {
        self.toasts.push(Toast { texte: texte.into(), erreur, depuis: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Raccourcis globaux (Windows, X11) ; sous Wayland le bureau s'en charge.
    pub fn poser_raccourcis(&mut self) {
        if self.affichage == Affichage::Wayland {
            self.raccourcis_indispo = Some(
                tr(
                    "Sous Wayland, une appli ne peut pas réserver de touche globale : liez les commandes ci-dessous dans les raccourcis clavier du bureau.",
                    "On Wayland, an app cannot grab a global key: bind the commands below in the desktop keyboard shortcuts.",
                )
                .into(),
            );
            return;
        }
        if self.raccourcis.is_none() {
            let c = self.ctx.clone();
            match Raccourcis::nouveau(self.tx.clone(), move || c.request_repaint()) {
                Ok(r) => self.raccourcis = Some(r),
                Err(e) => {
                    self.raccourcis_indispo = Some(tf!("Raccourcis globaux indisponibles : {e}", "Global shortcuts unavailable: {e}"));
                    return;
                }
            }
        }
        if let Some(r) = &mut self.raccourcis {
            self.erreurs_raccourcis = r.appliquer(&self.reglages.raccourcis);
        }
    }

    /// Demande une capture (bouton de l'interface).
    pub fn demander(&mut self, d: Demande) {
        let _ = self.tx.send(d);
        self.ctx.request_repaint();
    }

    // ------------------------------------------------------------------------------------------ logique ---

    /// Appelée avant chaque image, et seule quand la fenêtre est cachée : demandes, résultats des fils,
    /// mise à jour, téléchargements, délais.
    pub fn logique(&mut self, ctx: &egui::Context) {
        while let Ok(d) = self.rx.try_recv() {
            self.traiter(ctx, d, false);
        }
        if self.images >= 2
            && let Some(d) = self.demande_initiale.take()
        {
            self.traiter(ctx, d, true);
        }
        // bureau figé
        if let EtatCapture::Fige { demande, rx } = &self.capture {
            let d = *demande;
            match rx.try_recv() {
                Ok(r) => self.fige(ctx, d, r),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(30)),
                Err(TryRecvError::Disconnected) => {
                    self.capture = EtatCapture::Repos;
                    self.echec(ctx, tr("le fil de capture s'est arrêté", "the capture thread stopped").into());
                }
            }
        }
        // OCR
        while let Some(r) = self.ocr.recevoir() {
            let id = r.id();
            if let EtatCapture::Express { id: i, .. } = &self.capture
                && *i == id
            {
                let EtatCapture::Express { image, source, fenetre, .. } = std::mem::replace(&mut self.capture, EtatCapture::Repos) else {
                    unreachable!()
                };
                self.notif = None;
                match r {
                    Reponse::Lignes(_, l) => self.finir_express(ctx, image, source, fenetre, Some(l)),
                    // échec fermé : rien ne sort, la capture part dans l'éditeur avec le bandeau
                    Reponse::SansModeles(_) => {
                        self.modeles_ok = false;
                        self.ouvrir_editeur(ctx, image, source, fenetre, Some(EtatOcr::SansModeles), Some(avertissement_masquage()));
                    }
                    Reponse::Erreur(_, e) => {
                        self.ouvrir_editeur(ctx, image, source, fenetre, Some(EtatOcr::Erreur(e)), Some(avertissement_masquage()))
                    }
                }
                continue;
            }
            let regles = self.reglages.regles.clone();
            if let Some(e) = self.editeur.as_mut().filter(|e| e.ocr_id == id) {
                if matches!(r, Reponse::SansModeles(_)) {
                    self.modeles_ok = false;
                }
                e.recevoir_ocr(r, &regles);
            }
        }
        // masquage express : pas de délai fixe, on attend la lecture du texte (annulable par la notification)
        if matches!(self.capture, EtatCapture::Express { .. }) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.maj_tick(ctx);
        self.telechargement_tick(ctx);
        if let Some(n) = self.notif.as_ref().filter(|n| !n.attente) {
            let duree = if n.erreur { 8.0 } else { 4.0 };
            if n.depuis.elapsed().as_secs_f32() >= duree {
                self.notif = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }

    fn traiter(&mut self, ctx: &egui::Context, d: Demande, initiale: bool) {
        if d == Demande::Ouvrir {
            self.montrer(ctx);
            return;
        }
        if !matches!(self.capture, EtatCapture::Repos) {
            return;
        }
        if self.editeur.as_ref().is_some_and(|e| !e.calque.items.is_empty()) {
            self.montrer(ctx);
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
        let visible = !self.fenetre_cachee && !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.visible_avant = visible && !initiale;
        if visible {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.fenetre_cachee = true;
        }
        self.notif = None;
        let (tx, rx) = channel();
        let c = ctx.clone();
        let affichage = self.affichage;
        let attente = if visible { DELAI_CACHE } else { Duration::from_millis(40) };
        let _ = std::thread::Builder::new().name("kliche-figer".into()).spawn(move || {
            std::thread::sleep(attente);
            let _ = tx.send(acquerir(d, affichage));
            c.request_repaint();
        });
        self.capture = EtatCapture::Fige { demande: d, rx };
    }

    fn fige(&mut self, ctx: &egui::Context, d: Demande, r: Result<Bureau, String>) {
        self.capture = EtatCapture::Repos;
        let b = match r {
            Ok(b) => b,
            Err(e) => return self.echec(ctx, e),
        };
        let tout = Rect::new(b.origine.0, b.origine.1, b.image.w, b.image.h);
        self.dernier_ecran = b.ecran_sous(b.curseur).map(|e| e.rect).or(Some(tout));
        let wayland = self.affichage == Affichage::Wayland;
        match d {
            Demande::Ecran => {
                let r = b.ecran_sous(b.curseur).map(|e| e.rect).unwrap_or(tout);
                match b.decouper(r) {
                    Some(img) => self.terminer(ctx, img, Source::Ecran, String::new()),
                    None => self.echec(ctx, tr("écran hors de l'image", "screen outside the image").into()),
                }
            }
            Demande::MemeZone if self.reglages.derniere_zone.is_some_and(|z| b.decouper(z).is_some()) => {
                let z = self.reglages.derniere_zone.unwrap_or_default();
                if let Some(img) = b.decouper(z) {
                    self.terminer(ctx, img, Source::Zone, String::new());
                }
            }
            Demande::Fenetre if wayland => self.terminer(ctx, b.image, Source::Fenetre, String::new()),
            Demande::Zone | Demande::Fenetre | Demande::MemeZone => {
                if d == Demande::MemeZone {
                    self.toast(
                        tr("Aucune zone précédente sur cet écran : choisissez-en une.", "No previous area on this screen: pick one."),
                        false,
                    );
                }
                let mode = if d == Demande::Fenetre { surcouche::Mode::Fenetre } else { surcouche::Mode::Zone };
                self.capture = EtatCapture::Surcouche(Box::new(Surcouche::nouvelle(mode, b, !cfg!(windows))));
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
                ctx.request_repaint();
            }
            Demande::Ouvrir => {}
        }
    }

    fn echec(&mut self, ctx: &egui::Context, e: String) {
        let t = tf!("Capture impossible : {e}", "Capture failed: {e}");
        self.restaurer(ctx);
        self.notifier(ctx, "kliche".into(), t, true);
    }

    /// Image capturée : éditeur, ou mode express.
    fn terminer(&mut self, ctx: &egui::Context, img: Rgba, source: Source, fenetre: String) {
        let img = Arc::new(img);
        if self.reglages.ouvrir_editeur || (self.reglages.masquage_auto && self.visible_avant) {
            // éditeur demandé, ou kliche était à l'écran : la lecture du texte se suit dans l'éditeur
            self.ouvrir_editeur(ctx, img, source, fenetre, None, None);
        } else if !self.reglages.masquage_auto {
            self.finir_express(ctx, img, source, fenetre, None);
        } else if !self.modeles_ok {
            self.ouvrir_editeur(ctx, img, source, fenetre, Some(EtatOcr::SansModeles), Some(avertissement_masquage()));
        } else {
            self.ocr_compteur += 1;
            self.ocr.demander(self.ocr_compteur, img.clone());
            self.capture = EtatCapture::Express { image: img, source, fenetre, id: self.ocr_compteur };
            self.notif = None;
            self.notifier(
                ctx,
                tr("Masquage automatique en cours…", "Automatic masking in progress…").into(),
                tr("Cliquer pour ouvrir la capture dans l'éditeur", "Click to open the capture in the editor").into(),
                false,
            );
            if let Some(n) = &mut self.notif {
                n.attente = true;
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Ouvre une capture dans l'éditeur. `etat` imposé (sinon lecture du texte lancée si le masquage est actif) ;
    /// `avertissement` : bandeau en gras au-dessus de l'image.
    fn ouvrir_editeur(
        &mut self,
        ctx: &egui::Context,
        img: Arc<Rgba>,
        source: Source,
        fenetre: String,
        etat: Option<EtatOcr>,
        avertissement: Option<String>,
    ) {
        let (etat, id) = match etat {
            Some(e) => (e, 0),
            None if self.reglages.masquage_auto => {
                self.ocr_compteur += 1;
                self.ocr.demander(self.ocr_compteur, img.clone());
                (EtatOcr::EnCours, self.ocr_compteur)
            }
            None => (EtatOcr::Desactive, 0),
        };
        let mut e = Editeur::nouveau(img, source, fenetre, etat, id);
        e.avertissement = avertissement;
        self.editeur = Some(e);
        self.vue = Vue::Editeur;
        self.montrer(ctx);
    }

    /// Clic sur la notification « masquage en cours » : la capture passe dans l'éditeur, la lecture continue.
    fn express_vers_editeur(&mut self, ctx: &egui::Context) {
        self.notif = None;
        let EtatCapture::Express { image, source, fenetre, id } = std::mem::replace(&mut self.capture, EtatCapture::Repos) else { return };
        let mut e = Editeur::nouveau(image, source, fenetre, EtatOcr::EnCours, id);
        e.avertissement = None;
        self.editeur = Some(e);
        self.vue = Vue::Editeur;
        self.montrer(ctx);
    }

    /// Mode express : masques automatiques (tous retenus), fichier, presse-papiers, notification.
    fn finir_express(&mut self, ctx: &egui::Context, img: Arc<Rgba>, source: Source, fenetre: String, lignes: Option<Vec<LigneOcr>>) {
        if !garde::sortie_express_permise(self.reglages.masquage_auto, lignes.is_some()) {
            self.ouvrir_editeur(ctx, img, source, fenetre, Some(EtatOcr::SansModeles), Some(avertissement_masquage()));
            return;
        }
        let masques: Vec<Rect> = lignes
            .as_deref()
            .map(|l| kliche_core::masque::zones_a_masquer(l, &self.reglages.regles, 3).into_iter().map(|z| z.rect).collect())
            .unwrap_or_default();
        let r = self.enregistrer(&img, source, &fenetre, &Calque::default(), &masques, lignes.as_deref(), self.procedure_active);
        self.restaurer(ctx);
        match r {
            Ok(m) => self.notifier(ctx, tr("Capture prête", "Capture ready").into(), m, false),
            Err(e) => self.notifier(ctx, tr("Capture non enregistrée", "Capture not saved").into(), e, true),
        }
    }

    /// Fichier (selon les réglages, ou forcé), historique, presse-papiers, étape de procédure. Renvoie le message.
    #[allow(clippy::too_many_arguments)]
    fn enregistrer(
        &mut self,
        img: &Rgba,
        source: Source,
        fenetre: &str,
        calque: &Calque,
        masques: &[Rect],
        lignes: Option<&[LigneOcr]>,
        etape: bool,
    ) -> Result<String, String> {
        let mut reg = self.reglages.clone();
        if etape {
            reg.enregistrer = true;
        }
        let c = sortie::Capture { image: img, source, fenetre, calque, masques, lignes };
        let f = sortie::finaliser(&c, &reg, &self.dossier_captures(), Some(&self.hist))?;
        self.cache_hist = None;
        let mut copie = false;
        if self.reglages.presse_papiers {
            self.copier_image(&f.image)?;
            copie = true;
        }
        let nom = f.chemin.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        if etape && let Some(p) = &f.chemin {
            let n = self.procedure.ajouter(p.clone(), "");
            self.sauver_procedure();
            return Ok(tf!("Étape {n} ajoutée à la procédure : {}", "Step {n} added to the procedure: {}", nom.unwrap_or_default()));
        }
        Ok(match (copie, nom) {
            (true, Some(n)) => tf!("Copiée et enregistrée : {n}", "Copied and saved: {n}"),
            (false, Some(n)) => tf!("Enregistrée : {n}", "Saved: {n}"),
            (true, None) => tr("Copiée dans le presse-papiers", "Copied to the clipboard").into(),
            (false, None) => {
                tr("Capture terminée (ni copie ni fichier : voir les réglages)", "Capture done (no copy nor file: see the settings)").into()
            }
        })
    }

    fn presse_papiers(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.presse_papiers.is_none() {
            self.presse_papiers = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        self.presse_papiers.as_mut().ok_or_else(|| "presse-papiers".to_string())
    }

    /// Copie une image dans le presse-papiers (gardé par l'appli : le contenu reste servi sous X11).
    pub fn copier_image(&mut self, img: &Rgba) -> Result<(), String> {
        let cb = self.presse_papiers()?;
        sortie::copier(cb, img).map_err(|e| tf!("presse-papiers : {e}", "clipboard: {e}"))
    }

    pub fn copier_texte(&mut self, t: &str) -> Result<(), String> {
        let cb = self.presse_papiers()?;
        sortie::copier_texte(cb, t)
    }

    /// Montre la fenêtre principale au premier plan.
    pub fn montrer(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.fenetre_cachee = false;
    }

    /// Fin de capture : la fenêtre revient seulement si elle était visible avant.
    fn restaurer(&mut self, ctx: &egui::Context) {
        if self.visible_avant {
            self.montrer(ctx);
        }
    }

    /// Notification : dans la fenêtre si elle est visible, sinon petite fenêtre discrète au-dessus du bureau.
    fn notifier(&mut self, ctx: &egui::Context, titre: String, texte: String, erreur: bool) {
        if self.fenetre_cachee {
            let coin = self.dernier_ecran.map(|e| (e.right() as i32, e.bottom() as i32)).unwrap_or((1920, 1080));
            self.notif = Some(Notif { titre, texte, erreur, depuis: Instant::now(), coin, attente: false });
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        } else {
            self.toast(texte, erreur);
        }
    }

    fn maj_tick(&mut self, ctx: &egui::Context) {
        let (vue, quitter) = match self.maj.etat.lock() {
            Ok(mut s) => (s.vue_le.take(), std::mem::take(&mut s.quitter)),
            Err(_) => (None, false),
        };
        if let Some(t) = vue {
            self.reglages.maj_vue = Some(t);
            self.sauver_reglages();
        }
        if quitter {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.options.systeme && self.reglages.maj_auto == Some(true) && !self.maj.occupe() {
            let due = chrono::Utc::now().timestamp() - self.reglages.maj_vue.unwrap_or(0) >= maj::INTERVAL_SECS;
            let essaye = self.maj_essai.is_some_and(|t| t.elapsed() < Duration::from_secs(3600));
            if due && !essaye {
                self.maj_essai = Some(Instant::now());
                let c = ctx.clone();
                self.maj.rechercher(move || c.request_repaint());
            }
        }
        if self.maj.occupe() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    /// Lance le téléchargement des modèles OCR (clic de l'utilisateur seulement).
    pub fn obtenir_modeles(&mut self) {
        if self.telechargement.en_cours {
            return;
        }
        self.telechargement.en_cours = true;
        self.telechargement.erreur = None;
        self.telechargement.recu.store(0, Ordering::Relaxed);
        let (recu, fin, dossier, c) =
            (self.telechargement.recu.clone(), self.telechargement.fin.clone(), self.chemins.modeles(), self.ctx.clone());
        let _ = std::thread::Builder::new().name("kliche-modeles".into()).spawn(move || {
            let r = crate::reseau::telecharger_modeles(&dossier, &recu);
            if let Ok(mut f) = fin.lock() {
                *f = Some(r);
            }
            c.request_repaint();
        });
    }

    fn telechargement_tick(&mut self, ctx: &egui::Context) {
        if !self.telechargement.en_cours {
            return;
        }
        let fin = self.telechargement.fin.lock().ok().and_then(|mut f| f.take());
        match fin {
            Some(Ok(())) => {
                self.telechargement.en_cours = false;
                self.modeles_ok = kliche_ocr::trouver_modeles(&self.dossiers_ocr).is_some();
                self.toast(tr("Modèles de lecture du texte installés.", "Text reading models installed."), false);
                self.relancer_ocr_editeur();
            }
            Some(Err(e)) => {
                self.telechargement.en_cours = false;
                self.telechargement.erreur = Some(tf!("Téléchargement des modèles : {e}", "Model download: {e}"));
            }
            None => ctx.request_repaint_after(Duration::from_millis(150)),
        }
    }

    /// Total des modèles OCR (octets).
    pub fn taille_modeles() -> u64 {
        kliche_ocr::MODELES.iter().map(|m| m.taille).sum()
    }

    fn relancer_ocr_editeur(&mut self) {
        if let Some(e) = &mut self.editeur {
            self.ocr_compteur += 1;
            e.ocr_id = self.ocr_compteur;
            e.ocr = EtatOcr::EnCours;
            self.ocr.demander(self.ocr_compteur, e.image.clone());
        }
    }

    /// Historique filtré par la recherche (relu quand la recherche ou l'historique change).
    pub fn entrees(&mut self, max: usize) -> Vec<Entree> {
        let q = self.recherche.clone();
        if self.cache_hist.as_ref().is_none_or(|(k, _)| *k != q) {
            self.cache_hist = Some((q.clone(), self.hist.chercher(&q, 500)));
        }
        self.cache_hist.as_ref().map(|(_, v)| v.iter().take(max).cloned().collect()).unwrap_or_default()
    }

    /// Dernières captures (sans filtre).
    pub fn dernieres(&self, n: usize) -> Vec<Entree> {
        self.hist.toutes().into_iter().take(n).collect()
    }

    pub fn oublier_cache_historique(&mut self) {
        self.cache_hist = None;
    }

    // ------------------------------------------------------------------------------------------ interface ---

    /// Toute la fenêtre principale (et la surcouche, la notification) pour une image.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.images += 1;
        let sombre = theme::resoudre(self.reglages.theme, ctx.system_theme());
        if self.theme_pose != Some(sombre) {
            theme::appliquer(&ctx, sombre);
            self.theme_pose = Some(sombre);
        }
        if self.logos.is_none() {
            let charger = |nom: &str, b: &[u8]| {
                let img = Rgba::from_png(b).unwrap_or_else(|_| Rgba::new(1, 1, [0; 4]));
                ctx.load_texture(nom, vignettes::en_couleur(&img), TextureOptions::LINEAR)
            };
            self.logos = Some([
                charger("logo-clair", LOGO_CLAIR),
                charger("logo-sombre", LOGO_SOMBRE),
                charger("logo-grand-clair", LOGO_GRAND_CLAIR),
                charger("logo-grand-sombre", LOGO_GRAND_SOMBRE),
            ]);
        }
        self.vignettes.recevoir(&ctx);

        // surcouche de sélection
        if let EtatCapture::Surcouche(s) = &mut self.capture {
            let echelle = ctx.native_pixels_per_point().unwrap_or(1.0);
            if let Some(issue) = s.afficher(&ctx, echelle) {
                let EtatCapture::Surcouche(s) = std::mem::replace(&mut self.capture, EtatCapture::Repos) else { unreachable!() };
                self.issue(&ctx, *s, issue);
            }
        }
        self.notification(&ctx);

        egui::Panel::top("entete")
            .exact_size(48.0)
            .frame(egui::Frame::new().fill(theme::entete()).inner_margin(egui::Margin::symmetric(14, 6)))
            .show(ui, |ui| self.entete(ui));
        egui::Panel::bottom("etat")
            .exact_size(26.0)
            .frame(egui::Frame::new().fill(theme::entete()).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ui, |ui| self.barre_etat(ui));
        egui::Panel::left("nav")
            .exact_size(200.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::nav()).inner_margin(egui::Margin::symmetric(0, 10)))
            .show(ui, |ui| self.navigation(ui));
        if self.vue == Vue::Editeur && self.editeur.is_some() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::panneau())).show(ui, |ui| self.vue_editeur(ui));
        } else {
            if self.vue == Vue::Editeur {
                self.vue = Vue::Capturer;
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::panneau()).inner_margin(egui::Margin::symmetric(22, 16)))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt(("page", self.vue as u8)).auto_shrink([false, false]).show(ui, |ui| {
                        match self.vue {
                            Vue::Capturer => self.page_capturer(ui),
                            Vue::Historique => self.page_historique(ui),
                            Vue::Procedure => self.page_procedure(ui),
                            Vue::Ports => self.page_ports(ui),
                            Vue::Reglages => self.page_reglages(ui),
                            Vue::Apropos => self.page_apropos(ui),
                            Vue::Editeur => {}
                        }
                    });
                });
        }
        self.confirmations(&ctx);
        self.menu_aide_popup(&ctx);
        self.toasts(&ctx);
    }

    fn issue(&mut self, ctx: &egui::Context, s: Surcouche, issue: Issue) {
        match issue {
            Issue::Annulee => self.restaurer(ctx),
            Issue::Zone(r) => {
                self.reglages.derniere_zone = Some(r);
                self.sauver_reglages();
                match s.bureau().decouper(r) {
                    Some(img) => self.terminer(ctx, img, Source::Zone, String::new()),
                    None => self.echec(ctx, tr("zone hors de l'image", "area outside the image").into()),
                }
            }
            Issue::Fenetre(r, titre) => match s.bureau().decouper(r) {
                Some(img) => self.terminer(ctx, img, Source::Fenetre, titre),
                None => self.echec(ctx, tr("fenêtre hors de l'image", "window outside the image").into()),
            },
        }
    }

    fn vue_editeur(&mut self, ui: &mut Ui) {
        let dossier = self.dossier_captures();
        let telechargement =
            self.telechargement.en_cours.then(|| (self.telechargement.recu.load(Ordering::Relaxed), App::taille_modeles()));
        let erreur = self.telechargement.erreur.clone();
        let regles = self.reglages.regles.clone();
        let cx = editeur::Contexte {
            couleur_masque: self.reglages.couleur_masque,
            regles: &regles,
            telechargement,
            erreur_telechargement: erreur.as_deref(),
            dossier: &dossier,
        };
        let Some(e) = self.editeur.as_mut() else { return };
        let action = e.afficher(ui, &cx);
        // une fenêtre de confirmation ouverte garde la main (Entrée / Échap ne valident pas l'éditeur derrière)
        if let Some(a) = action
            && self.confirmation.is_none()
        {
            self.action_editeur(ui.ctx(), a);
        }
    }

    fn action_editeur(&mut self, ctx: &egui::Context, a: Action) {
        let sortie = matches!(a, Action::Valider | Action::Procedure | Action::EnregistrerSous(_));
        if sortie && self.editeur.as_ref().is_some_and(|e| e.ocr == EtatOcr::EnCours) {
            // lecture du texte pas finie : aucune sortie sans accord explicite
            self.confirmation = Some(Confirmation::SansMasquage(a));
            return;
        }
        self.executer_action(ctx, a);
    }

    fn executer_action(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::Valider | Action::Procedure => {
                let Some(e) = self.editeur.take() else { return };
                let etape = a == Action::Procedure || self.procedure_active;
                let masques = e.masques_actifs();
                match self.enregistrer(&e.image, e.source, &e.fenetre, &e.calque, &masques, e.lignes.as_deref(), etape) {
                    Ok(m) => {
                        self.toast(m.clone(), false);
                        self.vue = if a == Action::Procedure { Vue::Procedure } else { Vue::Capturer };
                        if !self.visible_avant && a == Action::Valider {
                            // capture lancée fenêtre cachée : on retourne au travail, notification discrète
                            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                            self.fenetre_cachee = true;
                            self.notifier(ctx, tr("Capture prête", "Capture ready").into(), m, false);
                        }
                    }
                    Err(err) => {
                        self.toast(err, true);
                        self.editeur = Some(e);
                    }
                }
            }
            Action::EnregistrerSous(p) => match garde::chemin_enregistrer_sous(&p.to_string_lossy()) {
                Ok(p) if std::fs::symlink_metadata(&p).is_ok() => self.confirmation = Some(Confirmation::EcraserFichier(p)),
                Ok(p) => self.ecrire_sous(&p, false),
                Err(err) => self.toast(err, true),
            },
            Action::CopierTexte => {
                let t = self.editeur.as_ref().map(|e| e.texte_visible()).unwrap_or_default();
                match self.copier_texte(&t) {
                    Ok(()) => self.toast(tr("Texte copié (zones masquées remplacées)", "Text copied (masked areas replaced)"), false),
                    Err(e) => self.toast(e, true),
                }
            }
            Action::Annuler => {
                if self.editeur.as_ref().is_some_and(|e| !e.calque.items.is_empty()) {
                    self.confirmation = Some(Confirmation::AbandonnerCapture);
                } else {
                    self.abandonner(ctx);
                }
            }
            Action::ObtenirModeles => self.obtenir_modeles(),
            Action::RelancerOcr => self.relancer_ocr_editeur(),
        }
    }

    /// Écrit l'image finale de l'éditeur : fichier neuf (création exclusive, `0600`), ou remplacement atomique
    /// après confirmation.
    fn ecrire_sous(&mut self, p: &Path, ecraser: bool) {
        let Some(e) = &self.editeur else { return };
        let img = e.rendu(self.reglages.couleur_masque);
        let r = img.to_png().and_then(|png| {
            let res = if ecraser {
                kliche_core::ecrire_atomique(p, &png)
            } else {
                use std::io::Write;
                kliche_core::creer_fichier_prive(p).and_then(|mut f| f.write_all(&png).and_then(|_| f.sync_all()))
            };
            res.map_err(|err| format!("{} : {err}", p.display()))
        });
        match r {
            Ok(()) => self.toast(tf!("Enregistrée : {}", "Saved: {}", p.display()), false),
            Err(err) => self.toast(err, true),
        }
    }

    fn abandonner(&mut self, ctx: &egui::Context) {
        self.editeur = None;
        self.vue = Vue::Capturer;
        if !self.visible_avant {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.fenetre_cachee = true;
        }
    }

    fn logo(&self, grand: bool) -> Option<&TextureHandle> {
        let l = self.logos.as_ref()?;
        let i = match (grand, theme::est_sombre()) {
            (false, false) => 0,
            (false, true) => 1,
            (true, false) => 2,
            (true, true) => 3,
        };
        l.get(i)
    }

    fn entete(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            // logo + nom + chevron : ouvre le menu d'aide au survol, au clic et au clavier
            let debut = ui.cursor().min;
            if let Some(t) = self.logo(false) {
                ui.add(egui::Image::new((t.id(), vec2(28.0, 28.0))));
            }
            ui.label(RichText::new("kliche").size(20.0).strong().color(theme::texte()));
            // chevron dessiné (« ▾ » absent des polices embarquées d'egui)
            let (rc, pc) = ui.allocate_painter(vec2(12.0, 12.0), Sense::hover());
            let c = rc.rect.center();
            pc.add(egui::Shape::line(
                vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.5), c + vec2(4.0, -2.0)],
                Stroke::new(1.8, theme::texte_doux()),
            ));
            let zone = egui::Rect::from_min_max(debut, egui::pos2(ui.cursor().min.x, debut.y + 34.0)).expand2(vec2(4.0, 0.0));
            let r = ui.interact(zone, egui::Id::unique("menu-aide-bouton"), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Menu d'aide", "Help menu")));
            if r.hovered() || r.has_focus() {
                ui.painter().rect_stroke(zone, 4.0, Stroke::new(1.0, theme::bord()), egui::StrokeKind::Inside);
            }
            if r.hovered() {
                self.menu_aide.ouvert = true;
                self.menu_aide.quitte = None;
            }
            if r.clicked() {
                self.menu_aide.ouvert = true;
                self.menu_aide.quitte = None;
            }
            ui.memory_mut(|m| m.data.insert_temp(egui::Id::unique("menu-aide-zone"), zone));
            ui.add_space(18.0);

            // recherche dans l'historique
            let largeur = (ui.available_width() - 330.0).clamp(160.0, 420.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.recherche)
                    .desired_width(largeur)
                    .hint_text(tr("Rechercher dans l'historique (texte, source:, date:)", "Search the history (text, source:, date:)")),
            );
            if r.changed() {
                self.vue = Vue::Historique;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.vue = Vue::Historique;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let libelle_langue = |l: Langue| match l {
                    Langue::Auto => tr("Langue : auto", "Language: auto"),
                    Langue::Fr => "Français",
                    Langue::En => "English",
                };
                let avant = self.reglages.langue;
                egui::ComboBox::from_id_salt("langue")
                    .width(130.0)
                    .selected_text(libelle_langue(avant))
                    .show_ui(ui, |ui| {
                        for l in [Langue::Auto, Langue::Fr, Langue::En] {
                            ui.selectable_value(&mut self.reglages.langue, l, libelle_langue(l));
                        }
                    })
                    .response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Langue", "Language")));
                if self.reglages.langue != avant {
                    appliquer_langue(self.reglages.langue);
                    self.sauver_reglages();
                }
                let libelle_theme = |t: Theme| match t {
                    Theme::Auto => tr("Thème : auto", "Theme: auto"),
                    Theme::Clair => tr("Thème : clair", "Theme: light"),
                    Theme::Sombre => tr("Thème : sombre", "Theme: dark"),
                };
                let avant = self.reglages.theme;
                egui::ComboBox::from_id_salt("theme")
                    .width(130.0)
                    .selected_text(libelle_theme(avant))
                    .show_ui(ui, |ui| {
                        for t in [Theme::Auto, Theme::Clair, Theme::Sombre] {
                            ui.selectable_value(&mut self.reglages.theme, t, libelle_theme(t));
                        }
                    })
                    .response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Thème", "Theme")));
                if self.reglages.theme != avant {
                    self.sauver_reglages();
                }
            });
        });
    }

    fn menu_aide_popup(&mut self, ctx: &egui::Context) {
        if !self.menu_aide.ouvert {
            return;
        }
        let zone = ctx.memory(|m| m.data.get_temp::<egui::Rect>(egui::Id::unique("menu-aide-zone")));
        let Some(zone) = zone else { return };
        let en = i18n::is_en();
        let mut fermer = false;
        let r = egui::Area::new(egui::Id::unique("menu-aide"))
            .order(egui::Order::Foreground)
            .fixed_pos(zone.left_bottom() + vec2(0.0, 2.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(theme::carte()).stroke(Stroke::new(1.0, theme::bord())).inner_margin(6.0).show(
                    ui,
                    |ui| {
                        ui.set_min_width(230.0);
                        for (libelle, url) in liens::liens_aide(en) {
                            let b = ui
                                .add(egui::Button::new(RichText::new(libelle).size(14.0)).frame(false).min_size(vec2(220.0, 28.0)))
                                .on_hover_text(url);
                            if b.clicked() {
                                if let Err(e) = liens::ouvrir(url) {
                                    self.toast(tf!("{url} : {e}", "{url}: {e}"), true);
                                }
                                fermer = true;
                            }
                        }
                    },
                );
            });
        let survol = ctx.pointer_hover_pos().is_some_and(|p| r.response.rect.expand(6.0).contains(p) || zone.expand(4.0).contains(p));
        if survol {
            self.menu_aide.quitte = None;
        } else {
            let t = *self.menu_aide.quitte.get_or_insert_with(Instant::now);
            // le menu se ferme peu après la sortie du pointeur, sauf s'il a été ouvert au clavier
            let clavier = ctx.memory(|m| m.has_focus(egui::Id::unique("menu-aide-bouton")));
            if t.elapsed() > Duration::from_millis(400) && !clavier {
                fermer = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || (ctx.input(|i| i.pointer.any_click()) && !survol) {
            fermer = true;
        }
        if fermer {
            self.menu_aide.ouvert = false;
            self.menu_aide.quitte = None;
        }
    }

    fn navigation(&mut self, ui: &mut Ui) {
        let n_etapes = self.procedure.etapes.len();
        if self.editeur.is_some() {
            self.entree_nav(ui, Vue::Editeur, Icone::Editeur, tr("Éditeur", "Editor"), None);
            ui.add_space(6.0);
        }
        self.entree_nav(ui, Vue::Capturer, Icone::Zone, tr("Capturer", "Capture"), None);
        self.entree_nav(ui, Vue::Historique, Icone::Historique, tr("Historique", "History"), None);
        self.entree_nav(ui, Vue::Procedure, Icone::Procedure, tr("Procédure", "Procedure"), (n_etapes > 0).then_some(n_etapes));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            theme::section(ui, tr("Infrastructure", "Infrastructure"));
        });
        self.entree_nav(ui, Vue::Ports, Icone::Ports, tr("Ports", "Ports"), None);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            theme::section(ui, tr("Administration", "Administration"));
        });
        self.entree_nav(ui, Vue::Reglages, Icone::Reglages, tr("Réglages", "Settings"), None);
        self.entree_nav(ui, Vue::Apropos, Icone::Apropos, tr("À propos", "About"), None);
    }

    fn entree_nav(&mut self, ui: &mut Ui, v: Vue, i: Icone, libelle: &str, badge: Option<usize>) {
        let choisi = self.vue == v;
        let (r, p) = ui.allocate_painter(vec2(ui.available_width(), 34.0), Sense::click());
        let rect = r.rect;
        if choisi {
            p.rect_filled(rect, 0.0, theme::choisi());
            p.rect_filled(egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, theme::accent());
        } else if r.hovered() {
            p.rect_filled(rect, 0.0, theme::carte_hi());
        }
        let c = if choisi { theme::accent() } else { theme::texte_doux() };
        composants::dessiner_icone(&p, egui::Rect::from_min_size(rect.min + vec2(16.0, 8.0), vec2(18.0, 18.0)), i, c);
        p.text(rect.min + vec2(44.0, 17.0), egui::Align2::LEFT_CENTER, libelle, egui::FontId::proportional(14.0), theme::texte());
        if let Some(n) = badge {
            let centre = egui::pos2(rect.right() - 22.0, rect.center().y);
            p.circle_filled(centre, 10.0, theme::principal());
            p.text(centre, egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(12.0), Color32::WHITE);
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, choisi, libelle));
        if r.clicked() {
            self.vue = v;
        }
    }

    fn barre_etat(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let petit = |t: String| RichText::new(t).size(12.0).color(theme::texte_doux());
            ui.label(petit(tf!("Captures : {}", "Captures: {}", self.dossier_captures().display())));
            ui.separator();
            let aff = match self.affichage {
                Affichage::Windows => "Windows",
                Affichage::X11 => "X11",
                Affichage::Wayland => "Wayland",
                Affichage::Inconnu => tr("affichage inconnu", "unknown display"),
            };
            ui.label(petit(aff.to_string()));
            ui.separator();
            let ocr = if self.modeles_ok {
                tr("Lecture du texte : prête", "Text reading: ready")
            } else {
                tr("Lecture du texte : modèles absents", "Text reading: models missing")
            };
            ui.label(petit(ocr.to_string()));
            if self.procedure_active {
                ui.separator();
                ui.label(
                    RichText::new(tf!("Mode procédure : {} étape(s)", "Procedure mode: {} step(s)", self.procedure.etapes.len()))
                        .size(12.0)
                        .color(theme::accent()),
                );
            }
            if let Some(v) = self.version_disponible() {
                ui.separator();
                let r = ui.add(
                    egui::Label::new(
                        RichText::new(tf!("Mise à jour {v} disponible", "Update {v} available")).size(12.0).color(theme::accent()),
                    )
                    .sense(Sense::click()),
                );
                if r.on_hover_text(tr("Ouvrir À propos", "Open About")).clicked() {
                    self.vue = Vue::Apropos;
                }
            }
        });
    }

    /// Version plus récente connue.
    pub fn version_disponible(&self) -> Option<String> {
        let s = self.maj.etat.lock().ok()?;
        s.release.as_ref().filter(|r| maj::newer(&r.version, maj::VERSION)).map(|r| r.version.clone())
    }

    fn toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.depuis.elapsed() < Duration::from_secs(if t.erreur { 9 } else { 5 }));
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let mut fermer = None;
        egui::Area::new(egui::Id::unique("toasts"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-16.0, -36.0))
            .show(ctx, |ui| {
                for (i, t) in self.toasts.iter().enumerate() {
                    let bord = if t.erreur { theme::erreur() } else { theme::accent() };
                    let r = egui::Frame::new()
                        .fill(theme::carte())
                        .stroke(Stroke::new(1.0, theme::bord()))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin { left: 14, right: 12, top: 8, bottom: 8 })
                        .show(ui, |ui| {
                            ui.set_max_width(420.0);
                            ui.add(
                                egui::Label::new(RichText::new(&t.texte).color(if t.erreur { theme::erreur() } else { theme::texte() }))
                                    .wrap(),
                            );
                        });
                    let rect = r.response.rect;
                    ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(4.0, rect.height())), 2.0, bord);
                    if r.response.interact(Sense::click()).clicked() {
                        fermer = Some(i);
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some(i) = fermer {
            self.toasts.remove(i);
        }
    }

    /// Petite fenêtre de notification (fenêtre principale cachée), en bas à droite de l'écran de la capture.
    fn notification(&mut self, ctx: &egui::Context) {
        if !self.fenetre_cachee {
            if let Some(n) = self.notif.take() {
                self.toast(n.texte, n.erreur);
            }
            return;
        }
        let Some(n) = &self.notif else { return };
        let e = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.25);
        let taille = vec2(400.0, 84.0);
        let pos = egui::pos2(n.coin.0 as f32 / e - taille.x - 18.0, n.coin.1 as f32 / e - taille.y - 54.0);
        let b = egui::ViewportBuilder::default()
            .with_title("kliche")
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_position(pos)
            .with_inner_size(taille);
        let (titre, texte, erreur, attente) = (n.titre.clone(), n.texte.clone(), n.erreur, n.attente);
        let mut fermer = false;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("kliche-notification"), b, |ui, _| {
            let fond = theme::carte();
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(fond).stroke(Stroke::new(1.0, theme::bord())).inner_margin(egui::Margin {
                    left: 16,
                    right: 12,
                    top: 10,
                    bottom: 10,
                }))
                .show(ui, |ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(rect.min - vec2(16.0, 10.0), vec2(5.0, rect.height() + 20.0)),
                        0.0,
                        if erreur { theme::erreur() } else { theme::principal() },
                    );
                    ui.label(RichText::new(titre.as_str()).strong().size(14.0).color(if erreur {
                        theme::erreur()
                    } else {
                        theme::texte()
                    }));
                    ui.add(egui::Label::new(RichText::new(texte.as_str()).size(13.0).color(theme::texte())).truncate());
                    if attente {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let aide = if attente {
                        tr("Ouvrir dans l'éditeur", "Open in the editor")
                    } else {
                        tr("Cliquer pour fermer", "Click to close")
                    };
                    if ui.interact(rect, egui::Id::unique("notif-clic"), Sense::click()).on_hover_text(aide).clicked() {
                        fermer = true;
                    }
                });
        });
        if fermer {
            if attente {
                self.express_vers_editeur(ctx);
            } else {
                self.notif = None;
            }
        }
    }

    fn confirmations(&mut self, ctx: &egui::Context) {
        let Some(c) = self.confirmation.clone() else { return };
        let mut reponse: Option<bool> = None;
        let mut c2 = c.clone();
        let m = egui::Modal::new(egui::Id::unique("confirmation")).frame(egui::Frame::popup(&ctx.global_style()).fill(theme::carte()).inner_margin(18.0)).show(ctx, |ui| {
            ui.set_max_width(480.0);
            let (titre, texte, bouton) = match &c {
                Confirmation::RetirerEntree { fichier, .. } => (
                    tr("Retirer de l'historique", "Remove from history"),
                    tf!(
                        "Retirer « {} » de l'historique ?",
                        "Remove “{}” from the history?",
                        fichier.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                    ),
                    tr("Retirer", "Remove"),
                ),
                Confirmation::RetirerEtape(i) => (
                    tr("Retirer l'étape", "Remove the step"),
                    tf!("Retirer l'étape {} de la procédure ? Le fichier image reste dans le dossier des captures.", "Remove step {} from the procedure? The image file stays in the captures folder.", i + 1),
                    tr("Retirer", "Remove"),
                ),
                Confirmation::NouvelleProcedure => (
                    tr("Nouvelle procédure", "New procedure"),
                    tf!(
                        "Vider la procédure « {} » ({} étape(s)) ? Les images restent dans le dossier des captures ; exportez d'abord si besoin.",
                        "Clear the procedure “{}” ({} step(s))? The images stay in the captures folder; export first if needed.",
                        if self.procedure.titre.is_empty() { tr("sans titre", "untitled") } else { self.procedure.titre.as_str() },
                        self.procedure.etapes.len()
                    ),
                    tr("Vider", "Clear"),
                ),
                Confirmation::AbandonnerCapture => (
                    tr("Abandonner la capture", "Discard the capture"),
                    tr("Abandonner cette capture et ses annotations ? Elle ne sera ni copiée ni enregistrée.", "Discard this capture and its annotations? It will be neither copied nor saved.").to_string(),
                    tr("Abandonner", "Discard"),
                ),
                Confirmation::SansMasquage(a) => (
                    tr("Masquage automatique pas terminé", "Automatic masking not finished"),
                    tr(
                        "La lecture du texte n'est pas finie : les adresses, e-mails et jetons ne seront pas masqués automatiquement. Continuer sans masquage automatique ?",
                        "Text reading is not finished: addresses, e-mails and tokens will not be masked automatically. Continue without automatic masking?",
                    )
                    .to_string(),
                    match a {
                        Action::EnregistrerSous(_) => tr("Enregistrer sans masquage", "Save without masking"),
                        Action::Procedure => tr("Ajouter sans masquage", "Add without masking"),
                        _ => tr("Copier sans masquage", "Copy without masking"),
                    },
                ),
                Confirmation::EcraserFichier(p) => (
                    tr("Remplacer le fichier", "Replace the file"),
                    tf!("« {} » existe déjà. Le remplacer ?", "“{}” already exists. Replace it?", p.display()),
                    tr("Remplacer", "Replace"),
                ),
                Confirmation::PurgerHistorique => (
                    tr("Appliquer la rétention", "Apply retention"),
                    tf!(
                        "Retirer de l'historique les captures de plus de {} jour(s) et supprimer leurs fichiers du dossier des captures ?",
                        "Remove captures older than {} day(s) from the history and delete their files from the captures folder?",
                        self.reglages.retention_jours
                    ),
                    tr("Supprimer", "Delete"),
                ),
            };
            ui.label(RichText::new(titre).size(17.0).strong());
            ui.add_space(6.0);
            ui.add(egui::Label::new(texte).wrap());
            if let Confirmation::RetirerEntree { supprimer_fichier, .. } = &mut c2 {
                ui.add_space(6.0);
                ui.checkbox(supprimer_fichier, tr("Supprimer aussi le fichier image", "Also delete the image file"));
            }
            let irreversible = matches!(&c2, Confirmation::RetirerEntree { supprimer_fichier: true, .. } | Confirmation::PurgerHistorique | Confirmation::EcraserFichier(_));
            if irreversible {
                ui.add_space(4.0);
                composants::avertissement(ui, tr("Suppression définitive du fichier.", "The file is deleted for good."));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if composants::bouton_danger(ui, bouton).clicked() {
                    reponse = Some(true);
                }
                if composants::bouton(ui, tr("Annuler", "Cancel")).clicked() {
                    reponse = Some(false);
                }
            });
        });
        if m.should_close() && reponse.is_none() {
            reponse = Some(false);
        }
        match reponse {
            Some(true) => {
                self.confirmation = None;
                self.confirmer(ctx, c2);
            }
            Some(false) => self.confirmation = None,
            None => self.confirmation = Some(c2),
        }
    }

    fn confirmer(&mut self, ctx: &egui::Context, c: Confirmation) {
        match c {
            Confirmation::RetirerEntree { id, fichier, supprimer_fichier } => {
                let dossier = self.dossier_captures();
                match self.hist.retirer(&id, supprimer_fichier, &dossier) {
                    Ok(_) => {
                        self.vignettes.oublier(&fichier);
                        self.cache_hist = None;
                        self.toast(
                            tf!(
                                "Retirée : {}",
                                "Removed: {}",
                                fichier.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                            ),
                            false,
                        );
                    }
                    Err(e) => self.toast(e.to_string(), true),
                }
            }
            Confirmation::RetirerEtape(i) => {
                self.procedure.retirer(i);
                self.sauver_procedure();
            }
            Confirmation::NouvelleProcedure => {
                self.procedure = Procedure::nouvelle("", &chrono::Local::now().format("%Y-%m-%d").to_string());
                self.dernier_export = None;
                self.sauver_procedure();
            }
            Confirmation::AbandonnerCapture => self.abandonner(ctx),
            Confirmation::SansMasquage(a) => self.executer_action(ctx, a),
            Confirmation::EcraserFichier(p) => self.ecrire_sous(&p, true),
            Confirmation::PurgerHistorique => {
                let dossier = self.dossier_captures();
                match sortie::appliquer_retention(&self.reglages, &self.hist, &dossier) {
                    Ok(n) => {
                        self.cache_hist = None;
                        self.toast(tf!("{n} capture(s) retirée(s)", "{n} capture(s) removed"), false);
                    }
                    Err(e) => self.toast(e.to_string(), true),
                }
            }
        }
    }
}

/// Bandeau de l'éditeur quand le masquage express n'a pas pu se faire.
fn avertissement_masquage() -> String {
    tr(
        "Masquage automatique non fait : rien n'a été copié ni enregistré. Vérifiez l'image et masquez à la main avant de valider.",
        "Automatic masking not done: nothing was copied or saved. Check the image and mask by hand before confirming.",
    )
    .into()
}

/// Langue de l'interface selon le réglage (auto = langue du système).
pub fn appliquer_langue(l: Langue) {
    i18n::set(match l {
        Langue::Auto => i18n::system(),
        Langue::Fr => Lang::Fr,
        Langue::En => Lang::En,
    });
}

/// Fige le bureau (X11, Windows) ou le demande au portail (Wayland) — fil de fond.
fn acquerir(d: Demande, affichage: Affichage) -> Result<Bureau, String> {
    if affichage == Affichage::Wayland {
        let image = kliche_capture::portail(d == Demande::Fenetre)?;
        let (w, h) = (image.w, image.h);
        return Ok(Bureau {
            ecrans: vec![Ecran { nom: String::new(), rect: Rect::new(0, 0, w, h), principal: true }],
            fenetres: vec![],
            curseur: ((w / 2) as i32, (h / 2) as i32),
            origine: (0, 0),
            image,
        });
    }
    kliche_capture::figer()
}

/// Nom de fichier lisible d'un chemin.
pub fn nom_fichier(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}
