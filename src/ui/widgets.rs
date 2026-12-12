//! Reusable widgets: parameter editors and parameter tables.

use eframe::egui::{self, Color32, RichText, collapsing_header::CollapsingState};

use super::{Ctx, kind_icon};
use crate::client::Request;
use crate::ember::glow::{ParameterContents, ParameterType, Value};
use crate::model::{ElementKind, path_to_string};

pub fn hex_string(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok())
        .collect()
}

/// Parse user input into a [`Value`] of the requested type.
pub fn parse_value(ty: ParameterType, s: &str) -> Option<Value> {
    let s = s.trim();
    Some(match ty {
        ParameterType::Integer | ParameterType::Enum => Value::Integer(s.parse().ok()?),
        ParameterType::Real => Value::Real(s.parse().ok()?),
        ParameterType::Boolean => Value::Boolean(match s.to_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => true,
            "0" | "false" | "off" | "no" => false,
            _ => return None,
        }),
        ParameterType::Octets => Value::Octets(parse_hex(s)?),
        ParameterType::Null => Value::Null,
        ParameterType::String | ParameterType::Trigger => Value::String(s.to_string()),
    })
}

/// A text field that shows the live value when not focused and commits on Enter.
fn text_value_editor(
    ui: &mut egui::Ui,
    ctx: &mut Ctx,
    path: &[u32],
    current: String,
    enabled: bool,
    width: f32,
    parse: impl Fn(&str) -> Option<Value>,
) {
    let id = egui::Id::unique(("param-edit", path.to_vec()));
    let focused = ui.memory(|m| m.has_focus(id));
    let buf = ctx
        .st
        .edit
        .entry(path.to_vec())
        .or_insert_with(|| current.clone());
    if !focused {
        *buf = current;
    }
    let r = ui.add_enabled(
        enabled,
        egui::TextEdit::singleline(buf).id(id).desired_width(width),
    );
    let valid = parse(buf).is_some();
    if r.has_focus() && !valid {
        ui.painter()
            .rect_stroke(r.rect, 2.0, (1.0, Color32::RED), egui::StrokeKind::Outside);
    }
    if r.lost_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter))
        && let Some(v) = parse(buf)
    {
        let p = path.to_vec();
        ctx.st.edit.remove(&p);
        ctx.set_value(&p, v);
    }
}

