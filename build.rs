//! Embeds app.manifest and the icon into the EXE.

use std::env;
use std::fs;
use std::path::Path;

const ICON: &str = "assets/taskbar-gauge.ico";
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:app.manifest");

    let resources = Path::new(&env::var("OUT_DIR").unwrap()).join("icon.res");
    fs::write(&resources, icon_resources(&fs::read(ICON).unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={}", resources.display());
}

/// Converts an .ico file to the .res format of the Windows linker: one resource per image
/// and a group with ID 1 that lists them.
fn icon_resources(ico: &[u8]) -> Vec<u8> {
    let u32_at = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut file = Vec::new();
    add_resource(&mut file, 0, 0, &[]); // a .res file starts with an empty resource
    let mut group = ico[..6].to_vec();
    for id in 1..=count {
        let entry = 6 + (id as usize - 1) * 16;
        let (size, offset) = (u32_at(entry + 8), u32_at(entry + 12));
        add_resource(&mut file, RT_ICON, id, &ico[offset..offset + size]);
        // Same entry as in the .ico file, but with the resource ID instead of the file offset
        group.extend_from_slice(&ico[entry..entry + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    add_resource(&mut file, RT_GROUP_ICON, 1, &group);
    file
}

fn add_resource(file: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    const HEADER_SIZE: u32 = 32;
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file.extend_from_slice(&HEADER_SIZE.to_le_bytes());
    for number in [kind, id] {
        file.extend_from_slice(&0xFFFF_u16.to_le_bytes()); // a number follows, not a name
        file.extend_from_slice(&number.to_le_bytes());
    }
    file.extend_from_slice(&[0; 16]); // versions, flags, language
    file.extend_from_slice(data);
    file.resize(file.len().next_multiple_of(4), 0);
}
