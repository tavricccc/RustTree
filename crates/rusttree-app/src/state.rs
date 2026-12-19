use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpui::{Appearance, Color, Waker};
use rusttree_core::{
    DiskTree, NodeId, ScanError, ScanOptions, ScanProgress, SortColumn, SortOrder, TreemapLayout,
    VolumeInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Tree,
    FileTypes,
    Largest,
}

#[derive(Debug, Clone, Copy)]
pub struct VisibleRow {
    pub node_id: NodeId,
    pub depth: u16,
    pub is_expanded: bool,
    pub has_children: bool,
    pub is_dir: bool,
}

pub struct SharedScanState {
    pub progress: Option<ScanProgress>,
    pub result: Option<Result<DiskTree, ScanError>>,
}

pub enum ScanStatus {
    Idle,
    Scanning {
        progress: Option<ScanProgress>,
        started_at: Instant,
        target: PathBuf,
        cancel: Arc<AtomicBool>,
    },
    Error(String),
}

pub struct AppState {
    pub volumes: Vec<VolumeInfo>,
    pub selected_target: String,
    pub custom_folder: Option<PathBuf>,
    pub appearance: Appearance,
    pub elevated: bool,

    pub tree: Option<DiskTree>,
    pub scan_status: ScanStatus,
    shared_scan: Option<Arc<Mutex<SharedScanState>>>,

    pub active_tab: AppTab,
    pub search_query: String,
    last_search_query: String,
    pub search_results: Vec<NodeId>,

    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub expanded: HashSet<NodeId>,
    pub visible_rows: Vec<VisibleRow>,
    pub largest_cache: Vec<NodeId>,

    pub selected_node: Option<NodeId>,
    pub hovered_treemap_node: Option<NodeId>,
    pub treemap_root: Option<NodeId>,
    pub treemap_layout: TreemapLayout,
    treemap_cache_root: Option<NodeId>,
    treemap_cache_size: (f32, f32),
    pub treemap_height: f32,

    pub status_notice: Option<(String, Instant)>,
}

