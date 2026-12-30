// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lecture du texte en tâche de fond : l'interface reste fluide pendant l'OCR (de l'ordre de la seconde pour
//! un écran). Le moteur est chargé à la première demande et gardé ensuite.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use kliche_core::image::Rgba;
use kliche_core::masque::LigneOcr;

#[derive(Debug)]
pub enum Reponse {
    Lignes(u64, Vec<LigneOcr>),
    /// Modèles absents ou altérés : masquage automatique indisponible (l'interface propose de les obtenir).
    SansModeles(u64),
    Erreur(u64, String),
}

impl Reponse {
    pub fn id(&self) -> u64 {
        match self {
            Reponse::Lignes(i, _) | Reponse::SansModeles(i) | Reponse::Erreur(i, _) => *i,
        }
    }
}

pub struct TacheOcr {
    tx: Sender<(u64, Arc<Rgba>)>,
    rx: Receiver<Reponse>,
}

impl TacheOcr {
    /// `dossiers` : où chercher les modèles (voir `kliche_ocr::dossiers_modeles`), relus à chaque demande tant
    /// que le moteur n'est pas chargé (modèles téléchargés entre-temps).
    pub fn lancer(dossiers: Vec<PathBuf>, reveil: impl Fn() + Send + 'static) -> TacheOcr {
        let (tx, rx_req) = channel::<(u64, Arc<Rgba>)>();
        let (tx_rep, rx) = channel();
        let _ = std::thread::Builder::new().name("kliche-ocr".into()).spawn(move || {
            let mut moteur: Option<kliche_ocr::Ocr> = None;
            while let Ok((id, img)) = rx_req.recv() {
                // ne lire que la demande la plus récente
                let (mut id, mut img) = (id, img);
                while let Ok((i, m)) = rx_req.try_recv() {
                    (id, img) = (i, m);
                }
                if moteur.is_none() {
                    match kliche_ocr::trouver_modeles(&dossiers) {
                        Some(d) => match kliche_ocr::Ocr::charger(&d) {
                            Ok(m) => moteur = Some(m),
                            Err(e) => {
                                let _ = tx_rep.send(Reponse::Erreur(id, e));
                                reveil();
                                continue;
                            }
                        },
                        None => {
                            let _ = tx_rep.send(Reponse::SansModeles(id));
                            reveil();
                            continue;
                        }
                    }
                }
                let r = match moteur.as_ref().map(|m| m.lire(&img)) {
                    Some(Ok(l)) => Reponse::Lignes(id, l),
                    Some(Err(e)) => Reponse::Erreur(id, e),
                    None => Reponse::SansModeles(id),
                };
                if tx_rep.send(r).is_err() {
                    break;
                }
                reveil();
            }
        });
        TacheOcr { tx, rx }
    }

    pub fn demander(&self, id: u64, img: Arc<Rgba>) {
        let _ = self.tx.send((id, img));
    }

    /// Réponse arrivée, sans attendre.
    pub fn recevoir(&self) -> Option<Reponse> {
        self.rx.try_recv().ok()
    }

    /// Réponse arrivée, en attendant au plus `delai` (mode sans éditeur).
    pub fn attendre(&self, delai: std::time::Duration) -> Option<Reponse> {
        self.rx.recv_timeout(delai).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sans_modeles() {
        let d = tempfile::tempdir().unwrap();
        let t = TacheOcr::lancer(vec![d.path().to_path_buf()], || {});
        t.demander(7, Arc::new(Rgba::new(10, 10, [255; 4])));
        match t.attendre(std::time::Duration::from_secs(5)).unwrap() {
            Reponse::SansModeles(7) => {}
            r => panic!("{r:?}"),
        }
    }
}
