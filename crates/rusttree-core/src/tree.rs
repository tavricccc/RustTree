use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::{NodeId, ScanEngine};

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
    /// Set by [`DiskTree::remove`]. The node keeps its place so that ids stay valid.
    pub removed: bool,
}

#[derive(Debug, Clone)]
pub struct ExtensionStat {
    pub ext: String,
    pub category: FileCategory,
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

/// What [`DiskTree::search`] looks for. Limits left at their default match everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilter {
    pub text: String,
    /// Least space on disk, in bytes.
    pub min_size: u64,
    /// Unix time; matches files last modified before it.
    pub modified_before: Option<i64>,
    pub category: Option<FileCategory>,
}

impl SearchFilter {
    pub fn has_limits(&self) -> bool {
        self.min_size > 0 || self.modified_before.is_some() || self.category.is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && !self.has_limits()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub items: Vec<NodeId>,
    /// Number of matches, including those beyond the limit.
    pub total: usize,
}

pub const NO_EXT_LABEL: &str = "(no ext)";
const OTHER_EXT_LABEL: &str = "(other)";
const MAX_INTERNED_EXTS: usize = (u16::MAX as usize) - 2;
const DIR_EXT_ID: u16 = u16::MAX;

/// Broad kind of content. Drives coloring, so the palette stays small and keeps its meaning
/// from one scan to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileCategory {
    Program,
    Media,
    Archive,
    Document,
    Data,
    Other,
}

impl FileCategory {
    pub const ALL: [FileCategory; 6] = [
        FileCategory::Program,
        FileCategory::Media,
        FileCategory::Archive,
        FileCategory::Document,
        FileCategory::Data,
        FileCategory::Other,
    ];

    /// Classifies a lowercase extension without its leading dot.
    pub fn from_extension(ext: &str) -> Self {
        match ext {
            "exe" | "dll" | "sys" | "so" | "dylib" | "bin" | "pdb" | "lib" | "a" | "o" | "obj"
            | "rlib" | "rmeta" | "wasm" | "com" | "scr" | "ocx" | "drv" | "node" | "elf"
            | "efi" | "pyd" | "mui" => Self::Program,

            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "ts" | "m2ts" | "vob" | "3gp" | "ogv" | "asf" | "mp3" | "flac" | "wav" | "aac"
            | "ogg" | "m4a" | "wma" | "opus" | "aiff" | "alac" | "mid" | "midi" | "ape" | "ac3"
            | "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "tif" | "tiff" | "ico"
            | "psd" | "cr2" | "nef" | "arw" | "heic" | "heif" | "avif" | "exr" | "dds" | "tga"
            | "ai" | "eps" => Self::Media,

            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz4" | "cab"
            | "msi" | "msix" | "appx" | "nupkg" | "whl" | "jar" | "war" | "apk" | "deb" | "rpm"
            | "crate" | "vsix" | "asar" => Self::Archive,

            "rs" | "c" | "h" | "cpp" | "hpp" | "cc" | "cxx" | "cs" | "java" | "kt" | "kts"
            | "py" | "pyi" | "js" | "mjs" | "cjs" | "jsx" | "tsx" | "go" | "rb" | "php"
            | "swift" | "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" | "html" | "htm" | "css"
            | "scss" | "less" | "json" | "jsonc" | "jsonl" | "yaml" | "yml" | "toml" | "xml"
            | "ini" | "cfg" | "conf" | "txt" | "md" | "markdown" | "log" | "sql" | "lock"
            | "lua" | "zig" | "vue" | "svelte" | "map" | "pdf" | "doc" | "docx" | "xls"
            | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "epub" | "csv" | "tsv"
            | "one" | "pages" | "numbers" | "key" | "tex" => Self::Document,

            // Disk images, databases, machine-learning models and packed game assets.
            "iso" | "img" | "raw" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "ext4" | "wim"
            | "esd" | "dmg" | "ova" | "ovf" | "db" | "sqlite" | "sqlite3" | "mdb" | "ldf"
            | "mdf" | "edb" | "bak" | "dat" | "data" | "gguf" | "safetensors" | "onnx" | "pak"
            | "vpk" | "wad" | "cas" | "ucas" | "utoc" | "texpack" | "ress" | "assets"
            | "bundle" | "binlog" => Self::Data,

            _ => Self::Other,
        }
    }
}

