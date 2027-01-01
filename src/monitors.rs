//! อ่านรายชื่อจอ ตำแหน่ง ความละเอียด และขนาดจริงจาก EDID

use crate::geom::{Mon, Rect};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::core::{BOOL, HSTRING, PCWSTR, w};

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

pub fn list() -> Vec<Mon> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HMONITOR>)).push(h) };
        true.into()
    }
    let mut hs: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&raw mut hs as isize));
    }
    let mut mons: Vec<Mon> = hs.into_iter().filter_map(read).collect();
    mons.sort_by_key(|m| (m.r.l, m.r.t));
    mons
}

fn read(h: HMONITOR) -> Option<Mon> {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let (mut dpi, mut dy) = (96, 96);
    unsafe {
        if !GetMonitorInfoW(h, &raw mut mi as *mut MONITORINFO).as_bool() {
            return None;
        }
        // flag 1 = EDD_GET_DEVICE_INTERFACE_NAME: ได้ path ที่คงที่ต่อจอและพอร์ต
        let _ = EnumDisplayDevicesW(PCWSTR(mi.szDevice.as_ptr()), 0, &mut dd, 1);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
    }
    let rc = mi.monitorInfo.rcMonitor;
    let r = Rect { l: rc.left, t: rc.top, r: rc.right, b: rc.bottom };
    let device = wide(&mi.szDevice);
    let path = wide(&dd.DeviceID);
    let edid = edid(&path).unwrap_or_default();
    let mm = edid_mm(&edid).map(|(a, b)| if (a > b) == (r.w() > r.h()) { (a, b) } else { (b, a) });
    let number = device.trim_start_matches(r"\\.\DISPLAY").to_string();
    Some(Mon {
        name: edid_name(&edid).unwrap_or_else(|| format!("จอ {number}")),
        id: if path.is_empty() { device } else { path },
        r,
        mm,
        dpi,
        primary: mi.monitorInfo.dwFlags & 1 != 0,
    })
}

/// path รูปแบบ \\?\DISPLAY#รุ่น#ตัวเครื่อง#{guid}
fn edid(path: &str) -> Option<Vec<u8>> {
    let mut parts = path.split('#').skip(1);
    let (model, inst) = (parts.next()?, parts.next()?);
    let key = HSTRING::from(format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{model}\{inst}\Device Parameters"));
    let mut buf = vec![0u8; 1024];
    let mut len = buf.len() as u32;
    let e = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &key, w!("EDID"), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    buf.truncate(len as usize);
    (e == ERROR_SUCCESS && len >= 128).then_some(buf)
}

pub fn edid_mm(e: &[u8]) -> Option<(f64, f64)> {
    if e.len() < 128 {
        return None;
    }
    // detailed timing แรกละเอียดระดับมิลลิเมตร, ไบต์ 21-22 ละเอียดแค่เซนติเมตร
    let mm = (e[66] as u32 | (e[68] as u32 & 0xF0) << 4, e[67] as u32 | (e[68] as u32 & 0x0F) << 8);
    let cm = (e[21] as u32 * 10, e[22] as u32 * 10);
    let near = |a: u32, b: u32| a.abs_diff(b) <= 15;
    let timing = e[54] != 0 || e[55] != 0;
    let pick = if timing && mm.0 > 50 && mm.1 > 50 && (cm.0 == 0 || cm.1 == 0 || near(mm.0, cm.0) && near(mm.1, cm.1)) {
        mm
    } else {
        cm
    };
    (pick.0 > 50 && pick.1 > 50).then_some((pick.0 as f64, pick.1 as f64))
}

fn edid_name(e: &[u8]) -> Option<String> {
    if e.len() < 128 {
        return None;
    }
    let d = e[54..126].chunks(18).find(|d| d[..4] == [0, 0, 0, 0xFC])?;
    let s: String = d[5..].iter().take_while(|&&c| c != b'\n').map(|&c| c as char).collect();
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edid_size_and_name() {
        let mut e = vec![0u8; 128];
        (e[21], e[22]) = (60, 34);
        assert_eq!(edid_mm(&e), Some((600.0, 340.0)));
        e[54] = 1;
        (e[66], e[67], e[68]) = (0x55, 0x50, 0x21);
        assert_eq!(edid_mm(&e), Some((597.0, 336.0)));
        // ค่ามั่วของจอบางรุ่น: ถ้าขัดกับหน่วยเซนติเมตรให้เชื่อเซนติเมตร
        e[68] = 0x11;
        assert_eq!(edid_mm(&e), Some((600.0, 340.0)));
        e[72..90].copy_from_slice(b"\0\0\0\xFC\0DELL U2723\n  ");
        assert_eq!(edid_name(&e).as_deref(), Some("DELL U2723"));
        assert_eq!(edid_mm(&[]), None);
    }
}
