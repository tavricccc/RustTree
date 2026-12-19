mod cleanup;
mod mft;
mod protect;
mod tree;
mod treemap;
mod volumes;
mod walk;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

pub use cleanup::{CleanupItem, CleanupKind, find_cleanup};
pub use protect::is_protected;
pub use tree::{
    DiskTree, ExtensionStat, FileCategory, FileNode, SearchFilter, SearchResults, SortColumn,
    SortOrder,
};
pub use treemap::{TreemapLayout, TreemapRect};
pub use volumes::{VolumeInfo, is_elevated, list_volumes, try_relaunch_elevated};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

impl NodeId {
    pub const NONE: NodeId = NodeId(u32::MAX);

    #[inline]
    pub fn is_none(self) -> bool {
        self.0 == u32::MAX
    }

    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanEngine {
    NtfsMft,
    ParallelWalk,
}

impl ScanEngine {
    pub fn label(self) -> &'static str {
        match self {
            ScanEngine::NtfsMft => "NTFS MFT",
            ScanEngine::ParallelWalk => "Standard",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanPhase {
    ReadingMft,
    BuildingTree,
    Walking,
    Aggregating,
    Done,
}

impl ScanPhase {
    pub fn label(self) -> &'static str {
        match self {
            ScanPhase::ReadingMft => "Reading NTFS MFT...",
            ScanPhase::BuildingTree => "Building directory tree...",
            ScanPhase::Walking => "Scanning directories...",
            ScanPhase::Aggregating => "Aggregating sizes...",
            ScanPhase::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ScanProgress {
    pub files_scanned: u64,
    pub dirs_scanned: u64,
    pub bytes_scanned: u64,
    pub engine: ScanEngine,
    pub phase: ScanPhase,
}

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub prefer_mft: bool,
    pub cancel: Arc<AtomicBool>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            prefer_mft: true,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ScanError {
    AccessDenied(String),
    NotFound(String),
    NotNtfs(String),
    Cancelled,
    Io(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::AccessDenied(s) => write!(f, "Access denied: {s}"),
            ScanError::NotFound(s) => write!(f, "Path not found: {s}"),
            ScanError::NotNtfs(s) => write!(f, "Not an NTFS volume: {s}"),
            ScanError::Cancelled => write!(f, "Scan cancelled"),
            ScanError::Io(s) => write!(f, "I/O error: {s}"),
        }
    }
}

impl std::error::Error for ScanError {}

/// Extracts the drive letter if `path` is a Windows volume root (e.g. `C:\`, `C:`, `C:/`).
#[allow(dead_code)]
fn volume_root_drive_letter(path: &Path) -> Option<char> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(bytes[0].to_ascii_uppercase() as char);
    }
    if bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return Some(bytes[0].to_ascii_uppercase() as char);
    }
    None
}

/// `path` as the NUL-terminated UTF-16 that Windows calls take.
#[cfg(windows)]
pub(crate) fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub fn scan_path(
    path: &Path,
    options: ScanOptions,
    on_progress: impl Fn(ScanProgress) + Send + Sync,
) -> Result<DiskTree, ScanError> {
    let start = Instant::now();

    #[cfg(windows)]
    if options.prefer_mft
        && let Some(drive) = volume_root_drive_letter(path)
    {
        match mft::scan_ntfs_volume(drive, path, &options, &on_progress) {
            Ok(mut tree) => {
                tree.elapsed_ms = start.elapsed().as_millis() as u64;
                return Ok(tree);
            }
            Err(ScanError::AccessDenied(_)) | Err(ScanError::NotNtfs(_)) => {
                // Fall back automatically to parallel directory walk.
            }
            Err(e) => return Err(e),
        }
    }

    let mut tree = walk::scan_parallel(path, &options, &on_progress)?;
    tree.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(tree)
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut val = bytes as f64;
    let mut unit = 0usize;
    while val >= 1024.0 && unit < UNITS.len() - 1 {
        val /= 1024.0;
        unit += 1;
    }
    if val >= 100.0 {
        format!("{val:.1} {}", UNITS[unit])
    } else {
        format!("{val:.2} {}", UNITS[unit])
    }
}

pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

pub fn format_timestamp(ts: i64) -> String {
    if ts <= 0 {
        return "-".to_string();
    }
    // Howard Hinnant civil-from-days algorithm for UTC YYYY-MM-DD
    let days = ts.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mft::{
        DataRun, ExtUpdate, MftEntry, apply_usa_fixup, build_tree_from_mft, decode_data_runs,
        filetime_to_unix_secs, parse_boot_sector, parse_mft_record,
    };
    use crate::tree::{DiskTreeBuilder, NO_EXT_LABEL};
    use std::path::PathBuf;

    /// Helper to build a synthetic 1024-byte NTFS `FILE` record with USA fixup applied in reverse.
    fn make_synthetic_mft_record(flags: u16, attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut rec = vec![0u8; 1024];
        rec[0..4].copy_from_slice(b"FILE");
        let usa_offset: u16 = 48;
        let usa_count: u16 = 3; // USN + 2 sectors (512 + 512 = 1024)
        rec[4..6].copy_from_slice(&usa_offset.to_le_bytes());
        rec[6..8].copy_from_slice(&usa_count.to_le_bytes());
        let first_attr: u16 = 56;
        rec[20..22].copy_from_slice(&first_attr.to_le_bytes());
        rec[22..24].copy_from_slice(&flags.to_le_bytes());

        let mut pos = first_attr as usize;
        for attr in attrs {
            rec[pos..pos + attr.len()].copy_from_slice(attr);
            pos += attr.len();
        }
        rec[pos..pos + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

        // Protect end of each 512-byte sector with USA (USN = 0x1234).
        let usn = 0x1234u16.to_le_bytes();
        rec[48..50].copy_from_slice(&usn);
        let orig0 = [rec[510], rec[511]];
        let orig1 = [rec[1022], rec[1023]];
        rec[50..52].copy_from_slice(&orig0);
        rec[52..54].copy_from_slice(&orig1);
        rec[510..512].copy_from_slice(&usn);
        rec[1022..1024].copy_from_slice(&usn);
        rec
    }

    fn make_std_info_attr(modified_filetime: u64) -> Vec<u8> {
        let total_len = 24 + 48;
        let mut attr = vec![0u8; total_len];
        attr[0..4].copy_from_slice(&0x10u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(total_len as u32).to_le_bytes());
        attr[8] = 0; // resident
        attr[16..20].copy_from_slice(&48u32.to_le_bytes());
        attr[20..22].copy_from_slice(&24u16.to_le_bytes());
        attr[24 + 8..24 + 16].copy_from_slice(&modified_filetime.to_le_bytes());
        attr
    }

    fn make_file_name_attr(parent_ref: u64, namespace: u8, name: &str) -> Vec<u8> {
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let content_len = 66 + utf16.len() * 2;
        let total_len = (24 + content_len).div_ceil(8) * 8;
        let mut attr = vec![0u8; total_len];
        attr[0..4].copy_from_slice(&0x30u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(total_len as u32).to_le_bytes());
        attr[8] = 0; // resident
        attr[16..20].copy_from_slice(&(content_len as u32).to_le_bytes());
        attr[20..22].copy_from_slice(&24u16.to_le_bytes());
        attr[24..32].copy_from_slice(&parent_ref.to_le_bytes());
        attr[24 + 64] = utf16.len() as u8;
        attr[24 + 65] = namespace;
        for (i, &ch) in utf16.iter().enumerate() {
            let off = 24 + 66 + i * 2;
            attr[off..off + 2].copy_from_slice(&ch.to_le_bytes());
        }
        attr
    }

    fn make_resident_data_attr(size: u32) -> Vec<u8> {
        let total_len = (24 + size as usize).div_ceil(8) * 8;
        let mut attr = vec![0u8; total_len];
        attr[0..4].copy_from_slice(&0x80u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(total_len as u32).to_le_bytes());
        attr[8] = 0; // resident
        attr[9] = 0; // unnamed
        attr[16..20].copy_from_slice(&size.to_le_bytes());
        attr[20..22].copy_from_slice(&24u16.to_le_bytes());
        attr
    }

    fn make_non_resident_data_attr(
        flags: u16,
        alloc_size: u64,
        real_size: u64,
        compressed_size: Option<u64>,
    ) -> Vec<u8> {
        let total_len = if compressed_size.is_some() { 72 } else { 64 };
        let mut attr = vec![0u8; total_len];
        attr[0..4].copy_from_slice(&0x80u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(total_len as u32).to_le_bytes());
        attr[8] = 1; // non-resident
        attr[9] = 0; // unnamed
        attr[12..14].copy_from_slice(&flags.to_le_bytes());
        attr[16..24].copy_from_slice(&0u64.to_le_bytes()); // lowest_vcn = 0
        attr[40..48].copy_from_slice(&alloc_size.to_le_bytes());
        attr[48..56].copy_from_slice(&real_size.to_le_bytes());
        if let Some(cs) = compressed_size {
            attr[64..72].copy_from_slice(&cs.to_le_bytes());
        }
        attr
    }

    #[test]
    fn test_boot_sector_parsing() {
        let mut boot = [0u8; 512];
        boot[3..11].copy_from_slice(b"NTFS    ");
        boot[11..13].copy_from_slice(&512u16.to_le_bytes());
        boot[13] = 8; // 4096 bytes/cluster
        boot[48..56].copy_from_slice(&786_432u64.to_le_bytes());
        boot[64] = (-10i8) as u8; // 2^10 = 1024 bytes per MFT record

        let parsed = parse_boot_sector(&boot).expect("valid NTFS boot sector");
        assert_eq!(parsed.bytes_per_sector, 512);
        assert_eq!(parsed.sectors_per_cluster, 8);
        assert_eq!(parsed.bytes_per_cluster, 4096);
        assert_eq!(parsed.mft_start_lcn, 786_432);
        assert_eq!(parsed.record_size, 1024);

        boot[3..11].copy_from_slice(b"MSDOS5.0");
        assert!(matches!(
            parse_boot_sector(&boot),
            Err(ScanError::NotNtfs(_))
        ));
    }

    #[test]
    fn test_usa_fixup_and_mft_record_parsing() {
        // 2025-01-01 00:00:00 UTC = Unix 1735689600
        let unix_ts: u64 = 1_735_689_600;
        let filetime = (unix_ts + 11_644_473_600) * 10_000_000;
        assert_eq!(filetime_to_unix_secs(filetime), unix_ts as i64);

        // DOS name first, then Win32 name — parser must prefer Win32 over DOS.
        let mut rec = make_synthetic_mft_record(
            0x0001, // in-use file
            &[
                make_std_info_attr(filetime),
                make_file_name_attr(5, 2, "LONGFI~1.MP4"),
                make_file_name_attr(5, 1, "LongFilenameVideo.MP4"),
                make_non_resident_data_attr(0, 16_384, 15_000, None),
            ],
        );

        let parsed = parse_mft_record(42, &mut rec, 512).expect("valid MFT record");
        assert_eq!(parsed.record_idx, 42);
        assert!(!parsed.is_dir);
        assert_eq!(parsed.parent_ref, 5);
        assert_eq!(parsed.name, "LongFilenameVideo.MP4");
        assert_eq!(parsed.modified_ts, unix_ts as i64);
        assert_eq!(parsed.logical_size, 15_000);
        assert_eq!(parsed.allocated_size, 16_384);

        // Compressed file must use compressed_size as allocated_size.
        let mut comp_rec = make_synthetic_mft_record(
            0x0001,
            &[
                make_file_name_attr(5, 3, "compressed.log"),
                make_non_resident_data_attr(0x0001, 65_536, 60_000, Some(8_192)),
            ],
        );
        let parsed_comp = parse_mft_record(43, &mut comp_rec, 512).expect("valid compressed rec");
        assert_eq!(parsed_comp.logical_size, 60_000);
        assert_eq!(parsed_comp.allocated_size, 8_192);

        // Resident file has logical_size = content_size, allocated_size = 0.
        let mut res_rec = make_synthetic_mft_record(
            0x0001,
            &[
                make_file_name_attr(5, 3, "tiny.txt"),
                make_resident_data_attr(128),
            ],
        );
        let parsed_res = parse_mft_record(44, &mut res_rec, 512).expect("valid resident rec");
        assert_eq!(parsed_res.logical_size, 128);
        assert_eq!(parsed_res.allocated_size, 0);

        // Corrupt USN must fail fixup.
        let mut bad_rec =
            make_synthetic_mft_record(0x0001, &[make_file_name_attr(5, 3, "bad.bin")]);
        bad_rec[510] ^= 0xFF;
        assert!(!apply_usa_fixup(&mut bad_rec, 512));
    }

    #[test]
    fn test_decode_data_runs() {
        // Run 1: len_size=1, off_size=2 => header 0x21, len=0x10 (16), off=+0x0100 (256) => LCN 256
        // Run 2: len_size=1, off_size=1 => header 0x11, len=0x08 (8), off=-16 (0xF0) => LCN 240
        // Run 3: sparse len_size=1, off_size=0 => header 0x01, len=0x04 (4)
        // Terminator: 0x00
        let raw = [0x21, 0x10, 0x00, 0x01, 0x11, 0x08, 0xF0, 0x01, 0x04, 0x00];
        let runs = decode_data_runs(&raw);
        assert_eq!(
            runs,
            vec![
                DataRun {
                    lcn: 256,
                    length_clusters: 16,
                    is_sparse: false,
                },
                DataRun {
                    lcn: 240,
                    length_clusters: 8,
                    is_sparse: false,
                },
                DataRun {
                    lcn: 0,
                    length_clusters: 4,
                    is_sparse: true,
                },
            ]
        );
    }

    #[test]
    fn test_tree_rollup_sorting_search_and_stats() {
        let mut b = DiskTreeBuilder::with_capacity(16, 256);
        let root = b.add_node(NodeId::NONE, "C:\\", 0, 0, 100, true);
        let dir_a = b.add_node(root, "Videos", 0, 0, 200, true);
        let dir_b = b.add_node(root, "Docs", 0, 0, 150, true);

        let f1 = b.add_node(dir_a, "movie.MP4", 900_000, 1_000_000, 300, false);
        let f2 = b.add_node(dir_a, "clip.mp4", 450_000, 500_000, 250, false);
        let f3 = b.add_node(dir_b, "readme", 1_000, 4_096, 400, false);
        let f4 = b.add_node(dir_b, "notes.md", 2_000, 4_096, 350, false);

        let tree = b.finalize(root, PathBuf::from("C:\\"), ScanEngine::ParallelWalk, 5, 0);

        assert_eq!(tree.node(root).allocated_size, 1_508_192);
        assert_eq!(tree.node(root).logical_size, 1_353_000);
        assert_eq!(tree.node(root).file_count, 4);
        assert_eq!(tree.node(root).dir_count, 2);

        assert_eq!(tree.node(dir_a).allocated_size, 1_500_000);
        assert_eq!(tree.node(dir_a).file_count, 2);
        assert_eq!(tree.extension(f1), "mp4");
        assert_eq!(tree.extension(f3), NO_EXT_LABEL);
        assert_eq!(tree.extension(f4), "md");

        // Path reconstruction & ancestors
        let expected_sep = if cfg!(windows) { '\\' } else { '/' };
        assert_eq!(
            tree.full_path(f1),
            format!("C:\\Videos{expected_sep}movie.MP4")
        );
        assert_eq!(tree.ancestors(f1), vec![root, dir_a, f1]);

        // Sorting
        let by_size = tree.sorted_children(root, SortColumn::AllocatedSize, SortOrder::Desc);
        assert_eq!(by_size, vec![dir_a, dir_b]);
        let by_name = tree.sorted_children(root, SortColumn::Name, SortOrder::Asc);
        assert_eq!(by_name, vec![dir_b, dir_a]);

        // Extension stats sorted desc by allocated_size
        let stats = tree.extension_stats();
        assert_eq!(stats[0].ext, "mp4");
        assert_eq!(stats[0].allocated_size, 1_500_000);
        assert_eq!(stats[0].file_count, 2);

        // Largest files
        let largest = tree.largest_files(2);
        assert_eq!(largest, vec![f1, f2]);

        // Case-insensitive search sorted by allocated_size desc
        let found = search_text(&tree, "mp4");
        assert_eq!(found, vec![f1, f2]);
    }

    #[test]
    fn test_treemap_bounds_non_overlap_and_hit_test() {
        let mut b = DiskTreeBuilder::with_capacity(16, 256);
        let root = b.add_node(NodeId::NONE, "root", 0, 0, 0, true);
        let d1 = b.add_node(root, "big", 0, 0, 0, true);
        let _f1 = b.add_node(d1, "a.bin", 600, 600, 0, false);
        let _f2 = b.add_node(d1, "b.bin", 400, 400, 0, false);
        let _f3 = b.add_node(root, "c.mp4", 500, 500, 0, false);
        let _f4 = b.add_node(root, "d.rs", 250, 250, 0, false);
        let tree = b.finalize(root, PathBuf::from("root"), ScanEngine::ParallelWalk, 1, 0);

        let w = 800.0f32;
        let h = 600.0f32;
        let layout = TreemapLayout::compute(&tree, root, w, h, 200);
        assert!(!layout.rects.is_empty());

        // Every rect must stay strictly within [0, w] x [0, h] with positive dimensions.
        for r in &layout.rects {
            assert!(r.x >= -0.001 && r.y >= -0.001);
            assert!(r.w > 0.0 && r.h > 0.0);
            assert!(r.x + r.w <= w + 0.01);
            assert!(r.y + r.h <= h + 0.01);
        }

        // Depth-0 sibling rects must not overlap each other.
        let top: Vec<&TreemapRect> = layout.rects.iter().filter(|r| r.depth == 0).collect();
        assert_eq!(top.len(), 3);
        for i in 0..top.len() {
            for j in (i + 1)..top.len() {
                let a = top[i];
                let b = top[j];
                let overlap_x = a.x < b.x + b.w - 0.01 && b.x < a.x + a.w - 0.01;
                let overlap_y = a.y < b.y + b.h - 0.01 && b.y < a.y + a.h - 0.01;
                assert!(
                    !(overlap_x && overlap_y),
                    "siblings overlapped: {a:?} vs {b:?}"
                );
            }
        }

        // Hit-test the center of every leaf rect -> must return that rect's node_id.
        for r in layout.rects.iter().filter(|r| !tree.node(r.node_id).is_dir) {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            assert_eq!(layout.hit_test(cx, cy), Some(r.node_id));
        }
    }

    #[test]
    fn test_treemap_joins_single_folder_chains() {
        let mut b = DiskTreeBuilder::with_capacity(16, 256);
        let root = b.add_node(NodeId::NONE, "root", 0, 0, 0, true);
        let outer = b.add_node(root, "outer", 0, 0, 0, true);
        let inner = b.add_node(outer, "inner", 0, 0, 0, true);
        b.add_node(inner, "a.zip", 500, 500, 0, false);
        b.add_node(inner, "b.exe", 400, 400, 0, false);
        b.add_node(root, "c.mp4", 600, 600, 0, false);
        let tree = b.finalize(root, PathBuf::from("root"), ScanEngine::ParallelWalk, 1, 0);

        let layout = TreemapLayout::compute(&tree, root, 800.0, 600.0, 200);
        let joined = layout
            .rects
            .iter()
            .find(|r| r.is_container)
            .expect("joined folder");
        assert_eq!((joined.chain_head, joined.node_id), (outer, inner));
        assert!(layout.rects.iter().all(|r| r.node_id != outer));
        assert_eq!(tree.category_for_node(outer), FileCategory::Archive);
    }

    #[test]
    fn test_treemap_keeps_folders_of_tiny_files_whole() {
        let mut b = DiskTreeBuilder::with_capacity(6000, 65536);
        let root = b.add_node(NodeId::NONE, "root", 0, 0, 0, true);
        let cache = b.add_node(root, "cache", 0, 0, 0, true);
        for i in 0..5000 {
            b.add_node(cache, &format!("{i}.dll"), 10, 10, 0, false);
        }
        b.add_node(root, "big.iso", 50_000, 50_000, 0, false);
        let tree = b.finalize(root, PathBuf::from("root"), ScanEngine::ParallelWalk, 1, 0);

        let layout = TreemapLayout::compute(&tree, root, 800.0, 400.0, 4000);
        assert_eq!(layout.rects.len(), 2);
        assert!(layout.rects.iter().all(|r| !r.is_container));
    }

    #[test]
    fn test_real_workspace_scan() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let opts = ScanOptions {
            prefer_mft: false,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let tree = scan_path(&manifest_dir, opts, |_| {}).expect("scan rusttree-core crate");
        assert!(tree.node_count() >= 5);
        assert!(tree.node(tree.root).allocated_size > 0);
        assert!(tree.node(tree.root).file_count >= 5);
        assert!(!search_text(&tree, "Cargo.toml").is_empty());
        assert!(!tree.extension_stats().is_empty());
    }

    #[test]
    fn test_build_tree_from_mft_with_orphans_and_ext_record() {
        let mut record_to_entry = vec![u32::MAX; 30];
        let entries = vec![
            MftEntry {
                record_idx: 5,
                parent_ref: 5,
                name: ".".into(),
                logical_size: 0,
                allocated_size: 0,
                modified_ts: 100,
                is_dir: true,
                has_data: false,
                has_name: true,
            },
            MftEntry {
                record_idx: 20,
                parent_ref: 5,
                name: "Games".into(),
                logical_size: 0,
                allocated_size: 0,
                modified_ts: 200,
                is_dir: true,
                has_data: false,
                has_name: true,
            },
            // Base record whose $DATA lives in an extension record
            MftEntry {
                record_idx: 21,
                parent_ref: 20,
                name: "huge.pak".into(),
                logical_size: 0,
                allocated_size: 0,
                modified_ts: 300,
                is_dir: false,
                has_data: false,
                has_name: true,
            },
            // Orphan pointing to deleted parent record 99
            MftEntry {
                record_idx: 22,
                parent_ref: 99,
                name: "orphan.tmp".into(),
                logical_size: 1234,
                allocated_size: 4096,
                modified_ts: 400,
                is_dir: false,
                has_data: true,
                has_name: true,
            },
        ];
        record_to_entry[5] = 0;
        record_to_entry[20] = 1;
        record_to_entry[21] = 2;
        record_to_entry[22] = 3;

        let ext_updates = vec![ExtUpdate {
            base_ref: 21,
            parent_ref: 0,
            name: String::new(),
            logical_size: 10_000_000,
            allocated_size: 10_002_432,
            modified_ts: 0,
            has_data: true,
            has_name: false,
        }];

        let tree = build_tree_from_mft(entries, &record_to_entry, ext_updates, Path::new("C:\\"));
        assert_eq!(tree.engine, ScanEngine::NtfsMft);
        assert_eq!(tree.node_count(), 3); // root + Games + huge.pak (orphan skipped)
        assert_eq!(tree.node(tree.root).allocated_size, 10_002_432);
        assert_eq!(tree.node(tree.root).logical_size, 10_000_000);
        assert_eq!(tree.node(tree.root).file_count, 1);
        assert_eq!(tree.node(tree.root).dir_count, 1);
        assert!(search_text(&tree, "orphan").is_empty());
        assert_eq!(search_text(&tree, "huge.pak").len(), 1);
    }

    #[test]
    fn test_list_volumes_smoke() {
        let vols = list_volumes();
        assert!(!vols.is_empty());
        let _ = is_elevated();
    }

    fn search_text(tree: &DiskTree, text: &str) -> Vec<NodeId> {
        let filter = SearchFilter {
            text: text.into(),
            ..SearchFilter::default()
        };
        tree.search(&filter, 10).items
    }

    /// Builds a tree from `(path under the root, size, modified)`; folders are made as needed.
    fn tree_of(root: &str, files: &[(&str, u64, i64)]) -> DiskTree {
        let mut b = DiskTreeBuilder::with_capacity(16, 256);
        let root_id = b.add_node(NodeId::NONE, root, 0, 0, 0, true);
        let mut folders = std::collections::HashMap::new();
        for &(path, size, modified) in files {
            let mut parent = root_id;
            let (folder, name) = path.rsplit_once('\\').unwrap_or(("", path));
            let mut at = String::new();
            for part in folder.split('\\').filter(|part| !part.is_empty()) {
                at = format!("{at}\\{part}");
                parent = *folders
                    .entry(at.clone())
                    .or_insert_with(|| b.add_node(parent, part, 0, 0, 0, true));
            }
            b.add_node(parent, name, size, size, modified, false);
        }
        b.finalize(root_id, root.into(), ScanEngine::ParallelWalk, 0, 0)
    }

    fn find(tree: &DiskTree, path: &str) -> NodeId {
        (0..tree.node_count() as u32)
            .map(NodeId)
            .find(|&id| tree.full_path(id) == path)
            .unwrap_or_else(|| panic!("{path} is not in the tree"))
    }

    #[test]
    fn search_limits_apply_to_files_only() {
        let tree = tree_of(
            r"D:\",
            &[
                (r"old\film.mkv", 900, 100),
                (r"old\notes.txt", 900, 100),
                (r"new\film.mkv", 900, 500),
                (r"new\clip.mkv", 10, 100),
                (r"new\undated.mkv", 900, 0),
            ],
        );
        let filter = SearchFilter {
            text: String::new(),
            min_size: 500,
            modified_before: Some(200),
            category: Some(FileCategory::Media),
        };
        let found = tree.search(&filter, 10);
        assert_eq!(found.items, [find(&tree, r"D:\old\film.mkv")]);
        assert_eq!(found.total, 1);

        let filter = SearchFilter {
            min_size: 1,
            ..SearchFilter::default()
        };
        let found = tree.search(&filter, 2);
        assert_eq!((found.items.len(), found.total), (2, 5));
        assert!(tree.search(&SearchFilter::default(), 10).items.is_empty());
    }

    #[test]
    fn removing_a_folder_updates_every_total() {
        let mut tree = tree_of(
            r"D:\",
            &[
                (r"a\b\big.iso", 1000, 0),
                (r"a\b\c\small.txt", 10, 0),
                (r"a\keep.txt", 5, 0),
                ("top.txt", 1, 0),
            ],
        );
        let (a, b) = (find(&tree, r"D:\a"), find(&tree, r"D:\a\b"));
        let iso = find(&tree, r"D:\a\b\big.iso");
        tree.remove(b);
        tree.remove(b);
        tree.remove(iso);
        tree.remove(tree.root);

        let root = *tree.node(tree.root);
        assert_eq!((root.allocated_size, root.logical_size), (6, 6));
        assert_eq!((root.file_count, root.dir_count), (2, 1));
        assert_eq!(tree.node(a).file_count, 1);
        assert_eq!(tree.children(a), [find(&tree, r"D:\a\keep.txt")]);
        assert_eq!(tree.category_for_node(a), FileCategory::Document);
        assert!(search_text(&tree, "big").is_empty());
        assert_eq!(tree.largest_files(10).len(), 2);
        let stats = tree.extension_stats();
        assert_eq!(stats.iter().map(|s| s.allocated_size).sum::<u64>(), 6);
        assert_eq!(stats.iter().map(|s| s.file_count).sum::<u64>(), 2);
    }

    #[test]
    fn nested_selection_counts_once() {
        let tree = tree_of(r"D:\", &[(r"a\b\x.txt", 1, 0), (r"c\y.txt", 1, 0)]);
        let [a, x, y] = [r"D:\a", r"D:\a\b\x.txt", r"D:\c\y.txt"].map(|p| find(&tree, p));
        let mut outer = tree.outermost([x, a, y]);
        outer.sort_by_key(|id| id.0);
        let mut expected = vec![a, y];
        expected.sort_by_key(|id| id.0);
        assert_eq!(outer, expected);
    }

    #[test]
    fn cleanup_finds_only_what_can_be_made_again() {
        let tree = tree_of(
            r"C:\",
            &[
                (r"Users\amy\AppData\Local\Temp\a.tmp", 50, 0),
                (r"Users\amy\AppData\Local\Temp\sub\b.tmp", 50, 0),
                (
                    r"Users\amy\AppData\Local\Google\Chrome\User Data\Default\Cache\f",
                    90,
                    0,
                ),
                (r"Users\amy\AppData\Local\App\node_modules\x.js", 900, 0),
                (r"Users\amy\AppData\Local\App\package.json", 1, 0),
                (r"dev\web\package.json", 1, 0),
                (r"dev\web\node_modules\x\node_modules\y.js", 80, 0),
                (r"dev\tool\Cargo.toml", 1, 0),
                (r"dev\tool\target\tool.exe", 70, 0),
                (r"photos\target\kid.jpg", 60, 0),
                (r"Program Files\App\package.json", 1, 0),
                (r"Program Files\App\node_modules\z.js", 70, 0),
            ],
        );
        let found: Vec<_> = find_cleanup(&tree)
            .into_iter()
            .map(|item| (tree.full_path(item.node), item.kind))
            .collect();
        let expected = [
            (r"C:\Users\amy\AppData\Local\Temp", CleanupKind::Temporary),
            (
                r"C:\Users\amy\AppData\Local\Google\Chrome\User Data\Default\Cache",
                CleanupKind::BrowserCache,
            ),
            (r"C:\dev\web\node_modules", CleanupKind::Dependencies),
            (r"C:\dev\tool\target", CleanupKind::BuildOutput),
        ];
        assert_eq!(found, expected.map(|(path, kind)| (path.to_string(), kind)));
    }

    #[test]
    fn deleting_the_temporary_folder_only_empties_it() {
        let tree = tree_of(
            r"C:\",
            &[
                (r"Users\amy\AppData\Local\Temp\a.tmp", 50, 0),
                (r"Windows\explorer.exe", 50, 0),
                (r"games\g.pak", 50, 0),
            ],
        );
        let ids = [
            r"C:\Users\amy\AppData\Local\Temp",
            r"C:\Windows\explorer.exe",
            r"C:\games",
        ]
        .map(|path| find(&tree, path));
        let mut paths: Vec<_> = tree
            .deletable(ids)
            .into_iter()
            .map(|id| tree.full_path(id))
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            [r"C:\Users\amy\AppData\Local\Temp\a.tmp", r"C:\games"]
        );
        assert!(tree.deletable([tree.root]).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn folder_scan_reports_the_space_a_sparse_file_really_takes() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::IO::DeviceIoControl;
        use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

        let folder = std::env::temp_dir().join(format!("rusttree-sparse-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = std::fs::File::create(folder.join("sparse.bin")).unwrap();
        let mut returned = 0u32;
        // SAFETY: the handle is open and `returned` outlives the call.
        let sparse = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_SPARSE,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(sparse, 0, "the temporary folder must be on NTFS");
        file.set_len(64 << 20).unwrap();
        drop(file);
        std::fs::write(folder.join("plain.bin"), [1u8; 5000]).unwrap();

        let tree = scan_path(&folder, ScanOptions::default(), |_| {}).unwrap();
        let sparse = tree.node(search_text(&tree, "sparse.bin")[0]);
        let plain = tree.node(search_text(&tree, "plain.bin")[0]);
        assert_eq!((sparse.logical_size, sparse.allocated_size), (64 << 20, 0));
        assert!(plain.allocated_size >= 5000 && plain.allocated_size.is_multiple_of(512));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn paths_lead_to_items_in_the_scan() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let tree = scan_path(folder, ScanOptions::default(), |_| {}).unwrap();
        assert_eq!(tree.find(folder), Some(tree.root));
        let file = tree.find(&folder.join("SRC").join("Lib.rs")).unwrap();
        assert_eq!(tree.name(file), "lib.rs");
        assert_eq!(tree.find(&folder.join("missing")), None);
        assert_eq!(tree.find(folder.parent().unwrap()), None);
    }
}
