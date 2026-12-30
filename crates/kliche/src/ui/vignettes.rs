// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images pour l'interface : réduction (vignettes, texture trop grande pour la carte graphique), conversion en
//! image egui, et vignettes de l'historique lues en tâche de fond (l'interface ne bloque jamais sur un PNG).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};
use kliche_core::image::Rgba;

/// Plus grand côté d'une vignette (pixels).
pub const COTE_VIGNETTE: u32 = 360;
/// Fichier plus gros ignoré pour une vignette (garde-fou).
const MAX_FICHIER: u64 = 256 * 1024 * 1024;

/// Image réduite par moyenne de blocs pour que son plus grand côté tienne dans `max_cote` (copie si elle tient).
pub fn reduire(img: &Rgba, max_cote: u32) -> Rgba {
    let cote = img.w.max(img.h);
    if cote <= max_cote || max_cote == 0 {
        return img.clone();
    }
    let f = cote.div_ceil(max_cote);
    let (w, h) = ((img.w / f).max(1), (img.h / f).max(1));
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut s = [0u32; 4];
            let mut n = 0u32;
            for yy in y * f..((y + 1) * f).min(img.h) {
                let ligne = (yy * img.w) as usize * 4;
                for xx in x * f..((x + 1) * f).min(img.w) {
                    let i = ligne + xx as usize * 4;
                    for c in 0..4 {
                        s[c] += img.data[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                data[o + c] = (s[c] / n.max(1)) as u8;
            }
        }
    }
    Rgba { w, h, data }
}

/// Image egui (RGBA non prémultipliée).
pub fn en_couleur(img: &Rgba) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.w as usize, img.h as usize], &img.data)
}

/// Texture d'une image, réduite si elle dépasse la taille permise par la carte graphique.
pub fn texture(ctx: &egui::Context, nom: &str, img: &Rgba, options: TextureOptions) -> TextureHandle {
    let max = ctx.input(|i| i.max_texture_side).max(1024) as u32;
    if img.w.max(img.h) > max {
        ctx.load_texture(nom, en_couleur(&reduire(img, max)), options)
    } else {
        ctx.load_texture(nom, en_couleur(img), options)
    }
}

/// Lit et réduit un PNG (fil de fond).
pub fn lire_vignette(p: &Path) -> Option<Rgba> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() || m.len() > MAX_FICHIER {
        return None;
    }
    let img = Rgba::from_png(&std::fs::read(p).ok()?).ok()?;
    Some(reduire(&img, COTE_VIGNETTE))
}

/// Vignettes de l'historique et de la procédure, lues par un fil de fond et gardées en mémoire.
pub struct Vignettes {
    tx: Sender<PathBuf>,
    rx: Receiver<(PathBuf, Option<Rgba>)>,
    pretes: HashMap<PathBuf, Option<TextureHandle>>,
    demandees: HashSet<PathBuf>,
}

impl Vignettes {
    pub fn nouveau(reveil: impl Fn() + Send + 'static) -> Vignettes {
        let (tx, rx_req) = channel::<PathBuf>();
        let (tx_rep, rx) = channel();
        let _ = std::thread::Builder::new().name("kliche-vignettes".into()).spawn(move || {
            while let Ok(p) = rx_req.recv() {
                let v = lire_vignette(&p);
                if tx_rep.send((p, v)).is_err() {
                    break;
                }
                reveil();
            }
        });
        Vignettes { tx, rx, pretes: HashMap::new(), demandees: HashSet::new() }
    }

    /// Range les vignettes arrivées (une fois par image).
    pub fn recevoir(&mut self, ctx: &egui::Context) {
        while let Ok((p, v)) = self.rx.try_recv() {
            self.demandees.remove(&p);
            let t = v.map(|i| ctx.load_texture(format!("vignette:{}", p.display()), en_couleur(&i), TextureOptions::LINEAR));
            self.pretes.insert(p, t);
        }
    }

    /// Vignette d'un fichier : `Some(Some(t))` prête, `Some(None)` illisible, `None` en cours de lecture.
    pub fn obtenir(&mut self, p: &Path) -> Option<Option<TextureHandle>> {
        if let Some(t) = self.pretes.get(p) {
            return Some(t.clone());
        }
        if self.demandees.insert(p.to_path_buf()) {
            let _ = self.tx.send(p.to_path_buf());
        }
        None
    }

    /// Oublie une vignette (fichier retiré ou remplacé).
    pub fn oublier(&mut self, p: &Path) {
        self.pretes.remove(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduction_par_blocs() {
        let mut img = Rgba::new(8, 4, [0, 0, 0, 255]);
        for y in 0..4 {
            for x in 0..4 {
                img.set_pixel(x, y, [200, 100, 50, 255]);
            }
        }
        let r = reduire(&img, 2);
        assert_eq!((r.w, r.h), (2, 1));
        assert_eq!(r.pixel(0, 0), [200, 100, 50, 255]);
        assert_eq!(r.pixel(1, 0), [0, 0, 0, 255]);
        assert_eq!(reduire(&img, 8), img, "tient déjà : copie");
        let r = reduire(&Rgba::new(7000, 10, [9; 4]), 360);
        assert!(r.w <= 360 && r.h >= 1);
    }

    #[test]
    fn vignette_lue_en_fond() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.png");
        std::fs::write(&p, Rgba::new(800, 400, [10, 20, 30, 255]).to_png().unwrap()).unwrap();
        let v = lire_vignette(&p).unwrap();
        assert_eq!((v.w, v.h), (266, 133));
        assert!(lire_vignette(&d.path().join("absent.png")).is_none());
        std::fs::write(d.path().join("faux.png"), b"pas une image").unwrap();
        assert!(lire_vignette(&d.path().join("faux.png")).is_none());
    }
}