/// Editor (or read-only display) for a parameter value.
pub fn param_editor(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32], compact: bool) {
    let Some(e) = ctx.tree.get(path) else { return };
    let p: ParameterContents = e.param.clone();
    let writable = p.access().can_write();
    let ty = p.effective_type();
    let width = if compact { 160.0 } else { 260.0 };

    match ty {
        ParameterType::Boolean => {
            let mut b = match &p.value {
                Some(Value::Boolean(b)) => *b,
                Some(v) => v.as_i64().unwrap_or(0) != 0,
                None => false,
            };
            let label = if b { "on" } else { "off" };
            if ui
                .add_enabled(writable, egui::Checkbox::new(&mut b, label))
                .changed()
            {
                ctx.set_value(path, Value::Boolean(b));
            }
        }
        ParameterType::Enum => {
            let current = p.value.as_ref().and_then(Value::as_i64);
            let entries = p.enum_entries();
            ui.add_enabled_ui(writable, |ui| {
                egui::ComboBox::from_id_salt(("enum", path.to_vec()))
                    .width(width)
                    .selected_text(p.display_value())
                    .show_ui(ui, |ui| {
                        for (n, label) in &entries {
                            if ui.selectable_label(current == Some(*n), label).clicked()
                                && current != Some(*n)
                            {
                                ctx.set_value(path, Value::Integer(*n));
                            }
                        }
                    });
            });
        }
        ParameterType::Integer => {
            let min = p.minimum.as_ref().and_then(Value::as_i64);
            let max = p.maximum.as_ref().and_then(Value::as_i64);
            let mut v = p.value.as_ref().and_then(Value::as_i64).unwrap_or(0);
            if !writable {
                read_only_numeric(
                    ui,
                    &p,
                    v as f64,
                    min.map(|x| x as f64),
                    max.map(|x| x as f64),
                    width,
                );
            } else {
                let r = match (min, max) {
                    (Some(a), Some(b)) if a < b => {
                        ui.spacing_mut().slider_width = width;
                        let mut s = egui::Slider::new(&mut v, a..=b);
                        if let Some(step) = p.step.filter(|s| *s > 0) {
                            s = s.step_by(step as f64);
                        }
                        ui.add(s)
                    }
                    _ => ui.add(egui::DragValue::new(&mut v).speed(p.step.unwrap_or(1).max(1))),
                };
                if r.changed() {
                    ctx.set_value(path, Value::Integer(v));
                }
                if p.factor.is_some_and(|f| f != 1 && f != 0) || p.format.is_some() {
                    ui.label(RichText::new(p.display_value()).monospace());
                }
            }
        }
        ParameterType::Real => {
            let min = p.minimum.as_ref().and_then(Value::as_f64);
            let max = p.maximum.as_ref().and_then(Value::as_f64);
            let mut v = p.value.as_ref().and_then(Value::as_f64).unwrap_or(0.0);
            if !writable {
                read_only_numeric(ui, &p, v, min, max, width);
            } else {
                let r = match (min, max) {
                    (Some(a), Some(b)) if a < b && a.is_finite() && b.is_finite() => {
                        ui.spacing_mut().slider_width = width;
                        ui.add(egui::Slider::new(&mut v, a..=b))
                    }
                    _ => ui.add(egui::DragValue::new(&mut v).speed(0.1)),
                };
                if r.changed() {
                    ctx.set_value(path, Value::Real(v));
                }
                if p.format.is_some() {
                    ui.label(RichText::new(p.display_value()).monospace());
                }
            }
        }
        ParameterType::String => {
            let current = match &p.value {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            text_value_editor(ui, ctx, path, current, writable, width, |s| {
                Some(Value::String(s.to_string()))
            });
        }
        ParameterType::Octets => {
            let current = match &p.value {
                Some(Value::Octets(o)) => hex_string(o),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            text_value_editor(ui, ctx, path, current, writable, width, |s| {
                parse_hex(s).map(Value::Octets)
            });
        }
        ParameterType::Trigger => {
            if ui
                .add_enabled(writable, egui::Button::new("▶ Trigger"))
                .clicked()
            {
                // Any value triggers; reuse the current value's type when known.
                let v = match &p.value {
                    Some(Value::Null) | None => Value::Integer(1),
                    Some(v) => v.clone(),
                };
                ctx.set_value(path, v);
            }
        }
        ParameterType::Null => {
            ui.label(RichText::new(p.display_value()).monospace());
        }
    }

    if p.stream_identifier.is_some() && !compact {
        let subscribed = ctx.tree.get(path).is_some_and(|e| e.subscribed);
        let label = if subscribed {
            "Unsubscribe"
        } else {
            "Subscribe"
        };
        if ui
            .button(label)
            .on_hover_text("Stream subscription for this parameter")
            .clicked()
        {
            ctx.client.send(if subscribed {
                Request::Unsubscribe(path.to_vec())
            } else {
                Request::Subscribe(path.to_vec())
            });
            if let Some(e) = ctx.tree.get_mut(path) {
                e.subscribed = !subscribed;
            }
        }
    }
}

fn read_only_numeric(
    ui: &mut egui::Ui,
    p: &ParameterContents,
    v: f64,
    min: Option<f64>,
    max: Option<f64>,
    width: f32,
) {
    match (min, max) {
        (Some(a), Some(b)) if a < b => {
            let frac = ((v - a) / (b - a)).clamp(0.0, 1.0) as f32;
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_width(width)
                    .text(p.display_value()),
            );
        }
        _ => {
            ui.label(RichText::new(p.display_value()).monospace());
        }
    }
}

/// Table of the children of `path`: parameters with inline editors, sub-nodes collapsible.
pub fn children_table(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32], depth: usize) {
    ctx.request_dir(path);
    let children = ctx.tree.children_of(path);
    let (req, rec) = ctx.tree.dir_state(path);
    if children.is_empty() {
        if req && !rec {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("loading…").weak());
            });
        } else {
            ui.label(RichText::new("(no children)").weak());
        }
        return;
    }
    egui::Grid::new(("children", path.to_vec()))
        .num_columns(3)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for child in &children {
                let Some(e) = ctx.tree.get(child).cloned() else {
                    continue;
                };
                if e.kind != ElementKind::Parameter {
                    continue;
                }
                let (icon, col) = kind_icon(&e);
                let r = ui.selectable_label(
                    ctx.st.selected.as_deref() == Some(child.as_slice()),
                    RichText::new(format!("{icon} {}", e.display_name()))
                        .color(ui.visuals().text_color()),
                );
                let _ = col;
                let r = r.on_hover_text(format!(
                    "{}\npath {}",
                    e.description().unwrap_or(""),
                    path_to_string(child)
                ));
                if r.double_clicked() {
                    ctx.st.selected = Some(child.clone());
                }
                ui.horizontal(|ui| param_editor(ui, ctx, child, true));
                ui.label(
                    RichText::new(format!("{:?}", e.param.effective_type()))
                        .weak()
                        .small(),
                );
                ui.end_row();
            }
        });
    for child in &children {
        let Some(e) = ctx.tree.get(child).cloned() else {
            continue;
        };
        if e.kind == ElementKind::Parameter {
            continue;
        }
        let (icon, _) = kind_icon(&e);
        let id = egui::Id::unique(("children-node", child.clone()));
        let state = CollapsingState::load_with_default_open(ui.ctx(), id, false);
        let open = state.is_open();
        state
            .show_header(ui, |ui| {
                let r = ui.selectable_label(false, format!("{icon} {}", e.display_name()));
                if r.double_clicked() {
                    ctx.st.selected = Some(child.clone());
                }
                r.on_hover_text("double-click to select");
            })
            .body(|ui| {
                if open && depth < 8 {
                    children_table(ui, ctx, child, depth + 1);
                }
            });
    }
}

