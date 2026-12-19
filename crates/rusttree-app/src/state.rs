use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpui::{Appearance, Easing, Waker};
use rusttree_core::{
    CleanupItem, DiskTree, NodeId, ScanError, ScanOptions, ScanProgress, SearchResults, SortColumn,
    SortOrder, TreemapLayout, VolumeInfo,
};

use crate::filter::Limits;
use crate::i18n::Lang;
use crate::selection::Selection;
use crate::settings::Settings;
use crate::shell;

const SEARCH_LIMIT: usize = 1000;
const LARGEST_LIMIT: usize = 500;

pub const EXPAND_OPEN_SECS: f32 = 0.18;
pub const EXPAND_CLOSE_SECS: f32 = 0.14;

#[derive(Debug, Clone, Copy)]
pub struct ExpandAnim {
    pub parent: NodeId,
    pub started_at: Instant,
    pub opening: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Tree,
    FileTypes,
    Largest,
    Cleanup,
}

#[derive(Debug, Clone, Copy)]
pub struct VisibleRow {
    pub node_id: NodeId,
    pub depth: u16,
    pub is_expanded: bool,
    pub has_children: bool,
    pub is_dir: bool,
}

/// A finished scan with what was derived from it off the UI thread.
pub struct ScanOutput {
    pub tree: DiskTree,
    pub cleanup: Vec<CleanupItem>,
    pub volumes: Vec<VolumeInfo>,
}

impl ScanOutput {
    pub fn new(tree: DiskTree) -> Self {
        Self {
            cleanup: rusttree_core::find_cleanup(&tree),
            volumes: rusttree_core::list_volumes(),
            tree,
        }
    }
}

pub struct SharedScanState {
    pub progress: Option<ScanProgress>,
    pub result: Option<Result<ScanOutput, ScanError>>,
}

/// Items on their way to the Recycle Bin.
struct TrashJob {
    items: Vec<NodeId>,
    /// Number of the scan that `items` belong to.
    scan: u64,
    done: Arc<Mutex<Option<TrashDone>>>,
}

struct TrashDone {
    /// Whether each item is gone from the disk.
    gone: Vec<bool>,
    volumes: Vec<VolumeInfo>,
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
    pub lang: Lang,
    pub elevated: bool,

    pub tree: Option<DiskTree>,
    pub scan_status: ScanStatus,
    shared_scan: Option<Arc<Mutex<SharedScanState>>>,

    /// Text of the path field. Follows [`AppState::shown_path`] unless it is being edited.
    pub path_input: String,
    pub editing_path: bool,

    pub active_tab: AppTab,
    pub search_query: String,
    last_search_query: String,
    last_limits: Limits,
    pub limits: Limits,
    pub search_results: SearchResults,
    /// Set to move the keyboard to the search field.
    pub focus_search: bool,

    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub expanded: HashSet<NodeId>,
    pub expand_anims: Vec<ExpandAnim>,
    pub visible_rows: Vec<VisibleRow>,
    pub largest_cache: Vec<NodeId>,
    pub cleanup: Vec<CleanupItem>,
    /// Extension ids, largest first, without those that are used no more.
    pub extensions: Vec<u16>,

    pub highlighted_ext: Option<u16>,
    pub ext_panel_width: f32,

    pub selection: Selection,
    /// Set when the keyboard moved the selection, so that the list scrolls to it.
    pub scroll_to: Option<NodeId>,
    pub hovered_treemap_node: Option<NodeId>,
    pub treemap_root: Option<NodeId>,
    pub treemap_layout: TreemapLayout,
    treemap_cache_root: Option<NodeId>,
    treemap_cache_size: (f32, f32),
    pub treemap_height: f32,

    pub status_notice: Option<(String, Instant)>,

    /// Items to be confirmed in the dialog before they go to the Recycle Bin.
    pub trash_request: Vec<NodeId>,
    trash_job: Option<TrashJob>,
    scan_number: u64,
}

