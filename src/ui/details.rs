//! Detail view of the selected element.

use eframe::egui::{self, Color32, RichText};

use super::widgets::{Props, children_table, param_editor, parse_value};
use super::{Ctx, kind_icon, matrix};
use crate::client::Request;
use crate::ember::glow::{ParameterType, Value};
use crate::model::{ElementKind, path_to_string};

pub fn details(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    let Some(e) = ctx.tree.get(path).cloned() else {
        // e.g. after its subtree was cleared: fetch the parent's directory.
        let parent = &path[..path.len().saturating_sub(1)];
        ctx.request_dir(parent);
        ui.horizontal(|ui| {
            if ctx.tree.is_loading(parent) {
                ui.spinner();
                ui.label(format!("loading {}…", path_to_string(path)));
            } else {
                ui.label(format!(
                    "Element {} is not available.",
                    path_to_string(path)
                ));
            }
        });
        return;
    };

    // Header
    ui.horizontal(|ui| {
        let (icon, col) = kind_icon(&e);
        ui.label(RichText::new(icon).size(22.0).color(col));
        ui.vertical(|ui| {
            ui.label(RichText::new(e.display_name()).size(18.0).strong());
            ui.label(
                RichText::new(format!(
                    "{}   [{}]   {:?}",
                    ctx.tree.identifier_path(path),
                    path_to_string(path),
                    e.kind
                ))
                .weak()
                .monospace(),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if e.is_container()
                && ui
                    .button("🗑 Clear & reload")
                    .on_hover_text(
                        "Drop all cached children below this element and fetch them again",
                    )
                    .clicked()
            {
                ctx.clear_and_reload(path);
            }
            if ui
                .button("⟳ Refresh")
                .on_hover_text("Send getDirectory")
                .clicked()
            {
                ctx.refresh(path);
            }
            if path.len() > 1 && ui.button("⬆ Parent").clicked() {
                ctx.st.selected = Some(path[..path.len() - 1].to_vec());
                ctx.st.scroll_to_selected = true;
            }
        });
    });
    if let Some(d) = e.description().filter(|d| !d.is_empty()) {
        ui.label(d);
    }
    ui.separator();

    match e.kind {
        ElementKind::Matrix => {
            matrix::matrix_view(ui, ctx, path);
        }
        ElementKind::Parameter => {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| parameter_view(ui, ctx, path));
        }
        ElementKind::Function => {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| function_view(ui, ctx, path));
        }
        _ => {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| node_view(ui, ctx, path));
        }
    }
}

fn node_view(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    let e = ctx.tree.get(path).unwrap().clone();
    egui::CollapsingHeader::new("Properties")
        .default_open(true)
        .show(ui, |ui| {
            Props::show(ui, ("node-props", path.to_vec()), |p| {
                p.row("Number", e.number());
                p.opt_str("Identifier", &e.node.identifier);
                p.opt_str("Description", &e.node.description);
                p.opt("Is root", &e.node.is_root);
                p.opt("Is online", &e.node.is_online);
                p.opt_str("Schema identifiers", &e.node.schema_identifiers);
                p.opt_path("Template reference", &e.node.template_reference);
                if let Some(t) = &e.template_description {
                    p.row("Template", t);
                }
            });
        });
    ui.add_space(6.0);
    ui.strong("Children");
    children_table(ui, ctx, path, 0);
}

