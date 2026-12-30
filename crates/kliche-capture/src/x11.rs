// SPDX-License-Identifier: AGPL-3.0-or-later
//! X11 : image de la fenêtre racine (`GetImage`, ZPixmap 32 bits), écrans par RandR (`GetMonitors`), fenêtres
//! par `_NET_CLIENT_LIST_STACKING` (norme EWMH), pointeur par `QueryPointer`. Client x11rb en Rust pur.

use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, MapState, Window};
use x11rb::rust_connection::RustConnection;

use kliche_core::image::{Rect, Rgba};

use crate::{Bureau, Ecran, Fenetre};

fn err(e: impl std::fmt::Display) -> String {
    format!("X11 : {e}")
}

struct Atomes {
    client_list: u32,
    frame: u32,
    gtk_frame: u32,
    nom: u32,
    utf8: u32,
    pid: u32,
    etat: u32,
    cache: u32,
}

fn atome(c: &RustConnection, n: &str) -> Result<u32, String> {
    Ok(c.intern_atom(false, n.as_bytes()).map_err(err)?.reply().map_err(err)?.atom)
}

fn cardinaux(c: &RustConnection, w: Window, prop: u32, ty: u32, n: u32) -> Option<Vec<u32>> {
    let r = c.get_property(false, w, prop, ty, 0, n).ok()?.reply().ok()?;
    let v: Vec<u32> = r.value32()?.collect();
    (!v.is_empty()).then_some(v)
}

pub fn figer() -> Result<Bureau, String> {
    let (c, n) = x11rb::connect(None).map_err(err)?;
    let ecran = &c.setup().roots[n];
    let racine = ecran.root;
    let (w, h) = (ecran.width_in_pixels as u32, ecran.height_in_pixels as u32);

    let img = c.get_image(ImageFormat::Z_PIXMAP, racine, 0, 0, w as u16, h as u16, !0).map_err(err)?.reply().map_err(err)?;
    let bpp = c.setup().pixmap_formats.iter().find(|f| f.depth == img.depth).map(|f| f.bits_per_pixel).unwrap_or(0);
    if bpp != 32 {
        return Err(format!("X11 : {bpp} bits par pixel (profondeur {}) non pris en charge", img.depth));
    }
    let mut data = img.data;
    if c.setup().image_byte_order == ImageOrder::MSB_FIRST {
        // XRGB -> BGRX
        for p in data.as_chunks_mut::<4>().0 {
            p.reverse();
        }
    }
    let image = Rgba::from_bgra(w, h, data)?;

    let mut ecrans = vec![];
    if let Ok(r) = c.randr_get_monitors(racine, true).map_err(err).and_then(|x| x.reply().map_err(err)) {
        for m in r.monitors {
            let nom = c.get_atom_name(m.name).ok().and_then(|x| x.reply().ok()).map(|x| String::from_utf8_lossy(&x.name).to_string());
            ecrans.push(Ecran {
                nom: nom.unwrap_or_default(),
                rect: Rect::new(m.x as i32, m.y as i32, m.width as u32, m.height as u32),
                principal: m.primary,
            });
        }
    }
    if ecrans.is_empty() {
        ecrans.push(Ecran { nom: "X11".into(), rect: Rect::new(0, 0, w, h), principal: true });
    }

    let a = Atomes {
        client_list: atome(&c, "_NET_CLIENT_LIST_STACKING")?,
        frame: atome(&c, "_NET_FRAME_EXTENTS")?,
        gtk_frame: atome(&c, "_GTK_FRAME_EXTENTS")?,
        nom: atome(&c, "_NET_WM_NAME")?,
        utf8: atome(&c, "UTF8_STRING")?,
        pid: atome(&c, "_NET_WM_PID")?,
        etat: atome(&c, "_NET_WM_STATE")?,
        cache: atome(&c, "_NET_WM_STATE_HIDDEN")?,
    };
    let mut fenetres = vec![];
    let moi = std::process::id();
    if let Some(liste) = cardinaux(&c, racine, a.client_list, AtomEnum::WINDOW.into(), 4096) {
        for &f in liste.iter().rev() {
            if let Some(x) = fenetre(&c, racine, f, &a, moi) {
                fenetres.push(x);
            }
        }
    }
    let fenetres = crate::nettoyer_fenetres(fenetres, Rect::new(0, 0, w, h));

    let p = c.query_pointer(racine).map_err(err)?.reply().map_err(err)?;
    Ok(Bureau { image, origine: (0, 0), ecrans, fenetres, curseur: (p.root_x as i32, p.root_y as i32) })
}

fn fenetre(c: &RustConnection, racine: Window, f: Window, a: &Atomes, moi: u32) -> Option<Fenetre> {
    let attr = c.get_window_attributes(f).ok()?.reply().ok()?;
    if attr.map_state != MapState::VIEWABLE {
        return None;
    }
    if cardinaux(c, f, a.pid, AtomEnum::CARDINAL.into(), 1).is_some_and(|v| v[0] == moi) {
        return None;
    }
    if cardinaux(c, f, a.etat, AtomEnum::ATOM.into(), 64).is_some_and(|v| v.contains(&a.cache)) {
        return None;
    }
    let g = c.get_geometry(f).ok()?.reply().ok()?;
    let t = c.translate_coordinates(f, racine, 0, 0).ok()?.reply().ok()?;
    let (mut x, mut y, mut w, mut h) = (t.dst_x as i64, t.dst_y as i64, g.width as i64, g.height as i64);
    if let Some(e) = cardinaux(c, f, a.frame, AtomEnum::CARDINAL.into(), 4).filter(|v| v.len() == 4) {
        // cadre du gestionnaire de fenêtres (barre de titre, bords) : inclus
        let (l, r, tp, b) = (e[0] as i64, e[1] as i64, e[2] as i64, e[3] as i64);
        x -= l;
        y -= tp;
        w += l + r;
        h += tp + b;
    }
    if let Some(e) = cardinaux(c, f, a.gtk_frame, AtomEnum::CARDINAL.into(), 4).filter(|v| v.len() == 4) {
        // ombre dessinée par l'appli (décorations côté client) : exclue
        let (l, r, tp, b) = (e[0] as i64, e[1] as i64, e[2] as i64, e[3] as i64);
        x += l;
        y += tp;
        w -= l + r;
        h -= tp + b;
    }
    if w <= 0 || h <= 0 {
        return None;
    }
    let titre = c
        .get_property(false, f, a.nom, a.utf8, 0, 256)
        .ok()
        .and_then(|r| r.reply().ok())
        .filter(|r| !r.value.is_empty())
        .or_else(|| c.get_property(false, f, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 256).ok().and_then(|r| r.reply().ok()))
        .map(|r| String::from_utf8_lossy(&r.value).to_string())
        .unwrap_or_default();
    Some(Fenetre { titre, rect: Rect::new(x as i32, y as i32, w as u32, h as u32) })
}
