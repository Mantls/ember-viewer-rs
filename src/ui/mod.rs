//! egui front end.

mod config;
mod details;
mod matrix;
mod range_store;
mod widgets;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText, collapsing_header::CollapsingState};

use crate::client::{Client, Request};
use crate::ember::glow::Path;
use crate::model::{
    ConnState, ElementKind, LogLevel, Shared, Tree, TreeElement, parse_path, path_to_string,
};

pub use matrix::MatrixUi;

/// Per-frame context handed to the view functions.
pub(crate) struct Ctx<'a> {
    pub tree: &'a mut Tree,
    pub client: &'a Client,
    pub st: &'a mut UiState,
}

impl Ctx<'_> {
    /// Send a getDirectory for `path` unless one was already sent in this session.
    pub fn request_dir(&mut self, path: &[u32]) {
        if self.tree.mark_dir_requested(path) {
            self.client.send(Request::GetDirectory(path.to_vec()));
        }
    }

    /// Drop all cached data below `path` and fetch it again (empty path = whole tree).
    /// Expanded nodes below it are re-requested as they reappear.
    pub fn clear_and_reload(&mut self, path: &[u32]) {
        self.tree.clear_subtree(path);
        self.tree.mark_dir_requested(path);
        self.client.send(Request::GetDirectory(path.to_vec()));
    }

    /// Force a (re-)request of `path`.
    pub fn refresh(&mut self, path: &[u32]) {
        self.tree.mark_dir_requested(path);
        self.client.send(Request::GetDirectory(path.to_vec()));
    }

    pub fn set_value(&mut self, path: &[u32], v: crate::ember::glow::Value) {
        if let Some(e) = self.tree.get_mut(path) {
            // Optimistic update; the provider will echo the authoritative value.
            e.param.value = Some(v.clone());
        }
        self.client.send(Request::SetValue(path.to_vec(), v));
    }
}

/// User-defined slider range for a numeric parameter (raw value units).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct RangeOverride {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
}

impl RangeOverride {
    pub fn is_active(&self) -> bool {
        self.min.is_some() || self.max.is_some() || self.step.is_some()
    }
}

#[derive(Default)]
pub(crate) struct UiState {
    pub selected: Option<Path>,
    /// Text edit buffers keyed by parameter path (only used while the field has focus).
    pub edit: HashMap<Path, String>,
    pub matrix: HashMap<Path, MatrixUi>,
    pub invoke_args: HashMap<Path, Vec<String>>,
    pub scroll_to_selected: bool,
    /// User overrides of slider min/max/step, keyed by parameter path.
    pub ranges: HashMap<Path, RangeOverride>,
}

pub struct EmberApp {
    shared: Arc<Mutex<Shared>>,
    client: Client,
    st: UiState,
    host: String,
    port: String,
    goto: String,
    show_log: bool,
    session: u64,
    tree_filter: String,
    pending_open: Option<Path>,
    /// Saved slider ranges of all providers.
    range_store: range_store::RangeStore,
    /// `host:port` of the current session, the key for saved ranges.
    provider: Option<String>,
    /// Last / recent connections, reopened on start.
    connections: config::ConnectionStore,
    /// Session whose successful connection was already added to the recent list.
    recorded_session: u64,
}

impl EmberApp {
    /// `cli`: provider given on the command line. Without one, the connection that was
    /// open when the app last closed is reopened.
    pub fn new(shared: Arc<Mutex<Shared>>, client: Client, cli: Option<(String, u16)>) -> Self {
        let mut connections = config::ConnectionStore::load();
        let reopen = cli
            .clone()
            .or_else(|| connections.last.clone().filter(|_| connections.open));
        let (host, port) = reopen
            .clone()
            .or_else(|| connections.last.clone())
            .unwrap_or_else(|| ("127.0.0.1".to_string(), 9000));
        if let Some((h, p)) = reopen {
            connections.opened(&h, p);
            let _ = connections.save();
            client.send(Request::Connect { host: h, port: p });
        }
        EmberApp {
            shared,
            client,
            st: UiState::default(),
            host,
            port: port.to_string(),
            goto: String::new(),
            show_log: true,
            session: 0,
            tree_filter: String::new(),
            pending_open: None,
            range_store: range_store::RangeStore::load(),
            provider: None,
            connections,
            recorded_session: 0,
        }
    }

    /// Expand and select `path` once the connection's root directory has arrived.
    pub fn open_on_connect(mut self, path: Path) -> Self {
        self.pending_open = Some(path).filter(|p| !p.is_empty());
        self
    }
}