impl AppState {
    pub fn new() -> Self {
        let volumes = rusttree_core::list_volumes();
        let selected_target = volumes.first().map(|v| v.path.clone()).unwrap_or_else(|| {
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
            lang: Lang::ZhTw,
            elevated: rusttree_core::is_elevated(),

            tree: None,
            scan_status: ScanStatus::Idle,
            shared_scan: None,

            path_input: String::new(),
            editing_path: false,

            active_tab: AppTab::Tree,
            search_query: String::new(),
            last_search_query: String::new(),
            last_limits: Limits::default(),
            limits: Limits::default(),
            search_results: SearchResults::default(),
            focus_search: false,

            sort_col: SortColumn::AllocatedSize,
            sort_order: SortOrder::Desc,
            expanded: HashSet::new(),
            expand_anims: Vec::new(),
            visible_rows: Vec::new(),
            largest_cache: Vec::new(),
            cleanup: Vec::new(),
            extensions: Vec::new(),

            highlighted_ext: None,
            ext_panel_width: 265.0,

            selection: Selection::default(),
            scroll_to: None,
            hovered_treemap_node: None,
            treemap_root: None,
            treemap_layout: TreemapLayout::default(),
            treemap_cache_root: None,
            treemap_cache_size: (0.0, 0.0),
            treemap_height: 380.0,

            status_notice: None,

            trash_request: Vec::new(),
            trash_job: None,
            scan_number: 0,
        }
    }

    pub fn apply_settings(&mut self, settings: &Settings) {
        self.lang = settings.lang;
        self.appearance = settings.appearance;
        self.sort_col = settings.sort_col;
        self.sort_order = settings.sort_order;
        self.treemap_height = settings.treemap_height;
        self.ext_panel_width = settings.ext_panel_width;
    }

    /// Selects `path` as the target and scans it.
    pub fn scan_folder(&mut self, path: PathBuf, waker: Waker) {
        self.selected_target = path.to_string_lossy().into_owned();
        if !self.volumes.iter().any(|v| v.path == self.selected_target) {
            self.custom_folder = Some(path.clone());
        }
        self.start_scan(path, waker);
    }

    pub fn is_scanning(&self) -> bool {
        matches!(self.scan_status, ScanStatus::Scanning { .. })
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
            })
            .map(ScanOutput::new);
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

    /// Shows a finished scan and resets everything that referred to the previous one.
    pub fn load_scan(&mut self, scan: ScanOutput) {
        let root = scan.tree.root;
        self.scan_number += 1;
        self.expanded.clear();
        self.expand_anims.clear();
        self.expanded.insert(root);
        self.highlighted_ext = None;
        self.selection.set_only(root);
        self.scroll_to = None;
        self.trash_request.clear();
        self.hovered_treemap_node = None;
        self.treemap_root = Some(root);
        self.volumes = scan.volumes;
        self.cleanup = scan.cleanup;
        self.tree = Some(scan.tree);
        self.scan_status = ScanStatus::Idle;
        self.refresh_derived();
    }

    /// Brings everything computed from the tree up to date with it.
    fn refresh_derived(&mut self) {
        let Some(tree) = &self.tree else {
            return;
        };
        self.largest_cache = tree.largest_files(LARGEST_LIMIT);
        let stats = tree.extension_stats();
        self.extensions = (0..stats.len() as u16)
            .filter(|&ext| stats[ext as usize].file_count > 0)
            .collect();
        self.extensions
            .sort_by_key(|&ext| std::cmp::Reverse(stats[ext as usize].allocated_size));
        self.invalidate_treemap();
        self.rebuild_visible_rows();
        self.run_search();
    }

