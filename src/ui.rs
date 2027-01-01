//! หน้าต่างหลัก ไอคอนที่ถาด และแถบลากจูนที่ขอบจอจริง

use crate::config::{self, Config};
use crate::geom::{Engine, Link, Mode, Mon, Rect};
use crate::gfx::{Al, Gfx, R, Surface, r};
use crate::hook::Hook;
use crate::monitors;
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, Result, w};

const CLASS: PCWSTR = w!("EdgeAlignMain");
const STRIP: PCWSTR = w!("EdgeAlignStrip");
const WM_TRAY: u32 = WM_APP + 2;
const WM_SHOW_ME: u32 = WM_APP + 3;
const W: f32 = 900.0;
const H: f32 = 640.0;

const BG: u32 = 0x12161F;
const CARD: u32 = 0x1A202C;
const LINE: u32 = 0x323B4D;
const TEXT: u32 = 0xEEF2F8;
const DIM: u32 = 0x9BA7BA;
const BLUE: u32 = 0x3D7BFF;
const GREEN: u32 = 0x21C097;
const DARK: u32 = 0x0B0E14;
/// สีหมุด 1 และ 2
const PIN: [u32; 2] = [0xFFA53D, 0x4DD0FF];

pub struct Options {
    pub tray: bool,
    pub demo: bool,
    pub accept_injected: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Toggle,
    Mode(Mode),
    Autostart,
    ClearAll,
    Tune(usize),
    Save,
    Cancel,
    Auto,
}

struct Strip {
    hwnd: HWND,
    surf: Option<Surface>,
    /// มุมซ้ายบนและขนาดเป็นพิกเซลจริง
    area: Rect,
    scale: f32,
}

struct Tuning {
    link: usize,
    before: Link,
    strips: [Strip; 2],
    /// (ฝั่งจอ, หมุด) ที่เลือกอยู่
    sel: (usize, usize),
    /// ระยะระหว่างจุดที่จับกับหมุด ขณะกำลังลาก
    grab: Option<f64>,
    /// ตำแหน่งเมาส์บนสองจอ ใช้วาดเส้นพรีวิว
    ghost: Option<[f64; 2]>,
    /// ยังเป็นค่าอัตโนมัติอยู่ บันทึกแล้วไม่ต้องเก็บค่าจูน
    pristine: bool,
}

struct App {
    hwnd: HWND,
    opt: Options,
    gfx: Gfx,
    surf: Option<Surface>,
    hook: Hook,
    cfg: Config,
    mons: Vec<Mon>,
    links: Vec<Link>,
    hits: Vec<(R, Act)>,
    hover: Option<Act>,
    tune: Option<Tuning>,
    autostart: bool,
    note: Option<String>,
    /// บอกผู้ใช้แล้วว่าแอปย้ายไปอยู่ที่ถาด
    told: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Win32 เรียก wndproc ซ้อนได้ ถ้าแอปถูกยืมอยู่ให้ข้ามไป
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn demo_monitors() -> Vec<Mon> {
    let m = |n: &str, l, t, w, h, mm, dpi| Mon {
        id: n.into(),
        name: n.into(),
        r: Rect { l, t, r: l + w, b: t + h },
        mm: Some(mm),
        dpi,
        primary: l == 0 && t == 0,
    };
    vec![
        m("Laptop", -1920, 700, 1920, 1200, (302.0, 189.0), 144),
        m("4K 27\"", 0, 0, 3840, 2160, (597.0, 336.0), 144),
        m("FHD 24\"", 3840, 0, 1920, 1080, (531.0, 299.0), 96),
        m("QHD 27\"", 3840, 1080, 2560, 1440, (597.0, 336.0), 96),
    ]
}

fn wide_into(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    for (d, c) in dst[..n].iter_mut().zip(s.encode_utf16()) {
        *d = c;
    }
}

pub fn run(opt: Options) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(None, false, w!("EdgeAlign.SingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS && !opt.demo {
            if let Ok(h) = FindWindowW(CLASS, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), WM_SHOW_ME, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }

        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default();
        for (name, cb) in [(CLASS, main_proc as WndProc), (STRIP, strip_proc as WndProc)] {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(cb),
                hInstance: inst,
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: name,
                ..Default::default()
            });
        }

        // วางกลางจอหลัก ขนาดตามสเกลของจอนั้น
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let hm = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dpi, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        let k = dpi as f32 / 96.0;
        let mut rc = RECT { left: 0, top: 0, right: (W * k) as i32, bottom: (H * k) as i32 };
        AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), dpi)?;
        let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
        let wa = mi.rcWork;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("EdgeAlign"),
            style,
            (wa.left + wa.right - ww) / 2,
            (wa.top + wa.bottom - wh) / 2,
            ww,
            wh,
            None,
            None,
            Some(inst),
            None,
        )?;
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);

        let tray = opt.tray;
        let mut app = App {
            hwnd,
            gfx: Gfx::new()?,
            surf: None,
            hook: Hook::start(opt.accept_injected),
            cfg: Config::load(),
            opt,
            mons: vec![],
            links: vec![],
            hits: vec![],
            hover: None,
            tune: None,
            autostart: config::autostart(),
            note: None,
            told: false,
        };
        app.refresh();
        app.tray(NIM_ADD);
        APP.set(Some(app));
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        if !tray {
            show(hwnd);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with(|a| a.tray(NIM_DELETE));
        Ok(())
    }
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

