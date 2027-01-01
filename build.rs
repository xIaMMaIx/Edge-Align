//! ฝังไอคอนกับ manifest ลงใน .exe โดยสร้าง COFF object ของ .rsrc เอง
//! จึงไม่ต้องมี rc.exe หรือ windres ในเครื่อง

use std::{env, fs, path::Path};

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness></windowsSettings></application>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let machine: u16 = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => 0x8664,
        Ok("aarch64") => 0xAA64,
        _ => return,
    };

    // แยก .ico เป็น RT_ICON (3) ทีละรูป + RT_GROUP_ICON (14)
    let ico = fs::read("assets/app.ico").unwrap();
    let u32_at = |p: usize| u32::from_le_bytes(ico[p..p + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = ico[..6].to_vec();
    let mut icons = Vec::new();
    for i in 0..count {
        let e = 6 + i * 16;
        let (size, off) = (u32_at(e + 8), u32_at(e + 12));
        let id = i as u32 + 1;
        group.extend(&ico[e..e + 12]);
        group.extend((id as u16).to_le_bytes());
        icons.push((id, ico[off..off + size].to_vec()));
    }
    let types: Vec<(u32, Vec<(u32, Vec<u8>)>)> =
        vec![(3, icons), (14, vec![(1, group)]), (24, vec![(1, MANIFEST.as_bytes().to_vec())])];

    let items: usize = types.iter().map(|t| t.1.len()).sum();
    let types_at = 16 + 8 * types.len();
    let langs_at = types_at + types.iter().map(|t| 16 + 8 * t.1.len()).sum::<usize>();
    let entries_at = langs_at + 24 * items;
    let data_at = entries_at + 16 * items;

    let dir = |n: usize| {
        let mut h = vec![0u8; 14];
        h.extend((n as u16).to_le_bytes());
        h
    };
    let put = |v: &mut Vec<u8>, a: u32, b: u32| {
        v.extend(a.to_le_bytes());
        v.extend(b.to_le_bytes());
    };
    const SUB: u32 = 0x8000_0000;
    let (mut root, mut mid, mut langs, mut entries, mut data) = (dir(types.len()), vec![], vec![], vec![], vec![]);
    let mut relocs = Vec::new();
    let mut n = 0;
    for (ty, list) in &types {
        put(&mut root, *ty, SUB | (types_at + mid.len()) as u32);
        mid.extend(dir(list.len()));
        for (id, bytes) in list {
            put(&mut mid, *id, SUB | (langs_at + 24 * n) as u32);
            langs.extend(dir(1));
            put(&mut langs, 0x409, (entries_at + 16 * n) as u32);
            relocs.push((entries_at + 16 * n) as u32);
            put(&mut entries, (data_at + data.len()) as u32, bytes.len() as u32);
            put(&mut entries, 0, 0);
            data.extend(bytes);
            data.resize(data.len().next_multiple_of(8), 0);
            n += 1;
        }
    }
    let raw: Vec<u8> = [root, mid, langs, entries, data].concat();

    let reloc_at = 60 + raw.len() as u32;
    let sym_at = reloc_at + 10 * relocs.len() as u32;
    let mut o = Vec::new();
    o.extend(machine.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    put(&mut o, 0, sym_at);
    put(&mut o, 1, 0);
    o.extend(b".rsrc\0\0\0");
    put(&mut o, 0, 0);
    put(&mut o, raw.len() as u32, 60);
    put(&mut o, reloc_at, 0);
    put(&mut o, relocs.len() as u32, 0x4040_0040);
    o.extend(raw);
    for r in relocs {
        put(&mut o, r, 0);
        // ADDR32NB: ค่าเป็น RVA เทียบกับฐานของ image
        o.extend((if machine == 0x8664 { 3u16 } else { 2 }).to_le_bytes());
    }
    o.extend(b".rsrc\0\0\0");
    o.extend(0u32.to_le_bytes());
    o.extend([1, 0, 0, 0, 3, 0]);
    o.extend(4u32.to_le_bytes());

    let path = Path::new(&env::var("OUT_DIR").unwrap()).join("app_rsrc.o");
    fs::write(&path, o).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
