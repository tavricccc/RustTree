use std::path::Path;

use crate::tree::DiskTreeBuilder;
use crate::{DiskTree, NodeId, ScanEngine, ScanError};

#[cfg(windows)]
use std::sync::atomic::Ordering;
#[cfg(windows)]
use crate::{ScanOptions, ScanPhase, ScanProgress};

const NTFS_OEM_ID: &[u8; 8] = b"NTFS    ";
const FILE_SIGNATURE: &[u8; 4] = b"FILE";
const ATTR_STANDARD_INFO: u32 = 0x10;
const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_END: u32 = 0xFFFF_FFFF;

const FLAG_IN_USE: u16 = 0x0001;
const FLAG_DIRECTORY: u16 = 0x0002;
const ATTR_FLAG_COMPRESSED: u16 = 0x0001;
const ATTR_FLAG_SPARSE: u16 = 0x8000;

const ROOT_MFT_RECORD: u64 = 5;
const FIRST_USER_MFT_RECORD: u64 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NtfsBootSector {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub bytes_per_cluster: u32,
    pub mft_start_lcn: u64,
    pub record_size: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DataRun {
    pub lcn: i64,
    pub length_clusters: u64,
    pub is_sparse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedMftRecord {
    pub record_idx: u64,
    pub base_record_ref: u64,
    pub is_dir: bool,
    pub parent_ref: u64,
    pub name: String,
    pub modified_ts: i64,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub has_data: bool,
    pub has_name: bool,
}

#[inline]
fn u16_le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

#[inline]
fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[inline]
fn u64_le(b: &[u8]) -> u64 {
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

#[inline]
fn ref48_le(b: &[u8]) -> u64 {
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], 0, 0])
}

/// Converts a Windows FILETIME (100ns intervals since 1601-01-01 UTC) to Unix timestamp in seconds.
#[inline]
pub(crate) fn filetime_to_unix_secs(ft: u64) -> i64 {
    const TICKS_PER_SEC: u64 = 10_000_000;
    const EPOCH_DIFF_SECS: u64 = 11_644_473_600;
    let secs = ft / TICKS_PER_SEC;
    if secs >= EPOCH_DIFF_SECS {
        (secs - EPOCH_DIFF_SECS) as i64
    } else {
        0
    }
}

/// Parses an NTFS `$Boot` sector (first 512 bytes of the volume).
pub(crate) fn parse_boot_sector(buf: &[u8]) -> Result<NtfsBootSector, ScanError> {
    if buf.len() < 512 {
        return Err(ScanError::NotNtfs("Boot sector too small".into()));
    }
    if &buf[3..11] != NTFS_OEM_ID {
        return Err(ScanError::NotNtfs("Volume is not NTFS".into()));
    }

    let bytes_per_sector = u16_le(&buf[11..13]) as u32;
    if !(512..=4096).contains(&bytes_per_sector) || !bytes_per_sector.is_power_of_two() {
        return Err(ScanError::NotNtfs(format!(
            "Invalid bytes_per_sector: {bytes_per_sector}"
        )));
    }

    let sectors_per_cluster = buf[13] as u32;
    if sectors_per_cluster == 0 {
        return Err(ScanError::NotNtfs("Invalid sectors_per_cluster: 0".into()));
    }

    let bytes_per_cluster = bytes_per_sector.saturating_mul(sectors_per_cluster);
    if bytes_per_cluster == 0 {
        return Err(ScanError::NotNtfs("Invalid cluster size".into()));
    }

    let mft_start_lcn = u64_le(&buf[48..56]);
    let raw_cpr = buf[64] as i8;
    let record_size = if raw_cpr < 0 {
        let shift = (-raw_cpr) as u32;
        if shift > 16 {
            return Err(ScanError::NotNtfs(format!(
                "Invalid MFT record size shift: {raw_cpr}"
            )));
        }
        1u32 << shift
    } else {
        (raw_cpr as u32).saturating_mul(bytes_per_cluster)
    };

    if !(512..=65536).contains(&record_size) {
        return Err(ScanError::NotNtfs(format!(
            "Unsupported MFT record size: {record_size}"
        )));
    }

    Ok(NtfsBootSector {
        bytes_per_sector,
        sectors_per_cluster,
        bytes_per_cluster,
        mft_start_lcn,
        record_size,
    })
}

