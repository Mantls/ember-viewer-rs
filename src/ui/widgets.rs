//! Reusable widgets: parameter editors and parameter tables.

use eframe::egui::{self, Color32, RichText, collapsing_header::CollapsingState};

use super::{Ctx, RangeOverride, kind_icon};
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
        ParameterType::Integer | ParameterType::Real => {
            numeric_editor(
                ui,
                ctx,
                path,
                &p,
                ty == ParameterType::Integer,
                writable,
                width,
            );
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

/// Slider range in effect: user override, else provider minimum/maximum/step.
fn effective_range(
    ctx: &Ctx,
    path: &[u32],
    p: &ParameterContents,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let o = ctx.st.ranges.get(path).copied().unwrap_or_default();
    let min = o
        .min
        .or(p.minimum.as_ref().and_then(Value::as_f64))
        .filter(|x| x.is_finite());
    let max = o
        .max
        .or(p.maximum.as_ref().and_then(Value::as_f64))
        .filter(|x| x.is_finite());
    let step = o.step.or(p.step.map(f64::from)).filter(|s| *s > 0.0);
    (min, max, step)
}

fn numeric_editor(
    ui: &mut egui::Ui,
    ctx: &mut Ctx,
    path: &[u32],
    p: &ParameterContents,
    is_int: bool,
    writable: bool,
    width: f32,
) {
    let (min, max, step) = effective_range(ctx, path, p);
    let cur = p.value.as_ref().and_then(Value::as_f64).unwrap_or(0.0);
    if !writable {
        read_only_numeric(ui, p, cur, min, max, width);
    } else if is_int {
        let mut v = p.value.as_ref().and_then(Value::as_i64).unwrap_or(0);
        let step = step.map(|s| s.round().max(1.0));
        let r = match (min, max) {
            (Some(a), Some(b)) if a < b => {
                ui.spacing_mut().slider_width = width;
                let mut s = egui::Slider::new(&mut v, a.ceil() as i64..=b.floor() as i64);
                if let Some(st) = step {
                    s = s.step_by(st);
                }
                ui.add(s)
            }
            _ => ui.add(
                egui::DragValue::new(&mut v)
                    .speed(step.unwrap_or(1.0))
                    .range(
                        min.map_or(i64::MIN, |m| m.ceil() as i64)
                            ..=max.map_or(i64::MAX, |m| m.floor() as i64),
                    ),
            ),
        };
        if r.changed() {
            ctx.set_value(path, Value::Integer(v));
        }
    } else {
        let mut v = cur;
        let r = match (min, max) {
            (Some(a), Some(b)) if a < b => {
                ui.spacing_mut().slider_width = width;
                let mut s = egui::Slider::new(&mut v, a..=b);
                if let Some(st) = step {
                    s = s.step_by(st);
                }
                ui.add(s)
            }
            _ => ui.add(
                egui::DragValue::new(&mut v)
                    .speed(step.unwrap_or(0.1))
                    .range(min.unwrap_or(f64::NEG_INFINITY)..=max.unwrap_or(f64::INFINITY)),
            ),
        };
        if r.changed() {
            ctx.set_value(path, Value::Real(v));
        }
    }
    if writable && (p.factor.is_some_and(|f| f != 1 && f != 0) || p.format.is_some()) {
        ui.label(RichText::new(p.display_value()).monospace());
    }
    range_menu(ui, ctx, path, p, is_int);
}

/// ⚙ menu to set a custom slider min / max / step for a parameter.
fn range_menu(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32], p: &ParameterContents, is_int: bool) {
    let mut o: RangeOverride = ctx.st.ranges.get(path).copied().unwrap_or_default();
    let before = o;
    let icon = if o.is_active() {
        RichText::new("⚙").color(ui.visuals().selection.bg_fill)
    } else {
        RichText::new("⚙").weak()
    };
    let provider_min = p.minimum.as_ref().and_then(Value::as_f64);
    let provider_max = p.maximum.as_ref().and_then(Value::as_f64);
    let provider_step = p.step.map(f64::from);
    // Close only on clicks outside, so the text fields can be clicked and edited.
    egui::containers::menu::MenuButton::new(icon)
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
            ui.strong("Slider range");
            ui.label(
                RichText::new("Raw value units; only affects this viewer.")
                    .weak()
                    .small(),
            );
            ui.label(
                RichText::new("Leave a field empty to use the provider's value.")
                    .weak()
                    .small(),
            );
            egui::Grid::new(("range-grid", path.to_vec()))
                .num_columns(2)
                .show(ui, |ui| {
                    let row = |ui: &mut egui::Ui,
                               name: &str,
                               field: &mut Option<f64>,
                               provider: Option<f64>,
                               is_step: bool| {
                        ui.label(name);
                        let id = egui::Id::unique(("range-text", path.to_vec(), name.to_string()));
                        let focused = ui.memory(|m| m.has_focus(id));
                        let mut text = ui
                            .data_mut(|d| d.get_temp::<String>(id))
                            .filter(|_| focused)
                            .unwrap_or_else(|| field.map(|v| v.to_string()).unwrap_or_default());
                        let hint =
                            provider.map_or("not set".to_string(), |v| format!("provider: {v}"));
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut text)
                                .id(id)
                                .hint_text(hint)
                                .desired_width(140.0),
                        );
                        let t = text.trim();
                        let parsed: Option<Option<f64>> = if t.is_empty() {
                            Some(None)
                        } else {
                            t.parse::<f64>()
                                .ok()
                                .filter(|v| v.is_finite())
                                .filter(|v| !is_step || *v > 0.0)
                                .filter(|v| !(is_int && is_step) || v.fract() == 0.0)
                                .map(Some)
                        };
                        match parsed {
                            Some(v) => *field = v,
                            None => {
                                ui.painter().rect_stroke(
                                    r.rect,
                                    2.0,
                                    (1.0, Color32::RED),
                                    egui::StrokeKind::Outside,
                                );
                            }
                        }
                        ui.data_mut(|d| d.insert_temp(id, text));
                        ui.end_row();
                    };
                    row(ui, "Min", &mut o.min, provider_min, false);
                    row(ui, "Max", &mut o.max, provider_max, false);
                    row(ui, "Step", &mut o.step, provider_step, true);
                });
            if let (Some(a), Some(b)) = (o.min, o.max)
                && a >= b
            {
                ui.colored_label(
                    Color32::from_rgb(230, 120, 60),
                    "Min must be below max (slider disabled).",
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(o.is_active(), egui::Button::new("Reset to provider"))
                    .clicked()
                {
                    o = RangeOverride::default();
                    ui.close();
                }
                if ui.button("Close").clicked() {
                    ui.close();
                }
            });
        })
        .0
        .on_hover_text(if o.is_active() {
            "Custom slider range (active)"
        } else {
            "Set custom slider range"
        });
    if o != before {
        if o.is_active() {
            ctx.st.ranges.insert(path.to_vec(), o);
        } else {
            ctx.st.ranges.remove(path);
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
    if children.is_empty() {
        if ctx.tree.is_loading(path) {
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