impl AppState {
    pub fn new() -> Self {
        let volumes = rusttree_core::list_volumes();
        let selected_target = volumes
            .first()
            .map(|v| v.path.clone())
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    "C:\\".to_string()
                } else {
                    "/".to_string()
                }
            });

        Self {
            volumes,
            selected_target,
            custom_folder: None,
            appearance: Appearance::System,
            elevated: rusttree_core::is_elevated(),

            tree: None,
            scan_status: ScanStatus::Idle,
            shared_scan: None,

            active_tab: AppTab::Tree,
            search_query: String::new(),
            last_search_query: String::new(),
            search_results: Vec::new(),

            sort_col: SortColumn::AllocatedSize,
            sort_order: SortOrder::Desc,
            expanded: HashSet::new(),
            visible_rows: Vec::new(),
            largest_cache: Vec::new(),

            selected_node: None,
            hovered_treemap_node: None,
            treemap_root: None,
            treemap_layout: TreemapLayout::default(),
            treemap_cache_root: None,
            treemap_cache_size: (0.0, 0.0),
            treemap_height: 310.0,

            status_notice: None,
        }
    }

    pub fn is_scanning(&self) -> bool {
        matches!(self.scan_status, ScanStatus::Scanning { .. })
    }

    pub fn selected_volume(&self) -> Option<&VolumeInfo> {
        self.volumes.iter().find(|v| v.path == self.selected_target)
    }

    pub fn start_scan(&mut self, path: PathBuf, waker: Waker) {
        self.cancel_scan();

        let cancel = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(SharedScanState {
            progress: None,
            result: None,
        }));

        self.scan_status = ScanStatus::Scanning {
            progress: None,
            started_at: Instant::now(),
            target: path.clone(),
            cancel: Arc::clone(&cancel),
        };
        self.shared_scan = Some(Arc::clone(&shared));

        let options = ScanOptions {
            prefer_mft: true,
            cancel,
        };

        std::thread::spawn(move || {
            let shared_progress = Arc::clone(&shared);
            let waker_progress = waker.clone();
            let result = rusttree_core::scan_path(&path, options, move |p| {
                if let Ok(mut guard) = shared_progress.lock() {
                    guard.progress = Some(p);
                }
                waker_progress.wake();
            });
            if let Ok(mut guard) = shared.lock() {
                guard.result = Some(result);
            }
            waker.wake();
        });
    }

    pub fn cancel_scan(&mut self) {
        if let ScanStatus::Scanning { cancel, .. } = &self.scan_status {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Polls background scan state. Returns `true` if a scan is still running.
    pub fn poll_scan(&mut self) -> bool {
        let Some(shared) = self.shared_scan.clone() else {
            return false;
        };

        let (progress, finished) = {
            let Ok(mut guard) = shared.lock() else {
                return self.is_scanning();
            };
            (guard.progress, guard.result.take())
        };

        if let Some(result) = finished {
            self.shared_scan = None;
            match result {
                Ok(tree) => {
                    let root = tree.root;
                    self.expanded.clear();
                    self.expanded.insert(root);
                    self.selected_node = Some(root);
                    self.hovered_treemap_node = None;
                    self.treemap_root = Some(root);
                    self.largest_cache = tree.largest_files(500);
                    self.tree = Some(tree);
                    self.scan_status = ScanStatus::Idle;
                    self.invalidate_treemap();
                    self.rebuild_visible_rows();
                    self.last_search_query.clear();
                    self.update_search();
                }
                Err(ScanError::Cancelled) => {
                    self.scan_status = ScanStatus::Idle;
                    self.set_notice("Scan cancelled");
                }
                Err(err) => {
                    self.scan_status = ScanStatus::Error(err.to_string());
                }
            }
            return false;
        }

        if let ScanStatus::Scanning {
            progress: slot, ..
        } = &mut self.scan_status
            && progress.is_some()
        {
            *slot = progress;
        }
        true
    }

    pub fn set_notice(&mut self, msg: impl Into<String>) {
        self.status_notice = Some((msg.into(), Instant::now()));
    }

    pub fn active_notice(&mut self) -> Option<&str> {
        let expired = self
            .status_notice
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed().as_secs() >= 3);
        if expired {
            self.status_notice = None;
        }
        self.status_notice.as_ref().map(|(s, _)| s.as_str())
    }

    pub fn cycle_appearance(&mut self) -> Appearance {
        self.appearance = match self.appearance {
            Appearance::System => Appearance::Light,
            Appearance::Light => Appearance::Dark,
            Appearance::Dark => Appearance::System,
        };
        self.appearance
    }

    pub fn appearance_label(&self) -> &'static str {
        match self.appearance {
            Appearance::System => "Auto",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    pub fn set_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_order = self.sort_order.toggle();
        } else {
            self.sort_col = col;
            self.sort_order = match col {
                SortColumn::Name => SortOrder::Asc,
                _ => SortOrder::Desc,
            };
        }
        self.rebuild_visible_rows();
    }

    pub fn toggle_expand(&mut self, id: NodeId) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
        self.rebuild_visible_rows();
    }

    pub fn zoom_treemap(&mut self, id: NodeId) {
        let Some(tree) = &self.tree else {
            return;
        };
        if tree.node(id).is_dir {
            self.treemap_root = Some(id);
            self.selected_node = Some(id);
            self.invalidate_treemap();
        }
    }

    pub fn zoom_treemap_up(&mut self) {
        let Some(tree) = &self.tree else {
            return;
        };
        let Some(current) = self.treemap_root else {
            return;
        };
        if current == tree.root {
            return;
        }
        let parent = tree.node(current).parent;
        if !parent.is_none() {
            self.treemap_root = Some(parent);
            self.selected_node = Some(parent);
            self.invalidate_treemap();
        }
    }

    pub fn invalidate_treemap(&mut self) {
        self.treemap_cache_root = None;
        self.treemap_cache_size = (0.0, 0.0);
    }

    pub fn ensure_treemap_layout(&mut self, w: f32, h: f32) {
        if w < 4.0 || h < 4.0 {
            return;
        }
        let Some(tree) = &self.tree else {
            self.treemap_layout.rects.clear();
            return;
        };
        let root = self.treemap_root.unwrap_or(tree.root);
        let size_changed = (w - self.treemap_cache_size.0).abs() > 4.0
            || (h - self.treemap_cache_size.1).abs() > 4.0;
        if self.treemap_cache_root != Some(root) || size_changed {
            self.treemap_layout = TreemapLayout::compute(tree, root, w, h, 4000);
            self.treemap_cache_root = Some(root);
            self.treemap_cache_size = (w, h);
        }
    }

    pub fn rebuild_visible_rows(&mut self) {
        self.visible_rows.clear();
        let Some(tree) = &self.tree else {
            return;
        };
        if tree.node_count() == 0 {
            return;
        }

        // Iterative DFS to avoid stack overflow on deeply nested directories.
        let mut stack: Vec<(NodeId, u16)> = Vec::with_capacity(256);
        stack.push((tree.root, 0));

        while let Some((id, depth)) = stack.pop() {
            let node = tree.node(id);
            let is_dir = node.is_dir;
            let has_children = is_dir && !node.first_child.is_none();
            let is_expanded = has_children && self.expanded.contains(&id);

            self.visible_rows.push(VisibleRow {
                node_id: id,
                depth,
                is_expanded,
                has_children,
                is_dir,
            });

            if is_expanded {
                let children = tree.sorted_children(id, self.sort_col, self.sort_order);
                let next_depth = depth.saturating_add(1);
                for &child in children.iter().rev() {
                    stack.push((child, next_depth));
                }
            }
        }
    }

    pub fn update_search(&mut self) {
        let trimmed = self.search_query.trim();
        if trimmed == self.last_search_query {
            return;
        }
        self.last_search_query = trimmed.to_string();
        if trimmed.is_empty() {
            self.search_results.clear();
            return;
        }
        if let Some(tree) = &self.tree {
            self.search_results = tree.search(trimmed, 1000);
        } else {
            self.search_results.clear();
        }
    }

    pub fn is_searching(&self) -> bool {
        !self.search_query.trim().is_empty()
    }
}

#[inline]
pub fn rgb_to_color(rgb: u32) -> Color {
    Color::hex(rgb & 0x00ff_ffff)
}

pub fn open_in_explorer(path: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{path}"))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-R", path])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let parent = std::path::Path::new(path)
            .parent()
            .and_then(|p| p.to_str())
            .unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
    }
}