/// Applies the NTFS Update Sequence Array (USA) fixup in-place to a `FILE` record.
/// Returns `false` if the signature, bounds, or USN check fail.
pub(crate) fn apply_usa_fixup(record: &mut [u8], sector_size: usize) -> bool {
    if record.len() < 48 || &record[0..4] != FILE_SIGNATURE {
        return false;
    }

    let usa_offset = u16_le(&record[4..6]) as usize;
    let usa_count = u16_le(&record[6..8]) as usize;
    if usa_count < 2 || usa_offset + usa_count * 2 > record.len() {
        return false;
    }

    let sectors = usa_count - 1;
    // NTFS USA normally protects every 512-byte stride even on 4K-sector volumes.
    let stride = if sectors * 512 == record.len() {
        512
    } else if sector_size > 0 && sectors * sector_size == record.len() {
        sector_size
    } else {
        512
    };

    let usn0 = record[usa_offset];
    let usn1 = record[usa_offset + 1];

    for i in 1..usa_count {
        let end_pos = i * stride;
        if end_pos < 2 || end_pos > record.len() {
            return false;
        }
        let fix_pos = end_pos - 2;
        if record[fix_pos] != usn0 || record[fix_pos + 1] != usn1 {
            return false;
        }
        let arr_pos = usa_offset + i * 2;
        record[fix_pos] = record[arr_pos];
        record[fix_pos + 1] = record[arr_pos + 1];
    }

    true
}

/// Decodes NTFS non-resident attribute data runs into physical cluster extents.
pub(crate) fn decode_data_runs(bytes: &[u8]) -> Vec<DataRun> {
    let mut runs = Vec::new();
    let mut pos = 0usize;
    let mut cur_lcn: i64 = 0;

    while pos < bytes.len() {
        let header = bytes[pos];
        if header == 0 {
            break;
        }
        pos += 1;

        let len_size = (header & 0x0F) as usize;
        let off_size = (header >> 4) as usize;

        if len_size == 0 || len_size > 8 || off_size > 8 || pos + len_size + off_size > bytes.len() {
            break;
        }

        let mut length_clusters = 0u64;
        for i in 0..len_size {
            length_clusters |= (bytes[pos + i] as u64) << (i * 8);
        }
        pos += len_size;

        if off_size == 0 {
            runs.push(DataRun {
                lcn: 0,
                length_clusters,
                is_sparse: true,
            });
        } else {
            let mut delta: i64 = 0;
            for i in 0..off_size {
                delta |= (bytes[pos + i] as i64) << (i * 8);
            }
            // Sign-extend if the highest bit of the offset field is set.
            if (bytes[pos + off_size - 1] & 0x80) != 0 && off_size < 8 {
                let sign_bits = !0i64 << (off_size * 8);
                delta |= sign_bits;
            }
            pos += off_size;

            cur_lcn = cur_lcn.wrapping_add(delta);
            runs.push(DataRun {
                lcn: cur_lcn,
                length_clusters,
                is_sparse: false,
            });
        }
    }

    runs
}

#[inline]
fn namespace_priority(ns: u8) -> u8 {
    match ns {
        3 => 3, // Win32 & DOS
        1 => 3, // Win32
        0 => 2, // POSIX
        2 => 1, // DOS 8.3 only
        _ => 0,
    }
}

