//! Create a bootable-looking FAT32 image with a `DWIN_SET` folder.
//!
//! The panel's SD-card bootloader reads a plain FAT32 card, so a raw image is the most
//! convenient artefact for a manual update: write it to a USB stick and power the display
//! with the stick inserted. Only the subset FAT32 needs for a directory and files is
//! written; there is no journal, no long names and no fragmentation.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SECTOR: usize = 512;
const SPC: usize = 8; // 4 KiB clusters
const RESERVED: usize = 32;
const FATS: usize = 2;
/// 1 MiB alignment.
pub const PART_START: usize = 2048;
const ATTR_DIR: u8 = 0x10;
const ATTR_ARCHIVE: u8 = 0x20;

/// 8.3 upper-case name; collisions get a `~N` suffix.
fn short_name(name: &str, used: &mut std::collections::BTreeSet<String>) -> String {
    let name = name.to_uppercase();
    let (base, ext) = match name.rfind('.') {
        Some(at) => (&name[..at], &name[at + 1..]),
        None => (name.as_str(), ""),
    };
    let allowed = |c: char| c.is_alphanumeric() || "_$~!#%&'()-@^`{}".contains(c);
    let mut base: String = base.chars().filter(|c| allowed(*c)).take(8).collect();
    if base.is_empty() {
        base = "FILE".into();
    }
    let ext: String = ext
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(3)
        .collect();
    let mut candidate = if ext.is_empty() {
        base.clone()
    } else {
        format!("{base}.{ext}")
    };
    let mut n = 1;
    while used.contains(&candidate) {
        let suffix = format!("~{n}");
        let mut b: String = base.chars().take(8 - suffix.len()).collect();
        b.push_str(&suffix);
        candidate = if ext.is_empty() {
            b
        } else {
            format!("{b}.{ext}")
        };
        n += 1;
    }
    used.insert(candidate.clone());
    candidate
}