/// Extracts the raw extension slice (without leading dot) from a file name.
/// Returns `None` for names without an extension, dotfiles (`.gitignore`), or trailing dots (`foo.`).
#[inline]
pub fn extract_raw_extension(name: &str) -> Option<&str> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    Some(&name[dot + 1..])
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

    pub fn full_path(&self, id: NodeId) -> String {
        if self.nodes.is_empty() || id.is_none() || id.index() >= self.nodes.len() {
            return self.root_path.to_string_lossy().into_owned();
        }
        if id == self.root {
            return self.root_path.to_string_lossy().into_owned();
        }

        let mut parts: Vec<&str> = Vec::new();
        let mut cur = id;
        let mut guard = 0usize;
        while !cur.is_none() && cur != self.root && cur.index() < self.nodes.len() {
            parts.push(self.name(cur));
            cur = self.nodes[cur.index()].parent;
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
        }
        parts.reverse();

        let root_str = self.root_path.to_string_lossy();
        let sep = if cfg!(windows) { '\\' } else { '/' };
        let extra_len: usize = parts.iter().map(|p| p.len() + 1).sum();
        let mut out = String::with_capacity(root_str.len() + extra_len);
        out.push_str(&root_str);

        for part in parts {
            if !out.is_empty() && !out.ends_with('\\') && !out.ends_with('/') {
                out.push(sep);
            }
            out.push_str(part);
        }
        out
    }

    /// The item at `path`, ignoring case as Windows does, if the scan covers it.
    pub fn find(&self, path: &Path) -> Option<NodeId> {
        if self.nodes.is_empty() {
            return None;
        }
        let fold = |part: &OsStr| part.to_string_lossy().to_lowercase();
        let mut parts = path.components();
        for part in self.root_path.components() {
            if fold(part.as_os_str()) != fold(parts.next()?.as_os_str()) {
                return None;
            }
        }
        parts.try_fold(self.root, |at, part| {
            let name = fold(part.as_os_str());
            self.children(at)
                .into_iter()
                .find(|&child| self.name(child).to_lowercase() == name)
        })
    }

    pub fn extension(&self, id: NodeId) -> &str {
        let ext_id = self.nodes[id.index()].ext_id as usize;
        self.ext_stats
            .get(ext_id)
            .map(|e| e.ext.as_str())
            .unwrap_or("")
    }

    pub fn children(&self, id: NodeId) -> Vec<NodeId> {
        if id.is_none() || id.index() >= self.nodes.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur = self.nodes[id.index()].first_child;
        let mut guard = 0usize;
        while !cur.is_none() && cur.index() < self.nodes.len() {
            out.push(cur);
            cur = self.nodes[cur.index()].next_sibling;
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
        }
        out
    }

    pub fn sorted_children(&self, id: NodeId, col: SortColumn, order: SortOrder) -> Vec<NodeId> {
        let mut kids = self.children(id);
        kids.sort_unstable_by(|&a, &b| {
            let na = &self.nodes[a.index()];
            let nb = &self.nodes[b.index()];
            let ord = match col {
                SortColumn::Name => {
                    cmp_ignore_ascii_case(self.name(a), self.name(b)).then_with(|| a.0.cmp(&b.0))
                }
                SortColumn::AllocatedSize => na
                    .allocated_size
                    .cmp(&nb.allocated_size)
                    .then_with(|| na.logical_size.cmp(&nb.logical_size))
                    .then_with(|| cmp_ignore_ascii_case(self.name(a), self.name(b))),
                SortColumn::LogicalSize => na
                    .logical_size
                    .cmp(&nb.logical_size)
                    .then_with(|| na.allocated_size.cmp(&nb.allocated_size))
                    .then_with(|| cmp_ignore_ascii_case(self.name(a), self.name(b))),
                SortColumn::FileCount => na
                    .file_count
                    .cmp(&nb.file_count)
                    .then_with(|| na.allocated_size.cmp(&nb.allocated_size))
                    .then_with(|| cmp_ignore_ascii_case(self.name(a), self.name(b))),
                SortColumn::Modified => na
                    .modified_ts
                    .cmp(&nb.modified_ts)
                    .then_with(|| na.allocated_size.cmp(&nb.allocated_size))
                    .then_with(|| cmp_ignore_ascii_case(self.name(a), self.name(b))),
            };
            match order {
                SortOrder::Asc => ord,
                SortOrder::Desc => ord.reverse(),
            }
        });
        kids
    }

    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        if self.nodes.is_empty() || id.is_none() || id.index() >= self.nodes.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur = id;
        let mut guard = 0usize;
        while !cur.is_none() && cur.index() < self.nodes.len() {
            out.push(cur);
            if cur == self.root {
                break;
            }
            cur = self.nodes[cur.index()].parent;
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
        }
        out.reverse();
        out
    }

    pub fn extension_stats(&self) -> &[ExtensionStat] {
        &self.ext_stats
    }

    pub fn largest_files(&self, limit: usize) -> Vec<NodeId> {
        if limit == 0 || self.nodes.is_empty() {
            return Vec::new();
        }
        let mut files: Vec<NodeId> = (0..self.nodes.len())
            .filter_map(|i| {
                let n = &self.nodes[i];
                if !n.is_dir && !n.removed {
                    Some(NodeId(i as u32))
                } else {
                    None
                }
            })
            .collect();

        let cmp_desc = |a: &NodeId, b: &NodeId| self.cmp_larger_first(*a, *b);
        if files.len() > limit {
            files.select_nth_unstable_by(limit, cmp_desc);
            files.truncate(limit);
        }
        files.sort_unstable_by(cmp_desc);
        files
    }

    /// Items matching `filter`, largest first. At most `limit` are returned, with the total count.
    pub fn search(&self, filter: &SearchFilter, limit: usize) -> SearchResults {
        if filter.is_empty() || limit == 0 || self.nodes.is_empty() {
            return SearchResults::default();
        }

        let text = filter.text.trim();
        let is_ascii = text.is_ascii();
        let needle_lower = text.to_lowercase();
        let name_matches = |name: &str| {
            if is_ascii {
                contains_ascii_case_insensitive(name.as_bytes(), needle_lower.as_bytes())
            } else {
                name.to_lowercase().contains(&needle_lower)
            }
        };

        let mut matches: Vec<NodeId> = (0..self.nodes.len() as u32)
            .map(NodeId)
            .filter(|&id| {
                let node = self.node(id);
                !node.removed && self.passes_limits(id, filter) && name_matches(self.name(id))
            })
            .collect();
        let total = matches.len();

        let cmp_desc = |a: &NodeId, b: &NodeId| self.cmp_larger_first(*a, *b);
        if total > limit {
            matches.select_nth_unstable_by(limit, cmp_desc);
            matches.truncate(limit);
        }
        matches.sort_unstable_by(cmp_desc);
        SearchResults {
            items: matches,
            total,
        }
    }

    /// Everything in `filter` but the text. These describe files, so folders never pass them.
    fn passes_limits(&self, id: NodeId, filter: &SearchFilter) -> bool {
        if !filter.has_limits() {
            return true;
        }
        let node = self.node(id);
        !node.is_dir
            && node.allocated_size >= filter.min_size
            && filter
                .modified_before
                .is_none_or(|ts| node.modified_ts > 0 && node.modified_ts < ts)
            && filter
                .category
                .is_none_or(|category| self.category_for_node(id) == category)
    }

    fn cmp_larger_first(&self, a: NodeId, b: NodeId) -> Ordering {
        let (na, nb) = (self.node(a), self.node(b));
        nb.allocated_size
            .cmp(&na.allocated_size)
            .then_with(|| nb.logical_size.cmp(&na.logical_size))
            .then_with(|| a.0.cmp(&b.0))
    }

    /// Whether `id` is `ancestor` or lies inside it.
    pub fn is_within(&self, id: NodeId, ancestor: NodeId) -> bool {
        let mut at = id;
        while !at.is_none() {
            if at == ancestor {
                return true;
            }
            at = self.node(at).parent;
        }
        false
    }

    /// `ids` without those inside another one of them, so that their sizes can be added up.
    pub fn outermost(&self, ids: impl IntoIterator<Item = NodeId>) -> Vec<NodeId> {
        let all: HashSet<NodeId> = ids.into_iter().collect();
        let mut out: Vec<NodeId> = all
            .iter()
            .copied()
            .filter(|&id| {
                let mut at = self.node(id).parent;
                while !at.is_none() {
                    if all.contains(&at) {
                        return false;
                    }
                    at = self.node(at).parent;
                }
                true
            })
            .collect();
        out.sort_unstable_by_key(|id| id.0);
        out
    }

    /// Takes an item that no longer exists on disk, with everything in it, out of the tree and
    /// every total. The root cannot be removed.
    pub fn remove(&mut self, id: NodeId) {
        if id == self.root || self.node(id).removed {
            return;
        }

        let mut stack = vec![id];
        while let Some(at) = stack.pop() {
            stack.extend(self.children(at));
            let node = &mut self.nodes[at.index()];
            node.removed = true;
            if !node.is_dir
                && let Some(stat) = self.ext_stats.get_mut(node.ext_id as usize)
            {
                stat.allocated_size -= node.allocated_size;
                stat.logical_size -= node.logical_size;
                stat.file_count -= 1;
            }
        }

        let gone = self.nodes[id.index()];
        self.unlink(id);
        let (files, dirs) = if gone.is_dir {
            (gone.file_count, gone.dir_count + 1)
        } else {
            (1, 0)
        };
        let mut at = gone.parent;
        while !at.is_none() {
            let ext_id = self.dominant_ext(at);
            let node = &mut self.nodes[at.index()];
            node.allocated_size -= gone.allocated_size;
            node.logical_size -= gone.logical_size;
            node.file_count -= files;
            node.dir_count -= dirs;
            node.ext_id = ext_id;
            at = node.parent;
        }
    }

    fn unlink(&mut self, id: NodeId) {
        let FileNode {
            parent,
            next_sibling,
            ..
        } = self.nodes[id.index()];
        if self.node(parent).first_child == id {
            self.nodes[parent.index()].first_child = next_sibling;
            return;
        }
        let before = self
            .children(parent)
            .into_iter()
            .find(|&child| self.node(child).next_sibling == id);
        if let Some(before) = before {
            self.nodes[before.index()].next_sibling = next_sibling;
        }
    }

    /// The extension of a folder's heaviest child, which decides its color.
    fn dominant_ext(&self, id: NodeId) -> u16 {
        self.children(id)
            .into_iter()
            .map(|child| self.node(child))
            .filter(|child| child.ext_id != DIR_EXT_ID)
            .max_by_key(|child| (child.allocated_size, child.logical_size))
            .map_or(DIR_EXT_ID, |child| child.ext_id)
    }

    /// Category of a file, or of a directory's dominant (largest-child) content.
    pub fn category_for_node(&self, id: NodeId) -> FileCategory {
        self.nodes
            .get(id.index())
            .and_then(|n| self.ext_stats.get(n.ext_id as usize))
            .map_or(FileCategory::Other, |e| e.category)
    }

    /// Returns true if a file has `target_ext`, or a directory's dominant extension is `target_ext`.
    pub fn node_matches_ext(&self, id: NodeId, target_ext: u16) -> bool {
        if id.is_none() || id.index() >= self.nodes.len() {
            return false;
        }
        self.nodes[id.index()].ext_id == target_ext
    }
}

