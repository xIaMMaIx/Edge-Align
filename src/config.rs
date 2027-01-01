//! ค่าที่ผู้ใช้ตั้ง เก็บที่ %APPDATA%\EdgeAlign\config.json และค่าเปิดพร้อม Windows

use crate::geom::{Link, Mode, Mon, auto_links};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, w};

/// ค่าจูนของขอบหนึ่งคู่ เก็บเป็นสัดส่วน 0..1 ของความยาวขอบแต่ละจอ
#[derive(Clone, Serialize, Deserialize)]
pub struct Tune {
    /// การวางจอทั้งชุดตอนที่จูน: เปลี่ยนการวางหรือความละเอียดแล้วค่าเก่าจะไม่ถูกใช้ผิดที่
    pub layout: String,
    pub a: String,
    pub b: String,
    pub side_by_side: bool,
    pub pa: [f64; 2],
    pub pb: [f64; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub mode: Mode,
    pub tunes: Vec<Tune>,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: true, mode: Mode::Resolution, tunes: Vec::new() }
    }
}

pub fn layout_key(mons: &[Mon]) -> String {
    let mut v: Vec<String> =
        mons.iter().map(|m| format!("{}@{},{},{}x{}", m.id, m.r.l, m.r.t, m.r.w(), m.r.h())).collect();
    v.sort();
    v.join("|")
}

fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("EdgeAlign").join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let p = path();
        let Ok(s) = std::fs::read_to_string(&p) else { return Self::default() };
        serde_json::from_str(&s).unwrap_or_else(|_| {
            // ไฟล์เสีย: เก็บสำเนาไว้ก่อนที่การบันทึกครั้งหน้าจะเขียนทับ
            let _ = std::fs::copy(&p, p.with_extension("json.bad"));
            Self::default()
        })
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = path();
        std::fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(tmp, p)
    }

    /// ขอบร่วมทั้งหมด: ค่าอัตโนมัติ แล้วทับด้วยค่าที่จูนไว้
    pub fn links(&self, mons: &[Mon]) -> Vec<Link> {
        let key = layout_key(mons);
        let mut links = auto_links(mons, self.mode);
        for l in &mut links {
            let found = self.tunes.iter().find(|t| {
                t.layout == key && t.side_by_side == l.side_by_side && t.a == mons[l.a].id && t.b == mons[l.b].id
            });
            let Some(t) = found else { continue };
            if t.pa[1] - t.pa[0] < 0.01 || t.pb[1] - t.pb[0] < 0.01 {
                continue;
            }
            let abs = |i: usize, f: [f64; 2]| {
                let (lo, hi) = mons[i].r.along(l.side_by_side);
                f.map(|v| lo + v * (hi - lo))
            };
            (l.pa, l.pb, l.tuned) = (abs(l.a, t.pa), abs(l.b, t.pb), true);
        }
        links
    }

    /// `keep = false` ลบค่าจูนของขอบนี้ กลับไปใช้ค่าอัตโนมัติ
    pub fn set_tune(&mut self, mons: &[Mon], l: &Link, keep: bool) {
        let layout = layout_key(mons);
        let (a, b) = (mons[l.a].id.clone(), mons[l.b].id.clone());
        self.tunes.retain(|t| !(t.layout == layout && t.side_by_side == l.side_by_side && t.a == a && t.b == b));
        if keep {
            let frac = |i: usize, p: [f64; 2]| {
                let (lo, hi) = mons[i].r.along(l.side_by_side);
                p.map(|v| (v - lo) / (hi - lo))
            };
            let (pa, pb) = (frac(l.a, l.pa), frac(l.b, l.pb));
            self.tunes.push(Tune { layout, a, b, side_by_side: l.side_by_side, pa, pb });
        }
    }

    pub fn clear_layout(&mut self, mons: &[Mon]) {
        let key = layout_key(mons);
        self.tunes.retain(|t| t.layout != key);
    }
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("EdgeAlign");

pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, VALUE, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let cmd = HSTRING::from(format!("\"{}\" --tray", exe.display()));
            let bytes = (cmd.len() as u32 + 1) * 2;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, VALUE, REG_SZ.0, Some(cmd.as_ptr().cast()), bytes);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE);
        }
    }
}
