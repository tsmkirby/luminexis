//! The shipped lx-app binary must not import darktable or the Bridge DLL.

use std::path::PathBuf;

#[test]
fn release_binary_has_no_darktable_dll_import() {
    let exe = shipped_binary();
    let bytes = std::fs::read(&exe).unwrap_or_else(|error| {
        panic!("read {}: {error}", exe.display());
    });
    let imports = pe_imports(&bytes).unwrap_or_else(|error| {
        panic!("parse PE imports of {}: {error}", exe.display());
    });
    let blocked: Vec<_> = imports
        .iter()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("darktable") || lower.contains("dtbridge")
        })
        .cloned()
        .collect();
    assert!(
        blocked.is_empty(),
        "{} imports darktable libraries: {blocked:?} (all imports: {imports:?})",
        exe.display()
    );
}

fn shipped_binary() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // luminexis/crates/lx-app -> target dir is CARGO_TARGET_DIR or workspace target.
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        dir = PathBuf::from(target);
    } else {
        dir = dir.join("../../../target");
    }
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let exe = dir.join(profile).join(if cfg!(windows) { "lx-app.exe" } else { "lx-app" });
    assert!(exe.is_file(), "missing shipped binary {}", exe.display());
    exe
}

fn pe_imports(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return Err("not a PE image".into());
    }
    let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    if bytes.len() < pe + 24 || &bytes[pe..pe + 4] != b"PE\0\0" {
        return Err("missing PE signature".into());
    }
    let opt = pe + 24;
    let magic = u16::from_le_bytes(bytes[opt..opt + 2].try_into().unwrap());
    let (dd_off, is_pe32_plus) = match magic {
        0x10b => (opt + 96, false),
        0x20b => (opt + 112, true),
        _ => return Err(format!("unknown optional header magic {magic:#x}")),
    };
    let import_rva = u32::from_le_bytes(bytes[dd_off + 8..dd_off + 12].try_into().unwrap());
    if import_rva == 0 {
        return Ok(Vec::new());
    }
    let sections = pe_sections(bytes, pe)?;
    let mut offset = rva_to_offset(import_rva, &sections)?;
    let mut names = Vec::new();
    loop {
        if offset + 20 > bytes.len() {
            return Err("truncated import descriptor".into());
        }
        let desc = &bytes[offset..offset + 20];
        if desc.iter().all(|&b| b == 0) {
            break;
        }
        let name_rva = u32::from_le_bytes(desc[12..16].try_into().unwrap());
        let name_off = rva_to_offset(name_rva, &sections)?;
        names.push(read_cstr(bytes, name_off)?);
        offset += 20;
        let _ = is_pe32_plus;
    }
    Ok(names)
}

struct Section {
    va: u32,
    raw: u32,
    size: u32,
}

fn pe_sections(bytes: &[u8], pe: usize) -> Result<Vec<Section>, String> {
    let coff = pe + 4;
    let section_count = u16::from_le_bytes(bytes[coff + 2..coff + 4].try_into().unwrap()) as usize;
    let opt_size = u16::from_le_bytes(bytes[coff + 16..coff + 18].try_into().unwrap()) as usize;
    let mut table = coff + 20 + opt_size;
    let mut sections = Vec::new();
    for _ in 0..section_count {
        if table + 40 > bytes.len() {
            return Err("truncated section table".into());
        }
        let va = u32::from_le_bytes(bytes[table + 12..table + 16].try_into().unwrap());
        let raw_size = u32::from_le_bytes(bytes[table + 16..table + 20].try_into().unwrap());
        let raw = u32::from_le_bytes(bytes[table + 20..table + 24].try_into().unwrap());
        sections.push(Section { va, raw, size: raw_size });
        table += 40;
    }
    Ok(sections)
}

fn rva_to_offset(rva: u32, sections: &[Section]) -> Result<usize, String> {
    for section in sections {
        if rva >= section.va && rva < section.va + section.size.max(1) {
            return Ok((section.raw + (rva - section.va)) as usize);
        }
    }
    Err(format!("RVA {rva:#x} is outside the mapped sections"))
}

fn read_cstr(bytes: &[u8], mut offset: usize) -> Result<String, String> {
    let start = offset;
    while offset < bytes.len() && bytes[offset] != 0 {
        offset += 1;
    }
    if offset >= bytes.len() {
        return Err("unterminated import name".into());
    }
    String::from_utf8(bytes[start..offset].to_vec()).map_err(|error| error.to_string())
}
