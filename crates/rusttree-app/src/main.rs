use cpui::{App, Options, Ui};

struct RustTreeApp;

impl App for RustTreeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().fill().p(24).children(|ui| {
            ui.heading("RustTree");
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    let options = Options::new("RustTree").size(1200, 800);
    cpui::run(options, RustTreeApp)
}
