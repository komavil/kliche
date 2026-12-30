// SPDX-License-Identifier: AGPL-3.0-or-later
//! Windows : bureau virtuel copié par GDI (`BitBlt` + `CAPTUREBLT`, image composée par DWM, fenêtres en couches
//! comprises) dans une section DIB 32 bits ; écrans par `EnumDisplayMonitors` ; fenêtres par `EnumWindows`
//! (ordre d'empilement, la plus haute d'abord) avec le cadre visible `DWMWA_EXTENDED_FRAME_BOUNDS` (sans ombre ni
//! bordure de redimensionnement invisible), les fenêtres masquées par DWM (`DWMWA_CLOAKED`, autres bureaux
//! virtuels, applis suspendues) écartées. Coordonnées en pixels physiques : l'appli se déclare « DPI par écran
//! v2 » au démarrage.
//!
//! Pas de Windows.Graphics.Capture ici : pour une image figée, BitBlt suffit, sans bordure jaune ni demande
//! d'accord ; WGC (ou la duplication DXGI) servira à la vidéo courte (feuille de route).

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetCursorPos, GetSystemMetrics, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    WS_EX_TOOLWINDOW,
};

use kliche_core::image::{Rect, Rgba};

use crate::{Bureau, Ecran, Fenetre};

fn copier_bureau(x: i32, y: i32, w: i32, h: i32) -> Result<Vec<u8>, String> {
    unsafe {
        let ecran: HDC = GetDC(std::ptr::null_mut());
        if ecran.is_null() {
            return Err("GetDC".into());
        }
        let mem = CreateCompatibleDC(ecran);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // de haut en bas
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let res = if dib.is_null() || bits.is_null() {
            Err("CreateDIBSection".to_string())
        } else {
            let ancien = SelectObject(mem, dib);
            let ok = BitBlt(mem, 0, 0, w, h, ecran, x, y, SRCCOPY | CAPTUREBLT) != 0;
            let data = ok.then(|| std::slice::from_raw_parts(bits as *const u8, w as usize * h as usize * 4).to_vec());
            SelectObject(mem, ancien);
            DeleteObject(dib);
            data.ok_or_else(|| "BitBlt".to_string())
        };
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), ecran);
        res
    }
}

unsafe extern "system" fn un_ecran(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> windows_sys::core::BOOL {
    let v = unsafe { &mut *(l as *mut Vec<Ecran>) };
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(m, &mut info as *mut MONITORINFOEXW as *mut _) } != 0 {
        let r = info.monitorInfo.rcMonitor;
        let n = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        v.push(Ecran {
            nom: String::from_utf16_lossy(&info.szDevice[..n]),
            rect: Rect::new(r.left, r.top, (r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32),
            principal: info.monitorInfo.dwFlags & 1 != 0,
        });
    }
    1
}

struct Collecte {
    moi: u32,
    fenetres: Vec<Fenetre>,
}

unsafe extern "system" fn une_fenetre(h: HWND, l: LPARAM) -> windows_sys::core::BOOL {
    let c = unsafe { &mut *(l as *mut Collecte) };
    unsafe {
        if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            return 1;
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == c.moi {
            return 1;
        }
        let mut cache = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cache as *mut u32 as *mut c_void, 4) == 0 && cache != 0 {
            return 1;
        }
        let mut r: RECT = std::mem::zeroed();
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        ) != 0
        {
            return 1;
        }
        let n = GetWindowTextLengthW(h);
        if n <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; n as usize + 1];
        let lu = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        let titre = String::from_utf16_lossy(&buf[..lu.max(0) as usize]);
        c.fenetres
            .push(Fenetre { titre, rect: Rect::new(r.left, r.top, (r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32) });
    }
    1
}

pub fn figer() -> Result<Bureau, String> {
    let (x, y, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if w <= 0 || h <= 0 {
        return Err("bureau virtuel vide".into());
    }
    let image = Rgba::from_bgra(w as u32, h as u32, copier_bureau(x, y, w, h)?)?;
    let mut ecrans: Vec<Ecran> = vec![];
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(un_ecran), &mut ecrans as *mut Vec<Ecran> as LPARAM) };
    let mut c = Collecte { moi: unsafe { GetCurrentProcessId() }, fenetres: vec![] };
    unsafe { EnumWindows(Some(une_fenetre), &mut c as *mut Collecte as LPARAM) };
    let fenetres = crate::nettoyer_fenetres(c.fenetres, Rect::new(x, y, w as u32, h as u32));
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    Ok(Bureau { image, origine: (x, y), ecrans, fenetres, curseur: (p.x, p.y) })
}