impl eframe::App for EmberApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let shared = self.shared.clone();
        let mut guard = shared.lock().unwrap();
        let s = &mut *guard;

        if s.session != self.session {
            self.session = s.session;
            // Per-connection state is reset; slider ranges come from the store.
            if let ConnState::Connecting(t) | ConnState::Connected(t) = &s.state {
                self.provider = Some(t.clone());
            }
            let ranges = self
                .provider
                .as_deref()
                .map(|p| self.range_store.get(p))
                .unwrap_or_default();
            self.st = UiState {
                ranges,
                ..Default::default()
            };
        }

        let mut connect = None;
        let mut disconnect = false;

        // ---- top bar -------------------------------------------------------
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Host");
                let h = ui.add(egui::TextEdit::singleline(&mut self.host).desired_width(160.0));
                ui.add_enabled_ui(!self.connections.recent.is_empty(), |ui| {
                    ui.menu_button("⏷", |ui| {
                        ui.label(RichText::new("Recent connections").weak());
                        let mut clear = false;
                        for (rh, rp) in &self.connections.recent {
                            if ui.button(format!("{rh}:{rp}")).clicked() {
                                self.host = rh.clone();
                                self.port = rp.to_string();
                                connect = Some((rh.clone(), *rp));
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Clear list").clicked() {
                            clear = true;
                            ui.close();
                        }
                        if clear {
                            self.connections.recent.clear();
                            let _ = self.connections.save();
                        }
                    })
                    .response
                    .on_hover_text("Recent connections");
                });
                ui.label("Port");
                let p = ui.add(egui::TextEdit::singleline(&mut self.port).desired_width(60.0));
                let enter = (h.lost_focus() || p.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let connected = matches!(s.state, ConnState::Connected(_) | ConnState::Connecting(_));
                if ui.button(if connected { "Reconnect" } else { "Connect" }).clicked() || enter {
                    connect = self.port.trim().parse::<u16>().ok().map(|p| (self.host.trim().to_string(), p));
                }
                if ui.add_enabled(connected, egui::Button::new("Disconnect")).clicked() {
                    disconnect = true;
                }
                ui.separator();
                let (txt, col) = match &s.state {
                    ConnState::Disconnected => ("⏺ Disconnected".to_string(), Color32::GRAY),
                    ConnState::Connecting(t) => (format!("⏺ Connecting to {t}…"), Color32::from_rgb(230, 180, 40)),
                    ConnState::Connected(t) => (format!("⏺ Connected to {t}"), Color32::from_rgb(60, 200, 90)),
                    ConnState::Error(e) => (format!("⏺ {e}"), Color32::from_rgb(230, 70, 60)),
                };
                ui.label(RichText::new(txt).color(col));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.toggle_value(&mut self.show_log, "Log");
                    ui.checkbox(&mut s.use_qualified, "Qualified requests")
                        .on_hover_text("Address elements with QualifiedNode/Parameter/Matrix (Glow ≥ 2.10).\nDisable for providers that only accept nested requests.");
                });
            });
            ui.add_space(2.0);
        });

        // ---- log -----------------------------------------------------------
        if self.show_log {
            egui::Panel::bottom("log")
                .resizable(true)
                .default_size(140.0)
                .min_size(60.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong("Log");
                        if ui.small_button("Clear").clicked() {
                            s.log.clear();
                        }
                    });
                    let start = s.log.front().map(|e| e.time);
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .stick_to_bottom(true)
                        .show_rows(
                            ui,
                            ui.text_style_height(&egui::TextStyle::Monospace),
                            s.log.len(),
                            |ui, range| {
                                for e in s.log.range(range) {
                                    let t = start
                                        .map(|s| e.time.duration_since(s).as_secs_f32())
                                        .unwrap_or(0.0);
                                    let (tag, col) = match e.level {
                                        LogLevel::Info => ("   ", ui.visuals().text_color()),
                                        LogLevel::Tx => ("TX ", Color32::from_rgb(90, 160, 240)),
                                        LogLevel::Rx => ("RX ", Color32::from_rgb(90, 200, 120)),
                                        LogLevel::Error => ("ERR", Color32::from_rgb(240, 90, 80)),
                                    };
                                    ui.label(
                                        RichText::new(format!("{t:9.3} {tag} {}", e.text))
                                            .monospace()
                                            .color(col),
                                    );
                                }
                            },
                        );
                });
        }

        let mut ctx = Ctx {
            tree: &mut s.tree,
            client: &self.client,
            st: &mut self.st,
        };
        if ctx.tree.root_received
            && let Some(p) = self.pending_open.take()
        {
            open_path(ui.ctx(), &mut ctx, &p);
        }

        // ---- tree ----------------------------------------------------------
        egui::Panel::left("tree")
            .resizable(true)
            .default_size(340.0)
            .min_size(180.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.strong("Tree");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("🗑")
                            .on_hover_text("Clear tree: drop all cached elements and reload")
                            .clicked()
                        {
                            ctx.clear_and_reload(&[]);
                        }
                        if ui.small_button("⟳").on_hover_text("Refresh root").clicked() {
                            ctx.refresh(&[]);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Go to");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.goto)
                            .hint_text("path e.g. 1.2.3")
                            .desired_width(f32::INFINITY),
                    );
                    if r.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && let Some(p) = parse_path(&self.goto).filter(|p| !p.is_empty())
                    {
                        open_path(ui.ctx(), &mut ctx, &p);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Filter");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.tree_filter)
                            .hint_text("identifier (loaded elements)")
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.separator();
                egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                    if ctx.tree.root_children.is_empty() {
                        dir_status(ui, &mut ctx, &[]);
                    }
                    if self.tree_filter.trim().is_empty() {
                        tree_view(ui, &mut ctx, &[]);
                    } else {
                        filtered_view(ui, &mut ctx, &self.tree_filter.to_lowercase());
                    }
                });
            });

        // ---- details -------------------------------------------------------
        egui::CentralPanel::default_margins().show(ui, |ui| match ctx.st.selected.clone() {
            Some(p) => details::details(ui, &mut ctx, &p),
            None => {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new("Select an element in the tree").weak());
                });
            }
        });

        // Persist connection state: reopened on the next start unless disconnected.
        let mut conn_changed = false;
        if let Some((h, p)) = &connect {
            self.connections.opened(h, *p);
            conn_changed = true;
        }
        if disconnect {
            self.connections.closed();
            conn_changed = true;
        }
        if let ConnState::Connected(t) = &s.state
            && self.recorded_session != s.session
        {
            self.recorded_session = s.session;
            if let Some((h, p)) = t
                .rsplit_once(':')
                .and_then(|(h, p)| Some((h, p.parse().ok()?)))
            {
                self.connections.add_recent(h, p);
                conn_changed = true;
            }
        }
        if conn_changed && let Err(e) = self.connections.save() {
            let file = self
                .connections
                .file()
                .map(|f| f.display().to_string())
                .unwrap_or_default();
            s.log(
                LogLevel::Error,
                format!("saving connections to {file} failed: {e}"),
            );
        }

        // Persist slider range changes.
        if let Some(p) = &self.provider
            && self.range_store.set(p, &self.st.ranges)
            && let Err(e) = self.range_store.save()
        {
            let file = self
                .range_store
                .file()
                .map(|f| f.display().to_string())
                .unwrap_or_default();
            s.log(
                LogLevel::Error,
                format!("saving slider ranges to {file} failed: {e}"),
            );
        }

        drop(guard);
        if let Some((host, port)) = connect {
            self.client.send(Request::Connect { host, port });
        }
        if disconnect {
            self.client.send(Request::Disconnect);
        }
    }
}