/// Builder for constructing a flat-arena `DiskTree` with packed names,
/// interned extensions, and iterative bottom-up rollup.
pub(crate) struct DiskTreeBuilder {
    nodes: Vec<FileNode>,
    names: String,
    ext_map: HashMap<String, u16>,
    ext_names: Vec<String>,
    no_ext_id: u16,
    other_ext_id: Option<u16>,
}

impl DiskTreeBuilder {
    pub(crate) fn with_capacity(node_cap: usize, name_cap: usize) -> Self {
        let mut ext_map = HashMap::with_capacity(256);
        let ext_names = vec![NO_EXT_LABEL.to_string()];
        ext_map.insert(NO_EXT_LABEL.to_string(), 0);
        Self {
            nodes: Vec::with_capacity(node_cap),
            names: String::with_capacity(name_cap),
            ext_map,
            ext_names,
            no_ext_id: 0,
            other_ext_id: None,
        }
    }

    fn intern_extension(&mut self, name: &str) -> u16 {
        let Some(raw) = extract_raw_extension(name) else {
            return self.no_ext_id;
        };

        // Fast zero-allocation lookup for short ASCII extensions.
        if raw.len() <= 32 && raw.is_ascii() {
            let mut buf = [0u8; 32];
            for (dst, &src) in buf.iter_mut().zip(raw.as_bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            // SAFETY: raw was ASCII, lowercasing preserves UTF-8.
            let key = unsafe { std::str::from_utf8_unchecked(&buf[..raw.len()]) };
            if let Some(&id) = self.ext_map.get(key) {
                return id;
            }
            if self.ext_names.len() >= MAX_INTERNED_EXTS {
                return self.get_or_create_other_ext();
            }
            let id = self.ext_names.len() as u16;
            let owned = key.to_string();
            self.ext_names.push(owned.clone());
            self.ext_map.insert(owned, id);
            return id;
        }

        let lower = raw.to_lowercase();
        if let Some(&id) = self.ext_map.get(&lower) {
            return id;
        }
        if self.ext_names.len() >= MAX_INTERNED_EXTS {
            return self.get_or_create_other_ext();
        }
        let id = self.ext_names.len() as u16;
        self.ext_names.push(lower.clone());
        self.ext_map.insert(lower, id);
        id
    }

    fn get_or_create_other_ext(&mut self) -> u16 {
        if let Some(id) = self.other_ext_id {
            return id;
        }
        let id = self.ext_names.len() as u16;
        let owned = OTHER_EXT_LABEL.to_string();
        self.ext_names.push(owned.clone());
        self.ext_map.insert(owned, id);
        self.other_ext_id = Some(id);
        id
    }

    /// Adds a node to the arena without linking it to a parent yet.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_node(
        &mut self,
        parent: NodeId,
        name: &str,
        logical_size: u64,
        allocated_size: u64,
        modified_ts: i64,
        is_dir: bool,
    ) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let name_offset = self.names.len() as u32;
        // Clamp name length to u16::MAX (UTF-8 char boundary safe).
        let truncated = if name.len() <= u16::MAX as usize {
            name
        } else {
            let mut end = u16::MAX as usize;
            while !name.is_char_boundary(end) {
                end -= 1;
            }
            &name[..end]
        };
        self.names.push_str(truncated);
        let name_len = truncated.len() as u16;

