//! What the built `flexdir.exe` carries by itself (spec 06 §1): no dependency on the VC++
//! runtime, the workspace's version, the product icon, the DPI manifest, and no console.
//! And that packaging gives the package that same version.
#![cfg(windows)]

use std::path::Path;
use std::process::Command;

use windows::core::HSTRING;
use windows::Win32::UI::Shell::ExtractIconExW;

const EXE: &str = env!("CARGO_BIN_EXE_flexdir");

/// `IMAGE_SUBSYSTEM_WINDOWS_GUI` and `_CUI`.
const GUI: u16 = 2;
const CONSOLE: u16 = 3;

struct Image(Vec<u8>);

impl Image {
    fn read() -> Image {
        Image(std::fs::read(EXE).expect("the executable was built"))
    }

    fn u16_at(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }

    fn u32_at(&self, at: usize) -> usize {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]]) as usize
    }

    /// The optional header of a 64-bit image, after the signature and the file header.
    fn optional_header(&self) -> usize {
        let pe = self.u32_at(0x3C);
        assert_eq!(&self.0[pe..pe + 4], b"PE\0\0");
        let optional = pe + 4 + 20;
        assert_eq!(self.u16_at(optional), 0x20B, "a 64-bit image");
        optional
    }

    fn subsystem(&self) -> u16 {
        self.u16_at(self.optional_header() + 68)
    }

    /// Where a relative virtual address is in the file, through the section table.
    fn offset_of(&self, rva: usize) -> usize {
        let pe = self.u32_at(0x3C);
        let sections = usize::from(self.u16_at(pe + 4 + 2));
        let table = self.optional_header() + usize::from(self.u16_at(pe + 4 + 16));
        for row in (0..sections).map(|i| table + i * 40) {
            let (size, start) = (self.u32_at(row + 8), self.u32_at(row + 12));
            if rva >= start && rva < start + size {
                return rva - start + self.u32_at(row + 20);
            }
        }
        panic!("{rva:#x} is in no section");
    }

    /// The DLLs the loader must find before the first instruction runs.
    fn imports(&self) -> Vec<String> {
        let directory = self.u32_at(self.optional_header() + 112 + 8);
        let mut names = Vec::new();
        let mut row = self.offset_of(directory);
        while self.0[row..row + 20].iter().any(|b| *b != 0) {
            let name = self.offset_of(self.u32_at(row + 12));
            let end = self.0[name..].iter().position(|b| *b == 0).unwrap_or(0);
            names.push(String::from_utf8_lossy(&self.0[name..name + end]).to_ascii_lowercase());
            row += 20;
        }
        names
    }

    fn holds(&self, needle: &[u8]) -> Option<usize> {
        self.0.windows(needle.len()).position(|w| w == needle)
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn the_c_runtime_is_linked_in() {
    let imports = Image::read().imports();
    assert!(
        imports.contains(&"kernel32.dll".to_string()),
        "the import table was read: {imports:?}"
    );
    let runtime = |name: &&String| {
        name.starts_with("vcruntime")
            || name.starts_with("msvcp")
            || name.starts_with("ucrtbase")
            || name.starts_with("api-ms-win-crt-")
    };
    let needed: Vec<&String> = imports.iter().filter(runtime).collect();
    assert!(needed.is_empty(), "{needed:?}");
}

#[test]
fn the_version_resource_is_the_workspace_version() {
    let image = Image::read();
    let key = utf16("ProductVersion");
    let at = image.holds(&key).expect("a version resource");
    let value = &image.0[at + key.len()..at + key.len() + 64];
    let version = utf16(concat!(env!("CARGO_PKG_VERSION"), "\0"));
    assert!(
        value.windows(version.len()).any(|w| w == version),
        "ProductVersion is not {}",
        env!("CARGO_PKG_VERSION")
    );
}

#[test]
fn the_product_icon_and_the_dpi_manifest_are_in_the_executable() {
    // SAFETY: the path outlives the call; -1 with no out arrays only counts the icons.
    let icons = unsafe { ExtractIconExW(&HSTRING::from(EXE), -1, None, None, 0) };
    assert!(icons >= 1, "{icons} icons");
    assert!(Image::read().holds(b"PerMonitorV2").is_some());
}

/// The screen is drawn by the CPU. A GPU renderer would bring OpenGL with it.
#[test]
fn the_executable_carries_no_opengl() {
    let image = Image::read();
    let imports = image.imports();
    assert!(
        !imports.contains(&"opengl32.dll".to_string()),
        "{imports:?}"
    );
    assert_eq!(
        image.holds(b"opengl32"),
        None,
        "the name of the OpenGL library"
    );
}

/// A debug build keeps its console for the diagnostics it prints there.
#[test]
fn a_release_build_opens_no_console() {
    let wanted = if cfg!(debug_assertions) { CONSOLE } else { GUI };
    assert_eq!(Image::read().subsystem(), wanted);
}

/// What `tools/pack.ps1` says and how it ends when asked what it would do. Nothing is built
/// or packed.
fn pack_dry_run(extra: &[&str]) -> (bool, String) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/pack.ps1");
    let run = Command::new("pwsh")
        .args(["-NoProfile", "-File"])
        .arg(script)
        .arg("-WhatIf")
        .args(extra)
        .output()
        .expect("PowerShell 7 runs the packaging script");
    let said = [run.stdout, run.stderr].concat();
    (
        run.status.success(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}

/// The version installs in the field already run: a package no newer than this updates none
/// of them (spec 06 §16).
const IN_THE_FIELD: [u32; 3] = [0, 9, 4];

#[test]
fn packaging_takes_the_workspace_version_and_warns_when_it_updates_nobody() {
    let version = env!("CARGO_PKG_VERSION");
    let (ok, said) = pack_dry_run(&[]);
    assert!(ok, "{said}");
    assert!(said.contains(&format!("flex-dir {version}")), "{said}");

    let core = version.split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<u32> = core.split('.').filter_map(|n| n.parse().ok()).collect();
    let updates_nobody = numbers.as_slice() <= IN_THE_FIELD.as_slice();
    assert_eq!(
        said.contains("갱신되지 않는다"),
        updates_nobody,
        "{version}: {said}"
    );
}

#[test]
fn packaging_takes_no_version_of_its_own() {
    let (ok, said) = pack_dry_run(&["-Version", "9.9.9"]);
    assert!(!ok, "{said}");
    assert!(!said.contains("flex-dir 9.9.9"), "{said}");
}
