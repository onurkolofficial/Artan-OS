//! # Artan Calculator Application Bootstrap (`app.rs`)

use libartan::settings::AppSettings;
use libartan_ui::{ArtanApp, WindowConfig};

use crate::window::CalculatorWindow;

pub struct CalculatorApp;

impl CalculatorApp {
    pub fn run(_args: &str) -> i32 {
        let settings = AppSettings::load("artan.calculator");
        let win = CalculatorWindow::new(settings);
        ArtanApp::run(
            WindowConfig {
                app_id: "artan.calculator",
                title: "Calculator",
                width: 344,
                height: 446,
                min_width: 280,
                min_height: 360,
            },
            win,
        )
    }
}