/// Parses a single raw NTFS `FILE` record (mutating it in-place for USA fixup).
pub(crate) fn parse_mft_record(
    record_idx: u64,
    rec: &mut [u8],
    sector_size: usize,
) -> Option<ParsedMftRecord> {
    if rec.len() < 48 || &rec[0..4] != FILE_SIGNATURE {
        return None;
    }

    let flags = u16_le(&rec[22..24]);
    if (flags & FLAG_IN_USE) == 0 {
        return None;
    }
    let is_dir = (flags & FLAG_DIRECTORY) != 0;
    let base_record_ref = ref48_le(&rec[32..40]);

    if !apply_usa_fixup(rec, sector_size) {
        return None;
    }

    let mut offset = u16_le(&rec[20..22]) as usize;
    let mut modified_ts: i64 = 0;
    let mut fn_modified_ts: i64 = 0;
    let mut best_ns_rank: u8 = 0;
    let mut parent_ref: u64 = 0;
    let mut name = String::new();
    let mut has_name = false;
    let mut logical_size: u64 = 0;
    let mut allocated_size: u64 = 0;
    let mut has_data = false;

    while offset + 8 <= rec.len() {
        let attr_type = u32_le(&rec[offset..offset + 4]);
        if attr_type == ATTR_END {
            break;
        }
        let attr_len = u32_le(&rec[offset + 4..offset + 8]) as usize;
        if attr_len < 16 || offset + attr_len > rec.len() {
            break;
        }

        let attr = &rec[offset..offset + attr_len];
        let non_resident = attr[8];
        let name_len = attr[9];
        let attr_flags = u16_le(&attr[12..14]);

        match attr_type {
            ATTR_STANDARD_INFO if non_resident == 0 && attr_len >= 24 => {
                let content_len = u32_le(&attr[16..20]) as usize;
                let content_off = u16_le(&attr[20..22]) as usize;
                if content_off + content_len <= attr_len && content_len >= 16 {
                    let content = &attr[content_off..content_off + content_len];
                    modified_ts = filetime_to_unix_secs(u64_le(&content[8..16]));
                }
            }
            ATTR_FILE_NAME if non_resident == 0 && attr_len >= 24 => {
                let content_len = u32_le(&attr[16..20]) as usize;
                let content_off = u16_le(&attr[20..22]) as usize;
                if content_off + content_len <= attr_len && content_len >= 66 {
                    let content = &attr[content_off..content_off + content_len];
                    let name_chars = content[64] as usize;
                    let ns = content[65];
                    let rank = namespace_priority(ns);
                    let name_byte_len = name_chars * 2;
                    if 66 + name_byte_len <= content_len && (!has_name || rank > best_ns_rank) {
                        best_ns_rank = rank;
                        parent_ref = ref48_le(&content[0..8]);
                        if fn_modified_ts == 0 {
                            fn_modified_ts = filetime_to_unix_secs(u64_le(&content[16..24]));
                        }
                        let mut utf16 = Vec::with_capacity(name_chars);
                        let raw_name = &content[66..66 + name_byte_len];
                        for &chunk in raw_name.as_chunks::<2>().0 {
                            utf16.push(u16::from_le_bytes(chunk));
                        }
                        name = String::from_utf16_lossy(&utf16);
                        has_name = true;
                    }
                }
            }
            ATTR_DATA if name_len == 0 && !is_dir => {
                if non_resident == 0 && attr_len >= 24 {
                    if !has_data {
                        let content_size = u32_le(&attr[16..20]) as u64;
                        logical_size = content_size;
                        allocated_size = 0; // Resident inside MFT record (0 external clusters)
                        has_data = true;
                    }
                } else if non_resident == 1 && attr_len >= 64 {
                    let lowest_vcn = u64_le(&attr[16..24]);
                    if lowest_vcn == 0 {
                        let alloc_size = u64_le(&attr[40..48]);
                        let real_size = u64_le(&attr[48..56]);
                        let is_comp_or_sparse = (attr_flags & ATTR_FLAG_COMPRESSED) != 0
                            || (attr_flags & ATTR_FLAG_SPARSE) != 0;
                        allocated_size = if is_comp_or_sparse && attr_len >= 72 {
                            u64_le(&attr[64..72])
                        } else {
                            alloc_size
                        };
                        logical_size = real_size;
                        has_data = true;
                    }
                }
            }
            _ => {}
        }

        offset += attr_len;
    }

    if modified_ts == 0 {
        modified_ts = fn_modified_ts;
    }

    Some(ParsedMftRecord {
        record_idx,
        base_record_ref,
        is_dir,
        parent_ref,
        name,
        modified_ts,
        logical_size,
        allocated_size,
        has_data,
        has_name,
    })
}