fn entry(name11: &[u8; 11], attr: u8, cluster: u32, size: u32) -> [u8; 32] {
    let mut e = [0u8; 32];
    e[..11].copy_from_slice(name11);
    e[11] = attr;
    e[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    e[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    e[28..32].copy_from_slice(&size.to_le_bytes());
    e
}

fn name11(short: &str) -> [u8; 11] {
    let (base, ext) = match short.find('.') {
        Some(at) => (&short[..at], &short[at + 1..]),
        None => (short, ""),
    };
    let mut out = [b' '; 11];
    for (i, b) in base.bytes().take(8).enumerate() {
        out[i] = b;
    }
    for (i, b) in ext.bytes().take(3).enumerate() {
        out[8 + i] = b;
    }
    out
}

/// Returns `(fat_sectors, data_sectors)` for the partition.
fn fat32_geometry(total_sectors: usize) -> (usize, usize) {
    let mut fat = 1;
    loop {
        let clusters = (total_sectors - RESERVED - FATS * fat) / SPC;
        let need = ((clusters + 2) * 4).div_ceil(SECTOR);
        if need <= fat {
            return (fat, clusters * SPC);
        }
        fat = need;
    }
}

/// Writes a FAT32 image containing `DWIN_SET/<files>`.
///
/// Keys may be plain names (put into DWIN_SET) or paths beginning with `DWIN_SET/`.
pub fn make_image(
    path: &Path,
    files: &BTreeMap<String, Vec<u8>>,
    size_mb: usize,
    label: &str,
) -> Result<PathBuf, String> {
    let total_bytes = size_mb * 1024 * 1024;
    let part_sectors = total_bytes / SECTOR - PART_START;
    let (fat_sectors, data_sectors) = fat32_geometry(part_sectors);
    let first_data = RESERVED + FATS * fat_sectors;
    let clusters = data_sectors / SPC;
    if clusters < 32 {
        return Err("image is too small for FAT32".into());
    }
    let mut image = vec![0u8; total_bytes];

    // MBR
    image[510..512].copy_from_slice(&[0x55, 0xAA]);
    let pe = 446;
    image[pe + 4] = 0x0C; // FAT32 LBA
    image[pe + 8..pe + 12].copy_from_slice(&(PART_START as u32).to_le_bytes());
    image[pe + 12..pe + 16].copy_from_slice(&(part_sectors as u32).to_le_bytes());

    let base = PART_START * SECTOR;
    let part = &mut image[base..base + part_sectors * SECTOR];
    // Boot sector
    let mut boot = [0u8; SECTOR];
    boot[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    boot[3..11].copy_from_slice(b"MSWIN4.1");
    boot[11..13].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    boot[13] = SPC as u8;
    boot[14..16].copy_from_slice(&(RESERVED as u16).to_le_bytes());
    boot[16] = FATS as u8;
    boot[21] = 0xF8;
    boot[24..26].copy_from_slice(&63u16.to_le_bytes());
    boot[26..28].copy_from_slice(&255u16.to_le_bytes());
    boot[28..32].copy_from_slice(&(PART_START as u32).to_le_bytes());
    boot[32..36].copy_from_slice(&(part_sectors as u32).to_le_bytes());
    boot[36..40].copy_from_slice(&(fat_sectors as u32).to_le_bytes());
    boot[44..48].copy_from_slice(&2u32.to_le_bytes()); // root cluster
    boot[48..50].copy_from_slice(&1u16.to_le_bytes()); // FSInfo
    boot[50..52].copy_from_slice(&6u16.to_le_bytes()); // backup boot
    boot[64] = 0x80;
    boot[66] = 0x29;
    boot[67..71].copy_from_slice(&0x2026_1213u32.to_le_bytes());
    let mut label11 = [b' '; 11];
    for (i, b) in label.bytes().take(11).enumerate() {
        label11[i] = b;
    }
    boot[71..82].copy_from_slice(&label11);
    boot[82..90].copy_from_slice(b"FAT32   ");
    boot[510..512].copy_from_slice(&[0x55, 0xAA]);
    part[0..SECTOR].copy_from_slice(&boot);
    part[6 * SECTOR..7 * SECTOR].copy_from_slice(&boot);

    // FSInfo
    let mut fsinfo = [0u8; SECTOR];
    fsinfo[0..4].copy_from_slice(&0x41615252u32.to_le_bytes());
    fsinfo[484..488].copy_from_slice(&0x61417272u32.to_le_bytes());
    fsinfo[488..492].copy_from_slice(&((clusters - 8) as u32).to_le_bytes());
    fsinfo[492..496].copy_from_slice(&3u32.to_le_bytes());
    fsinfo[508..512].copy_from_slice(&0xAA550000u32.to_le_bytes());
    part[SECTOR..2 * SECTOR].copy_from_slice(&fsinfo);
    part[7 * SECTOR..8 * SECTOR].copy_from_slice(&fsinfo);

    // FAT
    let mut fat = vec![0u8; fat_sectors * SECTOR];
    fat[0..4].copy_from_slice(&0x0FFF_FFF8u32.to_le_bytes());
    fat[4..8].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    fat[8..12].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes()); // root cluster 2
    let mut next_cluster = 3usize;

    // Normalise destinations into DWIN_SET/.
    let mut used = std::collections::BTreeSet::new();
    let mut names: BTreeMap<String, &[u8]> = BTreeMap::new();
    for (name, data) in files {
        let name = name.replace('\\', "/");
        let name = name.trim_start_matches('/');
        let name = name.strip_prefix("DWIN_SET/").unwrap_or(name);
        names.insert(name.to_string(), data);
    }

    // Allocate data before the directories so their clusters are compact.
    let mut file_entries = Vec::new();
    for (name, data) in &names {
        if name.contains('/') {
            return Err(format!(
                "DWIN_SET image supports one directory level: {}",
                name
            ));
        }
        let short = short_name(name, &mut used);
        let cluster = if data.is_empty() {
            0
        } else {
            let n = data.len().div_ceil(SPC * SECTOR);
            let first = next_cluster;
            for i in 0..n {
                let c = first + i;
                let val = if i == n - 1 {
                    0x0FFF_FFFFu32
                } else {
                    (c + 1) as u32
                };
                fat[c * 4..c * 4 + 4].copy_from_slice(&val.to_le_bytes());
            }
            next_cluster += n;
            if next_cluster >= clusters + 2 {
                return Err("image is full".into());
            }
            for i in 0..n {
                let src = &data[i * SPC * SECTOR..((i + 1) * SPC * SECTOR).min(data.len())];
                let off = first_data * SECTOR + (first - 2 + i) * SPC * SECTOR;
                part[off..off + src.len()].copy_from_slice(src);
            }
            first as u32
        };
        file_entries.push((name11(&short), cluster, data.len() as u32));
    }

    let dir_cluster = next_cluster;
    fat[dir_cluster * 4..dir_cluster * 4 + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    next_cluster += 1;
    let _ = next_cluster;
    let mut set_bytes = vec![0u8; SPC * SECTOR];
    for (i, (name11, cluster, size)) in file_entries.iter().enumerate() {
        set_bytes[i * 32..(i + 1) * 32].copy_from_slice(&entry(
            name11,
            ATTR_ARCHIVE,
            *cluster,
            *size,
        ));
    }
    let off = first_data * SECTOR;
    let mut root = vec![0u8; SPC * SECTOR];
    root[0..32].copy_from_slice(&entry(&label11, 0x08, 0, 0));
    root[32..64].copy_from_slice(&entry(&name11("DWIN_SET"), ATTR_DIR, dir_cluster as u32, 0));
    part[off..off + root.len()].copy_from_slice(&root);
    let off = first_data * SECTOR + (dir_cluster - 2) * SPC * SECTOR;
    part[off..off + set_bytes.len()].copy_from_slice(&set_bytes);

    for i in 0..FATS {
        let start = (RESERVED + i * fat_sectors) * SECTOR;
        part[start..start + fat.len()].copy_from_slice(&fat);
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, &image).map_err(|e| e.to_string())?;
    Ok(path.to_path_buf())
}

/// Packs every file of a built DWIN_SET directory into a FAT32 image.
pub fn image_from_dwin_set(dwin_set: &Path, out: &Path, size_mb: usize) -> Result<PathBuf, String> {
    image_from_dwin_set_opts(dwin_set, out, size_mb, false)
}

/// Like [`image_from_dwin_set`] but with an explicit CFG decision. Pass `true` only when
/// the build patched a vendor `T5LCFG.CFG` taken from the same panel.
pub fn image_from_dwin_set_opts(
    dwin_set: &Path,
    out: &Path,
    size_mb: usize,
    include_cfg: bool,
) -> Result<PathBuf, String> {
    let mut files = BTreeMap::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dwin_set)
        .map_err(|e| format!("{}: {}", dwin_set.display(), e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("bad file name: {}", path.display()))?
            .to_string();
        if name == "T5LCFG.CFG" && !include_cfg {
            continue;
        }
        let data = std::fs::read(&path).map_err(|e| e.to_string())?;
        files.insert(name, data);
    }
    make_image(out, &files, size_mb, "DWIN")
}
