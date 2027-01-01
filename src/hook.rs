//! ดักเมาส์ด้วย WH_MOUSE_LL บนเธรดของตัวเอง เพื่อให้เมาส์ลื่นแม้หน้าต่างแอปกำลังวาดอยู่

use crate::geom::{Engine, Rect};
use std::cell::{Cell, RefCell};
use std::sync::mpsc;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SET_ENGINE: u32 = WM_APP + 1;

thread_local! {
    static ENGINE: RefCell<Option<(Engine, Rect)>> = const { RefCell::new(None) };
    /// จำนวนครั้งที่ hook ถูกเรียก ใช้ตรวจว่า Windows ถอด hook ทิ้งหรือยัง
    static CALLS: Cell<u32> = const { Cell::new(0) };
    static ALLOW_INJECTED: Cell<bool> = const { Cell::new(false) };
}

pub struct Hook {
    tid: u32,
}

impl Hook {
    pub fn start(allow_injected: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || unsafe { run(tx, allow_injected) });
        Self { tid: rx.recv().unwrap_or(0) }
    }

    /// None = หยุดทำงาน ปล่อยเมาส์ตามปกติ
    pub fn set(&self, engine: Option<Engine>) {
        let p = engine.map_or(std::ptr::null_mut(), |e| Box::into_raw(Box::new(e)));
        unsafe {
            if PostThreadMessageW(self.tid, SET_ENGINE, WPARAM(0), LPARAM(p as isize)).is_err() && !p.is_null() {
                drop(Box::from_raw(p));
            }
        }
    }
}

unsafe fn install() -> Option<HHOOK> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        SetWindowsHookExW(WH_MOUSE_LL, Some(proc), Some(module.into()), 0).ok()
    }
}

unsafe fn run(tx: mpsc::Sender<u32>, allow_injected: bool) {
    unsafe {
        let mut msg = MSG::default();
        // สร้างคิวข้อความให้พร้อมก่อนบอกเธรดหลัก
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        ALLOW_INJECTED.set(allow_injected);
        let _ = tx.send(GetCurrentThreadId());

        let mut hook: Option<HHOOK> = None;
        let mut seen = (0u32, POINT::default());
        SetTimer(None, 0, 3000, None);
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                SET_ENGINE => {
                    let p = msg.lParam.0 as *mut Engine;
                    let e = (!p.is_null()).then(|| *Box::from_raw(p));
                    let want = e.is_some();
                    ENGINE.set(e.map(|e| {
                        let b = e.bounds();
                        (e, b)
                    }));
                    if want && hook.is_none() {
                        hook = install();
                    } else if !want && let Some(h) = hook.take() {
                        let _ = UnhookWindowsHookEx(h);
                    }
                }
                // Windows ถอด hook ที่ตอบช้าทิ้งเงียบ ๆ: เมาส์ขยับแต่ hook ไม่ถูกเรียก = ใส่ใหม่
                WM_TIMER => {
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let now = (CALLS.get(), p);
                    if ENGINE.with_borrow(|e| e.is_some()) && now.0 == seen.0 && now.1 != seen.1 {
                        if let Some(h) = hook.take() {
                            let _ = UnhookWindowsHookEx(h);
                        }
                        hook = install();
                    }
                    seen = now;
                }
                _ => {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && wp.0 as u32 == WM_MOUSEMOVE {
            CALLS.set(CALLS.get().wrapping_add(1));
            if redirect(&*(lp.0 as *const MSLLHOOKSTRUCT)) {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

unsafe fn redirect(m: &MSLLHOOKSTRUCT) -> bool {
    // ตำแหน่งจากโปรแกรมอื่นเป็นการสั่งไปจุดนั้นโดยตรง ไม่ใช่การลากข้ามขอบ
    if m.flags & LLMHF_INJECTED != 0 && !ALLOW_INJECTED.get() {
        return false;
    }
    // ลายเซ็นของปากกา/นิ้วที่ Windows แปลงเป็นเมาส์
    if m.dwExtraInfo & 0xFFFF_FF00 == 0xFF51_5700 {
        return false;
    }
    ENGINE.with_borrow(|e| unsafe {
        let Some((e, bounds)) = e else { return false };
        let mut prev = POINT::default();
        if GetCursorPos(&mut prev).is_err() {
            return false;
        }
        let Some(to) = e.step((prev.x, prev.y), (m.pt.x, m.pt.y)) else { return false };
        // เกมหรือโปรแกรมที่ขังเมาส์ไว้: ไม่ยุ่ง
        let mut clip = RECT::default();
        if GetClipCursor(&mut clip).is_ok()
            && (clip.right - clip.left < bounds.w() || clip.bottom - clip.top < bounds.h())
        {
            return false;
        }
        if SetCursorPos(to.0, to.1).is_err() {
            return false;
        }
        // จอที่สเกลต่างกัน บางครั้งการข้ามครั้งแรกคลาดตำแหน่ง ตรวจแล้วสั่งซ้ำ
        let mut now = POINT::default();
        if GetCursorPos(&mut now).is_ok() && (now.x, now.y) != to {
            let _ = SetCursorPos(to.0, to.1);
        }
        true
    })
}