/// Extracts the `$MFT` `$DATA` runs and total data size from record 0 (and optional resident `$ATTRIBUTE_LIST`).
#[cfg(windows)]
fn extract_mft_data_runs(rec: &[u8]) -> (Vec<DataRun>, u64, Vec<u64>) {
    let mut runs = Vec::new();
    let mut total_size = 0u64;
    let mut ext_data_records = Vec::new();

    if rec.len() < 48 || &rec[0..4] != FILE_SIGNATURE {
        return (runs, total_size, ext_data_records);
    }

    let mut offset = u16_le(&rec[20..22]) as usize;
    while offset + 8 <= rec.len() {
        let attr_type = u32_le(&rec[offset..offset + 4]);
        if attr_type == ATTR_END {
            break;
        }
        let attr_len = u32_le(&rec[offset + 4..offset + 8]) as usize;
        if attr_len < 16 || offset + attr_len > rec.len() {
            break;
        }
        let attr = &rec[offset..offset + attr_len];
        let non_resident = attr[8];
        let name_len = attr[9];

        if attr_type == ATTR_DATA && name_len == 0 && non_resident == 1 && attr_len >= 64 {
            let lowest_vcn = u64_le(&attr[16..24]);
            if lowest_vcn == 0 {
                total_size = u64_le(&attr[48..56]);
            }
            let runs_off = u16_le(&attr[32..34]) as usize;
            if runs_off < attr_len {
                runs.extend(decode_data_runs(&attr[runs_off..attr_len]));
            }
        } else if attr_type == ATTR_ATTRIBUTE_LIST && non_resident == 0 && attr_len >= 24 {
            let content_len = u32_le(&attr[16..20]) as usize;
            let content_off = u16_le(&attr[20..22]) as usize;
            if content_off + content_len <= attr_len {
                let list = &attr[content_off..content_off + content_len];
                let mut pos = 0usize;
                while pos + 26 <= list.len() {
                    let entry_type = u32_le(&list[pos..pos + 4]);
                    let entry_len = u16_le(&list[pos + 4..pos + 6]) as usize;
                    let entry_name_len = list[pos + 6];
                    if entry_len < 26 || pos + entry_len > list.len() {
                        break;
                    }
                    if entry_type == ATTR_DATA && entry_name_len == 0 {
                        let mft_ref = ref48_le(&list[pos + 16..pos + 24]);
                        if mft_ref != 0 && !ext_data_records.contains(&mft_ref) {
                            ext_data_records.push(mft_ref);
                        }
                    }
                    pos += entry_len;
                }
            }
        }

        offset += attr_len;
    }

    (runs, total_size, ext_data_records)
}

#[allow(dead_code)]
pub(crate) struct MftEntry {
    pub record_idx: u64,
    pub parent_ref: u64,
    pub name: String,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub modified_ts: i64,
    pub is_dir: bool,
    pub has_data: bool,
    pub has_name: bool,
}

#[allow(dead_code)]
pub(crate) struct ExtUpdate {
    pub base_ref: u64,
    pub parent_ref: u64,
    pub name: String,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub modified_ts: i64,
    pub has_data: bool,
    pub has_name: bool,
}

