use cpui::{Appearance, Locale};
use rusttree_core::{CleanupKind, FileCategory, ScanEngine, ScanPhase, format_count};

use crate::filter::{MinSize, Untouched};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    ZhTw,
    En,
}

impl Lang {
    pub fn toggle(self) -> Self {
        match self {
            Lang::ZhTw => Lang::En,
            Lang::En => Lang::ZhTw,
        }
    }

    pub fn cpui_locale(self) -> Locale {
        match self {
            Lang::ZhTw => Locale::zh_tw(),
            Lang::En => Locale::en(),
        }
    }

    pub fn switch_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "繁中",
            Lang::En => "EN",
        }
    }

    pub fn switch_tooltip(self) -> &'static str {
        match self {
            Lang::ZhTw => "Switch to English",
            Lang::En => "切換為繁體中文",
        }
    }

    pub fn tr(self) -> &'static Strings {
        match self {
            Lang::ZhTw => &ZH_TW,
            Lang::En => &EN,
        }
    }

    pub fn engine_label(self, engine: ScanEngine) -> &'static str {
        match (self, engine) {
            (Lang::ZhTw, ScanEngine::NtfsMft) => "NTFS MFT",
            (Lang::ZhTw, ScanEngine::ParallelWalk) => "標準模式",
            (Lang::En, ScanEngine::NtfsMft) => "NTFS MFT",
            (Lang::En, ScanEngine::ParallelWalk) => "Standard",
        }
    }

    pub fn category_label(self, category: FileCategory) -> &'static str {
        match (self, category) {
            (Lang::ZhTw, FileCategory::Program) => "程式",
            (Lang::ZhTw, FileCategory::Media) => "影音圖片",
            (Lang::ZhTw, FileCategory::Archive) => "壓縮封裝",
            (Lang::ZhTw, FileCategory::Document) => "文件與程式碼",
            (Lang::ZhTw, FileCategory::Data) => "資料與遊戲素材",
            (Lang::ZhTw, FileCategory::Other) => "其他",
            (Lang::En, FileCategory::Program) => "Programs",
            (Lang::En, FileCategory::Media) => "Media",
            (Lang::En, FileCategory::Archive) => "Archives",
            (Lang::En, FileCategory::Document) => "Documents & code",
            (Lang::En, FileCategory::Data) => "Data & game assets",
            (Lang::En, FileCategory::Other) => "Other",
        }
    }

    pub fn phase_label(self, phase: ScanPhase) -> &'static str {
        match (self, phase) {
            (Lang::ZhTw, ScanPhase::ReadingMft) => "讀取 NTFS MFT…",
            (Lang::ZhTw, ScanPhase::BuildingTree) => "建立目錄樹…",
            (Lang::ZhTw, ScanPhase::Walking) => "掃描檔案系統…",
            (Lang::ZhTw, ScanPhase::Aggregating) => "計算空間大小…",
            (Lang::ZhTw, ScanPhase::Done) => "完成",
            (Lang::En, ScanPhase::ReadingMft) => "Reading NTFS MFT…",
            (Lang::En, ScanPhase::BuildingTree) => "Building directory tree…",
            (Lang::En, ScanPhase::Walking) => "Scanning filesystem…",
            (Lang::En, ScanPhase::Aggregating) => "Aggregating sizes…",
            (Lang::En, ScanPhase::Done) => "Done",
        }
    }

    pub fn appearance_tooltip(self, appearance: Appearance) -> &'static str {
        match (self, appearance) {
            (Lang::ZhTw, Appearance::System) => "外觀：跟隨系統（點擊切換）",
            (Lang::ZhTw, Appearance::Light) => "外觀：淺色模式（點擊切換）",
            (Lang::ZhTw, Appearance::Dark) => "外觀：深色模式（點擊切換）",
            (Lang::En, Appearance::System) => "Theme: System (click to cycle)",
            (Lang::En, Appearance::Light) => "Theme: Light (click to cycle)",
            (Lang::En, Appearance::Dark) => "Theme: Dark (click to cycle)",
        }
    }

    pub fn format_scan_target(self, target: &str) -> String {
        match self {
            Lang::ZhTw => format!("掃描 {target}"),
            Lang::En => format!("Scan {target}"),
        }
    }

    pub fn format_scanning_target(self, target: &str, elapsed: f32) -> String {
        match self {
            Lang::ZhTw => format!("正在掃描 {target}… ({elapsed:.1}s)"),
            Lang::En => format!("Scanning {target}… ({elapsed:.1}s)"),
        }
    }

    pub fn format_scan_progress(
        self,
        phase: ScanPhase,
        files: &str,
        dirs: &str,
        bytes: &str,
        elapsed: f32,
    ) -> String {
        let phase_str = self.phase_label(phase);
        match self {
            Lang::ZhTw => {
                format!("{phase_str} · {files} 個檔案 · {dirs} 個資料夾 · {bytes} ({elapsed:.1}s)")
            }
            Lang::En => {
                format!("{phase_str} · {files} files · {dirs} folders · {bytes} ({elapsed:.1}s)")
            }
        }
    }

    pub fn format_scanned_files_summary(self, files: &str, secs: f64) -> String {
        match self {
            Lang::ZhTw => format!("{files} 個檔案 · {secs:.2}s"),
            Lang::En => format!("{files} files · {secs:.2}s"),
        }
    }

    pub fn format_other_items(self, count: u32) -> String {
        match self {
            Lang::ZhTw => format!("其他 {count} 項"),
            Lang::En => format!("Other {count}"),
        }
    }

    pub fn format_search_matches(self, shown: usize, total: usize) -> String {
        let count = format_count(total as u64);
        match (self, shown < total) {
            (Lang::ZhTw, false) => format!("搜尋結果 · {count} 筆"),
            (Lang::ZhTw, true) => format!("搜尋結果 · {count} 筆，顯示最大的 {shown} 筆"),
            (Lang::En, false) => format!("Search · {count} matches"),
            (Lang::En, true) => format!("Search · {count} matches, largest {shown} shown"),
        }
    }

    pub fn min_size_label(self, size: MinSize) -> &'static str {
        match (self, size) {
            (Lang::ZhTw, MinSize::Mb100) => "100 MB 以上",
            (Lang::ZhTw, MinSize::Gb1) => "1 GB 以上",
            (Lang::ZhTw, MinSize::Gb10) => "10 GB 以上",
            (Lang::En, MinSize::Mb100) => "Over 100 MB",
            (Lang::En, MinSize::Gb1) => "Over 1 GB",
            (Lang::En, MinSize::Gb10) => "Over 10 GB",
        }
    }

    pub fn untouched_label(self, age: Untouched) -> &'static str {
        match (self, age) {
            (Lang::ZhTw, Untouched::HalfYear) => "半年以上",
            (Lang::ZhTw, Untouched::Year) => "1 年以上",
            (Lang::ZhTw, Untouched::TwoYears) => "2 年以上",
            (Lang::En, Untouched::HalfYear) => "6 months",
            (Lang::En, Untouched::Year) => "1 year",
            (Lang::En, Untouched::TwoYears) => "2 years",
        }
    }

    pub fn cleanup_label(self, kind: CleanupKind) -> &'static str {
        match (self, kind) {
            (Lang::ZhTw, CleanupKind::Temporary) => "暫存檔",
            (Lang::ZhTw, CleanupKind::WindowsUpdate) => "更新安裝檔",
            (Lang::ZhTw, CleanupKind::BrowserCache) => "瀏覽器快取",
            (Lang::ZhTw, CleanupKind::AppCache) => "程式快取",
            (Lang::ZhTw, CleanupKind::CrashReport) => "當機報告",
            (Lang::ZhTw, CleanupKind::PackageCache) => "套件快取",
            (Lang::ZhTw, CleanupKind::Dependencies) => "專案套件",
            (Lang::ZhTw, CleanupKind::BuildOutput) => "編譯產物",
            (Lang::En, CleanupKind::Temporary) => "Temporary",
            (Lang::En, CleanupKind::WindowsUpdate) => "Update files",
            (Lang::En, CleanupKind::BrowserCache) => "Browser cache",
            (Lang::En, CleanupKind::AppCache) => "App cache",
            (Lang::En, CleanupKind::CrashReport) => "Crash reports",
            (Lang::En, CleanupKind::PackageCache) => "Package cache",
            (Lang::En, CleanupKind::Dependencies) => "Dependencies",
            (Lang::En, CleanupKind::BuildOutput) => "Build output",
        }
    }

    pub fn format_free_space(self, size: &str) -> String {
        match self {
            Lang::ZhTw => format!("可用 {size}"),
            Lang::En => format!("{size} free"),
        }
    }

    pub fn format_uncounted(self, size: &str) -> String {
        match self {
            Lang::ZhTw => format!("未計入 {size}"),
            Lang::En => format!("{size} not counted"),
        }
    }

    pub fn format_unreadable(self, count: &str) -> String {
        match self {
            Lang::ZhTw => format!("{count} 項無法讀取"),
            Lang::En => format!("{count} unreadable"),
        }
    }

    pub fn format_selected(self, count: usize, size: &str) -> String {
        match self {
            Lang::ZhTw => format!("已選 {count} 項，共 {size}"),
            Lang::En => format!("{count} selected, {size}"),
        }
    }

    pub fn format_menu_trash_many(self, count: usize) -> String {
        match self {
            Lang::ZhTw => format!("將 {count} 項移到資源回收筒"),
            Lang::En => format!("Move {count} Items to Recycle Bin"),
        }
    }

    pub fn format_trash_one(self, name: &str) -> String {
        match self {
            Lang::ZhTw => format!("將「{name}」移到資源回收筒？"),
            Lang::En => format!("Move “{name}” to the Recycle Bin?"),
        }
    }

    pub fn format_trash_many(self, count: usize) -> String {
        match self {
            Lang::ZhTw => format!("將 {count} 個項目移到資源回收筒？"),
            Lang::En => format!("Move {count} items to the Recycle Bin?"),
        }
    }

    pub fn format_trash_desc(self, size: &str) -> String {
        match self {
            Lang::ZhTw => format!("共 {size}。清空資源回收筒後，才會真正釋出空間。"),
            Lang::En => format!("{size} in total. Space is freed once you empty the Recycle Bin."),
        }
    }

    pub fn format_trashed(self, moved: usize, failed: usize) -> String {
        match (self, moved, failed) {
            (Lang::ZhTw, _, 0) => format!("已將 {moved} 項移到資源回收筒"),
            (Lang::ZhTw, 0, _) => format!("{failed} 項無法刪除，可能正在使用中或已取消"),
            (Lang::ZhTw, _, _) => {
                format!("已移動 {moved} 項，另外 {failed} 項無法刪除，可能正在使用中")
            }
            (Lang::En, _, 0) => format!("Moved {moved} to the Recycle Bin"),
            (Lang::En, 0, _) => format!("{failed} could not be deleted: in use or cancelled"),
            (Lang::En, _, _) => {
                format!("Moved {moved}; {failed} could not be deleted, maybe in use")
            }
        }
    }

    pub fn format_no_matches_desc(self, query: &str) -> String {
        match self {
            Lang::ZhTw => format!("找不到符合「{query}」的檔案或資料夾。"),
            Lang::En => format!("No items matched \"{query}\"."),
        }
    }

    pub fn format_scan_error(self, err: &str) -> String {
        match self {
            Lang::ZhTw => format!("掃描失敗：{err}"),
            Lang::En => format!("Scan error: {err}"),
        }
    }
}

