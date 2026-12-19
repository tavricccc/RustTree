use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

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

#[derive(Debug, Clone, Copy)]
pub struct FileNode {
    pub parent: NodeId,
    pub first_child: NodeId,
    pub next_sibling: NodeId,
    pub name_offset: u32,
    pub name_len: u16,
    pub ext_id: u16,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub file_count: u32,
    pub dir_count: u32,
    pub modified_ts: i64,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct ExtensionStat {
    pub ext: String,
    pub color_rgb: u32,
    pub allocated_size: u64,
    pub logical_size: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    AllocatedSize,
    LogicalSize,
    FileCount,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Asc,
    Desc,
}

impl SortOrder {
    pub fn toggle(self) -> Self {
        match self {
            SortOrder::Asc => SortOrder::Desc,
            SortOrder::Desc => SortOrder::Asc,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VolumeInfo {
    pub path: String,
    pub label: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub supports_mft: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct TreemapRect {
    pub node_id: NodeId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color_rgb: u32,
    pub depth: u8,
}

#[derive(Debug, Clone, Default)]
pub struct TreemapLayout {
    pub rects: Vec<TreemapRect>,
}

impl TreemapLayout {
    pub fn compute(
        _tree: &DiskTree,
        _root: NodeId,
        _width: f32,
        _height: f32,
        _max_rects: usize,
    ) -> Self {
        Self::default()
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<NodeId> {
        for r in self.rects.iter().rev() {
            if x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h {
                return Some(r.node_id);
            }
        }
        None
    }
}

#[derive(Debug)]
pub struct DiskTree {
    pub root: NodeId,
    pub root_path: PathBuf,
    pub engine: ScanEngine,
    pub elapsed_ms: u64,
    pub skipped_entries: u64,
    nodes: Vec<FileNode>,
    names: String,
    ext_stats: Vec<ExtensionStat>,
}

impl DiskTree {
    pub fn node(&self, id: NodeId) -> &FileNode {
        &self.nodes[id.index()]
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn name(&self, id: NodeId) -> &str {
        let n = &self.nodes[id.index()];
        let start = n.name_offset as usize;
        let end = start + n.name_len as usize;
        &self.names[start..end]
    }

    pub fn full_path(&self, _id: NodeId) -> String {
        self.root_path.to_string_lossy().into_owned()
    }

    pub fn extension(&self, id: NodeId) -> &str {
        let ext_id = self.nodes[id.index()].ext_id as usize;
        self.ext_stats.get(ext_id).map(|e| e.ext.as_str()).unwrap_or("")
    }

    pub fn children(&self, _id: NodeId) -> Vec<NodeId> {
        Vec::new()
    }

    pub fn sorted_children(&self, _id: NodeId, _col: SortColumn, _order: SortOrder) -> Vec<NodeId> {
        Vec::new()
    }

    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        vec![id]
    }

    pub fn extension_stats(&self) -> &[ExtensionStat] {
        &self.ext_stats
    }

    pub fn largest_files(&self, _limit: usize) -> Vec<NodeId> {
        Vec::new()
    }

    pub fn search(&self, _query: &str, _limit: usize) -> Vec<NodeId> {
        Vec::new()
    }

    pub fn color_for_node(&self, _id: NodeId) -> u32 {
        0x64748b
    }
}

pub fn list_volumes() -> Vec<VolumeInfo> {
    Vec::new()
}

pub fn is_elevated() -> bool {
    false
}

pub fn scan_path(
    _path: &Path,
    _options: ScanOptions,
    _on_progress: impl Fn(ScanProgress) + Send + Sync,
) -> Result<DiskTree, ScanError> {
    Err(ScanError::Io("not implemented yet".into()))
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
