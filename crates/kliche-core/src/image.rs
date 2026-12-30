// SPDX-License-Identifier: AGPL-3.0-or-later
//! Image RGBA 8 bits (non prémultipliée), rectangles, découpe, pixellisation, aplat, flou et PNG.
//!
//! Le masquage d'une donnée sensible se fait par **aplat** (pixels remplacés, rien ne reste de l'original) ou par
//! **pixellisation à gros blocs** ; le flou n'est qu'un effet d'annotation : un flou ou une pixellisation fine se
//! retournent (voir docs/etude-technique.md, « Masquage »), d'où l'aplat par défaut.

use std::io::Cursor;

/// Rectangle en pixels de l'image (coin haut gauche inclus, largeur et hauteur).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Rect { x, y, w, h }
    }

    /// Rectangle tendu entre deux points quelconques (glisser de la souris dans n'importe quel sens).
    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> Self {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Rect { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 }
    }

    pub fn right(&self) -> i64 {
        self.x as i64 + self.w as i64
    }

    pub fn bottom(&self) -> i64 {
        self.y as i64 + self.h as i64
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// Partie commune avec `o` (`None` si elle est vide).
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x0 = (self.x as i64).max(o.x as i64);
        let y0 = (self.y as i64).max(o.y as i64);
        let x1 = self.right().min(o.right());
        let y1 = self.bottom().min(o.bottom());
        (x1 > x0 && y1 > y0).then(|| Rect { x: x0 as i32, y: y0 as i32, w: (x1 - x0) as u32, h: (y1 - y0) as u32 })
    }

    /// Plus petit rectangle qui contient les deux.
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x0 = (self.x as i64).min(o.x as i64);
        let y0 = (self.y as i64).min(o.y as i64);
        let x1 = self.right().max(o.right());
        let y1 = self.bottom().max(o.bottom());
        Rect { x: x0 as i32, y: y0 as i32, w: (x1 - x0) as u32, h: (y1 - y0) as u32 }
    }

    /// Agrandi de `m` pixels de chaque côté.
    pub fn grow(&self, m: u32) -> Rect {
        Rect { x: self.x.saturating_sub(m as i32), y: self.y.saturating_sub(m as i32), w: self.w + 2 * m, h: self.h + 2 * m }
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        (px as i64) >= self.x as i64 && (px as i64) < self.right() && (py as i64) >= self.y as i64 && (py as i64) < self.bottom()
    }
}

/// Image RGBA 8 bits, lignes contiguës, sans marge.
#[derive(Clone, PartialEq, Eq)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rgba({}x{})", self.w, self.h)
    }
}

/// Plus grande image acceptée (16 384 × 16 384, soit 1 Gio en RGBA) : garde-fou contre un fichier ou un écran
/// annoncé avec des dimensions absurdes.
pub const MAX_COTE: u32 = 16_384;
/// Nombre de pixels maximal d'une image (80 Mpx, 320 Mo en mémoire : trois écrans 8K) : un PNG de quelques
/// centaines de Ko qui se déplierait en 1 Go est refusé avant décodage.
pub const MAX_PIXELS: u64 = 80_000_000;

impl Rgba {
    /// Image unie.
    pub fn new(w: u32, h: u32, px: [u8; 4]) -> Self {
        let n = w as usize * h as usize;
        let mut data = Vec::with_capacity(n * 4);
        for _ in 0..n {
            data.extend_from_slice(&px);
        }
        Rgba { w, h, data }
    }

    /// Depuis des octets RGBA ; refuse une taille incohérente ou démesurée.
    pub fn from_raw(w: u32, h: u32, data: Vec<u8>) -> Result<Self, String> {
        if w == 0 || h == 0 || w > MAX_COTE || h > MAX_COTE {
            return Err(format!("dimensions refusées : {w}x{h}"));
        }
        if data.len() != w as usize * h as usize * 4 {
            return Err(format!("taille des données incohérente pour {w}x{h} : {} octets", data.len()));
        }
        Ok(Rgba { w, h, data })
    }