pub struct Strings {
    pub scan: &'static str,
    pub rescan: &'static str,
    pub stop: &'static str,
    pub choose_folder: &'static str,
    pub select_folder_dialog: &'static str,
    pub search_placeholder: &'static str,
    pub tab_tree: &'static str,
    pub tab_types: &'static str,
    pub tab_largest: &'static str,
    pub tab_cleanup: &'static str,
    pub filter: &'static str,
    pub filter_size: &'static str,
    pub filter_untouched: &'static str,
    pub filter_category: &'static str,
    pub view_mode_aria: &'static str,
    pub theme_aria: &'static str,
    pub window_minimize: &'static str,
    pub window_maximize: &'static str,
    pub window_restore: &'static str,
    pub window_close: &'static str,

    pub col_name: &'static str,
    pub col_pct: &'static str,
    pub col_pct_parent: &'static str,
    pub col_allocated: &'static str,
    pub col_size: &'static str,
    pub col_files: &'static str,
    pub col_modified: &'static str,
    pub col_extension: &'static str,
    pub col_share: &'static str,
    pub col_path: &'static str,
    pub col_kind: &'static str,

    pub action_open: &'static str,
    pub action_open_tip: &'static str,
    pub action_copy: &'static str,
    pub action_copy_tip: &'static str,
    pub action_clear: &'static str,
    pub menu_open: &'static str,
    pub menu_reveal: &'static str,
    pub menu_terminal: &'static str,