/// Builds a finalized `DiskTree` from parsed MFT entries rooted at record 5 (`\`).
#[allow(dead_code)]
pub(crate) fn build_tree_from_mft(
    mut entries: Vec<MftEntry>,
    record_to_entry: &[u32],
    ext_updates: Vec<ExtUpdate>,
    root_path: &Path,
) -> DiskTree {
    // Apply extension record updates to their base entries.
    for upd in ext_updates {
        let base_idx = upd.base_ref as usize;
        if base_idx < record_to_entry.len() {
            let eidx = record_to_entry[base_idx];
            if eidx != u32::MAX {
                let entry = &mut entries[eidx as usize];
                if upd.has_data && !entry.has_data && !entry.is_dir {
                    entry.logical_size = upd.logical_size;
                    entry.allocated_size = upd.allocated_size;
                    entry.has_data = true;
                }
                if upd.has_name && !entry.has_name {
                    entry.parent_ref = upd.parent_ref;
                    entry.name = upd.name;
                    entry.has_name = true;
                }
                if entry.modified_ts == 0 && upd.modified_ts != 0 {
                    entry.modified_ts = upd.modified_ts;
                }
            }
        }
    }

    // Iterative reachability check from ROOT_MFT_RECORD (5).
    // 0 = unknown, 1 = visiting, 2 = reachable, 3 = orphan/unreachable
    let mut state = vec![0u8; entries.len()];
    let root_entry_idx = (ROOT_MFT_RECORD as usize)
        .checked_sub(0)
        .and_then(|r| record_to_entry.get(r).copied())
        .filter(|&i| i != u32::MAX);

    if let Some(ri) = root_entry_idx {
        state[ri as usize] = 2;
    }

    let mut path_stack: Vec<usize> = Vec::with_capacity(64);
    for start in 0..entries.len() {
        if state[start] != 0 {
            continue;
        }
        path_stack.clear();
        let mut cur = start;
        let result_state = loop {
            if state[cur] == 2 {
                break 2;
            }
            if state[cur] == 3 || state[cur] == 1 {
                break 3;
            }
            state[cur] = 1;
            path_stack.push(cur);

            let e = &entries[cur];
            if !e.has_name || e.parent_ref == e.record_idx {
                break 3;
            }
            let pref = e.parent_ref as usize;
            let parent_entry = record_to_entry.get(pref).copied().unwrap_or(u32::MAX);
            if parent_entry == u32::MAX {
                break 3;
            }
            cur = parent_entry as usize;
        };
        for &idx in &path_stack {
            state[idx] = result_state;
        }
    }

    let reachable_count = state.iter().filter(|&&s| s == 2).count();
    let mut builder = DiskTreeBuilder::with_capacity(reachable_count.max(16), reachable_count * 20);

    let root_name = root_path.to_string_lossy();
    let root_mtime = root_entry_idx
        .map(|ri| entries[ri as usize].modified_ts)
        .unwrap_or(0);
    let root_node = builder.add_node(NodeId::NONE, &root_name, 0, 0, root_mtime, true);

    let mut entry_to_node = vec![NodeId::NONE; entries.len()];
    if let Some(ri) = root_entry_idx {
        entry_to_node[ri as usize] = root_node;
    }

    // Pass 1: allocate all reachable non-root nodes in the flat arena.
    for (idx, e) in entries.iter().enumerate() {
        if state[idx] != 2 || e.record_idx == ROOT_MFT_RECORD {
            continue;
        }
        let nid = builder.add_node(
            NodeId::NONE,
            &e.name,
            e.logical_size,
            e.allocated_size,
            e.modified_ts,
            e.is_dir,
        );
        entry_to_node[idx] = nid;
    }

    // Pass 2: link each reachable node under its parent.
    for (idx, e) in entries.iter().enumerate() {
        if state[idx] != 2 || e.record_idx == ROOT_MFT_RECORD {
            continue;
        }
        let nid = entry_to_node[idx];
        let parent_eidx = record_to_entry[e.parent_ref as usize] as usize;
        let parent_nid = entry_to_node[parent_eidx];
        if !parent_nid.is_none() {
            builder.link_child(parent_nid, nid);
        }
    }

    builder.finalize(
        root_node,
        root_path.to_path_buf(),
        ScanEngine::NtfsMft,
        0,
        0,
    )
}

