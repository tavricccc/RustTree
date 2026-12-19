#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod filter;
mod flat_list;
mod i18n;
mod menu;
mod palette;
mod selection;
mod settings;
mod shell;
mod state;
mod toolbar;
mod tree_view;
mod treemap_view;

use std::path::PathBuf;

use cpui::{App, Bitmap, IconName, Options, Ui};
use rusttree_core::{format_bytes, format_count};

use i18n::Lang;
use settings::{Settings, SettingsFile};
use state::{AppState, ScanStatus};

struct RustTreeApp {
    state: AppState,
    /// Absent in tests, which must not touch the user's settings.
    settings: Option<SettingsFile>,
    /// Folder given on the command line, scanned as soon as the window is up.
    startup_scan: Option<PathBuf>,
}

impl RustTreeApp {
    fn new() -> Self {
        Self {
            state: AppState::new(),
            settings: None,
            startup_scan: None,
        }
    }
}

impl App for RustTreeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if let Some(path) = self.startup_scan.take() {
            let waker = ui.waker();
            self.state.scan_folder(path, waker);
        }
        self.state.poll_trash();
        actions::handle_keys(ui, &mut self.state);

        // Poll background scan progress/completion and active expand/collapse transitions.
        // Only request continuous repaints while actively scanning or animating (0% idle CPU).
        let scanning = self.state.poll_scan();
        let animating = self.state.tick_animations();
        if scanning || animating {
            ui.request_repaint();
        }

        let frame = palette::frame(&ui.theme());
        ui.column().fill().bg(frame).children(|ui| {
            // 1. Toolbar, which is also the title bar.
            toolbar::show_header(ui, &mut self.state);

            // 2. Data view above the treemap, or a single card before the first scan.
            let mut treemap_h = self.state.treemap_height;
            ui.column().fill().px(8).children(|ui| {
                if self.state.tree.is_none() {
                    tree_view::show_upper_panel(ui, &mut self.state);
                    return;
                }
                ui.resizable(&mut treemap_h)
                    .vertical()
                    .size_second()
                    .min(140)
                    .min_rest(180)
                    .first(|ui| {
                        tree_view::show_upper_panel(ui, &mut self.state);
                    })
                    .second(|ui| {
                        treemap_view::show_treemap_panel(ui, &mut self.state);
                    });
            });
            self.state.treemap_height = treemap_h;

            // 3. Minimal Bottom Status Bar (28px).
            show_status_bar(ui, &mut self.state);
        });

        actions::show_trash_dialog(ui, &mut self.state);
        if let Some(settings) = &mut self.settings {
            settings.sync(ui, &self.state);
        }
    }
}

