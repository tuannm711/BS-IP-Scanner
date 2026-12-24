//! Gives the exe its icon, its version and its manifest.
//!
//! The usual tools for this (`rc.exe`, `windres`) are not part of the build setup, so the object
//! file with the resources is written here. Both linkers of Windows take it.

#[allow(dead_code)]
#[path = "src/icons.rs"]
mod icons;
#[path = "src/logo.rs"]
mod logo;

use std::path::PathBuf;

const NAME: &str = "BS IP Scanner";
const SIZES: [usize; 6] = [16, 24, 32, 48, 64, 256];
const LANGUAGE: u32 = 0x409;

fn main() {
    for file in ["build.rs", "src/icons.rs", "src/logo.rs"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let for_what = |key: &str| std::env::var(key).unwrap_or_default();
    let target = (for_what("CARGO_CFG_TARGET_OS"), for_what("CARGO_CFG_TARGET_ARCH"));
    if target != ("windows".into(), "x86_64".into()) {
        return;
    }
    let pictures: Vec<Vec<u8>> = SIZES.iter().map(|n| picture(*n)).collect();
    let mut all: Vec<(u32, u32, Vec<u8>)> = vec![];
    let group = group(&pictures);
    for (id, picture) in (1..).zip(pictures) {
        all.push((3, id, picture));
    }
    all.push((14, 1, group));
    all.push((16, 1, version(&for_what("CARGO_PKG_VERSION"))));
    all.push((24, 1, MANIFEST.as_bytes().to_vec()));
    let file = PathBuf::from(for_what("OUT_DIR")).join("resources.o");
    std::fs::write(&file, object(&all)).expect("the resources can be written");
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

/// No administrator rights, sharp on every screen, controls and dialogs of today's Windows.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32"
    name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*"
    publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings"
      >PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>
"#;

/// A little-endian writer.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u16(&mut self, values: &[usize]) -> &mut Self {
        values.iter().for_each(|v| self.0.extend((*v as u16).to_le_bytes()));
        self
    }
    fn u32(&mut self, values: &[usize]) -> &mut Self {
        values.iter().for_each(|v| self.0.extend((*v as u32).to_le_bytes()));
        self
    }
    fn align(&mut self, to: usize) -> &mut Self {
        self.0.resize(self.0.len().next_multiple_of(to), 0);
        self
    }
}

/// One size of the icon: a bitmap from the bottom to the top, and a mask that nobody uses.
fn picture(n: usize) -> Vec<u8> {
    let mut out = Bytes::default();
    out.u32(&[40, n, 2 * n]).u16(&[1, 32]).u32(&[0, 0, 0, 0, 0, 0]);
    for line in logo::paint(n).chunks_exact(n * 4).rev() {
        out.0.extend(line.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]));
    }
    out.0.resize(out.0.len() + n.div_ceil(32) * 4 * n, 0);
    out.0
}

fn group(pictures: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Bytes::default();
    out.u16(&[0, 1, pictures.len()]);
    for (i, (n, data)) in SIZES.iter().zip(pictures).enumerate() {
        // 256 is written as 0.
        out.0.extend([*n as u8, *n as u8, 0, 0]);
        out.u16(&[1, 32]).u32(&[data.len()]).u16(&[i + 1]);
    }
    out.0
}

/// A part of the version: its name, its value and the parts in it. `is_text` counts in letters.
fn part(key: &str, value: &[u8], is_text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Bytes::default();
    let length = if is_text { value.len() / 2 } else { value.len() };
    out.u16(&[0, length, is_text.into()]);
    out.0.extend(wide(key));
    out.align(4).0.extend(value);
    for child in children {
        out.align(4).0.extend(child);
    }
    let size = out.0.len() as u16;
    out.0[..2].copy_from_slice(&size.to_le_bytes());
    out.0
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn version(text: &str) -> Vec<u8> {
    let mut n = text.split(['.', '-']).map(|t| t.parse::<usize>().unwrap_or(0));
    let mut next = || n.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    let mut fixed = Bytes::default();
    fixed.u32(&[0xFEEF_04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0]);
    let strings = [
        ("FileDescription", NAME),
        ("FileVersion", text),
        ("InternalName", "BSIPScanner"),
        ("OriginalFilename", "BSIPScanner.exe"),
        ("ProductName", NAME),
        ("ProductVersion", text),
    ];
    let strings = strings.map(|(key, value)| part(key, &wide(value), true, &[]));
    let table = part("040904B0", &[], true, &strings);
    let mut language = Bytes::default();
    language.u16(&[LANGUAGE as usize, 0x4B0]);
    let children = [
        part("StringFileInfo", &[], true, &[table]),
        part("VarFileInfo", &[], true, &[part("Translation", &language.0, false, &[])]),
    ];
    part("VS_VERSION_INFO", &fixed.0, false, &children)
}

/// An object file with one section of resources: a tree by type, number and language. `all` is in
/// the order of types and numbers.
fn object(all: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    const SUB: usize = 0x8000_0000;
    let mut types: Vec<u32> = all.iter().map(|(t, ..)| *t).collect();
    types.dedup();
    let table = |entries: usize| 16 + 8 * entries;
    let ids_at = table(types.len());
    let languages_at = ids_at + types.len() * 16 + all.len() * 8;
    let entries_at = languages_at + all.len() * table(1);
    let data_at = (entries_at + all.len() * 16).next_multiple_of(8);

    let mut tree = Bytes::default();
    let head = |out: &mut Bytes, count: usize| {
        out.u32(&[0, 0, 0]).u16(&[0, count]);
    };
    head(&mut tree, types.len());
    let mut at = ids_at;
    for kind in &types {
        tree.u32(&[*kind as usize, SUB | at]);
        at += table(all.iter().filter(|(t, ..)| t == kind).count());
    }
    let mut number = 0;
    for kind in &types {
        let ids: Vec<u32> = all.iter().filter(|(t, ..)| t == kind).map(|(_, id, _)| *id).collect();
        head(&mut tree, ids.len());
        for id in ids {
            tree.u32(&[id as usize, SUB | (languages_at + number * table(1))]);
            number += 1;
        }
    }
    for i in 0..all.len() {
        head(&mut tree, 1);
        tree.u32(&[LANGUAGE as usize, entries_at + i * 16]);
    }
    // The linker adds the place of the section to these addresses.
    let mut places = vec![];
    let mut at = data_at;
    for (.., data) in all {
        places.push(tree.0.len());
        tree.u32(&[at, data.len(), 0, 0]);
        at = (at + data.len()).next_multiple_of(8);
    }
    for (.., data) in all {
        tree.align(8).0.extend(data);
    }
    tree.align(8);

    let size = tree.0.len();
    let relocations_at = 20 + 40 + size;
    let mut out = Bytes::default();
    out.u16(&[0x8664, 1]).u32(&[0, relocations_at + places.len() * 10, 1]).u16(&[0, 0]);
    out.0.extend(b".rsrc\0\0\0");
    out.u32(&[0, 0, size, 60, relocations_at, 0]).u16(&[places.len(), 0]);
    out.u32(&[0x4030_0040]);
    out.0.extend(tree.0);
    for place in places {
        // "Address without the base of the image", counted from the first symbol.
        out.u32(&[place, 0]).u16(&[3]);
    }
    out.0.extend(b".rsrc\0\0\0");
    out.u32(&[0]).u16(&[1, 0]).0.extend([3, 0]);
    // An empty list of long names.
    out.u32(&[4]);
    out.0
}