fn tree_id(path: &[u32]) -> egui::Id {
    egui::Id::unique(("ember-tree", path.to_vec()))
}

/// Expand the tree along `path`, requesting directories as needed, and select it.
fn open_path(ctx_egui: &egui::Context, ctx: &mut Ctx, path: &[u32]) {
    for i in 1..path.len() {
        let p = &path[..i];
        let mut st = CollapsingState::load_with_default_open(ctx_egui, tree_id(p), false);
        st.set_open(true);
        st.store(ctx_egui);
        ctx.request_dir(p);
    }
    ctx.request_dir(&path[..path.len() - 1]);
    ctx.st.selected = Some(path.to_vec());
    ctx.st.scroll_to_selected = true;
}

pub(crate) fn kind_icon(e: &TreeElement) -> (&'static str, Color32) {
    match e.kind {
        ElementKind::Node => ("📁", Color32::from_rgb(220, 180, 80)),
        ElementKind::Parameter => ("⚙", Color32::from_rgb(110, 170, 240)),
        ElementKind::Matrix => ("🔀", Color32::from_rgb(200, 120, 230)),
        ElementKind::Function => ("ƒ", Color32::from_rgb(120, 210, 150)),
        ElementKind::Template => ("T", Color32::GRAY),
        ElementKind::Unknown => ("?", Color32::GRAY),
    }
}