fn show_status_bar(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();
    let notice = state.active_notice().map(str::to_string);

    ui.row().w_fill().h(28).px(16).gap(12).children(|ui| {
        // Left: notice > live scan progress > scan error > hovered/selected path > idle.
        if let Some(msg) = notice {
            ui.text(msg)
                .text_sm()
                .text_color(theme.accent)
                .truncate()
                .w_fill();
        } else if let ScanStatus::Scanning {
            progress, target, ..
        } = &state.scan_status
        {
            let line = if let Some(p) = progress {
                lang.format_scan_progress(
                    p.phase,
                    &format_count(p.files_scanned),
                    &format_count(p.dirs_scanned),
                    &format_bytes(p.bytes_scanned),
                )
            } else {
                lang.format_scanning_target(&target.display().to_string())
            };
            ui.text(line)
                .text_sm()
                .muted()
                .tabular_nums(true)
                .truncate()
                .w_fill();
        } else if let ScanStatus::Error(err) = &state.scan_status {
            ui.text(lang.format_scan_error(err))
                .text_sm()
                .text_color(theme.danger)
                .truncate()
                .w_fill();
        } else if let Some(tree) = &state.tree
            && state.selection.len() > 1
            && state.hovered_treemap_node.is_none()
        {
            let size = tree
                .outermost(state.selection.iter())
                .into_iter()
                .map(|id| tree.node(id).allocated_size)
                .sum();
            ui.text(lang.format_selected(state.selection.len(), &format_bytes(size)))
                .text_sm()
                .font_medium()
                .tabular_nums(true)
                .w_fill();
        } else if let Some(tree) = &state.tree {
            // The path field already shows where the selected item is.
            let hovered = state.hovered_treemap_node;
            if let Some(id) = hovered {
                ui.text(tree.full_path(id)).text_sm().muted().truncate();
                ui.text("·").text_sm().muted();
            }
            let id = hovered.or(state.selection.lead()).unwrap_or(tree.root);
            let size = tree.node(id).allocated_size;
            let whole = tree.node(tree.root).allocated_size.max(1);
            let pct = (size as f64 / whole as f64 * 100.0).clamp(0.0, 100.0);
            ui.text(format_bytes(size))
                .text_sm()
                .font_medium()
                .tabular_nums(true);
            ui.text(format_args!("({pct:.1}%)"))
                .text_sm()
                .muted()
                .tabular_nums(true);
            ui.spacer();
        } else {
            ui.text(tr.status_idle).text_sm().muted().w_fill();
        }

        // Right: what is lost without administrator rights, and the language.
        if cfg!(windows) && !state.elevated {
            let mut warning = theme;
            warning.foreground = theme.warning;
            let restart = ui.with_theme(warning, |ui| {
                ui.button(tr.admin_tip)
                    .ghost()
                    .small()
                    .icon(IconName::Warning)
                    .icon_only()
                    .tooltip(tr.admin_tip)
                    .clicked()
            });
            if restart {
                let open = state.tree.is_some() || state.is_scanning();
                let folder = open.then(|| PathBuf::from(&state.selected_target));
                if rusttree_core::try_relaunch_elevated(folder.as_deref()) {
                    std::process::exit(0);
                }
            }
        }

        show_language_menu(ui, state);
    });
}

fn show_language_menu(ui: &mut Ui<'_>, state: &mut AppState) {
    let label = state.lang.tr().language;
    let button = ui
        .button(label)
        .ghost()
        .small()
        .icon(IconName::Globe)
        .icon_only()
        .tooltip(label)
        .response();
    ui.with_theme(palette::menu_theme(ui.theme()), |ui| {
        ui.dropdown_menu(&button).children(|ui| {
            for lang in Lang::ALL {
                let item = ui.menu_item(lang.name()).checked(lang == state.lang);
                if item.clicked() {
                    state.lang = lang;
                    ui.set_locale(lang.cpui_locale());
                }
            }
        });
    });
}

/// The folder to scan from the command line, as the Explorer menu passes it.
fn folder_argument(args: impl Iterator<Item = String>) -> Option<PathBuf> {
    let arg = args.into_iter().find(|arg| !arg.starts_with("--"))?;
    state::parse_path(&arg)
}

fn main() -> Result<(), cpui::Error> {
    let no_elevate = std::env::args().any(|a| a == "--no-elevate");
    if cfg!(windows)
        && !no_elevate
        && !rusttree_core::is_elevated()
        && rusttree_core::try_relaunch_elevated(None)
    {
        return Ok(());
    }
    // User declined UAC or elevation failed: continue launching in standard mode.

    let settings_file = SettingsFile::open();
    let settings = settings_file
        .as_ref()
        .map_or_else(Settings::default, |file| file.saved().clone());
    let mut app = RustTreeApp::new();
    app.state.apply_settings(&settings);
    app.settings = settings_file;
    app.startup_scan = folder_argument(std::env::args().skip(1));

    let icon = Bitmap::from_rgba(64, 64, include_bytes!("../assets/icon-64.rgba").to_vec());
    let mut options = Options::new("RustTree")
        .size(settings.window.0, settings.window.1)
        .min_size(880, 580)
        .maximized(settings.maximized)
        .centered()
        // The toolbar doubles as the title bar; see `toolbar::show_header`.
        .decorations(false)
        .appearance(settings.appearance)
        .locale(settings.lang.cpui_locale())
        .themes(palette::light_theme(), palette::dark_theme());
    if let Some(icon) = icon {
        options = options.icon(icon);
    }

    cpui::run(options, app)
}

