//! ตัวช่วยวาดด้วย Direct2D/DirectWrite (DirectWrite จัดวรรณยุกต์ไทยให้ถูกตำแหน่ง)

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::core::{Result, w};
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> R {
        r(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

/// สี 0xRRGGBB
pub fn color(c: u32, a: f32) -> D2D1_COLOR_F {
    let ch = |s: u32| ((c >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: ch(16), g: ch(8), b: ch(0), a }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Al {
    Left,
    Center,
}

pub struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
}

pub struct Surface {
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    dw: IDWriteFactory,
    hwnd: HWND,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            })
        }
    }

    pub fn surface(&self, hwnd: HWND) -> Result<Surface> {
        unsafe {
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: client(hwnd), ..Default::default() };
            let rt = self.d2d.CreateHwndRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES::default(), &hp)?;
            let brush = rt.CreateSolidColorBrush(&color(0, 1.0), None)?;
            Ok(Surface { rt, brush, dw: self.dw.clone(), hwnd })
        }
    }
}

fn client(hwnd: HWND) -> D2D_SIZE_U {
    let mut c = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut c);
    }
    D2D_SIZE_U { width: c.right.max(1) as u32, height: c.bottom.max(1) as u32 }
}

impl Surface {
    /// วาดหนึ่งเฟรม หน่วยเป็น 1/96 นิ้วเมื่อส่ง dpi จริง หรือพิกเซลเมื่อส่ง 96
    pub fn frame(&self, dpi: f32, bg: u32, draw: impl FnOnce(&Self)) -> Result<()> {
        unsafe {
            let (have, want) = (self.rt.GetPixelSize(), client(self.hwnd));
            if (have.width, have.height) != (want.width, want.height) {
                self.rt.Resize(&want)?;
            }
            self.rt.SetDpi(dpi, dpi);
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(bg, 1.0)));
            draw(self);
            self.rt.EndDraw(None, None)
        }
    }

    fn ink(&self, c: u32, a: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(c, a)) };
        &self.brush
    }

    pub fn fill(&self, b: R, rad: f32, c: u32, a: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: rad, radiusY: rad };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.ink(c, a)) }
    }

    pub fn stroke(&self, b: R, rad: f32, c: u32, width: f32) {
        let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: rad, radiusY: rad };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.ink(c, 1.0), width, None) }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), c: u32, alpha: f32, width: f32) {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        unsafe { self.rt.DrawLine(v(a), v(b), self.ink(c, alpha), width, None) }
    }

    pub fn circle(&self, x: f32, y: f32, rad: f32, c: u32) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: rad, radiusY: rad };
        unsafe { self.rt.FillEllipse(&e, self.ink(c, 1.0)) }
    }

    /// ข้อความตัดบรรทัดอัตโนมัติ จัดกึ่งกลางแนวตั้งในกรอบ
    pub fn text(&self, s: &str, b: R, size: f32, bold: bool, al: Al, c: u32) {
        let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(f) = self.dw.CreateTextFormat(
                w!("Leelawadee UI"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("th-th"),
            ) else {
                return;
            };
            let _ = f.SetTextAlignment(if al == Al::Left { DWRITE_TEXT_ALIGNMENT_LEADING } else { DWRITE_TEXT_ALIGNMENT_CENTER });
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            self.rt.DrawText(&u, &f, &b.d2d(), self.ink(c, 1.0), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}