/// Two-column key/value property grid.
pub struct Props<'a> {
    ui: &'a mut egui::Ui,
}

impl<'a> Props<'a> {
    pub fn show(
        ui: &mut egui::Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        f: impl FnOnce(&mut Props),
    ) {
        egui::Grid::new(id)
            .num_columns(2)
            .striped(true)
            .spacing([16.0, 3.0])
            .show(ui, |ui| {
                let mut p = Props { ui };
                f(&mut p);
            });
    }

    pub fn row(&mut self, key: &str, value: impl ToString) {
        self.ui.label(RichText::new(key).weak());
        self.ui
            .add(egui::Label::new(RichText::new(value.to_string()).monospace()).wrap());
        self.ui.end_row();
    }

    pub fn opt<T: std::fmt::Debug>(&mut self, key: &str, v: &Option<T>) {
        if let Some(v) = v {
            self.row(key, format!("{v:?}"));
        }
    }

    pub fn opt_str(&mut self, key: &str, v: &Option<String>) {
        if let Some(v) = v {
            self.row(key, v.replace('\n', " | "));
        }
    }

    pub fn opt_value(&mut self, key: &str, v: &Option<Value>) {
        if let Some(v) = v {
            self.row(key, v.to_string());
        }
    }

    pub fn opt_path(&mut self, key: &str, v: &Option<Vec<u32>>) {
        if let Some(v) = v {
            self.row(key, path_to_string(v));
        }
    }
}