    pub menu_zoom: &'static str,
    pub menu_zoom_up: &'static str,
    pub menu_scan: &'static str,
    pub menu_copy_path: &'static str,
    pub menu_copy_name: &'static str,
    pub menu_properties: &'static str,
    pub menu_trash: &'static str,

    pub treemap_up: &'static str,
    pub treemap_reset: &'static str,

    pub empty_title: &'static str,
    pub empty_desc: &'static str,
    pub scanning_title: &'static str,
    pub scanning_desc: &'static str,
    pub no_file_types: &'static str,
    pub no_files_found: &'static str,
    pub no_matching_files: &'static str,
    pub no_cleanup: &'static str,
    pub disk_totals_tip: &'static str,
    pub no_ext: &'static str,
    pub unnamed: &'static str,
    pub zoomed_badge: &'static str,

    pub status_idle: &'static str,
    pub notice_copied: &'static str,
    pub notice_name_copied: &'static str,
    pub notice_protected: &'static str,
    pub notice_trash_busy: &'static str,
    pub trash_confirm: &'static str,
    pub notice_cancelled: &'static str,
    pub admin_mft_hint: &'static str,
    pub admin_mft_tooltip: &'static str,
    pub ext_sidebar_title: &'static str,
    pub ext_sidebar_empty: &'static str,
}

