use cpui::{Appearance, Locale};
use rusttree_core::{FileCategory, ScanEngine, ScanPhase};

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

    pub fn format_search_matches(self, count: &str) -> String {
        match self {
            Lang::ZhTw => format!("搜尋結果 · {count} 筆"),
            Lang::En => format!("Search · {count} matches"),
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

    pub action_open: &'static str,
    pub action_open_tip: &'static str,
    pub action_copy: &'static str,
    pub action_copy_tip: &'static str,
    pub action_clear: &'static str,

    pub menu_zoom: &'static str,
    pub menu_zoom_up: &'static str,
    pub menu_expand: &'static str,
    pub menu_collapse: &'static str,
    pub menu_open_explorer: &'static str,
    pub menu_copy_path: &'static str,

    pub treemap_up: &'static str,
    pub treemap_reset: &'static str,

    pub empty_title: &'static str,
    pub empty_desc: &'static str,
    pub scanning_title: &'static str,
    pub scanning_desc: &'static str,
    pub no_file_types: &'static str,
    pub no_files_found: &'static str,
    pub no_matching_files: &'static str,
    pub no_ext: &'static str,
    pub unnamed: &'static str,
    pub zoomed_badge: &'static str,

    pub status_idle: &'static str,
    pub notice_copied: &'static str,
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

    action_open: "開啟",
    action_open_tip: "在檔案總管中開啟",
    action_copy: "複製",
    action_copy_tip: "複製完整路徑",
    action_clear: "清除",

    menu_zoom: "放大檢視",
    menu_zoom_up: "上一層",
    menu_expand: "展開",
    menu_collapse: "收合",
    menu_open_explorer: "在檔案總管中開啟",
    menu_copy_path: "複製路徑",

    treemap_up: "上一層",
    treemap_reset: "重設",

    empty_title: "分析硬碟空間分佈",
    empty_desc: "從上方選擇硬碟或資料夾開始掃描，也可以直接將資料夾拖曳到視窗中。",
    scanning_title: "正在掃描硬碟…",
    scanning_desc: "正在建立目錄結構並計算空間配置。",
    no_file_types: "尚無檔案類型統計",
    no_files_found: "找不到檔案",
    no_matching_files: "找不到符合的項目",
    no_ext: "（無副檔名）",
    unnamed: "（未命名）",
    zoomed_badge: "檢視中",

    status_idle: "就緒",
    notice_copied: "已複製路徑到剪貼簿",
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

    action_open: "Open",
    action_open_tip: "Reveal in File Explorer",
    action_copy: "Copy",
    action_copy_tip: "Copy full path to clipboard",
    action_clear: "Clear",

    menu_zoom: "Zoom in Treemap",
    menu_zoom_up: "Go Up",
    menu_expand: "Expand",
    menu_collapse: "Collapse",
    menu_open_explorer: "Open in Explorer",
    menu_copy_path: "Copy Path",

    treemap_up: "Up",
    treemap_reset: "Reset",

    empty_title: "Analyze Disk Space",
    empty_desc: "Pick a drive or folder above to scan, or drop a folder directly onto this window.",
    scanning_title: "Scanning disk…",
    scanning_desc: "Building directory hierarchy and calculating allocated sizes.",
    no_file_types: "No file type statistics",
    no_files_found: "No files found",
    no_matching_files: "No matching items",
    no_ext: "(no ext)",
    unnamed: "(unnamed)",
    zoomed_badge: "Zoomed",

    status_idle: "Ready",
    notice_copied: "Copied path to clipboard",
    notice_cancelled: "Scan cancelled",
    admin_mft_hint: "Elevate for MFT",
    admin_mft_tooltip: "Relaunch as Administrator to enable instant NTFS MFT scanning",
    ext_sidebar_title: "Extensions",
    ext_sidebar_empty: "No extensions",
};
