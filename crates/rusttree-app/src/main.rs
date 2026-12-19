#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod palette;
mod state;
mod toolbar;
mod tree_view;
mod treemap_view;

use cpui::{App, Appearance, IconName, Locale, Options, Ui};
use rusttree_core::{format_bytes, format_count};

use state::{AppState, ScanStatus};

struct RustTreeApp {
    state: AppState,
}

impl RustTreeApp {
    fn new() -> Self {
        Self {
            state: AppState::new(),
        }
    }
}

impl App for RustTreeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // Support dropping a folder directly onto the window to scan it.
        if let Some(dropped) = ui.dropped_files().first().cloned() {
            let target = if dropped.is_dir() {
                dropped
            } else {
                dropped.parent().map(|p| p.to_path_buf()).unwrap_or(dropped)
            };
            let target_str = target.to_string_lossy().into_owned();
            self.state.custom_folder = Some(target.clone());
            self.state.selected_target = target_str;
            let waker = ui.waker();
            self.state.start_scan(target, waker);
        }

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
    }
}

fn show_status_bar(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();
    let notice = state.active_notice().map(str::to_string);
    let mut toggle_lang = false;

    ui.row().w_fill().h(28).px(16).gap(12).children(|ui| {
        // Left: notice > live scan progress > scan error > hovered/selected path > idle.
        if let Some(msg) = notice {
            ui.text(msg)
                .text_sm()
                .text_color(theme.accent)
                .truncate()
                .w_fill();
        } else if let ScanStatus::Scanning {
            progress,
            started_at,
            target,
            ..
        } = &state.scan_status
        {
            let elapsed = started_at.elapsed().as_secs_f32();
            let line = if let Some(p) = progress {
                lang.format_scan_progress(
                    p.phase,
                    &format_count(p.files_scanned),
                    &format_count(p.dirs_scanned),
                    &format_bytes(p.bytes_scanned),
                    elapsed,
                )
            } else {
                lang.format_scanning_target(&target.display().to_string(), elapsed)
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
        } else if let Some(tree) = &state.tree {
            let focus_id = state.hovered_treemap_node.or(state.selected_node);
            if let Some(id) = focus_id
                && id.index() < tree.node_count()
            {
                let node = tree.node(id);
                let root_alloc = tree.node(tree.root).allocated_size.max(1) as f64;
                let pct = (node.allocated_size as f64 / root_alloc * 100.0).clamp(0.0, 100.0);
                ui.text(tree.full_path(id)).text_sm().muted().truncate();
                ui.text("·").text_sm().muted();
                ui.text(format_bytes(node.allocated_size))
                    .text_sm()
                    .font_medium()
                    .tabular_nums(true);
                ui.text(format_args!("({pct:.1}%)"))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
                ui.spacer();
            } else {
                let root_node = tree.node(tree.root);
                ui.text(tree.root_path.to_string_lossy())
                    .text_sm()
                    .muted()
                    .truncate();
                ui.text("·").text_sm().muted();
                ui.text(format_bytes(root_node.allocated_size))
                    .text_sm()
                    .font_medium()
                    .tabular_nums(true);
                ui.text("(100.0%)").text_sm().muted().tabular_nums(true);
                ui.spacer();
            }
        } else {
            ui.text(tr.status_idle).text_sm().muted().w_fill();
        }

        // Right: subtle engine indicator, quiet Windows admin hint, and 繁中 / EN toggle.
        if let Some(tree) = &state.tree {
            ui.text(lang.engine_label(tree.engine)).text_sm().muted();
        }

        if cfg!(windows) && !state.elevated {
            let elev_btn = ui
                .button(tr.admin_mft_hint)
                .ghost()
                .small()
                .icon(IconName::Shield)
                .response();
            ui.tooltip(&elev_btn, tr.admin_mft_tooltip);
            if elev_btn.clicked() && rusttree_core::try_relaunch_elevated() {
                std::process::exit(0);
            }
        }

        let lang_btn = ui.button(lang.switch_label()).ghost().small().response();
        ui.tooltip(&lang_btn, lang.switch_tooltip());
        if lang_btn.clicked() {
            toggle_lang = true;
        }
    });

    if toggle_lang {
        let next = state.toggle_lang();
        ui.set_locale(next.cpui_locale());
    }
}

fn main() -> Result<(), cpui::Error> {
    let no_elevate = std::env::args().any(|a| a == "--no-elevate");
    if cfg!(windows)
        && !no_elevate
        && !rusttree_core::is_elevated()
        && rusttree_core::try_relaunch_elevated()
    {
        return Ok(());
    }
    // User declined UAC or elevation failed: continue launching in standard mode.

    let options = Options::new("RustTree")
        .size(1280, 840)
        .min_size(880, 580)
        .centered()
        // The toolbar doubles as the title bar; see `toolbar::show_header`.
        .decorations(false)
        .appearance(Appearance::System)
        .locale(Locale::zh_tw())
        .themes(palette::light_theme(), palette::dark_theme());

    cpui::run(options, RustTreeApp::new())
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

        for (name, theme) in [
            ("empty", palette::light_theme()),
            ("light", palette::light_theme()),
            ("dark", palette::dark_theme()),
            ("filtered", palette::light_theme()),
        ] {
            if name == "light" {
                app.state.load_tree(tree.take().expect("loaded once"));
            }
            if name == "filtered" {
                app.state.toggle_highlighted_ext(0);
            }
            let mut canvas = Offscreen::new(w, h, 1.5).expect("offscreen target");
            let mut ctx = Context::new(theme);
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
