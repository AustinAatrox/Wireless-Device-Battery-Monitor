//! "Change DPI of a stage": the small window behind a right click on one of the hover card's DPI
//! chips. It writes the value to the stage on the mouse (class 04, command 06) on a worker thread
//! and tells the taskbar program (the message it passes in) when the write finished.
//!
//! Runs inside the taskbar process (unlike `rename`, which is its own short-lived process): the
//! window shares the taskbar's message loop, so there is no second process to start for a click.
use std::cell::RefCell;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::gui::{self, Buffer, Face, Fonts, Hits, Theme, rect};
use crate::i18n::{tr, trf};

const CLASS: PCWSTR = w!("BatteryHub.DpiEdit");
const ID_EDIT: i32 = 100;
const ID_SAVE: u32 = 1;
const ID_CANCEL: u32 = 2;
const EM_SETSEL: u32 = 0xB1;
const EM_LIMITTEXT: u32 = 0xC5;
const ES_NUMBER: u32 = 0x2000;

struct Dlg {
    hwnd: HWND,
    edit: HWND,
    owner: HWND,
    msg: u32,
    theme: Theme,
    s: f32,
    fonts: Fonts,
    buf: Option<Buffer>,
    hits: Hits,
    hover: Option<u32>,
    vid: u16,
    pid: u16,
    slot: usize,
    key: String,
    error: Option<String>,
    edit_brush: HBRUSH,
}

impl Drop for Dlg {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.edit_brush.0));
        }
    }
}

thread_local! {
    static DLG: RefCell<Option<Dlg>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Dlg) -> R) -> Option<R> {
    DLG.with(|d| d.try_borrow_mut().ok().and_then(|mut d| d.as_mut().map(f)))
}

fn wnd() -> Option<HWND> {
    DLG.with(|d| d.borrow().as_ref().map(|d| d.hwnd).filter(|h| !h.0.is_null()))
}

/// Starts the dialog for stage `slot` of the device `vid:pid` (one at a time).
#[allow(clippy::too_many_arguments)]
pub fn open(owner: HWND, msg: u32, vid: u16, pid: u16, slot: usize, value: u16, key: String, name: &str) {
    unsafe {
        if let Some(h) = wnd() {
            let _ = DestroyWindow(h);
        }
        DLG.with(|c| *c.borrow_mut() = None);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let dpi = GetDpiForWindow(owner).max(96);
        let s = dpi as f32 / 96.0;
        let style = WS_CAPTION | WS_SYSMENU;
        let mut wr = RECT { left: 0, top: 0, right: (420.0 * s) as i32, bottom: (236.0 * s) as i32 };
        let _ = AdjustWindowRectExForDpi(&mut wr, style, false, WINDOW_EX_STYLE::default(), dpi);
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        // Just below the mouse, kept inside the work area of its monitor.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let x = (pt.x - w / 2).clamp(work.left, (work.right - w).max(work.left));
        let y = (pt.y + 12).min((work.bottom - h).max(work.top));
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            &HSTRING::from(format!("{} - BatteryHub", trf("DPI of stage {stage}", &[("stage", &format!("{}", slot + 1))]))),
            style,
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };
        let theme = Theme::current();
        gui::style_frame(hwnd, &theme);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            &HSTRING::from(value.to_string()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(0x80 /* ES_AUTOHSCROLL */ | ES_NUMBER),
            0,
            0,
            10,
            10,
            Some(hwnd),
            Some(HMENU(ID_EDIT as usize as *mut _)),
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default();
        if theme.dark {
            let _ = SetWindowTheme(edit, w!("DarkMode_CFD"), PCWSTR::null());
        }
        SendMessageW(edit, EM_LIMITTEXT, Some(WPARAM(5)), None);
        let d = Dlg {
            hwnd,
            edit,
            owner,
            msg,
            theme,
            s: GetDpiForWindow(hwnd).max(96) as f32 / 96.0,
            fonts: Fonts::default(),
            buf: None,
            hits: Hits::default(),
            hover: None,
            vid,
            pid,
            slot,
            key,
            error: None,
            edit_brush: CreateSolidBrush(COLORREF(theme.card.0)),
        };
        DLG.with(|c| *c.borrow_mut() = Some(d));
        with(|d| d.layout());
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(edit));
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        let _ = name;
    }
}

