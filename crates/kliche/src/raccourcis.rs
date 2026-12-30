// SPDX-License-Identifier: AGPL-3.0-or-later
//! Raccourcis globaux (crate `global-hotkey`) : Windows (`RegisterHotKey`) et Linux X11 (`XGrabKey`).
//! Sous Wayland, une appli ne peut pas réserver une touche globale : on lie `kliche --zone` (etc.) à un
//! raccourci dans les réglages du bureau (voir le README), la demande arrive par [`crate::ipc`].
//!
//! Format des raccourcis : `Ctrl+Shift+1`, `Alt+PrintScreen`, `Super+Shift+S`… (modificateurs `Ctrl`, `Alt`,
//! `Shift`, `Super` ; touche : lettre, chiffre, `F1`…`F24`, `PrintScreen`…). Texte vide = pas de raccourci.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::demande::Demande;

/// Lit un raccourci (`None` pour un texte vide).
pub fn analyser(texte: &str) -> Result<Option<HotKey>, String> {
    let t = texte.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.len() > 60 {
        return Err("raccourci trop long".into());
    }
    HotKey::from_str(t).map(Some).map_err(|e| e.to_string())
}

pub struct Raccourcis {
    manager: GlobalHotKeyManager,
    poses: Vec<HotKey>,
    ids: Arc<Mutex<HashMap<u32, Demande>>>,
}

impl Raccourcis {
    /// Crée le gestionnaire (Windows : sur le fil de la boucle d'événements, donc le fil principal) et lance
    /// le fil qui transmet les appuis à `tx`, puis appelle `reveil` (redemande une image de l'interface).
    pub fn nouveau(tx: Sender<Demande>, reveil: impl Fn() + Send + 'static) -> Result<Raccourcis, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let ids: Arc<Mutex<HashMap<u32, Demande>>> = Arc::default();
        let ids2 = ids.clone();
        std::thread::Builder::new()
            .name("kliche-raccourcis".into())
            .spawn(move || {
                while let Ok(ev) = GlobalHotKeyEvent::receiver().recv() {
                    if ev.state != HotKeyState::Pressed {
                        continue;
                    }
                    let d = ids2.lock().ok().and_then(|m| m.get(&ev.id).copied());
                    if let Some(d) = d {
                        if tx.send(d).is_err() {
                            break;
                        }
                        reveil();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Raccourcis { manager, poses: vec![], ids })
    }

    /// Remplace les raccourcis posés. Renvoie, pour chaque raccourci refusé, la demande et la raison (touche
    /// déjà prise par une autre appli, texte illisible).
    pub fn appliquer(&mut self, r: &kliche_core::reglages::Raccourcis) -> Vec<(Demande, String)> {
        for h in self.poses.drain(..) {
            let _ = self.manager.unregister(h);
        }
        let mut erreurs = vec![];
        let mut ids = HashMap::new();
        for (d, t) in
            [(Demande::Zone, &r.zone), (Demande::Fenetre, &r.fenetre), (Demande::Ecran, &r.ecran), (Demande::MemeZone, &r.meme_zone)]
        {
            match analyser(t) {
                Ok(None) => {}
                Ok(Some(h)) => match self.manager.register(h) {
                    Ok(()) => {
                        ids.insert(h.id(), d);
                        self.poses.push(h);
                    }
                    Err(e) => erreurs.push((d, e.to_string())),
                },
                Err(e) => erreurs.push((d, e)),
            }
        }
        if let Ok(mut m) = self.ids.lock() {
            *m = ids;
        }
        erreurs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture() {
        assert!(analyser("").unwrap().is_none());
        assert!(analyser("Ctrl+Shift+1").unwrap().is_some());
        assert!(analyser("Alt+PrintScreen").unwrap().is_some());
        assert!(analyser("Super+Shift+S").unwrap().is_some());
        assert!(analyser("Ctrl+Shift").is_err());
        assert!(analyser("Ctrl+Toto").is_err());
        assert!(analyser(&"Ctrl+".repeat(20)).is_err());
        assert_eq!(analyser("ctrl+shift+1").unwrap(), analyser("Ctrl+Shift+1").unwrap());
    }

    #[test]
    fn valeurs_par_defaut_lisibles() {
        let r = kliche_core::reglages::Raccourcis::default();
        for t in [&r.zone, &r.fenetre, &r.ecran, &r.meme_zone] {
            assert!(analyser(t).unwrap().is_some(), "{t}");
        }
    }
}