    /// The path the path field shows: what is selected, or what is or would be scanned.
    pub fn shown_path(&self) -> String {
        match (&self.scan_status, &self.tree) {
            (ScanStatus::Scanning { target, .. }, _) => target.to_string_lossy().into_owned(),
            (_, Some(tree)) => tree.full_path(self.selection.lead().unwrap_or(tree.root)),
            _ => self.selected_target.clone(),
        }
    }

    pub fn can_go_up(&self) -> bool {
        self.tree.as_ref().is_some_and(|tree| {
            let at_root = |id: Option<NodeId>| id.is_none_or(|id| id == tree.root);
            !self.is_scanning() && !(at_root(self.selection.lead()) && at_root(self.treemap_root))
        })
    }

    /// Selects the folder above the shown path. The treemap follows once that is outside of it.
    pub fn go_up(&mut self) {
        let Some(tree) = &self.tree else {
            return;
        };
        let above = match self.selection.lead() {
            Some(id) if id != tree.root => tree.node(id).parent,
            _ => tree.root,
        };
        self.show_in_treemap(above);
        self.reveal(above);
    }

    /// Shows `text`, a path, in the current scan, or scans it if the scan does not cover it.
    pub fn go_to(&mut self, text: &str, waker: Waker) {
        let Some(path) = parse_path(text) else {
            return;
        };
        let found = self
            .tree
            .as_ref()
            .filter(|_| !self.is_scanning())
            .and_then(|tree| Some((tree.find(&path)?, tree)));
        if let Some((id, tree)) = found {
            if tree.node(id).is_dir {
                self.treemap_root = Some(id);
                self.invalidate_treemap();
                self.expanded.insert(id);
            } else {
                self.show_in_treemap(tree.node(id).parent);
            }
            self.active_tab = AppTab::Tree;
            self.reveal(id);
        } else if path.is_dir() {
            self.scan_folder(path, waker);
        } else if let Some(folder) = path.parent().filter(|_| path.is_file()) {
            self.scan_folder(folder.to_path_buf(), waker);
        } else {
            self.set_notice(self.lang.tr().notice_no_path);
            return;
        }
        self.path_input = self.shown_path();
    }

    /// Zooms the treemap out to `folder` if it shows only a part of it or something else.
    fn show_in_treemap(&mut self, folder: NodeId) {
        let Some(tree) = &self.tree else {
            return;
        };
        if !tree.is_within(folder, self.treemap_root.unwrap_or(tree.root)) {
            self.treemap_root = Some(folder);
            self.invalidate_treemap();
        }
    }

    /// Selects `id` and brings it into view in the tree.
    fn reveal(&mut self, id: NodeId) {
        let Some(tree) = &self.tree else {
            return;
        };
        let above = tree.ancestors(id);
        self.expand_anims.retain(|a| !above.contains(&a.parent));
        self.expanded
            .extend(above.into_iter().filter(|&folder| folder != id));
        self.selection.set_only(id);
        self.rebuild_visible_rows();
        self.scroll_to = Some(id);
    }

    /// Items of the list on screen, top to bottom.
    pub fn listed_items(&self) -> Vec<NodeId> {
        if self.is_searching() {
            return self.search_results.items.clone();
        }
        match self.active_tab {
            AppTab::Tree => self.visible_rows.iter().map(|row| row.node_id).collect(),
            AppTab::Largest => self.largest_cache.clone(),
            AppTab::Cleanup => self.cleanup.iter().map(|item| item.node).collect(),
            AppTab::FileTypes => Vec::new(),
        }
    }

    pub fn is_trashing(&self) -> bool {
        self.trash_job.is_some()
    }