#[cfg(test)]
mod title_bar_tests {
    use super::*;
    use cpui::{Context, FrameOutput, Offscreen};

    /// Puts the pointer `from_right` pixels from the window's right edge, on the title bar,
    /// and holds the button down there.
    fn press(app: &mut RustTreeApp, width: f32, from_right: f32) -> (Context, Offscreen) {
        let mut canvas = Offscreen::new(width, 580.0, 1.0).expect("offscreen target");
        let mut ctx = Context::new(palette::light_theme());
        ctx.frame(&mut canvas, app);
        ctx.input.pointer = Some((width - from_right, 23.0));
        ctx.frame(&mut canvas, app);
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut canvas, app);
        ctx.input.pressed = false;
        (ctx, canvas)
    }

    fn click(app: &mut RustTreeApp, width: f32, from_right: f32) -> FrameOutput {
        let (mut ctx, mut canvas) = press(app, width, from_right);
        ctx.input.down = false;
        ctx.input.released = true;
        ctx.frame(&mut canvas, app)
    }

    /// Moves the held pointer without ever releasing it, so no button is clicked.
    fn drags_window(app: &mut RustTreeApp, width: f32, from_right: f32) -> bool {
        let (mut ctx, mut canvas) = press(app, width, from_right);
        ctx.input.pointer = Some((width - from_right, 43.0));
        ctx.frame(&mut canvas, app).drag_window
    }

    #[test]
    fn window_buttons_work_at_every_width() {
        let app = &mut RustTreeApp::new();
        for width in [880.0, 1280.0, 2560.0] {
            assert!(click(app, width, 22.0).request_close, "close at {width}");
            let maximize = click(app, width, 56.0).window_maximized;
            assert_eq!(maximize, Some(true), "maximize at {width}");
            assert!(
                click(app, width, 90.0).minimize_window,
                "minimize at {width}"
            );

            let (ctx, _) = press(app, width, 56.0);
            assert!(ctx.maximize_button().is_some(), "snap layouts at {width}");
        }
    }

    #[test]
    fn empty_title_bar_space_drags_the_window() {
        let app = &mut RustTreeApp::new();
        for width in [880.0, 1280.0] {
            let step = 16;
            let probes = (8..width as usize).step_by(step);
            let room = step
                * probes
                    .filter(|&x| drags_window(app, width, x as f32))
                    .count();
            assert!(room >= 64, "only {room}px to drag at {width}");
            assert!(!drags_window(app, width, 22.0), "close button drags");
        }
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use cpui::{Context, Key, Offscreen, Shortcut};
    use rusttree_core::{NodeId, ScanOptions, scan_path};
    use selection::SelectMode;
    use state::{AppTab, ScanOutput};

    const SIZE: (f32, f32) = (1280.0, 840.0);

    struct Driver {
        app: RustTreeApp,
        ctx: Context,
        canvas: Offscreen,
    }

    impl Driver {
        /// The app showing a scan of its own source folder.
        fn new() -> Self {
            let mut app = RustTreeApp::new();
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let tree = scan_path(folder, ScanOptions::default(), |_| {}).expect("scan");
            app.state.load_scan(ScanOutput::new(tree));
            let mut driver = Self {
                app,
                ctx: Context::new(palette::light_theme()),
                canvas: Offscreen::new(SIZE.0, SIZE.1, 1.0).expect("offscreen target"),
            };
            driver.frame();
            driver.frame();
            driver
        }

        fn frame(&mut self) -> cpui::FrameOutput {
            self.ctx.frame(&mut self.canvas, &mut self.app)
        }

        fn press(&mut self, shortcut: Shortcut) -> cpui::FrameOutput {
            self.ctx.input.push_shortcut(shortcut);
            let out = self.frame();
            self.frame();
            out
        }

        /// Clicks the middle of row `row` of the tree table.
        fn click_row(&mut self, row: usize, shift: bool, ctrl: bool) {
            self.ctx.input.pointer = Some((300.0, 46.0 + 36.0 + 34.0 + 30.0 * row as f32 + 15.0));
            self.frame();
            (self.ctx.input.pressed, self.ctx.input.down) = (true, true);
            self.frame();
            self.ctx.input.down = false;
            self.ctx.input.released = true;
            (self.ctx.input.shift, self.ctx.input.command) = (shift, ctrl);
            self.frame();
            (self.ctx.input.shift, self.ctx.input.command) = (false, false);
            self.frame();
        }

        fn row(&self, row: usize) -> NodeId {
            self.app.state.visible_rows[row].node_id
        }
    }

    #[test]
    fn rows_select_with_shift_and_ctrl() {
        let mut d = Driver::new();
        assert!(d.app.state.visible_rows.len() >= 3);
        d.click_row(1, false, false);
        assert_eq!(d.app.state.selection.single(), Some(d.row(1)));
        d.click_row(2, false, true);
        assert_eq!(d.app.state.selection.len(), 2);
        d.click_row(1, false, true);
        assert_eq!(d.app.state.selection.single(), Some(d.row(2)));
        d.click_row(1, true, false);
        assert_eq!(d.app.state.selection.len(), 1);
        d.click_row(2, true, false);
        assert_eq!(d.app.state.selection.len(), 2);
    }

    #[test]
    fn keyboard_moves_opens_and_copies() {
        let mut d = Driver::new();
        let src = d
            .app
            .state
            .visible_rows
            .iter()
            .position(|row| row.has_children && row.depth == 1)
            .expect("the source folder");
        for _ in 0..src {
            d.press(Shortcut::new(Key::Down));
        }
        assert_eq!(d.app.state.selection.single(), Some(d.row(src)));

        let closed = d.app.state.visible_rows.len();
        d.press(Shortcut::new(Key::Right));
        assert!(d.app.state.visible_rows.len() > closed);
        d.press(Shortcut::new(Key::Right));
        assert_eq!(d.app.state.selection.single(), Some(d.row(src + 1)));
        d.press(Shortcut::new(Key::Left));
        assert_eq!(d.app.state.selection.single(), Some(d.row(src)));

        let copied = d.press(Shortcut::command('c')).clipboard;
        assert!(copied.is_some_and(|text| text.ends_with("src")));
    }

    #[test]
    fn delete_asks_first_and_never_for_protected_items() {
        let mut d = Driver::new();
        d.press(Shortcut::new(Key::Delete));
        assert!(
            d.app.state.trash_request.is_empty(),
            "the scanned folder stays"
        );

        let item = d.row(1);
        d.app
            .state
            .selection
            .click(item, SelectMode::Only, Vec::new);
        d.press(Shortcut::new(Key::Delete));
        assert_eq!(d.app.state.trash_request, [item]);
        assert!(
            !d.app.state.is_trashing(),
            "nothing moves before the answer"
        );
        // The dialog holds the keyboard.
        d.press(Shortcut::new(Key::Down));
        assert_eq!(d.app.state.selection.single(), Some(item));
        d.press(Shortcut::new(Key::Escape));
        assert!(!d.app.state.is_trashing());
    }

    #[test]
    fn typing_in_the_search_field_leaves_the_selection_alone() {
        let mut d = Driver::new();
        let before = d.app.state.selection.lead();
        d.press(Shortcut::command('f'));
        d.ctx.input.text.push_str("rs");
        d.frame();
        d.frame();
        assert_eq!(d.app.state.search_query, "rs");
        assert!(d.app.state.search_results.total > 3);
        d.press(Shortcut::new(Key::Delete));
        d.press(Shortcut::command('a'));
        assert_eq!(d.app.state.selection.lead(), before);
        assert!(d.app.state.trash_request.is_empty());
    }

    /// Clicks the path field.
    fn click_path(d: &mut Driver) {
        d.ctx.input.pointer = Some((600.0, 46.0 + 18.0));
        d.frame();
        (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
        d.frame();
        (d.ctx.input.pressed, d.ctx.input.down) = (false, false);
        d.ctx.input.released = true;
        d.frame();
        d.ctx.input.released = false;
        d.frame();
    }

    #[test]
    fn the_path_field_copies_and_goes_to_a_path() {
        let mut d = Driver::new();
        let root = d.app.state.shown_path();
        click_path(&mut d);
        let copied = d.press(Shortcut::command('c')).clipboard;
        assert_eq!(copied.as_deref(), Some(root.as_str()));

        // Typing replaces the selected path.
        let file = std::path::Path::new(&root).join("src").join("main.rs");
        d.ctx.input.text.push_str(&file.to_string_lossy());
        d.frame();
        d.press(Shortcut::new(Key::Enter));
        let state = &d.app.state;
        let tree = state.tree.as_ref().unwrap();
        let id = state.selection.single().unwrap();
        assert_eq!(tree.name(id), "main.rs");
        assert!(state.visible_rows.iter().any(|row| row.node_id == id));
        assert!(!state.is_scanning(), "already in this scan");

        // A path that does not exist changes nothing but says so.
        click_path(&mut d);
        d.press(Shortcut::command('a'));
        d.ctx.input.text.push_str(r"Q:\no\such folder");
        d.frame();
        d.press(Shortcut::new(Key::Enter));
        assert_eq!(d.app.state.selection.single(), Some(id));
        assert!(!d.app.state.is_scanning());
        assert!(d.app.state.status_notice.is_some());

        // Left without Enter, the field shows the selected item again.
        d.click_row(0, false, false);
        assert_eq!(d.app.state.path_input, root);
    }

    #[test]
    fn the_list_the_path_and_the_treemap_stay_together() {
        let mut d = Driver::new();
        let root = d.row(0);
        let at = |d: &Driver, dir: bool| {
            let tree = d.app.state.tree.as_ref().unwrap();
            let rows = &d.app.state.visible_rows;
            rows.iter()
                .position(|row| row.depth == 1 && tree.node(row.node_id).is_dir == dir)
                .unwrap()
        };
        let (folder_row, file_row) = (at(&d, true), at(&d, false));
        let (folder, file) = (d.row(folder_row), d.row(file_row));
        let path = |d: &Driver, id| d.app.state.tree.as_ref().unwrap().full_path(id);

        d.click_row(folder_row, false, false);
        assert_eq!(d.app.state.treemap_root, Some(folder));
        assert_eq!(d.app.state.path_input, path(&d, folder));
        d.click_row(file_row, false, false);
        assert_eq!(d.app.state.treemap_root, Some(root));
        assert_eq!(d.app.state.path_input, path(&d, file));

        // Several items: the treemap stays, and the path is the folder it shows.
        d.click_row(folder_row, false, true);
        assert_eq!(d.app.state.selection.len(), 2);
        assert_eq!(d.app.state.treemap_root, Some(root));
        assert_eq!(d.app.state.path_input, path(&d, root));

        // A click in the treemap leaves it in place and finds the item in the tree.
        let deep = |r: &&rusttree_core::TreemapRect| {
            let tree = d.app.state.tree.as_ref().unwrap();
            r.other_count == 0
                && !r.is_container
                && r.w > 4.0
                && r.h > 4.0
                && tree.node(r.node_id).parent != root
        };
        let tile = d.app.state.treemap_layout.rects.iter().find(deep);
        let tile = tile.expect("a tile inside a folder").node_id;
        let mut pointer = None;
        'search: for y in (460..800).step_by(3) {
            for x in (16..1260).step_by(6) {
                d.ctx.input.pointer = Some((x as f32, y as f32));
                d.frame();
                if d.app.state.hovered_treemap_node == Some(tile) {
                    pointer = d.ctx.input.pointer;
                    break 'search;
                }
            }
        }
        assert!(pointer.is_some());
        (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
        d.frame();
        (d.ctx.input.pressed, d.ctx.input.down) = (false, false);
        d.ctx.input.released = true;
        d.frame();
        d.frame();
        let state = &d.app.state;
        assert_eq!(state.selection.single(), Some(tile));
        assert_eq!(state.treemap_root, Some(root));
        assert!(state.visible_rows.iter().any(|row| row.node_id == tile));
    }

    #[test]
    fn the_globe_lists_the_languages() {
        let mut d = Driver::new();
        assert_eq!(d.app.state.lang, Lang::ZhTw);
        let click = |d: &mut Driver, x: f32, y: f32| {
            d.ctx.input.pointer = Some((x, y));
            d.frame();
            (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
            d.frame();
            (d.ctx.input.pressed, d.ctx.input.down) = (false, false);
            d.ctx.input.released = true;
            d.frame();
            d.ctx.input.released = false;
            d.frame();
        };
        click(&mut d, SIZE.0 - 30.0, SIZE.1 - 14.0);
        assert_eq!(d.app.state.lang, Lang::ZhTw, "opening changes nothing");
        // The last of the list, right above the button.
        click(&mut d, SIZE.0 - 120.0, SIZE.1 - 47.0);
        assert_eq!(d.app.state.lang, Lang::En);
    }

    #[test]
    fn up_leads_back_to_the_scanned_folder() {
        let mut d = Driver::new();
        let root = d.row(0);
        assert!(!d.app.state.can_go_up());
        let src = std::path::Path::new(&d.app.state.shown_path()).join("src");
        click_path(&mut d);
        d.ctx.input.text.push_str(&src.to_string_lossy());
        d.frame();
        d.press(Shortcut::new(Key::Enter));
        assert_ne!(d.app.state.treemap_root, Some(root));

        d.ctx.input.pointer = Some((22.0, 46.0 + 18.0));
        d.frame();
        (d.ctx.input.pressed, d.ctx.input.down) = (true, true);
        d.frame();
        (d.ctx.input.pressed, d.ctx.input.down) = (false, false);
        d.ctx.input.released = true;
        d.frame();
        assert_eq!(d.app.state.selection.single(), Some(root));
        assert_eq!(d.app.state.treemap_root, Some(root));
        assert!(!d.app.state.can_go_up());
    }

    #[test]
    fn every_view_draws() {
        let mut d = Driver::new();
        for tab in [AppTab::FileTypes, AppTab::Largest, AppTab::Cleanup] {
            d.app.state.active_tab = tab;
            d.frame();
            d.frame();
        }
    }

    #[test]
    fn explorer_arguments_become_folders() {
        let parse = |args: &[&str]| folder_argument(args.iter().map(|s| s.to_string()));
        assert_eq!(parse(&["--no-elevate"]), None);
        assert_eq!(parse(&["--no-elevate", "C:\""]), Some("C:\\".into()));
        assert_eq!(parse(&["C:\\\""]), Some("C:\\".into()));
        assert_eq!(parse(&[r"D:\my files"]), Some(r"D:\my files".into()));
    }
}

#[cfg(test)]
mod preview {
    use super::*;
    use cpui::{Context, Offscreen};
    use std::io::Write;
    use std::time::{Duration, Instant};

    /// Renders the real interface to `<RUSTTREE_PREVIEW_OUT>/{empty,light,dark,filtered}.bmp` without a window:
    /// `cargo test --release -p rusttree-app preview -- --ignored`
    #[test]
    #[ignore = "writes images for visual review"]
    fn render_preview() {
        let target = std::env::var("RUSTTREE_PREVIEW_PATH").expect("folder to scan");
        let out = std::env::var("RUSTTREE_PREVIEW_OUT").expect("output folder");
        let size = std::env::var("RUSTTREE_PREVIEW_SIZE").unwrap_or_else(|_| "1280x840".into());
        let (w, h) = size.split_once('x').expect("WxH");
        let (w, h): (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());

        let options = rusttree_core::ScanOptions {
            prefer_mft: true,
            cancel: Default::default(),
        };
        let tree = rusttree_core::scan_path(target.as_ref(), options, |_| {}).expect("scan");
        let mut app = RustTreeApp::new();
        let mut tree = Some(tree);
        let lang = std::env::var("RUSTTREE_PREVIEW_LANG").unwrap_or_default();
        let lang = Lang::ALL.into_iter().find(|known| known.code() == lang);
        app.state.lang = lang.unwrap_or_default();
        app.state.custom_folder = Some(target.clone().into());
        app.state.selected_target = target;

        for (name, theme) in [
            ("empty", palette::light_theme()),
            ("light", palette::light_theme()),
            ("dark", palette::dark_theme()),
            ("menu", palette::light_theme()),
            ("menu_dark", palette::dark_theme()),
            ("dialog", palette::light_theme()),
            ("filter", palette::light_theme()),
            ("cleanup", palette::light_theme()),
            ("language", palette::light_theme()),
            ("filtered", palette::light_theme()),
        ] {
            match name {
                "light" => app
                    .state
                    .load_scan(state::ScanOutput::new(tree.take().expect("loaded once"))),
                "filter" => {
                    app.state.limits.min_size = Some(filter::MinSize::Mb100);
                    app.state.update_search();
                }
                "cleanup" => {
                    app.state.clear_search();
                    app.state.active_tab = state::AppTab::Cleanup;
                }
                "filtered" => {
                    app.state.active_tab = state::AppTab::Tree;
                    app.state.toggle_highlighted_ext(0);
                }
                _ => {}
            }
            // Only one image needs the hint about missing rights.
            app.state.elevated = name != "empty";
            let mut canvas = Offscreen::new(w, h, 1.5).expect("offscreen target");
            let mut ctx = Context::new(theme);
            ctx.set_locale(app.state.lang.cpui_locale());
            let started = Instant::now();
            for _ in 0..4 {
                ctx.frame(&mut canvas, &mut app);
            }
            println!(
                "{name}: {} tiles, {:?} for 4 frames",
                app.state.treemap_layout.rects.len(),
                started.elapsed()
            );
            assert!(started.elapsed() < Duration::from_secs(10));
            match name {
                "menu" | "menu_dark" => {
                    ctx.input.pointer = Some((320.0, 190.0));
                    ctx.frame(&mut canvas, &mut app);
                    ctx.input.secondary = true;
                }
                "language" => {
                    ctx.input.pointer = Some((w - 30.0, h - 14.0));
                    ctx.frame(&mut canvas, &mut app);
                    (ctx.input.pressed, ctx.input.down) = (true, true);
                    ctx.frame(&mut canvas, &mut app);
                    (ctx.input.pressed, ctx.input.down) = (false, false);
                    ctx.input.released = true;
                }
                "dialog" => ctx
                    .input
                    .push_shortcut(cpui::Shortcut::new(cpui::Key::Delete)),
                "filter" => {
                    app.state.focus_search = true;
                    ctx.frame(&mut canvas, &mut app);
                    ctx.input.push_key(cpui::Key::Tab);
                    ctx.frame(&mut canvas, &mut app);
                    ctx.input.push_key(cpui::Key::Enter);
                }
                _ => {}
            }
            // Long enough for menus and dialogs to finish fading in.
            for _ in 0..30 {
                ctx.frame(&mut canvas, &mut app);
                std::thread::sleep(Duration::from_millis(10));
            }
            write_bmp(&format!("{out}/{name}.bmp"), canvas.snapshot());
        }
    }

    fn write_bmp(path: &str, shot: &cpui::Snapshot) {
        let bytes = (shot.pixels.len() * 4) as u32;
        let mut file = std::io::BufWriter::new(std::fs::File::create(path).expect("create image"));
        let mut header = b"BM".to_vec();
        for v in [54 + bytes, 0, 54, 40, shot.width] {
            header.extend(v.to_le_bytes());
        }
        // A negative height stores rows top-down, as the snapshot does.
        header.extend((-(shot.height as i32)).to_le_bytes());
        header.extend([1, 0, 32, 0]);
        for v in [0, bytes, 0, 0, 0, 0] {
            header.extend(v.to_le_bytes());
        }
        file.write_all(&header).expect("write header");
        for pixel in &shot.pixels {
            file.write_all(&pixel.to_le_bytes()).expect("write pixels");
        }
    }
}