    /// Depuis des octets BGRA (Windows GDI, X11 ZPixmap 32 bits) ; l'alpha est forcé à 255.
    pub fn from_bgra(w: u32, h: u32, mut data: Vec<u8>) -> Result<Self, String> {
        for p in data.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        Self::from_raw(w, h, data)
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.w as usize + x as usize) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, px: [u8; 4]) {
        let i = (y as usize * self.w as usize + x as usize) * 4;
        self.data[i..i + 4].copy_from_slice(&px);
    }

    /// Partie de l'image dans `r` (bornée à l'image) ; `None` si `r` est hors de l'image.
    pub fn crop(&self, r: Rect) -> Option<Rgba> {
        let r = r.intersect(&self.bounds())?;
        let mut data = Vec::with_capacity(r.w as usize * r.h as usize * 4);
        for y in r.y as u32..r.y as u32 + r.h {
            let i = (y as usize * self.w as usize + r.x as usize) * 4;
            data.extend_from_slice(&self.data[i..i + r.w as usize * 4]);
        }
        Some(Rgba { w: r.w, h: r.h, data })
    }

    /// Remplit `r` d'une couleur opaque : aucun pixel d'origine ne reste.
    pub fn fill(&mut self, r: Rect, px: [u8; 4]) {
        let Some(r) = r.intersect(&self.bounds()) else { return };
        for y in r.y as u32..r.y as u32 + r.h {
            for x in r.x as u32..r.x as u32 + r.w {
                self.set_pixel(x, y, px);
            }
        }
    }

    /// Pixellise `r` en blocs de `bloc` pixels (moyenne du bloc).
    pub fn pixelate(&mut self, r: Rect, bloc: u32) {
        let bloc = bloc.max(1);
        let Some(r) = r.intersect(&self.bounds()) else { return };
        let (x0, y0) = (r.x as u32, r.y as u32);
        let mut by = y0;
        while by < y0 + r.h {
            let bh = bloc.min(y0 + r.h - by);
            let mut bx = x0;
            while bx < x0 + r.w {
                let bw = bloc.min(x0 + r.w - bx);
                let mut s = [0u64; 4];
                for y in by..by + bh {
                    for x in bx..bx + bw {
                        let p = self.pixel(x, y);
                        for c in 0..4 {
                            s[c] += p[c] as u64;
                        }
                    }
                }
                let n = (bw * bh) as u64;
                let m = [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, (s[3] / n) as u8];
                for y in by..by + bh {
                    for x in bx..bx + bw {
                        self.set_pixel(x, y, m);
                    }
                }
                bx += bw;
            }
            by += bh;
        }
    }

    /// Flou en boîte (trois passes, proche d'un flou gaussien) de rayon `rayon` dans `r`. Effet visuel seulement :
    /// pour cacher une donnée, utiliser [`Rgba::fill`].
    pub fn blur(&mut self, r: Rect, rayon: u32) {
        let Some(r) = r.intersect(&self.bounds()) else { return };
        let Some(mut zone) = self.crop(r) else { return };
        let rayon = rayon.clamp(1, 64) as i64;
        for _ in 0..3 {
            box_pass(&mut zone, rayon, true);
            box_pass(&mut zone, rayon, false);
        }
        self.paste(&zone, r.x, r.y);
    }

    /// Recopie `src` à la position (`x`, `y`) (bornée à l'image).
    pub fn paste(&mut self, src: &Rgba, x: i32, y: i32) {
        for sy in 0..src.h {
            let dy = y as i64 + sy as i64;
            if dy < 0 || dy >= self.h as i64 {
                continue;
            }
            for sx in 0..src.w {
                let dx = x as i64 + sx as i64;
                if dx < 0 || dx >= self.w as i64 {
                    continue;
                }
                self.set_pixel(dx as u32, dy as u32, src.pixel(sx, sy));
            }
        }
    }

    /// Encode en PNG (sans métadonnées : ni date, ni logiciel, ni position).
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.w, self.h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            let mut w = enc.write_header().map_err(|e| e.to_string())?;
            w.write_image_data(&self.data).map_err(|e| e.to_string())?;
        }
        Ok(out)
    }

    /// Décode un PNG (8 bits RGB ou RGBA, gris, palette ; 16 bits ramenés à 8). Dimensions bornées à [`MAX_COTE`].
    pub fn from_png(bytes: &[u8]) -> Result<Rgba, String> {
        let mut dec = png::Decoder::new(Cursor::new(bytes));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
        let mut r = dec.read_info().map_err(|e| e.to_string())?;
        let (w, h) = (r.info().width, r.info().height);
        if w == 0 || h == 0 || w > MAX_COTE || h > MAX_COTE || w as u64 * h as u64 > MAX_PIXELS {
            return Err(format!("dimensions refusées : {w}x{h}"));
        }
        let mut buf = vec![0; r.output_buffer_size().ok_or("PNG trop grand")?];
        let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(info.buffer_size());
        let data = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::GrayscaleAlpha => buf.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err("PNG à palette non déplié".into()),
        };
        Rgba::from_raw(w, h, data)
    }

    /// Octets RGB (sans alpha), pour l'OCR.
    pub fn to_rgb(&self) -> Vec<u8> {
        self.data.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
    }
}