        let ext_id = if is_dir {
            DIR_EXT_ID
        } else {
            self.intern_extension(truncated)
        };

        self.nodes.push(FileNode {
            parent,
            first_child: NodeId::NONE,
            next_sibling: NodeId::NONE,
            name_offset,
            name_len,
            ext_id,
            logical_size: if is_dir { 0 } else { logical_size },
            allocated_size: if is_dir { 0 } else { allocated_size },
            file_count: 0,
            dir_count: 0,
            modified_ts,
            is_dir,
            removed: false,
        });

        if !parent.is_none() {
            self.link_child(parent, id);
        }

        id
    }

    /// Links `child` under `parent` by prepending to `parent.first_child`.
    pub(crate) fn link_child(&mut self, parent: NodeId, child: NodeId) {
        let old_first = self.nodes[parent.index()].first_child;
        self.nodes[child.index()].parent = parent;
        self.nodes[child.index()].next_sibling = old_first;
        self.nodes[parent.index()].first_child = child;
    }

    /// Performs iterative bottom-up size & count aggregation and builds sorted extension stats.
    pub(crate) fn finalize(
        mut self,
        root: NodeId,
        root_path: PathBuf,
        engine: ScanEngine,
        elapsed_ms: u64,
        skipped_entries: u64,
    ) -> DiskTree {
        if self.nodes.is_empty() || root.is_none() {
            return DiskTree {
                root: NodeId::NONE,
                root_path,
                engine,
                elapsed_ms,
                skipped_entries,
                nodes: self.nodes,
                names: self.names,
                ext_stats: Vec::new(),
            };
        }

        // 1. Iterative preorder traversal from `root` (no recursion -> no stack overflow).
        let mut order: Vec<NodeId> = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<NodeId> = Vec::with_capacity(256);
        stack.push(root);
        while let Some(id) = stack.pop() {
            order.push(id);
            let mut child = self.nodes[id.index()].first_child;
            while !child.is_none() {
                stack.push(child);
                child = self.nodes[child.index()].next_sibling;
            }
        }

        // 2. Accumulate extension stats for reachable files and perform bottom-up rollup.
        // Also track each directory's dominant (largest-child) extension id for Treemap coloring.
        let num_exts = self.ext_names.len();
        let mut ext_alloc = vec![0u64; num_exts];
        let mut ext_logic = vec![0u64; num_exts];
        let mut ext_files = vec![0u64; num_exts];
        let mut best_child_weight = vec![0u64; self.nodes.len()];

        for &id in order.iter().rev() {
            let node = self.nodes[id.index()];
            if !node.is_dir {
                let eid = node.ext_id as usize;
                if eid < num_exts {
                    ext_alloc[eid] = ext_alloc[eid].saturating_add(node.allocated_size);
                    ext_logic[eid] = ext_logic[eid].saturating_add(node.logical_size);
                    ext_files[eid] = ext_files[eid].saturating_add(1);
                }
            }

            if !node.parent.is_none() && id != root {
                let pidx = node.parent.index();
                let child_weight = if node.allocated_size > 0 {
                    node.allocated_size
                } else {
                    node.logical_size
                };
                if node.ext_id != DIR_EXT_ID && child_weight > best_child_weight[pidx] {
                    best_child_weight[pidx] = child_weight;
                    self.nodes[pidx].ext_id = node.ext_id;
                }

                let p = &mut self.nodes[pidx];
                p.logical_size = p.logical_size.saturating_add(node.logical_size);
                p.allocated_size = p.allocated_size.saturating_add(node.allocated_size);
                if node.is_dir {
                    p.file_count = p.file_count.saturating_add(node.file_count);
                    p.dir_count = p.dir_count.saturating_add(node.dir_count).saturating_add(1);
                } else {
                    p.file_count = p.file_count.saturating_add(1);
                }
            }
        }

        // 3. Build sorted extension_stats (desc by allocated_size) and remap node.ext_id.
        let mut indexed: Vec<(usize, ExtensionStat)> = (0..num_exts)
            .filter(|&i| ext_files[i] > 0)
            .map(|i| {
                let ext = std::mem::take(&mut self.ext_names[i]);
                let category = FileCategory::from_extension(&ext);
                (
                    i,
                    ExtensionStat {
                        ext,
                        category,
                        allocated_size: ext_alloc[i],
                        logical_size: ext_logic[i],
                        file_count: ext_files[i],
                    },
                )
            })
            .collect();

        indexed.sort_unstable_by(|a, b| {
            b.1.allocated_size
                .cmp(&a.1.allocated_size)
                .then_with(|| b.1.logical_size.cmp(&a.1.logical_size))
                .then_with(|| a.1.ext.cmp(&b.1.ext))
        });

        let mut remap = vec![u16::MAX; num_exts];
        let mut ext_stats = Vec::with_capacity(indexed.len());
        for (new_idx, (old_idx, stat)) in indexed.into_iter().enumerate() {
            remap[old_idx] = new_idx as u16;
            ext_stats.push(stat);
        }

        for node in &mut self.nodes {
            let old = node.ext_id as usize;
            node.ext_id = if old < remap.len() {
                remap[old]
            } else {
                u16::MAX
            };
        }

        DiskTree {
            root,
            root_path,
            engine,
            elapsed_ms,
            skipped_entries,
            nodes: self.nodes,
            names: self.names,
            ext_stats,
        }
    }
}

#[inline]
fn cmp_ignore_ascii_case(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let len = ab.len().min(bb.len());
    for i in 0..len {
        let ca = ab[i].to_ascii_lowercase();
        let cb = bb[i].to_ascii_lowercase();
        if ca != cb {
            return ca.cmp(&cb);
        }
    }
    ab.len().cmp(&bb.len()).then_with(|| a.cmp(b))
}

#[inline]
fn contains_ascii_case_insensitive(haystack: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.len() > haystack.len() {
        return false;
    }
    let first = needle_lower[0];
    let last_start = haystack.len() - needle_lower.len();
    for i in 0..=last_start {
        if haystack[i].to_ascii_lowercase() == first {
            let mut matched = true;
            for j in 1..needle_lower.len() {
                if haystack[i + j].to_ascii_lowercase() != needle_lower[j] {
                    matched = false;
                    break;
                }
            }
            if matched {
                return true;
            }
        }
    }
    false
}
