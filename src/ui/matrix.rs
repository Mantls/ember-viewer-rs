//! Matrix crosspoint view including labels and inline / base-path matrix parameters.

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{
    self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2, epaint::TextShape,
};

use super::Ctx;
use super::widgets::{Props, children_table};
use crate::client::Request;
use crate::ember::glow::{
    ConnectionDisposition, ConnectionOperation, MatrixType, ParametersLocation, Path,
};
use crate::model::{MatrixState, path_to_string};

pub struct MatrixUi {
    pub sel_target: Option<u32>,
    pub sel_source: Option<u32>,
    pub label_set: usize,
    pub cell: f32,
    pub show_numbers: bool,
}

impl Default for MatrixUi {
    fn default() -> Self {
        MatrixUi {
            sel_target: None,
            sel_source: None,
            label_set: 0,
            cell: 20.0,
            show_numbers: true,
        }
    }
}

const HDR_W: f32 = 170.0;
const HDR_H: f32 = 130.0;

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Target(usize),
    Source(usize),
    Cross(usize, usize),
}

pub fn matrix_view(ui: &mut egui::Ui, ctx: &mut Ctx, path: &[u32]) {
    // Contents may have arrived via the parent's directory; connections and children need our own.
    ctx.request_dir(path);
    let m: MatrixState = ctx.tree.get(path).unwrap().matrix.clone();
    let mut mu = ctx.st.matrix.remove(path).unwrap_or_default();

    let targets = m.target_list();
    let sources = m.source_list();

    // Labels: fetch the selected label set.
    let labels = m.contents.labels.clone().unwrap_or_default();
    if mu.label_set >= labels.len() {
        mu.label_set = 0;
    }
    let label_base: Option<Path> = labels.get(mu.label_set).map(|l| l.base_path.clone());
    if let Some(b) = &label_base {
        for sub in [None, Some(1), Some(2)] {
            let mut p = b.clone();
            p.extend(sub);
            ctx.request_dir(&p);
        }
    }
    let label_of = |ctx: &Ctx, kind: u32, n: u32| -> Option<String> {
        let mut p = label_base.clone()?;
        p.extend([kind, n]);
        ctx.tree.string_value(&p)
    };
    let target_names: Vec<String> = targets
        .iter()
        .map(|t| {
            label_of(ctx, 1, *t)
                .map(|l| {
                    if mu.show_numbers {
                        format!("{t}: {l}")
                    } else {
                        l
                    }
                })
                .unwrap_or_else(|| format!("T{t}"))
        })
        .collect();
    let source_names: Vec<String> = sources
        .iter()
        .map(|s| {
            label_of(ctx, 2, *s)
                .map(|l| {
                    if mu.show_numbers {
                        format!("{s}: {l}")
                    } else {
                        l
                    }
                })
                .unwrap_or_else(|| format!("S{s}"))
        })
        .collect();

    // ---- toolbar -----------------------------------------------------------
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "{:?} · {:?} · {} targets × {} sources",
                m.matrix_type(),
                m.contents
                    .addressing_mode
                    .unwrap_or(crate::ember::glow::MatrixAddressingMode::Linear),
                targets.len(),
                sources.len()
            ))
            .strong(),
        );
        ui.separator();
        if !labels.is_empty() {
            ui.label("Labels");
            egui::ComboBox::from_id_salt(("labels", path.to_vec()))
                .selected_text(labels[mu.label_set].description.clone())
                .show_ui(ui, |ui| {
                    for (i, l) in labels.iter().enumerate() {
                        ui.selectable_value(
                            &mut mu.label_set,
                            i,
                            format!("{} [{}]", l.description, path_to_string(&l.base_path)),
                        );
                    }
                });
            ui.checkbox(&mut mu.show_numbers, "numbers");
        }
        ui.label("Zoom");
        ui.add(egui::Slider::new(&mut mu.cell, 10.0..=40.0).show_value(false));
    });

    egui::CollapsingHeader::new("Matrix properties")
        .id_salt(("mprops", path.to_vec()))
        .show(ui, |ui| {
            let c = &m.contents;
            Props::show(ui, ("matrix-props", path.to_vec()), |r| {
                r.opt_str("Identifier", &c.identifier);
                r.opt_str("Description", &c.description);
                r.opt("Type", &c.matrix_type);
                r.opt("Addressing mode", &c.addressing_mode);
                r.opt("Target count", &c.target_count);
                r.opt("Source count", &c.source_count);
                r.opt("Max. total connects", &c.maximum_total_connects);
                r.opt("Max. connects per target", &c.maximum_connects_per_target);
                match &c.parameters_location {
                    Some(ParametersLocation::Inline(n)) => {
                        r.row("Parameters location", format!("inline (child node {n})"))
                    }
                    Some(ParametersLocation::BasePath(p)) => r.row(
                        "Parameters location",
                        format!("base path {}", path_to_string(p)),
                    ),
                    None => {}
                }
                r.opt("Gain parameter number", &c.gain_parameter_number);
                for l in &labels {
                    r.row(
                        "Label set",
                        format!("{} → {}", l.description, path_to_string(&l.base_path)),
                    );
                }
                r.opt_str("Schema identifiers", &c.schema_identifiers);
                r.opt_path("Template reference", &c.template_reference);
            });
        });
    ui.separator();

    // ---- signal / crosspoint parameters (right side) -------------------------
    let params_base = m.parameters_base(path);
    if params_base.is_some() || label_base.is_some() {
        egui::Panel::right(egui::Id::unique(("matrix-side", path.to_vec())))
            .resizable(true)
            .default_size(360.0)
            .min_size(220.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        side_panel(
                            ui,
                            ctx,
                            path,
                            &m,
                            &mut mu,
                            &target_names,
                            &source_names,
                            &targets,
                            &sources,
                        );
                    });
            });
    }

    // ---- crosspoint grid ---------------------------------------------------
    if targets.is_empty() || sources.is_empty() {
        let (req, rec) = ctx.tree.dir_state(path);
        if req && !rec {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("loading matrix…");
            });
        } else {
            ui.label(RichText::new("Matrix has no targets or sources.").weak());
            if ui.button("Load (getDirectory)").clicked() {
                ctx.refresh(path);
            }
        }
        ctx.st.matrix.insert(path.to_vec(), mu);
        return;
    }

    let gain_num = m.contents.gain_parameter_number;
    let cell = mu.cell;
    let total = Vec2::new(
        HDR_W + targets.len() as f32 * cell,
        HDR_H + sources.len() as f32 * cell,
    );
    let mut clicked: Option<Hit> = None;
    let mut hovered: Option<Hit> = None;

    egui::ScrollArea::both()
        .id_salt(("mgrid", path.to_vec()))
        .auto_shrink(false)
        .show_viewport(ui, |ui, viewport| {
            let (rect, resp) = ui.allocate_exact_size(total, Sense::click());
            let origin = rect.min;
            let vis = viewport.translate(origin.to_vec2());
            let painter = ui.painter_at(vis);
            let visuals = ui.visuals().clone();
            let grid_stroke = Stroke::new(
                1.0,
                visuals
                    .widgets
                    .noninteractive
                    .bg_stroke
                    .color
                    .gamma_multiply(0.7),
            );
            let text_col = visuals.text_color();
            let font = FontId::proportional((cell * 0.6).clamp(9.0, 14.0));

            let cells_x0 = origin.x + HDR_W;
            let cells_y0 = origin.y + HDR_H;
            let col_range = visible_range(
                vis.left() + HDR_W - cells_x0,
                vis.right() - cells_x0,
                cell,
                targets.len(),
            );
            let row_range = visible_range(
                vis.top() + HDR_H - cells_y0,
                vis.bottom() - cells_y0,
                cell,
                sources.len(),
            );

            // Hit testing
            if let Some(pos) = resp.hover_pos() {
                let in_cols = pos.x >= vis.left() + HDR_W;
                let in_rows = pos.y >= vis.top() + HDR_H;
                let ti = ((pos.x - cells_x0) / cell).floor();
                let si = ((pos.y - cells_y0) / cell).floor();
                let ti_ok = ti >= 0.0 && (ti as usize) < targets.len();
                let si_ok = si >= 0.0 && (si as usize) < sources.len();
                hovered = match (in_cols, in_rows) {
                    (true, true) if ti_ok && si_ok => Some(Hit::Cross(ti as usize, si as usize)),
                    (true, false) if ti_ok => Some(Hit::Target(ti as usize)),
                    (false, true) if si_ok => Some(Hit::Source(si as usize)),
                    _ => None,
                };
            }
            if resp.clicked() {
                clicked = hovered;
            }
            let hover_t = match hovered {
                Some(Hit::Cross(t, _) | Hit::Target(t)) => Some(t),
                _ => None,
            };
            let hover_s = match hovered {
                Some(Hit::Cross(_, s) | Hit::Source(s)) => Some(s),
                _ => None,
            };
            let sel_t = mu
                .sel_target
                .and_then(|t| targets.iter().position(|x| *x == t));
            let sel_s = mu
                .sel_source
                .and_then(|s| sources.iter().position(|x| *x == s));

            let hl = visuals.selection.bg_fill.gamma_multiply(0.25);
            let hover_hl = visuals.widgets.hovered.bg_fill.gamma_multiply(0.5);

            // Cells
            for ti in col_range.clone() {
                let x = cells_x0 + ti as f32 * cell;
                let col_rect = Rect::from_min_size(
                    Pos2::new(x, cells_y0),
                    Vec2::new(cell, sources.len() as f32 * cell),
                );
                if Some(ti) == sel_t {
                    painter.rect_filled(col_rect, 0.0, hl);
                } else if Some(ti) == hover_t {
                    painter.rect_filled(col_rect, 0.0, hover_hl);
                }
            }
            for si in row_range.clone() {
                let y = cells_y0 + si as f32 * cell;
                let row_rect = Rect::from_min_size(
                    Pos2::new(cells_x0, y),
                    Vec2::new(targets.len() as f32 * cell, cell),
                );
                if Some(si) == sel_s {
                    painter.rect_filled(row_rect, 0.0, hl);
                } else if Some(si) == hover_s {
                    painter.rect_filled(row_rect, 0.0, hover_hl);
                }
            }
            for ti in col_range.clone() {
                let t = targets[ti];
                let conn = m.connections.get(&t);
                let disp = conn.and_then(|c| c.disposition);
                for si in row_range.clone() {
                    let s = sources[si];
                    let r = Rect::from_min_size(
                        Pos2::new(cells_x0 + ti as f32 * cell, cells_y0 + si as f32 * cell),
                        Vec2::splat(cell),
                    );
                    painter.rect_stroke(r, 0.0, grid_stroke, egui::StrokeKind::Inside);
                    if conn.is_some_and(|c| c.sources.contains(&s)) {
                        let col = match disp {
                            Some(ConnectionDisposition::Locked) => Color32::from_rgb(220, 70, 60),
                            Some(ConnectionDisposition::Pending) => Color32::from_rgb(230, 170, 40),
                            _ => Color32::from_rgb(60, 190, 90),
                        };
                        painter.rect_filled(r.shrink(cell * 0.18), 3.0, col);
                    }
                }
                if disp == Some(ConnectionDisposition::Locked) {
                    let x = cells_x0 + ti as f32 * cell;
                    painter.line_segment(
                        [
                            Pos2::new(x + 1.0, cells_y0),
                            Pos2::new(x + cell - 1.0, cells_y0),
                        ],
                        Stroke::new(3.0, Color32::from_rgb(220, 70, 60)),
                    );
                }
            }

            // Sticky column header (targets)
            let col_hdr = Rect::from_min_max(
                Pos2::new(vis.left(), vis.top()),
                Pos2::new(vis.right(), vis.top() + HDR_H),
            );
            painter.rect_filled(col_hdr, 0.0, visuals.panel_fill);
            for ti in col_range.clone() {
                let x = cells_x0 + ti as f32 * cell;
                let r = Rect::from_min_size(Pos2::new(x, vis.top()), Vec2::new(cell, HDR_H));
                if Some(ti) == sel_t {
                    painter.rect_filled(r, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
                } else if Some(ti) == hover_t {
                    painter.rect_filled(r, 0.0, hover_hl);
                }
                painter.rect_stroke(r, 0.0, grid_stroke, egui::StrokeKind::Inside);
                let text = truncate(&target_names[ti], 22);
                let galley = painter.layout_no_wrap(text, font.clone(), text_col);
                let pos = Pos2::new(x + (cell - galley.size().y) / 2.0, vis.top() + HDR_H - 4.0);
                painter.add(TextShape::new(pos, galley, text_col).with_angle(-FRAC_PI_2));
            }

            // Sticky row header (sources)
            let row_hdr = Rect::from_min_max(
                Pos2::new(vis.left(), vis.top() + HDR_H),
                Pos2::new(vis.left() + HDR_W, vis.bottom()),
            );
            painter.rect_filled(row_hdr, 0.0, visuals.panel_fill);
            for si in row_range.clone() {
                let y = cells_y0 + si as f32 * cell;
                let r = Rect::from_min_size(Pos2::new(vis.left(), y), Vec2::new(HDR_W, cell));
                if Some(si) == sel_s {
                    painter.rect_filled(r, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
                } else if Some(si) == hover_s {
                    painter.rect_filled(r, 0.0, hover_hl);
                }
                painter.rect_stroke(r, 0.0, grid_stroke, egui::StrokeKind::Inside);
                let galley =
                    painter.layout_no_wrap(truncate(&source_names[si], 26), font.clone(), text_col);
                painter.galley(
                    Pos2::new(r.left() + 6.0, y + (cell - galley.size().y) / 2.0),
                    galley,
                    text_col,
                );
            }

            // Corner
            let corner = Rect::from_min_size(vis.min, Vec2::new(HDR_W, HDR_H));
            painter.rect_filled(corner, 0.0, visuals.panel_fill);
            painter.rect_stroke(corner, 0.0, grid_stroke, egui::StrokeKind::Inside);
            painter.text(
                corner.right_top() + Vec2::new(-6.0, 6.0),
                egui::Align2::RIGHT_TOP,
                "targets ➡",
                FontId::proportional(12.0),
                visuals.weak_text_color(),
            );
            painter.text(
                corner.left_bottom() + Vec2::new(6.0, -6.0),
                egui::Align2::LEFT_BOTTOM,
                "sources ⬇",
                FontId::proportional(12.0),
                visuals.weak_text_color(),
            );

            // Tooltip
            if let Some(h) = hovered {
                let text = match h {
                    Hit::Target(ti) => format!("Target {}\n{}", targets[ti], target_names[ti]),
                    Hit::Source(si) => format!("Source {}\n{}", sources[si], source_names[si]),
                    Hit::Cross(ti, si) => {
                        let (t, s) = (targets[ti], sources[si]);
                        let c = m.connections.get(&t);
                        let mut txt = format!(
                            "{} ← {}\n{}",
                            target_names[ti],
                            source_names[si],
                            if m.is_connected(t, s) {
                                "connected"
                            } else {
                                "not connected"
                            }
                        );
                        if let Some(d) = c.and_then(|c| c.disposition) {
                            txt += &format!(" ({d:?})");
                        }
                        if let (Some(g), Some(mut p)) =
                            (gain_num, m.connection_params_path(path, t, s))
                        {
                            p.push(g as u32);
                            if let Some(e) = ctx.tree.get(&p) {
                                txt += &format!("\ngain: {}", e.param.display_value());
                            }
                        }
                        txt += "\nclick to toggle";
                        txt
                    }
                };
                resp.on_hover_text_at_pointer(text);
            }
        });

    // ---- handle clicks -----------------------------------------------------
    match clicked {
        Some(Hit::Target(ti)) => {
            let t = targets[ti];
            mu.sel_target = if mu.sel_target == Some(t) {
                None
            } else {
                Some(t)
            };
        }
        Some(Hit::Source(si)) => {
            let s = sources[si];
            mu.sel_source = if mu.sel_source == Some(s) {
                None
            } else {
                Some(s)
            };
        }
        Some(Hit::Cross(ti, si)) => {
            let (t, s) = (targets[ti], sources[si]);
            mu.sel_target = Some(t);
            mu.sel_source = Some(s);
            let (sources, op) = toggle_request(&m, t, s);
            ctx.client.send(Request::MatrixConnect {
                path: path.to_vec(),
                target: t,
                sources,
                operation: op,
            });
        }
        None => {}
    }

    ctx.st.matrix.insert(path.to_vec(), mu);
}

/// Decide the connection request for a click on crosspoint (t, s).
fn toggle_request(m: &MatrixState, t: u32, s: u32) -> (Vec<u32>, ConnectionOperation) {
    if m.is_connected(t, s) {
        return (vec![s], ConnectionOperation::Disconnect);
    }
    let single = m.contents.maximum_connects_per_target == Some(1);
    match m.matrix_type() {
        MatrixType::NToN if !single => (vec![s], ConnectionOperation::Connect),
        _ => (vec![s], ConnectionOperation::Absolute),
    }
}

fn visible_range(from: f32, to: f32, cell: f32, n: usize) -> std::ops::Range<usize> {
    let a = (from / cell).floor().max(0.0) as usize;
    let b = ((to / cell).ceil().max(0.0) as usize).min(n);
    a.min(b)..b
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n - 1).collect();
        t.push('…');
        t
    }
}

