//! Ember+ viewer: browse Ember+ provider trees, read/write parameters, and
//! control matrices including their inline / base-path parameters.
//!
//! Usage: `ember-viewer [host[:port] [path]]`  (default port 9000; `path` e.g. `1.3` is opened on connect)

use std::sync::{Arc, Mutex};

use eframe::egui;
use ember_viewer::client::Client;
use ember_viewer::model::{Shared, parse_path};
use ember_viewer::ui::EmberApp;

fn main() -> eframe::Result {
    let arg = std::env::args().nth(1);
    let (host, port, autoconnect) = match arg.as_deref() {
        Some(a) => match a.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().unwrap_or(9000), true),
            None => (a.to_string(), 9000, true),
        },
        None => ("127.0.0.1".to_string(), 9000, false),
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("failed to start tokio runtime");

    let shared = Arc::new(Mutex::new(Shared::default()));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ember+ Viewer")
            .with_inner_size([1280.0, 820.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Ember+ Viewer",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let client = Client::spawn(
                rt.handle(),
                shared.clone(),
                Arc::new(move || ctx.request_repaint()),
            );
            // Keep the runtime alive for the lifetime of the app.
            let mut app = EmberApp::new(shared, client, host, port, autoconnect);
            if let Some(p) = std::env::args().nth(2).and_then(|p| parse_path(&p)) {
                app = app.open_on_connect(p);
            }
            Ok(Box::new(AppWithRuntime { _rt: rt, app }))
        }),
    )
}

struct AppWithRuntime {
    _rt: tokio::runtime::Runtime,
    app: EmberApp,
}

impl eframe::App for AppWithRuntime {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }
}
