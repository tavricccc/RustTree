use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use rayon::prelude::*;

use crate::tree::DiskTreeBuilder;
use crate::{DiskTree, NodeId, ScanEngine, ScanError, ScanOptions, ScanPhase, ScanProgress};

const MAX_WALK_DEPTH: usize = 256;
const PROGRESS_STEP: u64 = 1024;
const DEFAULT_CLUSTER_SIZE: u64 = 4096;

struct WalkNode {
    name: String,
    is_dir: bool,
    logical_size: u64,
    allocated_size: u64,
    modified_ts: i64,
    children: Vec<WalkNode>,
}

struct WalkCounters<'a, F>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    skipped: AtomicU64,
    cluster_size: u64,
    options: &'a ScanOptions,
    on_progress: &'a F,
}

impl<'a, F> WalkCounters<'a, F>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    #[inline]
    fn is_cancelled(&self) -> bool {
        self.options.cancel.load(Ordering::Relaxed)
    }

    #[inline]
    fn maybe_report(&self, count: u64) {
        if count.is_multiple_of(PROGRESS_STEP) {
            self.report(ScanPhase::Walking);
        }
    }

    fn report(&self, phase: ScanPhase) {
        (self.on_progress)(ScanProgress {
            files_scanned: self.files.load(Ordering::Relaxed),
            dirs_scanned: self.dirs.load(Ordering::Relaxed),
            bytes_scanned: self.bytes.load(Ordering::Relaxed),
            engine: ScanEngine::ParallelWalk,
            phase,
        });
    }
}

pub(crate) fn scan_parallel(
    path: &Path,
    options: &ScanOptions,
    on_progress: &(impl Fn(ScanProgress) + Send + Sync),
) -> Result<DiskTree, ScanError> {
    if options.cancel.load(Ordering::Relaxed) {
        return Err(ScanError::Cancelled);
    }

    let root_meta = fs::symlink_metadata(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => ScanError::NotFound(path.display().to_string()),
        ErrorKind::PermissionDenied => ScanError::AccessDenied(path.display().to_string()),
        _ => ScanError::Io(e.to_string()),
    })?;

    let counters = WalkCounters {
        files: AtomicU64::new(0),
        dirs: AtomicU64::new(1),
        bytes: AtomicU64::new(0),
        skipped: AtomicU64::new(0),
        cluster_size: cluster_size_of(path),
        options,
        on_progress,
    };

    counters.report(ScanPhase::Walking);

    let root_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());

    let root_walk = if root_meta.is_dir() {
        // Verify we can open the root directory itself.
        let entries = fs::read_dir(path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => ScanError::NotFound(path.display().to_string()),
            ErrorKind::PermissionDenied => ScanError::AccessDenied(path.display().to_string()),
            _ => ScanError::Io(e.to_string()),
        })?;
        let children = scan_dir_entries(entries, 1, &counters)?;
        WalkNode {
            name: root_name,
            is_dir: true,
            logical_size: 0,
            allocated_size: 0,
            modified_ts: modified_unix_secs(&root_meta),
            children,
        }
    } else {
        let logical = root_meta.len();
        let alloc = allocated_size(&root_meta, || path.to_path_buf(), counters.cluster_size);
        counters.files.fetch_add(1, Ordering::Relaxed);
        counters.bytes.fetch_add(alloc, Ordering::Relaxed);
        WalkNode {
            name: root_name,
            is_dir: false,
            logical_size: logical,
            allocated_size: alloc,
            modified_ts: modified_unix_secs(&root_meta),
            children: Vec::new(),
        }
    };

    if counters.is_cancelled() {
        return Err(ScanError::Cancelled);
    }

    counters.report(ScanPhase::Aggregating);

    let total_nodes = (counters.files.load(Ordering::Relaxed)
        + counters.dirs.load(Ordering::Relaxed))
    .min(5_000_000) as usize;
    let mut builder = DiskTreeBuilder::with_capacity(total_nodes.max(64), total_nodes * 20);

    let root_id = builder.add_node(
        NodeId::NONE,
        &root_walk.name,
        root_walk.logical_size,
        root_walk.allocated_size,
        root_walk.modified_ts,
        root_walk.is_dir,
    );

    // Iteratively flatten WalkNode tree into DiskTreeBuilder (no recursion).
    let mut stack: Vec<(NodeId, Vec<WalkNode>)> = Vec::with_capacity(256);
    if !root_walk.children.is_empty() {
        stack.push((root_id, root_walk.children));
    }

    while let Some((parent_id, children)) = stack.pop() {
        for child in children {
            let cid = builder.add_node(
                parent_id,
                &child.name,
                child.logical_size,
                child.allocated_size,
                child.modified_ts,
                child.is_dir,
            );
            if !child.children.is_empty() {
                stack.push((cid, child.children));
            }
        }
    }

    let skipped = counters.skipped.load(Ordering::Relaxed);
    let tree = builder.finalize(
        root_id,
        path.to_path_buf(),
        ScanEngine::ParallelWalk,
        0,
        skipped,
    );

    counters.report(ScanPhase::Done);
    Ok(tree)
}

fn scan_dir<F>(
    path: &Path,
    depth: usize,
    counters: &WalkCounters<'_, F>,
) -> Result<Vec<WalkNode>, ScanError>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    if counters.is_cancelled() {
        return Err(ScanError::Cancelled);
    }
    if depth > MAX_WALK_DEPTH {
        counters.skipped.fetch_add(1, Ordering::Relaxed);
        return Ok(Vec::new());
    }

    let entries = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(_) => {
            counters.skipped.fetch_add(1, Ordering::Relaxed);
            return Ok(Vec::new());
        }
    };

    scan_dir_entries(entries, depth, counters)
}