#[allow(clippy::too_many_arguments)]
fn side_panel(
    ui: &mut egui::Ui,
    ctx: &mut Ctx,
    path: &[u32],
    m: &MatrixState,
    mu: &mut MatrixUi,
    target_names: &[String],
    source_names: &[String],
    targets: &[u32],
    sources: &[u32],
) {
    let name_t = |t: u32| {
        targets
            .iter()
            .position(|x| *x == t)
            .map(|i| target_names[i].clone())
            .unwrap_or(format!("T{t}"))
    };
    let name_s = |s: u32| {
        sources
            .iter()
            .position(|x| *x == s)
            .map(|i| source_names[i].clone())
            .unwrap_or(format!("S{s}"))
    };

    ui.add_space(4.0);
    ui.strong("Selection");
    ui.horizontal(|ui| {
        ui.label("Target");
        let mut t = mu.sel_target.map(|t| t as i64).unwrap_or(-1);
        if ui
            .add(egui::DragValue::new(&mut t).range(-1..=i64::from(u32::MAX)))
            .changed()
        {
            mu.sel_target = (t >= 0).then_some(t as u32);
        }
        ui.label("Source");
        let mut s = mu.sel_source.map(|s| s as i64).unwrap_or(-1);
        if ui
            .add(egui::DragValue::new(&mut s).range(-1..=i64::from(u32::MAX)))
            .changed()
        {
            mu.sel_source = (s >= 0).then_some(s as u32);
        }
    });

    if let Some(t) = mu.sel_target {
        let conn = m.connections.get(&t);
        let srcs = conn
            .map(|c| {
                c.sources
                    .iter()
                    .map(|s| name_s(*s))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        ui.label(format!(
            "{} ← {}",
            name_t(t),
            if srcs.is_empty() {
                "(none)".into()
            } else {
                srcs
            }
        ));
        if let Some(d) = conn.and_then(|c| c.disposition) {
            ui.label(RichText::new(format!("disposition: {d:?}")).weak());
        }
        ui.horizontal(|ui| {
            if let Some(s) = mu.sel_source {
                let connected = m.is_connected(t, s);
                if ui
                    .add_enabled(!connected, egui::Button::new("Connect"))
                    .clicked()
                {
                    let (sources, op) = toggle_request(m, t, s);
                    ctx.client.send(Request::MatrixConnect {
                        path: path.to_vec(),
                        target: t,
                        sources,
                        operation: op,
                    });
                }
                if ui
                    .add_enabled(connected, egui::Button::new("Disconnect"))
                    .clicked()
                {
                    ctx.client.send(Request::MatrixConnect {
                        path: path.to_vec(),
                        target: t,
                        sources: vec![s],
                        operation: ConnectionOperation::Disconnect,
                    });
                }
            }
            if ui
                .button("Clear target")
                .on_hover_text("absolute connect with no sources")
                .clicked()
            {
                ctx.client.send(Request::MatrixConnect {
                    path: path.to_vec(),
                    target: t,
                    sources: vec![],
                    operation: ConnectionOperation::Absolute,
                });
            }
        });
    }

    let Some(base) = m.parameters_base(path) else {
        ui.add_space(8.0);
        ui.label(RichText::new("This matrix has no parametersLocation, so it exposes no target/source/connection parameters.").weak());
        return;
    };
    ui.add_space(8.0);
    ui.label(
        RichText::new(format!("Parameters base: {}", path_to_string(&base)))
            .weak()
            .monospace(),
    );

    if let Some(t) = mu.sel_target {
        ui.separator();
        ui.strong(format!("Target parameters — {}", name_t(t)));
        let p = m.target_params_path(path, t).unwrap();
        children_table(ui, ctx, &p, 0);
    }
    if let Some(s) = mu.sel_source {
        ui.separator();
        ui.strong(format!("Source parameters — {}", name_s(s)));
        let p = m.source_params_path(path, s).unwrap();
        children_table(ui, ctx, &p, 0);
    }
    if let (Some(t), Some(s)) = (mu.sel_target, mu.sel_source) {
        ui.separator();
        ui.strong(format!(
            "Connection parameters — {} ← {}",
            name_t(t),
            name_s(s)
        ));
        let p = m.connection_params_path(path, t, s).unwrap();
        // Make sure the per-target connection node is known as well.
        ctx.request_dir(&p[..p.len() - 1]);
        children_table(ui, ctx, &p, 0);
        if let Some(g) = m.contents.gain_parameter_number {
            let mut gp = p.clone();
            gp.push(g as u32);
            if ctx.tree.get(&gp).is_some() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Gain").strong());
                    super::widgets::param_editor(ui, ctx, &gp, false);
                });
            }
        }
    }
    if mu.sel_target.is_none() && mu.sel_source.is_none() {
        ui.add_space(8.0);
        ui.label(RichText::new("Click a target (column header), source (row header) or crosspoint to view its parameters.").weak());
    }
}