const ZH_TW: Strings = Strings {
    scan: "掃描",
    rescan: "重新掃描",
    stop: "停止",
    choose_folder: "選擇資料夾…",
    select_folder_dialog: "選擇要掃描的資料夾",
    search_placeholder: "搜尋檔案…",
    tab_tree: "樹狀",
    tab_types: "類型",
    tab_largest: "最大",
    tab_cleanup: "清理",
    filter: "篩選",
    filter_size: "大小",
    filter_untouched: "多久沒修改",
    filter_category: "類型",
    view_mode_aria: "檢視模式",
    theme_aria: "切換佈景主題",
    window_minimize: "最小化",
    window_maximize: "最大化",
    window_restore: "還原",
    window_close: "關閉",

    col_name: "名稱",
    col_pct: "佔比",
    col_pct_parent: "占上層",
    col_allocated: "配置大小",
    col_size: "實際大小",
    col_files: "檔案數",
    col_modified: "修改日期",
    col_extension: "副檔名",
    col_share: "空間佔比",
    col_path: "路徑",
    col_kind: "種類",

    action_open: "開啟",
    action_open_tip: "在檔案總管中開啟",
    action_copy: "複製",
    action_copy_tip: "複製完整路徑",
    action_clear: "清除",
    menu_open: "開啟",
    menu_reveal: "在檔案總管中顯示",
    menu_terminal: "在終端機中開啟",

    menu_zoom: "在方塊圖中放大",
    menu_zoom_up: "方塊圖回上一層",
    menu_scan: "只掃描此資料夾",
    menu_copy_path: "複製路徑",
    menu_copy_name: "複製名稱",
    menu_properties: "內容",
    menu_trash: "移到資源回收筒",

    treemap_up: "上一層",
    treemap_reset: "重設",

    empty_title: "分析硬碟空間分佈",
    empty_desc: "從上方選擇硬碟或資料夾開始掃描，也可以在檔案總管的資料夾上按右鍵，選「用 RustTree 分析」。",
    scanning_title: "正在掃描硬碟…",
    scanning_desc: "正在建立目錄結構並計算空間配置。",
    no_file_types: "尚無檔案類型統計",
    no_files_found: "找不到檔案",
    no_matching_files: "找不到符合的項目",
    no_cleanup: "沒有可以清理的項目",
    disk_totals_tip: "未計入的空間多半是系統保留區、還原點，或沒有權限讀取的檔案",
    no_ext: "（無副檔名）",
    unnamed: "（未命名）",
    zoomed_badge: "檢視中",

    status_idle: "就緒",
    notice_copied: "已複製路徑到剪貼簿",
    notice_name_copied: "已複製名稱到剪貼簿",
    notice_protected: "這是系統需要的項目，不能刪除",
    notice_trash_busy: "正在移動到資源回收筒，請稍候",
    trash_confirm: "移到資源回收筒",
    notice_cancelled: "已取消掃描",
    admin_mft_hint: "管理員啟用 MFT",
    admin_mft_tooltip: "以系統管理員重新啟動以啟用 NTFS MFT 極速掃描",
    ext_sidebar_title: "副檔名",
    ext_sidebar_empty: "無副檔名資料",
};