#[cfg(windows)]
struct VolumeHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for VolumeHandle {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn open_volume(drive_letter: char) -> Result<VolumeHandle, ScanError> {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GENERIC_READ,
        GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_SEQUENTIAL_SCAN, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    let dev_path = format!("\\\\.\\{}:", drive_letter.to_ascii_uppercase());
    let mut wide: Vec<u16> = dev_path.encode_utf16().collect();
    wide.push(0);

    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_SEQUENTIAL_SCAN,
            std::ptr::null_mut(),
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        return match err {
            ERROR_ACCESS_DENIED => Err(ScanError::AccessDenied(format!(
                "Administrator privileges required to read raw NTFS volume {dev_path}"
            ))),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Err(ScanError::NotFound(dev_path)),
            _ => Err(ScanError::Io(format!(
                "CreateFileW({dev_path}) failed with Win32 error {err}"
            ))),
        };
    }

    Ok(VolumeHandle(handle))
}

#[cfg(windows)]
fn read_at(handle: &VolumeHandle, offset: u64, buf: &mut [u8]) -> Result<usize, ScanError> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Storage::FileSystem::{FILE_BEGIN, ReadFile, SetFilePointerEx};

    let mut new_pos: i64 = 0;
    let seek_ok = unsafe { SetFilePointerEx(handle.0, offset as i64, &mut new_pos, FILE_BEGIN) };
    if seek_ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(ScanError::Io(format!(
            "SetFilePointerEx({offset}) failed with Win32 error {err}"
        )));
    }

    let mut total_read = 0usize;
    while total_read < buf.len() {
        let remaining = &mut buf[total_read..];
        let to_read = remaining.len().min(u32::MAX as usize) as u32;
        let mut bytes_read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                handle.0,
                remaining.as_mut_ptr(),
                to_read,
                &mut bytes_read,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(ScanError::Io(format!(
                "ReadFile at offset {} failed with Win32 error {err}",
                offset + total_read as u64
            )));
        }
        if bytes_read == 0 {
            break;
        }
        total_read += bytes_read as usize;
    }

    Ok(total_read)
}