    /// Moves the confirmed items to the Recycle Bin in the background.
    pub fn start_trash(&mut self, waker: Waker) {
        let items = std::mem::take(&mut self.trash_request);
        let Some(tree) = self.tree.as_ref().filter(|_| !items.is_empty()) else {
            return;
        };
        if self.trash_job.is_some() {
            return;
        }
        let paths: Vec<PathBuf> = items
            .iter()
            .map(|&id| PathBuf::from(tree.full_path(id)))
            .collect();
        let done = Arc::new(Mutex::new(None));
        self.trash_job = Some(TrashJob {
            items,
            scan: self.scan_number,
            done: Arc::clone(&done),
        });
        std::thread::spawn(move || {
            shell::move_to_recycle_bin(&paths);
            // What is really gone decides, not what the system reported: the user may have
            // cancelled, and files in use stay behind.
            let gone = paths.iter().map(|path| is_gone(path)).collect();
            let volumes = rusttree_core::list_volumes();
            if let Ok(mut slot) = done.lock() {
                *slot = Some(TrashDone { gone, volumes });
            }
            waker.wake();
        });
    }

    /// Takes the items that reached the Recycle Bin out of the tree.
    pub fn poll_trash(&mut self) {
        let finished = self
            .trash_job
            .as_ref()
            .and_then(|job| job.done.lock().ok()?.take());
        let Some(finished) = finished else {
            return;
        };
        let Some(job) = self.trash_job.take() else {
            return;
        };
        self.volumes = finished.volumes;
        let moved: Vec<NodeId> = job
            .items
            .iter()
            .zip(&finished.gone)
            .filter(|&(_, &gone)| gone)
            .map(|(&id, _)| id)
            .collect();
        let failed = job.items.len() - moved.len();

        // A new scan has replaced the tree meanwhile; it already shows what is left.
        if job.scan == self.scan_number
            && let Some(tree) = &mut self.tree
            && !moved.is_empty()
        {
            for &id in &moved {
                tree.remove(id);
            }
            let parent = tree.node(moved[0]).parent;
            self.selection.retain(|id| !tree.node(id).removed);
            if self.selection.is_empty() {
                self.selection.set_only(parent);
            }
            if self.treemap_root.is_some_and(|id| tree.node(id).removed) {
                self.treemap_root = Some(parent);
            }
            self.expanded.retain(|&id| !tree.node(id).removed);
            self.expand_anims.retain(|a| !tree.node(a.parent).removed);
            self.cleanup.retain(|item| {
                let node = tree.node(item.node);
                !node.removed && node.allocated_size > 0
            });
            self.hovered_treemap_node = None;
            self.refresh_derived();
        }
        self.set_notice(self.lang.format_trashed(moved.len(), failed));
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
                Ok(scan) => self.load_scan(scan),
                Err(ScanError::Cancelled) => {
                    self.scan_status = ScanStatus::Idle;
                    self.set_notice(self.lang.tr().notice_cancelled);
                }
                Err(err) => {
                    self.scan_status = ScanStatus::Error(err.to_string());
                }
            }
            return false;
        }

        if let ScanStatus::Scanning { progress: slot, .. } = &mut self.scan_status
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

    pub fn toggle_lang(&mut self) -> Lang {
        self.lang = self.lang.toggle();
        self.lang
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
        if self.expanded.contains(&id) {
            if self.is_closing(id) {
                // Re-open if user clicked while it was closing.
                self.expand_anims.retain(|a| a.parent != id);
                self.expand_anims.push(ExpandAnim {
                    parent: id,
                    started_at: Instant::now(),
                    opening: true,
                });
            } else {
                // Keep rows visible during the close transition; tick_animations removes them.
                self.expand_anims.retain(|a| a.parent != id);
                self.expand_anims.push(ExpandAnim {
                    parent: id,
                    started_at: Instant::now(),
                    opening: false,
                });
            }
        } else {
            self.expanded.insert(id);
            self.rebuild_visible_rows();
            self.expand_anims.retain(|a| a.parent != id);
            self.expand_anims.push(ExpandAnim {
                parent: id,
                started_at: Instant::now(),
                opening: true,
            });
        }
    }

    pub fn is_closing(&self, id: NodeId) -> bool {
        self.expand_anims
            .iter()
            .any(|a| a.parent == id && !a.opening)
    }

    /// Advances expand/collapse animations. Returns `true` while any animation is active.
    pub fn tick_animations(&mut self) -> bool {
        if self.expand_anims.is_empty() {
            return false;
        }
        let mut need_rebuild = false;
        let expanded = &mut self.expanded;
        self.expand_anims.retain(|anim| {
            let dur = if anim.opening {
                EXPAND_OPEN_SECS
            } else {
                EXPAND_CLOSE_SECS
            };
            if anim.started_at.elapsed().as_secs_f32() >= dur {
                if !anim.opening {
                    expanded.remove(&anim.parent);
                    need_rebuild = true;
                }
                false
            } else {
                true
            }
        });
        if need_rebuild {
            self.rebuild_visible_rows();
        }
        !self.expand_anims.is_empty()
    }

    /// Returns the eased visibility progress (0..=1) if any ancestor of `id` is currently animating.
    pub fn row_anim_progress(&self, id: NodeId) -> Option<f32> {
        if self.expand_anims.is_empty() {
            return None;
        }
        let tree = self.tree.as_ref()?;
        let mut cur = tree.node(id).parent;
        let mut min_prog: Option<f32> = None;
        let mut guard = 0usize;
        while !cur.is_none() && cur.index() < tree.node_count() {
            if let Some(anim) = self.expand_anims.iter().find(|a| a.parent == cur) {
                let dur = if anim.opening {
                    EXPAND_OPEN_SECS
                } else {
                    EXPAND_CLOSE_SECS
                };
                let t = (anim.started_at.elapsed().as_secs_f32() / dur).clamp(0.0, 1.0);
                let eased = Easing::EaseOut.at(t);
                let prog = if anim.opening { eased } else { 1.0 - eased };
                min_prog = Some(min_prog.map_or(prog, |p| p.min(prog)));
            }
            if cur == tree.root {
                break;
            }
            cur = tree.node(cur).parent;
            guard += 1;
            if guard > 256 {
                break;
            }
        }
        min_prog
    }

    pub fn toggle_highlighted_ext(&mut self, ext_id: u16) {
        if self.highlighted_ext == Some(ext_id) {
            self.highlighted_ext = None;
        } else {
            self.highlighted_ext = Some(ext_id);
        }
    }

    pub fn zoom_treemap(&mut self, id: NodeId) {
        let Some(tree) = &self.tree else {
            return;
        };
        if tree.node(id).is_dir {
            self.treemap_root = Some(id);
            self.selection.set_only(id);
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
            self.selection.set_only(parent);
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
        let text = self.search_query.trim();
        if text != self.last_search_query || self.limits != self.last_limits {
            self.run_search();
        }
    }

    fn run_search(&mut self) {
        self.last_search_query = self.search_query.trim().to_string();
        self.last_limits = self.limits;
        let filter = self.limits.to_filter(&self.last_search_query);
        self.search_results = match &self.tree {
            Some(tree) => tree.search(&filter, SEARCH_LIMIT),
            None => SearchResults::default(),
        };
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.limits = Limits::default();
        self.update_search();
    }

    pub fn is_searching(&self) -> bool {
        !self.search_query.trim().is_empty() || self.limits != Limits::default()
    }
}

/// Reads a path as people and Explorer write it: maybe quoted, or a drive as `C:`.
pub fn parse_path(text: &str) -> Option<PathBuf> {
    // Explorer passes a drive as `"C:\"`, whose last quote then reads as part of the path.
    let path = text.trim().trim_matches('"').trim();
    if path.is_empty() {
        return None;
    }
    let path = if path.ends_with(':') {
        PathBuf::from(format!("{path}\\"))
    } else {
        PathBuf::from(path)
    };
    Some(std::path::absolute(&path).unwrap_or(path))
}

/// Whether nothing is left at `path`. A path that cannot be checked counts as still there.
fn is_gone(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}