fn parameter_view(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    let e = ctx.tree.get(path).unwrap().clone();
    let p = &e.param;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Value").strong());
        ui.label(RichText::new(p.display_value()).monospace().size(16.0));
    });
    ui.horizontal(|ui| {
        param_editor(ui, ctx, path, false);
    });
    if !p.access().can_write() {
        ui.label(RichText::new("read-only").weak().italics());
    }
    if e.param.is_online == Some(false) {
        ui.label(RichText::new("offline").color(Color32::from_rgb(230, 120, 60)));
    }

    // Manual set with explicit type (useful for untyped / odd parameters).
    if p.access().can_write() {
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Set raw value").show(ui, |ui| {
            let id = egui::Id::unique(("raw-set", path.to_vec()));
            let (mut ty, mut text) = ui.data_mut(|d| {
                d.get_temp::<(i64, String)>(id)
                    .unwrap_or((p.effective_type().to_i64(), String::new()))
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("raw-ty", path.to_vec()))
                    .selected_text(format!(
                        "{:?}",
                        ParameterType::from_i64(ty).unwrap_or(ParameterType::Null)
                    ))
                    .show_ui(ui, |ui| {
                        for t in ParameterType::ALL {
                            ui.selectable_value(&mut ty, t.to_i64(), format!("{t:?}"));
                        }
                    });
                ui.text_edit_singleline(&mut text);
                let parsed = parse_value(
                    ParameterType::from_i64(ty).unwrap_or(ParameterType::Null),
                    &text,
                );
                if ui
                    .add_enabled(parsed.is_some(), egui::Button::new("Set"))
                    .clicked()
                {
                    ctx.set_value(path, parsed.unwrap());
                }
            });
            ui.data_mut(|d| d.insert_temp(id, (ty, text)));
        });
    }

    ui.add_space(6.0);
    egui::CollapsingHeader::new("Properties")
        .default_open(true)
        .show(ui, |ui| {
            Props::show(ui, ("param-props", path.to_vec()), |r| {
                r.row("Number", e.number());
                r.opt_str("Identifier", &p.identifier);
                r.opt_str("Description", &p.description);
                r.row(
                    "Type",
                    format!(
                        "{:?}{}",
                        p.effective_type(),
                        if p.param_type.is_none() {
                            " (inferred)"
                        } else {
                            ""
                        }
                    ),
                );
                r.row("Access", format!("{:?}", p.access()));
                r.opt_value("Value (raw)", &p.value);
                r.opt_value("Minimum", &p.minimum);
                r.opt_value("Maximum", &p.maximum);
                r.opt_value("Default", &p.default);
                r.opt("Step", &p.step);
                r.opt("Factor", &p.factor);
                r.opt_str("Format", &p.format);
                r.opt_str("Formula", &p.formula);
                r.opt_str("Enumeration", &p.enumeration);
                if let Some(m) = &p.enum_map {
                    r.row(
                        "Enum map",
                        m.iter()
                            .map(|(s, i)| format!("{i}={s}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                }
                r.opt("Is online", &p.is_online);
                r.opt("Stream identifier", &p.stream_identifier);
                if let Some(d) = &p.stream_descriptor {
                    r.row(
                        "Stream descriptor",
                        format!(
                            "{} @ offset {}",
                            d.format
                                .map(|f| format!("{f:?}"))
                                .unwrap_or(d.format_raw.to_string()),
                            d.offset
                        ),
                    );
                }
                r.opt_str("Schema identifiers", &p.schema_identifiers);
                r.opt_path("Template reference", &p.template_reference);
            });
        });

    if !e.children.is_empty() {
        ui.add_space(6.0);
        ui.strong("Children");
        children_table(ui, ctx, path, 0);
    }
}

fn function_view(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    let e = ctx.tree.get(path).unwrap().clone();
    let f = &e.function;
    let args = f.arguments.clone().unwrap_or_default();

    ui.strong("Invoke");
    let buf = ctx
        .st
        .invoke_args
        .entry(path.to_vec())
        .or_insert_with(|| vec![String::new(); args.len()]);
    buf.resize(args.len(), String::new());
    let mut parsed: Vec<Option<Value>> = Vec::new();
    egui::Grid::new(("fn-args", path.to_vec()))
        .num_columns(3)
        .show(ui, |ui| {
            for (i, a) in args.iter().enumerate() {
                ui.label(a.name.clone().unwrap_or_else(|| format!("arg{i}")));
                ui.label(RichText::new(format!("{:?}", a.param_type)).weak());
                let v = parse_value(a.param_type, &buf[i]);
                let r = ui.text_edit_singleline(&mut buf[i]);
                if v.is_none() {
                    ui.painter().rect_stroke(
                        r.rect,
                        2.0,
                        (1.0, Color32::RED),
                        egui::StrokeKind::Outside,
                    );
                }
                parsed.push(v);
                ui.end_row();
            }
        });
    let all_ok = parsed.iter().all(Option::is_some);
    if ui
        .add_enabled(all_ok, egui::Button::new("▶ Invoke"))
        .clicked()
    {
        let arguments: Vec<Value> = parsed.into_iter().flatten().collect();
        let id = ctx.tree.new_invocation(path.to_vec(), arguments.clone());
        ctx.client.send(Request::Invoke {
            path: path.to_vec(),
            invocation_id: id,
            arguments,
        });
    }

    ui.add_space(6.0);
    ui.strong("Invocations");
    let results = f.result.clone().unwrap_or_default();
    let mut any = false;
    for (id, inv) in ctx
        .tree
        .invocations
        .iter()
        .rev()
        .filter(|(_, i)| i.path == path)
        .take(20)
    {
        any = true;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("#{id}")).monospace());
            ui.label(format!(
                "({})",
                inv.arguments
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            match &inv.result {
                None => {
                    ui.spinner();
                }
                Some(r) => {
                    let ok = r.success.unwrap_or(true);
                    ui.label(
                        RichText::new(if ok { "✔" } else { "✖ failed" }).color(if ok {
                            Color32::from_rgb(60, 200, 90)
                        } else {
                            Color32::from_rgb(230, 70, 60)
                        }),
                    );
                    let txt = r
                        .result
                        .iter()
                        .enumerate()
                        .map(|(i, v)| match results.get(i).and_then(|d| d.name.clone()) {
                            Some(n) => format!("{n}={v}"),
                            None => v.to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.label(RichText::new(txt).monospace());
                }
            }
        });
    }
    if !any {
        ui.label(RichText::new("none yet").weak());
    }

    ui.add_space(6.0);
    egui::CollapsingHeader::new("Properties")
        .default_open(true)
        .show(ui, |ui| {
            Props::show(ui, ("fn-props", path.to_vec()), |r| {
                r.row("Number", e.number());
                r.opt_str("Identifier", &f.identifier);
                r.opt_str("Description", &f.description);
                let fmt = |v: &Vec<crate::ember::glow::TupleItemDescription>| {
                    v.iter()
                        .map(|a| {
                            format!("{}: {:?}", a.name.clone().unwrap_or_default(), a.param_type)
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                if let Some(a) = &f.arguments {
                    r.row("Arguments", fmt(a));
                }
                if let Some(a) = &f.result {
                    r.row("Result", fmt(a));
                }
                r.opt_path("Template reference", &f.template_reference);
            });
        });
}