const EN: Strings = Strings {
    scan: "Scan",
    rescan: "Rescan",
    stop: "Stop",
    choose_folder: "Choose Folder…",
    select_folder_dialog: "Select folder to scan",
    search_placeholder: "Search files…",
    tab_tree: "Tree",
    tab_types: "Types",
    tab_largest: "Largest",
    tab_cleanup: "Cleanup",
    filter: "Filter",
    filter_size: "Size",
    filter_untouched: "Not modified for",
    filter_category: "Type",
    view_mode_aria: "View mode",
    theme_aria: "Toggle theme",
    window_minimize: "Minimize",
    window_maximize: "Maximize",
    window_restore: "Restore",
    window_close: "Close",

    col_name: "Name",
    col_pct: "%",
    col_pct_parent: "% Parent",
    col_allocated: "Allocated",
    col_size: "Size",
    col_files: "Files",
    col_modified: "Modified",
    col_extension: "Extension",
    col_share: "Share",
    col_path: "Path",
    col_kind: "Kind",

    action_open: "Open",
    action_open_tip: "Reveal in File Explorer",
    action_copy: "Copy",
    action_copy_tip: "Copy full path to clipboard",
    action_clear: "Clear",
    menu_open: "Open",
    menu_reveal: "Show in Explorer",
    menu_terminal: "Open in Terminal",

    menu_zoom: "Zoom in Treemap",
    menu_zoom_up: "Treemap Up One Level",
    menu_scan: "Scan This Folder Only",
    menu_copy_path: "Copy Path",
    menu_copy_name: "Copy Name",
    menu_properties: "Properties",
    menu_trash: "Move to Recycle Bin",

    treemap_up: "Up",
    treemap_reset: "Reset",

    empty_title: "Analyze Disk Space",
    empty_desc: "Pick a drive or folder above to scan, or right-click a folder in Explorer and choose “Analyze with RustTree”.",
    scanning_title: "Scanning disk…",
    scanning_desc: "Building directory hierarchy and calculating allocated sizes.",
    no_file_types: "No file type statistics",
    no_files_found: "No files found",
    no_matching_files: "No matching items",
    no_cleanup: "Nothing to clean up",
    disk_totals_tip: "Space not counted is mostly reserved by the system, restore points, or files you may not read",
    no_ext: "(no ext)",
    unnamed: "(unnamed)",
    zoomed_badge: "Zoomed",

    status_idle: "Ready",
    notice_copied: "Copied path to clipboard",
    notice_name_copied: "Copied name to clipboard",
    notice_protected: "Windows needs this item, so it cannot be deleted",
    notice_trash_busy: "Still moving items to the Recycle Bin",
    trash_confirm: "Move to Recycle Bin",
    notice_cancelled: "Scan cancelled",
    admin_mft_hint: "Elevate for MFT",
    admin_mft_tooltip: "Relaunch as Administrator to enable instant NTFS MFT scanning",
    ext_sidebar_title: "Extensions",
    ext_sidebar_empty: "No extensions",
};