/// Une passe de flou en boîte horizontale ou verticale (somme glissante, bords répétés).
fn box_pass(img: &mut Rgba, r: i64, horiz: bool) {
    let (len, lines) = if horiz { (img.w as i64, img.h) } else { (img.h as i64, img.w) };
    let mut tmp = vec![[0u8; 4]; len as usize];
    for l in 0..lines {
        let at = |i: i64| -> (u32, u32) {
            let i = i.clamp(0, len - 1) as u32;
            if horiz { (i, l) } else { (l, i) }
        };
        let mut s = [0i64; 4];
        for i in -r..=r {
            let (x, y) = at(i);
            let p = img.pixel(x, y);
            for c in 0..4 {
                s[c] += p[c] as i64;
            }
        }
        let n = 2 * r + 1;
        for i in 0..len {
            tmp[i as usize] = [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, (s[3] / n) as u8];
            let (ox, oy) = at(i - r);
            let (nx, ny) = at(i + r + 1);
            let (po, pn) = (img.pixel(ox, oy), img.pixel(nx, ny));
            for c in 0..4 {
                s[c] += pn[c] as i64 - po[c] as i64;
            }
        }
        for i in 0..len {
            let (x, y) = at(i);
            img.set_pixel(x, y, tmp[i as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn damier(w: u32, h: u32) -> Rgba {
        let mut i = Rgba::new(w, h, [0, 0, 0, 255]);
        for y in 0..h {
            for x in 0..w {
                if (x + y) % 2 == 0 {
                    i.set_pixel(x, y, [255, 255, 255, 255]);
                }
            }
        }
        i
    }

    #[test]
    fn rect_points_et_intersection() {
        let r = Rect::from_points((10, 20), (4, 2));
        assert_eq!(r, Rect::new(4, 2, 6, 18));
        assert_eq!(Rect::new(0, 0, 10, 10).intersect(&Rect::new(5, 5, 10, 10)), Some(Rect::new(5, 5, 5, 5)));
        assert_eq!(Rect::new(0, 0, 10, 10).intersect(&Rect::new(10, 0, 5, 5)), None);
        assert_eq!(Rect::new(0, 0, 2, 2).union(&Rect::new(5, 5, 1, 1)), Rect::new(0, 0, 6, 6));
        assert_eq!(Rect::new(5, 5, 2, 2).grow(2), Rect::new(3, 3, 6, 6));
        assert!(Rect::new(0, 0, 2, 2).contains(1, 1) && !Rect::new(0, 0, 2, 2).contains(2, 1));
    }

    #[test]
    fn crop_borne() {
        let i = damier(8, 8);
        let c = i.crop(Rect::new(6, 6, 10, 10)).unwrap();
        assert_eq!((c.w, c.h), (2, 2));
        assert_eq!(c.pixel(0, 0), i.pixel(6, 6));
        assert!(i.crop(Rect::new(20, 20, 2, 2)).is_none());
    }

    #[test]
    fn aplat_efface_tout() {
        let mut i = damier(8, 8);
        i.fill(Rect::new(2, 2, 4, 4), [0, 0, 0, 255]);
        for y in 2..6 {
            for x in 2..6 {
                assert_eq!(i.pixel(x, y), [0, 0, 0, 255]);
            }
        }
        assert_eq!(i.pixel(0, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn pixellisation_moyenne_par_bloc() {
        let mut i = damier(4, 4);
        i.pixelate(i.bounds(), 2);
        let p = i.pixel(0, 0);
        assert!((126..=128).contains(&p[0]), "{p:?}");
        assert_eq!(i.pixel(3, 3), p);
    }

    #[test]
    fn flou_lisse() {
        let mut i = damier(16, 16);
        i.blur(i.bounds(), 2);
        let p = i.pixel(8, 8);
        assert!((100..=155).contains(&p[0]), "{p:?}");
    }

    #[test]
    fn png_aller_retour() {
        let i = damier(5, 3);
        let png = i.to_png().unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(Rgba::from_png(&png).unwrap(), i);
        assert!(Rgba::from_png(b"pas un png").is_err());
    }

    #[test]
    fn tailles_refusees() {
        assert!(Rgba::from_raw(0, 1, vec![]).is_err());
        assert!(Rgba::from_raw(2, 2, vec![0; 15]).is_err());
        assert!(Rgba::from_raw(MAX_COTE + 1, 1, vec![]).is_err());
        // PNG minuscule annonçant 16384 x 16384 : refusé avant toute allocation
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, MAX_COTE, MAX_COTE);
            e.set_color(png::ColorType::Grayscale);
            let mut w = e.write_header().unwrap();
            let _ = w.write_image_data(&[]);
        }
        assert!(Rgba::from_png(&png).is_err());
        let b = Rgba::from_bgra(1, 1, vec![1, 2, 3, 0]).unwrap();
        assert_eq!(b.pixel(0, 0), [3, 2, 1, 255]);
    }
}
