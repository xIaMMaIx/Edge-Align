#![windows_subsystem = "windows"]
//! EdgeAlign: ให้เมาส์ข้ามจอที่ความละเอียดไม่เท่ากันได้ตรงขอบ

mod config;
mod geom;
mod gfx;
mod hook;
mod monitors;
mod ui;

fn main() -> windows::core::Result<()> {
    let has = |f: &str| std::env::args().any(|a| a == f);
    ui::run(ui::Options {
        tray: has("--tray"),
        // สำหรับทดสอบ: จอสมมติ และยอมรับเมาส์ที่โปรแกรมจำลองขึ้น
        demo: has("--demo"),
        accept_injected: has("--accept-injected"),
    })
}