#[cfg(windows)]
pub(crate) fn scan_ntfs_volume(
    drive_letter: char,
    root_path: &Path,
    options: &ScanOptions,
    on_progress: &(impl Fn(ScanProgress) + Send + Sync),
) -> Result<DiskTree, ScanError> {
    if options.cancel.load(Ordering::Relaxed) {
        return Err(ScanError::Cancelled);
    }

    let handle = open_volume(drive_letter)?;

    // 1. Read boot sector (4096-byte aligned read works on both 512e and 4Kn drives).
    let mut boot_buf = [0u8; 4096];
    let n = read_at(&handle, 0, &mut boot_buf)?;
    if n < 512 {
        return Err(ScanError::NotNtfs("Failed to read NTFS boot sector".into()));
    }
    let boot = parse_boot_sector(&boot_buf)?;

    // 2. Read MFT Record 0 ($MFT) to discover all physical MFT data runs.
    let rec_size = boot.record_size as usize;
    let sector_size = boot.bytes_per_sector as usize;
    let cluster_size = boot.bytes_per_cluster as u64;
    let mft0_offset = boot.mft_start_lcn.saturating_mul(cluster_size);
    let mft0_read_len = rec_size.max(sector_size).div_ceil(sector_size) * sector_size;
    let mut mft0_buf = vec![0u8; mft0_read_len];
    let n = read_at(&handle, mft0_offset, &mut mft0_buf)?;
    if n < rec_size {
        return Err(ScanError::Io("Failed to read $MFT record 0".into()));
    }
    if !apply_usa_fixup(&mut mft0_buf[..rec_size], sector_size) {
        return Err(ScanError::Io("Invalid $MFT record 0 USA fixup".into()));
    }

    let (mut data_runs, mut mft_total_bytes, ext_records) =
        extract_mft_data_runs(&mft0_buf[..rec_size]);

    // If $MFT is heavily fragmented and has an $ATTRIBUTE_LIST, read its extension records too.
    if !ext_records.is_empty() && !data_runs.is_empty() {
        let mut ext_buf = vec![0u8; mft0_read_len];
        for ext_rec_idx in ext_records {
            if let Some(disk_off) = locate_record_offset(
                ext_rec_idx,
                rec_size as u64,
                cluster_size,
                &data_runs,
            ) {
                let aligned_off = (disk_off / sector_size as u64) * sector_size as u64;
                let inner_off = (disk_off - aligned_off) as usize;
                let need = (inner_off + rec_size).div_ceil(sector_size) * sector_size;
                if ext_buf.len() < need {
                    ext_buf.resize(need, 0);
                }
                if let Ok(read_n) = read_at(&handle, aligned_off, &mut ext_buf[..need])
                    && read_n >= inner_off + rec_size
                {
                    let slice = &mut ext_buf[inner_off..inner_off + rec_size];
                    if apply_usa_fixup(slice, sector_size) {
                        let (more_runs, more_size, _) = extract_mft_data_runs(slice);
                        if mft_total_bytes == 0 && more_size > 0 {
                            mft_total_bytes = more_size;
                        }
                        data_runs.extend(more_runs);
                    }
                }
            }
        }
    }

    if data_runs.is_empty() {
        return Err(ScanError::Io("Could not locate $MFT data runs".into()));
    }

    let total_run_bytes: u64 = data_runs
        .iter()
        .map(|r| r.length_clusters.saturating_mul(cluster_size))
        .sum();
    if mft_total_bytes == 0 || mft_total_bytes > total_run_bytes {
        mft_total_bytes = total_run_bytes;
    }

    let max_records = (mft_total_bytes / rec_size as u64) as usize;
    let est_entries = (max_records / 2).max(1024);

    let mut entries: Vec<MftEntry> = Vec::with_capacity(est_entries);
    let mut record_to_entry: Vec<u32> = vec![u32::MAX; max_records.saturating_add(1)];
    let mut ext_updates: Vec<ExtUpdate> = Vec::new();

    // 3. Stream-read MFT extents in 4 MiB aligned chunks.
    let align_unit = rec_size.max(sector_size);
    let chunk_size = ((4 * 1024 * 1024) / align_unit) * align_unit;
    let mut chunk_buf = vec![0u8; chunk_size.max(align_unit)];

    let mut files_scanned = 0u64;
    let mut dirs_scanned = 0u64;
    let mut bytes_scanned = 0u64;
    let mut record_idx = 0u64;
    let mut remaining_mft_bytes = mft_total_bytes;

    on_progress(ScanProgress {
        files_scanned: 0,
        dirs_scanned: 0,
        bytes_scanned: 0,
        engine: ScanEngine::NtfsMft,
        phase: ScanPhase::ReadingMft,
    });

    for run in &data_runs {
        if remaining_mft_bytes == 0 {
            break;
        }
        let run_bytes = run
            .length_clusters
            .saturating_mul(cluster_size)
            .min(remaining_mft_bytes);

        if run.is_sparse || run.lcn < 0 {
            record_idx += run_bytes / rec_size as u64;
            remaining_mft_bytes = remaining_mft_bytes.saturating_sub(run_bytes);
            continue;
        }

        let mut disk_offset = (run.lcn as u64).saturating_mul(cluster_size);
        let mut run_remaining = run_bytes;

        while run_remaining >= rec_size as u64 {
            if options.cancel.load(Ordering::Relaxed) {
                return Err(ScanError::Cancelled);
            }

            let want = (run_remaining as usize).min(chunk_buf.len());
            let aligned_want = (want / align_unit) * align_unit;
            if aligned_want == 0 {
                break;
            }

            let got = read_at(&handle, disk_offset, &mut chunk_buf[..aligned_want])?;
            if got < rec_size {
                break;
            }

            let usable = (got / rec_size) * rec_size;
            for rec_slice in chunk_buf[..usable].chunks_exact_mut(rec_size) {
                let cur_idx = record_idx;
                record_idx += 1;

                // Skip NTFS metadata system files 0..=15 except root dir record 5.
                if cur_idx < FIRST_USER_MFT_RECORD && cur_idx != ROOT_MFT_RECORD {
                    continue;
                }

                if let Some(parsed) = parse_mft_record(cur_idx, rec_slice, sector_size) {
                    if parsed.base_record_ref != 0 {
                        if parsed.has_data || parsed.has_name {
                            ext_updates.push(ExtUpdate {
                                base_ref: parsed.base_record_ref,
                                parent_ref: parsed.parent_ref,
                                name: parsed.name,
                                logical_size: parsed.logical_size,
                                allocated_size: parsed.allocated_size,
                                modified_ts: parsed.modified_ts,
                                has_data: parsed.has_data,
                                has_name: parsed.has_name,
                            });
                        }
                    } else if (cur_idx as usize) < record_to_entry.len() {
                        if parsed.is_dir {
                            dirs_scanned += 1;
                        } else {
                            files_scanned += 1;
                            bytes_scanned = bytes_scanned.saturating_add(parsed.allocated_size);
                        }
                        let eidx = entries.len() as u32;
                        record_to_entry[cur_idx as usize] = eidx;
                        entries.push(MftEntry {
                            record_idx: cur_idx,
                            parent_ref: parsed.parent_ref,
                            name: parsed.name,
                            logical_size: parsed.logical_size,
                            allocated_size: parsed.allocated_size,
                            modified_ts: parsed.modified_ts,
                            is_dir: parsed.is_dir,
                            has_data: parsed.has_data,
                            has_name: parsed.has_name,
                        });
                    }
                }
            }

            disk_offset += usable as u64;
            run_remaining = run_remaining.saturating_sub(usable as u64);
            remaining_mft_bytes = remaining_mft_bytes.saturating_sub(usable as u64);

            on_progress(ScanProgress {
                files_scanned,
                dirs_scanned,
                bytes_scanned,
                engine: ScanEngine::NtfsMft,
                phase: ScanPhase::ReadingMft,
            });
        }
    }

    if options.cancel.load(Ordering::Relaxed) {
        return Err(ScanError::Cancelled);
    }

    on_progress(ScanProgress {
        files_scanned,
        dirs_scanned,
        bytes_scanned,
        engine: ScanEngine::NtfsMft,
        phase: ScanPhase::BuildingTree,
    });

    let tree = build_tree_from_mft(entries, &record_to_entry, ext_updates, root_path);

    on_progress(ScanProgress {
        files_scanned,
        dirs_scanned,
        bytes_scanned,
        engine: ScanEngine::NtfsMft,
        phase: ScanPhase::Done,
    });

    Ok(tree)
}

#[cfg(windows)]
fn locate_record_offset(
    record_idx: u64,
    rec_size: u64,
    cluster_size: u64,
    runs: &[DataRun],
) -> Option<u64> {
    let mut byte_pos = record_idx.checked_mul(rec_size)?;
    for run in runs {
        let run_bytes = run.length_clusters.checked_mul(cluster_size)?;
        if byte_pos < run_bytes {
            if run.is_sparse || run.lcn < 0 {
                return None;
            }
            return (run.lcn as u64)
                .checked_mul(cluster_size)?
                .checked_add(byte_pos);
        }
        byte_pos -= run_bytes;
    }
    None
}