thread_local! {
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn show(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn hide_to_tray(hwnd: HWND) {
    with(|a| a.end_tune(false));
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    with(|a| {
        if !a.told {
            a.told = true;
            a.tray_balloon();
        }
    });
}

fn xy(lp: LPARAM) -> (i32, i32) {
    (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let dip = || {
            let k = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let (x, y) = xy(lp);
            (x as f32 / k, y as f32 / k)
        };
        match msg {
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                with(|a| a.paint());
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE => {
                let (x, y) = dip();
                with(|a| a.set_hover(a.hit(x, y)));
                track_leave(hwnd);
            }
            WM_MOUSELEAVE => {
                with(|a| a.set_hover(None));
            }
            WM_SETCURSOR if lp.0 as u16 as u32 == HTCLIENT => {
                let hand = with(|a| a.hover.is_some()).unwrap_or(false);
                if let Ok(c) = LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_LBUTTONUP => {
                let (x, y) = dip();
                with(|a| {
                    if let Some(act) = a.hit(x, y) {
                        a.act(act);
                    }
                });
            }
            WM_KEYDOWN => {
                with(|a| a.key(wp.0 as u16));
            }
            WM_DPICHANGED => {
                let rc = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rc.left,
                    rc.top,
                    rc.right - rc.left,
                    rc.bottom - rc.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            // รอให้ Windows จัดจอเสร็จก่อนอ่านค่าใหม่
            WM_DISPLAYCHANGE => {
                SetTimer(Some(hwnd), 1, 700, None);
            }
            WM_TIMER => {
                let _ = KillTimer(Some(hwnd), 1);
                with(|a| a.refresh());
            }
            WM_SHOW_ME => show(hwnd),
            WM_TRAY => match lp.0 as u32 {
                WM_LBUTTONUP => show(hwnd),
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            },
            // ปิดหรือย่อหน้าต่าง = ซ่อนไปที่ถาด แอปยังทำงานต่อ
            WM_CLOSE => hide_to_tray(hwnd),
            WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_MINIMIZE => hide_to_tray(hwnd),
            WM_DESTROY => PostQuitMessage(0),
            m if m != 0 && m == TASKBAR_CREATED.get() => {
                with(|a| a.tray(NIM_ADD));
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}

fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

unsafe fn tray_menu(hwnd: HWND) {
    let Some(on) = with(|a| a.cfg.enabled) else { return };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let check = if on { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("เปิดหน้าต่าง"));
        let _ = AppendMenuW(menu, MF_STRING | check, 2, w!("เปิดใช้งาน"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("ออกจากโปรแกรม"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match cmd.0 {
            1 => show(hwnd),
            2 => {
                with(|a| a.act(Act::Toggle));
            }
            3 => {
                with(|a| a.end_tune(false));
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn strip_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                with(|a| a.paint_strip(hwnd));
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_LBUTTONDOWN => {
                with(|a| a.strip_down(hwnd));
            }
            WM_MOUSEMOVE => {
                with(|a| a.strip_move(hwnd));
                track_leave(hwnd);
            }
            WM_MOUSELEAVE => {
                with(|a| {
                    if let Some(t) = &mut a.tune {
                        t.ghost = None;
                    }
                    a.redraw_strips();
                });
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                with(|a| a.strip_up());
            }
            WM_CAPTURECHANGED => {
                with(|a| a.strip_up());
            }
            WM_KEYDOWN => {
                with(|a| a.key(wp.0 as u16));
            }
            WM_CLOSE => {
                with(|a| a.end_tune(false));
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}

impl App {
    // ---------- สถานะ ----------

    /// อ่านจอใหม่ทั้งหมดและคำนวณขอบใหม่
    fn refresh(&mut self) {
        self.end_tune(false);
        self.mons = if self.opt.demo { demo_monitors() } else { monitors::list() };
        self.relink();
    }

    fn relink(&mut self) {
        self.links = self.cfg.links(&self.mons);
        self.push();
        self.redraw();
    }

    /// ส่งค่าปัจจุบันให้ hook ระหว่างจูนให้ทำงานเสมอเพื่อลองข้ามได้ทันที
    fn push(&self) {
        let on = !self.opt.demo && (self.cfg.enabled || self.tune.is_some()) && !self.links.is_empty();
        self.hook.set(on.then(|| Engine::new(&self.mons, &self.links)));
    }

    fn save(&mut self) {
        if self.opt.demo {
            return;
        }
        self.note = self.cfg.save().err().map(|e| format!("บันทึกค่าไม่สำเร็จ: {e}"));
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn redraw_strips(&self) {
        if let Some(t) = &self.tune {
            for s in &t.strips {
                unsafe {
                    let _ = InvalidateRect(Some(s.hwnd), None, false);
                }
            }
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Act> {
        self.hits.iter().rev().find(|h| h.0.has(x, y)).map(|h| h.1)
    }

    fn set_hover(&mut self, h: Option<Act>) {
        if self.hover != h {
            self.hover = h;
            self.redraw();
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Toggle => {
                self.cfg.enabled = !self.cfg.enabled;
                self.save();
                self.push();
                self.tray(NIM_MODIFY);
            }
            Act::Mode(m) => {
                self.cfg.mode = m;
                self.save();
                self.relink();
            }
            Act::Autostart => {
                config::set_autostart(!self.autostart);
                self.autostart = config::autostart();
            }
            Act::ClearAll => {
                self.cfg.clear_layout(&self.mons);
                self.save();
                self.relink();
            }
            Act::Tune(i) => self.begin_tune(i),
            Act::Save => self.end_tune(true),
            Act::Cancel => self.end_tune(false),
            Act::Auto => self.reset_tune(),
        }
        self.hover = None;
        self.redraw();
    }

    fn tray(&self, op: NOTIFY_ICON_MESSAGE) {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        wide_into(&mut n.szTip, if self.cfg.enabled { "EdgeAlign: ทำงานอยู่" } else { "EdgeAlign: ปิดอยู่" });
        unsafe {
            if let Ok(m) = GetModuleHandleW(None) {
                n.hIcon = LoadIconW(Some(m.into()), PCWSTR(1 as _)).unwrap_or_default();
            }
            let _ = Shell_NotifyIconW(op, &n);
        }
    }

    fn tray_balloon(&self) {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        wide_into(&mut n.szInfoTitle, "EdgeAlign ยังทำงานอยู่");
        wide_into(&mut n.szInfo, "คลิกไอคอนที่ถาดระบบเพื่อเปิดหน้าต่าง หรือคลิกขวาเพื่อออก");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &n);
        }
    }

    // ---------- จูน ----------

    fn begin_tune(&mut self, i: usize) {
        self.end_tune(false);
        let before = self.links[i].clone();
        if !before.tuned {
            self.links[i].inset(&self.mons);
        }
        let l = self.links[i].clone();
        let Some(strips) = self.open_strips(&l) else {
            self.links[i] = before;
            self.note = Some("เปิดแถบจูนที่ขอบจอไม่สำเร็จ".into());
            return;
        };
        self.tune = Some(Tuning {
            link: i,
            pristine: !before.tuned,
            before,
            strips,
            sel: (0, 0),
            grab: None,
            ghost: None,
        });
        unsafe {
            // หน้าต่างหลักต้องอยู่เหนือแถบ จะได้กดบันทึกได้
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetFocus(Some(self.hwnd));
        }
        self.push();
    }

    fn open_strips(&self, l: &Link) -> Option<[Strip; 2]> {
        let make = |side: usize| -> Option<Strip> {
            let m = &self.mons[l.mon(side)];
            let scale = m.dpi as f32 / 96.0;
            let thick = (180.0 * scale) as i32;
            let mut a = m.r;
            match (l.side_by_side, side) {
                (true, 0) => a.l = a.r - thick.min(a.w() / 2),
                (true, _) => a.r = a.l + thick.min(a.w() / 2),
                (false, 0) => a.t = a.b - thick.min(a.h() / 2),
                (false, _) => a.b = a.t + thick.min(a.h() / 2),
            }
            unsafe {
                let inst = GetModuleHandleW(None).ok()?;
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    STRIP,
                    w!("EdgeAlign"),
                    WS_POPUP,
                    a.l,
                    a.t,
                    a.w(),
                    a.h(),
                    None,
                    None,
                    Some(inst.into()),
                    None,
                )
                .ok()?;
                // สร้างข้ามจอที่สเกลต่างกันอาจถูกย่อขยาย สั่งขนาดซ้ำให้เป๊ะ
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), a.l, a.t, a.w(), a.h(), SWP_NOACTIVATE | SWP_SHOWWINDOW);
                Some(Strip { hwnd, surf: None, area: a, scale })
            }
        };
        let first = make(0)?;
        match make(1) {
            Some(second) => Some([first, second]),
            None => {
                unsafe {
                    let _ = DestroyWindow(first.hwnd);
                }
                None
            }
        }
    }

    fn end_tune(&mut self, keep: bool) {
        let Some(t) = self.tune.take() else { return };
        unsafe {
            let _ = ClipCursor(None);
            for s in &t.strips {
                let _ = DestroyWindow(s.hwnd);
            }
            let _ = SetWindowPos(self.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if keep {
            let l = self.links[t.link].clone();
            self.cfg.set_tune(&self.mons, &l, !t.pristine);
            self.save();
        } else {
            self.links[t.link] = t.before;
        }
        self.relink();
    }

    fn reset_tune(&mut self) {
        let Some(t) = &mut self.tune else { return };
        let old = &self.links[t.link];
        let auto = crate::geom::auto_links(&self.mons, self.cfg.mode)
            .into_iter()
            .find(|l| (l.a, l.b, l.side_by_side) == (old.a, old.b, old.side_by_side));
        if let Some(mut l) = auto {
            l.inset(&self.mons);
            self.links[t.link] = l;
            t.pristine = true;
            t.ghost = None;
            self.push();
            self.redraw_strips();
        }
    }

    fn move_pin(&mut self, side: usize, pin: usize, to: f64) {
        let Some(t) = &mut self.tune else { return };
        let l = &mut self.links[t.link];
        let (lo, hi) = self.mons[l.mon(side)].r.along(l.side_by_side);
        // หมุดสองตัวห้ามสลับลำดับหรือชิดกันเกินไป ไม่งั้นความชันเพี้ยน
        let gap = (hi - lo) * 0.05;
        let p = if side == 0 { &mut l.pa } else { &mut l.pb };
        p[pin] = if pin == 0 { to.clamp(lo, p[1] - gap) } else { to.clamp(p[0] + gap, hi) };
        t.pristine = false;
        self.push();
        self.redraw_strips();
        self.redraw();
    }

    /// ฝั่งของแถบ และตำแหน่งเมาส์ตามแนวขอบเป็นพิกัดจอจริง
    fn strip_at(&self, hwnd: HWND) -> Option<(usize, f64)> {
        let t = self.tune.as_ref()?;
        let side = t.strips.iter().position(|s| s.hwnd == hwnd)?;
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p).ok()? };
        let v = if self.links[t.link].side_by_side { p.y } else { p.x };
        Some((side, v as f64 + 0.5))
    }

    fn strip_down(&mut self, hwnd: HWND) {
        let Some((side, at)) = self.strip_at(hwnd) else { return };
        let Some(t) = &mut self.tune else { return };
        let l = &self.links[t.link];
        let pins = if side == 0 { l.pa } else { l.pb };
        let pin = if (pins[0] - at).abs() <= (pins[1] - at).abs() { 0 } else { 1 };
        let s = &t.strips[side];
        let reach = if l.side_by_side { 28.0 } else { 56.0 } * s.scale as f64;
        // หมุดใกล้ปลายจอ ป้ายถูกดันเข้าด้านในจึงเผื่อระยะเพิ่ม
        if (pins[pin] - at).abs() > reach {
            return;
        }
        t.sel = (side, pin);
        t.grab = Some(pins[pin] - at);
        unsafe {
            SetCapture(hwnd);
            let a = s.area;
            let _ = ClipCursor(Some(&RECT { left: a.l, top: a.t, right: a.r, bottom: a.b }));
        }
        self.redraw_strips();
        self.redraw();
    }

    fn strip_move(&mut self, hwnd: HWND) {
        let Some((side, at)) = self.strip_at(hwnd) else { return };
        let Some(t) = &mut self.tune else { return };
        let l = &self.links[t.link];
        if let Some(g) = t.grab {
            t.ghost = None;
            let (s, pin) = t.sel;
            self.move_pin(s, pin, at + g);
        } else {
            let other = l.map(side, at);
            t.ghost = Some(if side == 0 { [at, other] } else { [other, at] });
            self.redraw_strips();
        }
    }

    fn strip_up(&mut self) {
        if let Some(t) = &mut self.tune
            && t.grab.take().is_some()
        {
            unsafe {
                let _ = ClipCursor(None);
            }
            self.redraw_strips();
        }
    }

    fn key(&mut self, vk: u16) {
        let Some(t) = &mut self.tune else { return };
        let step = if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 { 10.0 } else { 1.0 };
        let (side, pin) = t.sel;
        let nudge = match VIRTUAL_KEY(vk) {
            VK_RETURN => return self.act(Act::Save),
            VK_ESCAPE => return self.act(Act::Cancel),
            VK_TAB => {
                let k = (side * 2 + pin + 1) % 4;
                t.sel = (k / 2, k % 2);
                self.redraw_strips();
                return self.redraw();
            }
            VK_UP | VK_LEFT => -step,
            VK_DOWN | VK_RIGHT => step,
            _ => return,
        };
        let l = &self.links[t.link];
        let now = if side == 0 { l.pa } else { l.pb }[pin];
        self.move_pin(side, pin, now + nudge);
    }

    // ---------- วาด ----------

    fn paint(&mut self) {
        if self.surf.is_none() {
            self.surf = self.gfx.surface(self.hwnd).ok();
        }
        let Some(s) = self.surf.take() else { return };
        let dpi = unsafe { GetDpiForWindow(self.hwnd) } as f32;
        let mut hits = Vec::new();
        let ok = s.frame(dpi, BG, |s| self.draw(s, &mut hits)).is_ok();
        self.hits = hits;
        // การ์ดจอรีเซ็ต: ทิ้ง surface แล้วสร้างใหม่รอบหน้า
        if ok {
            self.surf = Some(s);
        } else {
            self.redraw();
        }
    }

    fn button(&self, s: &Surface, hits: &mut Vec<(R, Act)>, b: R, label: &str, act: Act, main: bool) {
        let hot = self.hover == Some(act);
        let c = if main { BLUE } else if hot { LINE } else { CARD };
        s.fill(b, 8.0, c, 1.0);
        s.stroke(b.inset(0.5), 8.0, if hot { TEXT } else if main { BLUE } else { LINE }, 1.0);
        s.text(label, b, 14.0, main, Al::Center, TEXT);
        hits.push((b, act));
    }

    fn draw(&self, s: &Surface, hits: &mut Vec<(R, Act)>) {
        let on = self.cfg.enabled;
        s.text("EdgeAlign", r(28.0, 18.0, 300.0, 34.0), 24.0, true, Al::Left, TEXT);
        let tuned = self.links.iter().filter(|l| l.tuned).count();
        let status = match (&self.note, self.links.len()) {
            (Some(n), _) => n.clone(),
            (_, 0) => "ไม่พบขอบจอที่ติดกัน ต่อจอเพิ่มแล้วแอปจะตรวจพบเอง".into(),
            (_, n) => format!("พบ {} จอ ขอบที่เชื่อมกัน {} จุด จูนเองแล้ว {} จุด", self.mons.len(), n, tuned),
        };
        s.text(&status, r(28.0, 52.0, 620.0, 24.0), 14.0, false, Al::Left, DIM);

        // สวิตช์เปิดปิด
        let sw = r(816.0, 32.0, 56.0, 30.0);
        s.text(if on { "เปิดใช้งานอยู่" } else { "ปิดอยู่" }, r(690.0, 32.0, 118.0, 30.0), 14.0, false, Al::Center, if on { GREEN } else { DIM });
        s.fill(sw, 15.0, if on { GREEN } else { LINE }, 1.0);
        s.circle(if on { sw.x + 41.0 } else { sw.x + 15.0 }, sw.y + 15.0, 11.0, TEXT);
        hits.push((r(690.0, 28.0, 182.0, 38.0), Act::Toggle));

        self.draw_map(s, r(28.0, 92.0, 844.0, 360.0), hits);
        if self.tune.is_some() {
            self.draw_tune_footer(s, hits);
        } else {
            self.draw_footer(s, hits);
        }
    }

    fn draw_map(&self, s: &Surface, card: R, hits: &mut Vec<(R, Act)>) {
        s.fill(card, 14.0, CARD, 1.0);
        if self.mons.is_empty() {
            return;
        }
        let b = Engine::new(&self.mons, &[]).bounds();
        let room = card.inset(24.0);
        let k = (room.w / b.w() as f32).min(room.h / b.h() as f32);
        let ox = card.x + (card.w - b.w() as f32 * k) / 2.0;
        let oy = card.y + (card.h - b.h() as f32 * k) / 2.0;
        let map = |x: f64, y: f64| (ox + (x as f32 - b.l as f32) * k, oy + (y as f32 - b.t as f32) * k);
        let active = self.tune.as_ref().map(|t| &self.links[t.link]);

        for (i, m) in self.mons.iter().enumerate() {
            let (x, y) = map(m.r.l as f64, m.r.t as f64);
            let q = r(x, y, m.r.w() as f32 * k, m.r.h() as f32 * k).inset(2.0);
            let lit = active.is_some_and(|l| l.a == i || l.b == i);
            s.fill(q, 8.0, 0x262F40, 1.0);
            s.stroke(q, 8.0, if lit { BLUE } else { LINE }, if lit { 2.0 } else { 1.0 });
            let mut lines = vec![(m.name.clone(), 15.0, true, TEXT), (format!("{} × {}", m.r.w(), m.r.h()), 13.0, false, DIM)];
            if let Some((a, c)) = m.mm {
                lines.push((format!("{:.0} นิ้ว  {:.0}%", a.hypot(c) / 25.4, m.dpi as f32 / 0.96), 12.0, false, DIM));
            }
            if m.primary {
                lines.push(("จอหลัก".into(), 12.0, false, DIM));
            }
            let fit = ((q.h - 8.0) / 21.0).max(1.0) as usize;
            lines.truncate(fit);
            let top = q.y + (q.h - lines.len() as f32 * 21.0) / 2.0;
            for (n, (t, size, bold, c)) in lines.iter().enumerate() {
                // เว้นข้างไว้ให้ปุ่มจูนที่ขอบ
                s.text(t, r(q.x + 18.0, top + n as f32 * 21.0, (q.w - 36.0).max(20.0), 21.0), *size, *bold, Al::Center, *c);
            }
        }

        for (i, l) in self.links.iter().enumerate() {
            let (ra, rb) = (self.mons[l.a].r, self.mons[l.b].r);
            let (a, c) = (ra.along(l.side_by_side), rb.along(l.side_by_side));
            // ช่วงที่ติดกันบนผัง (จอที่จับคู่แต่ไม่ซ้อนกันเลยใช้กึ่งกลางระหว่างสองจอ)
            let (lo, hi) = (a.0.max(c.0), a.1.min(c.1));
            let mid = (lo + hi) / 2.0;
            let (x, y) = if l.side_by_side { map(ra.r as f64, mid) } else { map(mid, ra.b as f64) };
            let act = Act::Tune(i);
            let current = self.tune.as_ref().is_some_and(|t| t.link == i);
            let col = if l.tuned { GREEN } else { BLUE };
            if hi > lo {
                let (p, q) = if l.side_by_side {
                    (map(ra.r as f64, lo), map(ra.r as f64, hi))
                } else {
                    (map(lo, ra.b as f64), map(hi, ra.b as f64))
                };
                s.line(p, q, col, 0.9, 3.0);
            }
            let hot = self.hover == Some(act) || current;
            s.circle(x, y, if hot { 18.0 } else { 15.0 }, if hot { TEXT } else { col });
            let ink = if hot { DARK } else { TEXT };
            // ลูกศรสองทิศข้ามขอบ
            let dir = |u: f32, v: f32| if l.side_by_side { (x + u, y + v) } else { (x + v, y + u) };
            s.line(dir(-8.0, 0.0), dir(8.0, 0.0), ink, 1.0, 2.0);
            for e in [-1.0, 1.0] {
                s.line(dir(8.0 * e, 0.0), dir(4.0 * e, -4.0), ink, 1.0, 2.0);
                s.line(dir(8.0 * e, 0.0), dir(4.0 * e, 4.0), ink, 1.0, 2.0);
            }
            if self.tune.is_none() {
                hits.push((r(x - 20.0, y - 20.0, 40.0, 40.0), act));
            }
        }
    }

    fn draw_footer(&self, s: &Surface, hits: &mut Vec<(R, Act)>) {
        s.text("คำนวณอัตโนมัติจาก", r(28.0, 470.0, 160.0, 36.0), 14.0, true, Al::Left, TEXT);
        for (i, (m, label)) in [(Mode::Resolution, "ความละเอียดจอ"), (Mode::Physical, "ขนาดจอจริง")].into_iter().enumerate() {
            let b = r(188.0 + i as f32 * 148.0, 470.0, 140.0, 36.0);
            self.button(s, hits, b, label, Act::Mode(m), self.cfg.mode == m);
        }
        let known = self.mons.iter().all(|m| m.mm.is_some());
        let help = match self.cfg.mode {
            Mode::Resolution => "เทียบสัดส่วนพิกเซลให้ปลายขอบของสองจอตรงกัน",
            Mode::Physical if known => "รักษาระดับจริงบนโต๊ะ โดยใช้ขนาดที่จอแจ้งมา เหมาะกับจอที่สูงต่างกันมาก",
            Mode::Physical => "บางจอไม่แจ้งขนาดจริง ขอบของจอนั้นจะใช้ความละเอียดแทน",
        };
        s.text(help, r(28.0, 510.0, 844.0, 26.0), 13.0, false, Al::Left, DIM);
        s.text("อยากให้ตรงกว่านี้ กดปุ่มวงกลมบนขอบจอในผัง แล้วลากหมุดเทียบกันบนจอจริง", r(28.0, 536.0, 844.0, 26.0), 13.0, false, Al::Left, DIM);

        // ช่องเลือกเปิดพร้อม Windows
        let c = r(28.0, 588.0, 20.0, 20.0);
        s.fill(c, 5.0, if self.autostart { BLUE } else { CARD }, 1.0);
        s.stroke(c.inset(0.5), 5.0, if self.hover == Some(Act::Autostart) { TEXT } else { DIM }, 1.0);
        if self.autostart {
            s.line((33.0, 598.0), (37.0, 602.5), TEXT, 1.0, 2.0);
            s.line((37.0, 602.5), (44.0, 594.0), TEXT, 1.0, 2.0);
        }
        s.text("เปิดพร้อม Windows", r(58.0, 580.0, 150.0, 36.0), 14.0, false, Al::Left, TEXT);
        hits.push((r(28.0, 580.0, 180.0, 36.0), Act::Autostart));
        s.text("ปิดหรือย่อหน้าต่างแล้วยังทำงานต่อที่ถาดระบบ", r(230.0, 580.0, 330.0, 36.0), 13.0, false, Al::Left, DIM);
        if self.links.iter().any(|l| l.tuned) {
            self.button(s, hits, r(692.0, 580.0, 180.0, 36.0), "ล้างค่าที่จูนทั้งหมด", Act::ClearAll, false);
        }
    }

    fn draw_tune_footer(&self, s: &Surface, hits: &mut Vec<(R, Act)>) {
        let Some(t) = &self.tune else { return };
        let l = &self.links[t.link];
        let dir = if l.side_by_side { "ความสูง" } else { "แนวซ้ายขวา" };
        s.text(
            &format!("ลากหมุดหมายเลขเดียวกันบนสองจอ ให้อยู่{dir}ตรงกันเมื่อมองจากที่นั่งจริง"),
            r(28.0, 464.0, 844.0, 28.0),
            15.0,
            true,
            Al::Left,
            TEXT,
        );
        for pin in 0..2 {
            let y = 500.0 + pin as f32 * 30.0;
            s.circle(40.0, y + 13.0, 11.0, PIN[pin]);
            s.text(["1", "2"][pin], r(28.0, y, 24.0, 26.0), 13.0, true, Al::Center, DARK);
            for side in 0..2 {
                let m = &self.mons[l.mon(side)];
                let p = [l.pa, l.pb][side][pin] - m.r.along(l.side_by_side).0;
                let b = r(62.0 + side as f32 * 260.0, y, 250.0, 26.0);
                if t.sel == (side, pin) {
                    s.fill(b, 6.0, LINE, 1.0);
                }
                s.text(&format!("{}: {:.0} px", m.name, p), r(b.x + 10.0, y, 236.0, 26.0), 14.0, false, Al::Left, TEXT);
            }
        }
        s.text(
            "ลูกศร: ขยับ 1 px\nShift + ลูกศร: 10 px\nTab: เปลี่ยนหมุด",
            r(610.0, 496.0, 262.0, 66.0),
            13.0,
            false,
            Al::Left,
            DIM,
        );
        self.button(s, hits, r(28.0, 580.0, 150.0, 40.0), "บันทึก (Enter)", Act::Save, true);
        self.button(s, hits, r(190.0, 580.0, 150.0, 40.0), "ยกเลิก (Esc)", Act::Cancel, false);
        self.button(s, hits, r(692.0, 580.0, 180.0, 40.0), "กลับเป็นค่าอัตโนมัติ", Act::Auto, false);
    }

    fn paint_strip(&mut self, hwnd: HWND) {
        let Some(t) = &mut self.tune else { return };
        let Some(side) = t.strips.iter().position(|s| s.hwnd == hwnd) else { return };
        let surf = match t.strips[side].surf.take() {
            Some(s) => s,
            None => match self.gfx.surface(hwnd) {
                Ok(s) => s,
                Err(_) => return,
            },
        };
        let ok = {
            let t = self.tune.as_ref().unwrap();
            surf.frame(96.0, DARK, |s| self.draw_strip(s, t, side)).is_ok()
        };
        if ok {
            self.tune.as_mut().unwrap().strips[side].surf = Some(surf);
        } else {
            self.redraw_strips();
        }
    }

    /// วาดเป็นพิกเซลจริง เส้นหมุดจึงตรงกับตำแหน่งที่เมาส์จะข้ามพอดี
    fn draw_strip(&self, s: &Surface, t: &Tuning, side: usize) {
        let l = &self.links[t.link];
        let st = &t.strips[side];
        let k = st.scale;
        let sbs = l.side_by_side;
        let (w, h) = (st.area.w() as f32, st.area.h() as f32);
        let (len, thick) = if sbs { (h, w) } else { (w, h) };
        let origin = self.mons[l.mon(side)].r.along(sbs).0;
        // (ตามแนวขอบ, ระยะจากขอบร่วม) -> พิกัดในแถบ
        let at = |u: f32, d: f32| {
            let d = if side == 0 { thick - d } else { d };
            if sbs { (d, u) } else { (u, d) }
        };
        let pins = [l.pa, l.pb][side].map(|p| (p - origin) as f32);

        // พื้นที่ระหว่างหมุดและไม้บรรทัดทุก 50 px
        let (p, q) = (at(pins[0], thick), at(pins[1], 0.0));
        s.fill(r(p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs()), 0.0, CARD, 1.0);
        for i in 0..=(len as i32 / 50) {
            let u = i as f32 * 50.0 + 0.5;
            s.line(at(u, 0.0), at(u, if i % 2 == 0 { 22.0 } else { 12.0 } * k), DIM, 0.6, 1.0);
        }
        s.line(at(0.0, 1.5 * k), at(len, 1.5 * k), BLUE, 1.0, 3.0 * k);

        let mid = (pins[0] + pins[1]) / 2.0;
        let hint = if sbs { r(14.0 * k, mid - 60.0 * k, w - 28.0 * k, 120.0 * k) } else { r(mid - 130.0 * k, h / 2.0 - 40.0 * k, 260.0 * k, 80.0 * k) };
        s.text("ลากหมุดเลขเดียวกันบนสองจอให้ตรงกัน", hint, 14.0 * k, false, Al::Center, DIM);

        for pin in 0..2 {
            let u = pins[pin];
            let sel = t.sel == (side, pin);
            s.line(at(u, 0.0), at(u, thick), PIN[pin], 1.0, if sel { 3.0 * k } else { 2.0 * k });
            // ป้ายจับ ดันเข้าในจอเมื่อหมุดชิดปลาย
            let (bw, bh) = (100.0 * k, 38.0 * k);
            let half = if sbs { bh / 2.0 } else { bw / 2.0 };
            let c = at(u.clamp(half, len - half), thick / 2.0);
            let b = r(c.0 - bw / 2.0, c.1 - bh / 2.0, bw, bh);
            s.fill(b, bh / 2.0, PIN[pin], 1.0);
            if sel {
                s.stroke(b.inset(k), bh / 2.0, TEXT, 2.0 * k);
            }
            s.text(&format!("{}  ·  {:.0}", pin + 1, u), b, 16.0 * k, true, Al::Center, DARK);
        }

        if let Some(g) = t.ghost {
            let u = (g[side] - origin) as f32;
            s.line(at(u, 0.0), at(u, thick), TEXT, 0.9, 1.0);
        }
    }
}