fn scan_dir_entries<F>(
    entries: fs::ReadDir,
    depth: usize,
    counters: &WalkCounters<'_, F>,
) -> Result<Vec<WalkNode>, ScanError>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let mut files: Vec<WalkNode> = Vec::new();
    let mut subdirs: Vec<(PathBuf, String, i64)> = Vec::new();

    for entry_res in entries {
        if counters.is_cancelled() {
            return Err(ScanError::Cancelled);
        }

        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => {
                counters.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };

        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => {
                counters.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };

        // Never follow links. On Windows this covers junctions and mount points too, while
        // OneDrive folders, which are reparse points but not links, are still entered.
        if ft.is_symlink() {
            continue;
        }

        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => {
                counters.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };

        let name = entry.file_name().to_string_lossy().into_owned();
        let mtime = modified_unix_secs(&meta);

        if ft.is_dir() {
            let d = counters.dirs.fetch_add(1, Ordering::Relaxed) + 1;
            counters.maybe_report(d);
            subdirs.push((entry.path(), name, mtime));
        } else {
            let logical = meta.len();
            let alloc = allocated_size(&meta, || entry.path(), counters.cluster_size);
            let f = counters.files.fetch_add(1, Ordering::Relaxed) + 1;
            counters.bytes.fetch_add(alloc, Ordering::Relaxed);
            counters.maybe_report(f);
            files.push(WalkNode {
                name,
                is_dir: false,
                logical_size: logical,
                allocated_size: alloc,
                modified_ts: mtime,
                children: Vec::new(),
            });
        }
    }

    // Parallelize subdirectory scanning with rayon when there are multiple subdirs.
    let dir_nodes: Result<Vec<WalkNode>, ScanError> = if subdirs.len() > 1 {
        subdirs
            .into_par_iter()
            .map(|(sub_path, name, mtime)| {
                let children = scan_dir(&sub_path, depth + 1, counters)?;
                Ok(WalkNode {
                    name,
                    is_dir: true,
                    logical_size: 0,
                    allocated_size: 0,
                    modified_ts: mtime,
                    children,
                })
            })
            .collect()
    } else {
        subdirs
            .into_iter()
            .map(|(sub_path, name, mtime)| {
                let children = scan_dir(&sub_path, depth + 1, counters)?;
                Ok(WalkNode {
                    name,
                    is_dir: true,
                    logical_size: 0,
                    allocated_size: 0,
                    modified_ts: mtime,
                    children,
                })
            })
            .collect()
    };

    let mut dir_nodes = dir_nodes?;
    files.append(&mut dir_nodes);
    Ok(files)
}

/// Disk space taken by a file: its size rounded up to whole clusters, or what the file system
/// reports for files that are compressed, sparse or kept only in the cloud.
fn allocated_size(meta: &fs::Metadata, path: impl FnOnce() -> PathBuf, cluster_size: u64) -> u64 {
    let size = if stored_smaller_than_size(meta) {
        stored_size(&path()).unwrap_or(meta.len())
    } else {
        meta.len()
    };
    size.div_ceil(cluster_size) * cluster_size
}

#[cfg(windows)]
fn stored_smaller_than_size(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_SPARSE_FILE,
    };
    const PARTIAL: u32 = FILE_ATTRIBUTE_COMPRESSED
        | FILE_ATTRIBUTE_SPARSE_FILE
        | FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    meta.file_attributes() & PARTIAL != 0
}

#[cfg(not(windows))]
fn stored_smaller_than_size(_: &fs::Metadata) -> bool {
    false
}

/// Asks the file system how much of a file is stored. Never downloads cloud files.
#[cfg(windows)]
fn stored_size(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Foundation::{GetLastError, NO_ERROR, SetLastError};
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, INVALID_FILE_SIZE};

    let wide = crate::wide_path(path);
    let mut high = 0u32;
    // SAFETY: `wide` is NUL-terminated and `high` outlives the call.
    unsafe {
        SetLastError(NO_ERROR);
        let low = GetCompressedFileSizeW(wide.as_ptr(), &mut high);
        // This value is also a valid low half, so only the error code tells them apart.
        if low == INVALID_FILE_SIZE && GetLastError() != NO_ERROR {
            return None;
        }
        Some((u64::from(high) << 32) | u64::from(low))
    }
}

#[cfg(not(windows))]
fn stored_size(_: &Path) -> Option<u64> {
    None
}

#[cfg(windows)]
fn cluster_size_of(path: &Path) -> u64 {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceW, GetVolumePathNameW};

    let wide = crate::wide_path(path);
    let mut root = [0u16; 512];
    let (mut sectors, mut bytes, mut free, mut total) = (0u32, 0u32, 0u32, 0u32);
    // SAFETY: both strings are NUL-terminated and every out pointer is valid for the call.
    let ok = unsafe {
        GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
            && GetDiskFreeSpaceW(
                root.as_ptr(),
                &mut sectors,
                &mut bytes,
                &mut free,
                &mut total,
            ) != 0
    };
    let size = u64::from(sectors) * u64::from(bytes);
    if ok && size > 0 {
        size
    } else {
        DEFAULT_CLUSTER_SIZE
    }
}

#[cfg(not(windows))]
fn cluster_size_of(_: &Path) -> u64 {
    DEFAULT_CLUSTER_SIZE
}

#[inline]
fn modified_unix_secs(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