impl Dlg {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }

    fn layout(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
            let p = self.px(24.0);
            let _ = MoveWindow(self.edit, p + self.px(10.0), self.px(91.0), rc.right - 2 * p - self.px(20.0), self.px(22.0), true);
            let f = self.fonts.get(self.px(13.0), 400, Face::Text);
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
        }
    }

    fn paint(&mut self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let (w, h) = (rc.right, rc.bottom);
        if self.buf.as_ref().is_none_or(|b| b.w != w || b.h != h) {
            self.buf = Buffer::new(w, h);
        }
        let Some(mut b) = self.buf.take() else { return };
        let t = self.theme;
        self.hits.clear();
        b.clear(t.bg);
        let p = self.px(24.0);
        let tf = self.fonts.get(self.px(18.0), 600, Face::Display);
        b.text(
            &trf("DPI of stage {stage}", &[("stage", &format!("{}", self.slot + 1))]),
            tf,
            t.text,
            rect(p, self.px(16.0), w - 2 * p, self.px(28.0)),
            DT_LEFT | DT_SINGLELINE,
        );
        let nf = self.fonts.get(self.px(13.0), 400, Face::Text);
        b.text(
            &tr("100-20000, stored on the mouse"),
            nf,
            t.dim,
            rect(p, self.px(50.0), w - 2 * p, self.px(32.0)),
            DT_LEFT | DT_WORDBREAK,
        );
        // Text box frame (the native edit control sits inside it), accent line at the bottom.
        let (bx, by, bw, bh) = (p as f32, self.px(84.0) as f32, (w - 2 * p) as f32, self.px(36.0) as f32);
        b.card(bx, by, bw, bh, 4.0 * self.s, t.card, t.stroke);
        b.rrect(bx + 1.0, by + bh - 2.0 * self.s, bw - 2.0, 2.0 * self.s, 1.0 * self.s, t.accent, 1.0);
        if let Some(e) = &self.error {
            b.text(e, nf, crate::ui::rgb(206, 40, 40), rect(p, self.px(126.0), w - 2 * p, self.px(18.0)), DT_LEFT | DT_SINGLELINE);
        }
        let bw2 = self.px(104.0);
        let bh2 = self.px(32.0);
        let y = h - p - bh2;
        let save = rect(w - p - 2 * bw2 - self.px(8.0), y, bw2, bh2);
        let cancel = rect(w - p - bw2, y, bw2, bh2);
        gui::button(&mut b, &mut self.fonts, &t, self.s, save, &tr("Save"), true, (self.hover == Some(ID_SAVE)) as u8 as f32, true);
        gui::button(&mut b, &mut self.fonts, &t, self.s, cancel, &tr("Cancel"), false, (self.hover == Some(ID_CANCEL)) as u8 as f32, true);
        self.hits.add(save, ID_SAVE);
        self.hits.add(cancel, ID_CANCEL);
        b.blit(hdc);
        self.buf = Some(b);
    }

    fn text(&self) -> String {
        unsafe {
            let n = GetWindowTextLengthW(self.edit).max(0) as usize;
            let mut buf = vec![0u16; n + 1];
            let got = GetWindowTextW(self.edit, &mut buf).max(0) as usize;
            String::from_utf16_lossy(&buf[..got])
        }
    }

    fn fail(&mut self, text: String) {
        self.error = Some(text);
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn save(&mut self) {
        let Ok(v) = self.text().trim().parse::<u16>() else {
            return self.fail(tr("Enter a DPI from 100 to 20000"));
        };
        if !(100..=20000).contains(&v) {
            return self.fail(tr("Enter a DPI from 100 to 20000"));
        }
        if crate::drivers::razer::BUSY.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return self.fail(tr("The mouse is busy, try again"));
        }
        let (owner, msg, vid, pid, slot, key) = (self.owner.0 as usize, self.msg, self.vid, self.pid, self.slot, self.key.clone());
        std::thread::spawn(move || {
            let dpi = crate::drivers::razer::set_dpi_value(vid, pid, slot, v);
            crate::drivers::razer::BUSY.store(false, std::sync::atomic::Ordering::Relaxed);
            let ptr = Box::into_raw(Box::new((key, dpi)));
            unsafe {
                let hwnd = HWND(owner as *mut core::ffi::c_void);
                if PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                    drop(Box::from_raw(ptr));
                }
            }
        });
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn close(&self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Enter saves, Esc closes (the taskbar's message loop calls this before dispatching).
pub fn pre_translate(msg: &MSG) -> bool {
    let Some(h) = wnd() else { return false };
    if msg.hwnd.0.is_null() {
        return false;
    }
    let mine = msg.hwnd == h || unsafe { GetParent(msg.hwnd).ok() == Some(h) };
    if !mine || msg.message != WM_KEYDOWN {
        return false;
    }
    if msg.wParam.0 != VK_RETURN.0 as usize && msg.wParam.0 != VK_ESCAPE.0 as usize {
        return false;
    }
    if msg.wParam.0 == VK_RETURN.0 as usize {
        with(|d| d.save());
    } else {
        with(|d| d.close());
    }
    true
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                with(|d| d.paint(hdc));
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wp.0 as *mut _);
                with(|d| {
                    SetTextColor(hdc, d.theme.text);
                    SetBkColor(hdc, d.theme.card);
                    LRESULT(d.edit_brush.0 as isize)
                })
                .unwrap_or(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                with(|d| {
                    let h = d.hits.at(x, y);
                    if h != d.hover {
                        d.hover = h;
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    SetCursor(LoadCursorW(None, if h.is_some() { IDC_HAND } else { IDC_ARROW }).ok());
                });
                LRESULT(0)
            }
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT && HWND(wp.0 as *mut _) == hwnd => LRESULT(1),
            WM_LBUTTONUP => {
                let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                match with(|d| d.hits.at(x, y)).flatten() {
                    Some(ID_SAVE) => {
                        with(|d| d.save());
                    }
                    Some(ID_CANCEL) => {
                        with(|d| d.close());
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                with(|d| {
                    d.s = (wp.0 & 0xFFFF) as f32 / 96.0;
                    d.fonts.clear();
                });
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                with(|d| d.layout());
                LRESULT(0)
            }
            // The window is destroyed by save / close / its close box: nothing to post (the
            // taskbar keeps running).
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