/// Returns true when the label was double-clicked.
fn element_label(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32], e: &TreeElement) -> bool {
    let (icon, col) = kind_icon(e);
    let mut job = egui::text::LayoutJob::default();
    let style = ui.style().clone();
    RichText::new(format!("{icon} ")).color(col).append_to(
        &mut job,
        &style,
        egui::FontSelection::Default,
        egui::Align::Center,
    );
    let offline = e.node.is_online == Some(false) || e.param.is_online == Some(false);
    let mut name = RichText::new(e.display_name());
    if offline {
        name = name.weak().strikethrough();
    }
    name.append_to(
        &mut job,
        &style,
        egui::FontSelection::Default,
        egui::Align::Center,
    );
    if e.kind == ElementKind::Parameter {
        RichText::new(format!("  {}", e.param.display_value()))
            .weak()
            .monospace()
            .append_to(
                &mut job,
                &style,
                egui::FontSelection::Default,
                egui::Align::Center,
            );
    }
    let selected = ctx.st.selected.as_deref() == Some(path);
    let r = ui.selectable_label(selected, job);
    if selected && ctx.st.scroll_to_selected {
        r.scroll_to_me(Some(egui::Align::Center));
        ctx.st.scroll_to_selected = false;
    }
    let r = match e.description() {
        Some(d) if !d.is_empty() => r.on_hover_text(format!("{d}\n{}", path_to_string(path))),
        _ => r.on_hover_text(path_to_string(path)),
    };
    if r.clicked() {
        ctx.st.selected = Some(path.to_vec());
    }
    r.context_menu(|ui| {
        if ui
            .button("⟳ Refresh")
            .on_hover_text("Send getDirectory again")
            .clicked()
        {
            ctx.refresh(path);
            ui.close();
        }
        if e.is_container()
            && ui
                .button("🗑 Clear subtree & reload")
                .on_hover_text("Drop all cached children below this element and fetch them again")
                .clicked()
        {
            ctx.clear_and_reload(path);
            ui.close();
        }
        if ui.button("Copy path").clicked() {
            ui.ctx().copy_text(path_to_string(path));
            ui.close();
        }
    });
    r.double_clicked()
}

/// Status line for an element whose children are not (yet) known.
fn dir_status(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    let (req, rec) = ctx.tree.dir_state(path);
    if ctx.tree.is_loading(path) {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("loading…").weak());
        });
    } else if req && !rec {
        ui.horizontal(|ui| {
            ui.label(RichText::new("(no response)").weak());
            if ui.small_button("retry").clicked() {
                ctx.clear_and_reload(path);
            }
        });
    } else if !path.is_empty() {
        ui.label(RichText::new("(empty)").weak());
    }
}

fn tree_view(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    for child in ctx.tree.children_of(path) {
        let Some(e) = ctx.tree.get(&child).cloned() else {
            continue;
        };
        if e.is_container() {
            let state = CollapsingState::load_with_default_open(ui.ctx(), tree_id(&child), false);
            if state.is_open() {
                ctx.request_dir(&child);
            }
            let mut double_clicked = false;
            let mut header = state.show_header(ui, |ui| {
                double_clicked = element_label(ui, ctx, &child, &e);
            });
            // Double-click on the label opens/closes the node, like the arrow.
            if double_clicked {
                header.toggle();
            }
            header.body(|ui| {
                if ctx.tree.children_of(&child).is_empty() {
                    dir_status(ui, ctx, &child);
                }
                tree_view(ui, ctx, &child);
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent);
                element_label(ui, ctx, &child, &e);
            });
        }
    }
}

/// Flat list of loaded elements matching the filter.
fn filtered_view(ui: &mut egui::Ui, ctx: &mut Ctx, filter: &str) {
    let mut hits: Vec<Path> = ctx
        .tree
        .elements
        .values()
        .filter(|e| {
            e.identifier()
                .is_some_and(|i| i.to_lowercase().contains(filter))
        })
        .map(|e| e.path.clone())
        .collect();
    hits.sort();
    if hits.is_empty() {
        ui.label(RichText::new("no loaded element matches").weak());
    }
    for p in hits.into_iter().take(2000) {
        let e = ctx.tree.get(&p).unwrap().clone();
        ui.horizontal(|ui| {
            element_label(ui, ctx, &p, &e);
            ui.label(RichText::new(ctx.tree.identifier_path(&p)).weak().small());
        });
    }
}
