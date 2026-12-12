//! Matrix crosspoint view including labels and inline / base-path matrix parameters.

use std::collections::{BTreeSet, HashSet};
use std::f32::consts::FRAC_PI_2;

use eframe::egui::{
    self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2, epaint::TextShape,
};

use super::Ctx;
use super::widgets::{Props, children_table};
use crate::client::Request;
use crate::ember::glow::{
    Connection, ConnectionDisposition, ConnectionOperation, MatrixType, ParametersLocation, Path,
};
use crate::model::{MatrixState, path_to_string};

pub struct MatrixUi {
    /// Focused target/source: whose parameters the side panel shows.
    pub sel_target: Option<u32>,
    pub sel_source: Option<u32>,
    /// Multi-selection for bulk connect.
    pub targets_sel: BTreeSet<u32>,
    pub sources_sel: BTreeSet<u32>,
    /// Shift-click anchors (display indices).
    anchor_t: Option<usize>,
    anchor_s: Option<usize>,
    /// First corner (target, source display indices) of a shift+click block selection.
    block_anchor: Option<(usize, usize)>,
    pub bulk_mode: BulkMode,
    /// Pairs mode: start again from the first source when there are fewer sources than targets.
    pub wrap_sources: bool,
    /// nToN: replace the targets' existing connections (absolute) instead of adding.
    pub replace: bool,
    pub preview: bool,
    pub label_set: usize,
    pub cell: f32,
    pub show_numbers: bool,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum BulkMode {
    /// i-th selected target ← i-th selected source.
    #[default]
    Pairs,
    /// Every selected target ← all selected sources (nToN).
    FanOut,
}

impl Default for MatrixUi {
    fn default() -> Self {
        MatrixUi {
            sel_target: None,
            sel_source: None,
            targets_sel: BTreeSet::new(),
            sources_sel: BTreeSet::new(),
            anchor_t: None,
            anchor_s: None,
            block_anchor: None,
            bulk_mode: BulkMode::Pairs,
            wrap_sources: true,
            replace: true,
            preview: true,
            label_set: 0,
            cell: 20.0,
            show_numbers: true,
        }
    }
}

const HDR_W: f32 = 170.0;
const HDR_H: f32 = 130.0;

#[derive(Clone, Copy, PartialEq, Debug)]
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
    {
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
        if ctx.tree.is_loading(path) {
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
    let planned: HashSet<(u32, u32)> = if mu.preview {
        bulk_plan(&m, &mu, &targets, &sources)
            .into_iter()
            .flat_map(|(t, ss)| ss.into_iter().map(move |s| (t, s)))
            .collect()
    } else {
        HashSet::new()
    };
    let mods = ui.input(|i| i.modifiers);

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
            let hit_at = |pos: Pos2| -> Option<Hit> {
                let in_cols = pos.x >= vis.left() + HDR_W;
                let in_rows = pos.y >= vis.top() + HDR_H;
                let ti = ((pos.x - cells_x0) / cell).floor();
                let si = ((pos.y - cells_y0) / cell).floor();
                let ti_ok = ti >= 0.0 && (ti as usize) < targets.len();
                let si_ok = si >= 0.0 && (si as usize) < sources.len();
                match (in_cols, in_rows) {
                    (true, true) if ti_ok && si_ok => Some(Hit::Cross(ti as usize, si as usize)),
                    (true, false) if ti_ok => Some(Hit::Target(ti as usize)),
                    (false, true) if si_ok => Some(Hit::Source(si as usize)),
                    _ => None,
                }
            };
            hovered = resp.hover_pos().and_then(hit_at);
            if resp.clicked() {
                clicked = hovered;
            }

            if resp.hovered() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                mu.targets_sel.clear();
                mu.sources_sel.clear();
                mu.block_anchor = None;
            }
            let anchor_cell = mu.block_anchor;
            let hover_t = match hovered {
                Some(Hit::Cross(t, _) | Hit::Target(t)) => Some(t),
                _ => None,
            };
            let hover_s = match hovered {
                Some(Hit::Cross(_, s) | Hit::Source(s)) => Some(s),
                _ => None,
            };
            let t_selected = |ti: usize| mu.targets_sel.contains(&targets[ti]);
            let s_selected = |si: usize| mu.sources_sel.contains(&sources[si]);
            let t_focus = |ti: usize| mu.sel_target == Some(targets[ti]);
            let s_focus = |si: usize| mu.sel_source == Some(sources[si]);
            let focus_stroke = Stroke::new(1.5, visuals.selection.stroke.color);

            let hl = visuals.selection.bg_fill.gamma_multiply(0.25);
            let hover_hl = visuals.widgets.hovered.bg_fill.gamma_multiply(0.5);

            // Cells
            for ti in col_range.clone() {
                let x = cells_x0 + ti as f32 * cell;
                let col_rect = Rect::from_min_size(
                    Pos2::new(x, cells_y0),
                    Vec2::new(cell, sources.len() as f32 * cell),
                );
                if t_selected(ti) || t_focus(ti) {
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
                if s_selected(si) || s_focus(si) {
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
                    if anchor_cell == Some((ti, si)) {
                        painter.rect_stroke(
                            r.expand(1.0),
                            0.0,
                            Stroke::new(2.0, Color32::from_rgb(230, 170, 40)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if planned.contains(&(t, s)) {
                        painter.rect_stroke(
                            r.shrink(cell * 0.1),
                            3.0,
                            Stroke::new(2.0, visuals.selection.stroke.color),
                            egui::StrokeKind::Inside,
                        );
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
                if t_selected(ti) {
                    painter.rect_filled(r, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
                } else if Some(ti) == hover_t {
                    painter.rect_filled(r, 0.0, hover_hl);
                }
                painter.rect_stroke(r, 0.0, grid_stroke, egui::StrokeKind::Inside);
                if t_focus(ti) {
                    painter.rect_stroke(r.shrink(1.0), 0.0, focus_stroke, egui::StrokeKind::Inside);
                }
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
                if s_selected(si) {
                    painter.rect_filled(r, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
                } else if Some(si) == hover_s {
                    painter.rect_filled(r, 0.0, hover_hl);
                }
                painter.rect_stroke(r, 0.0, grid_stroke, egui::StrokeKind::Inside);
                if s_focus(si) {
                    painter.rect_stroke(r.shrink(1.0), 0.0, focus_stroke, egui::StrokeKind::Inside);
                }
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
                    Hit::Target(ti) => format!(
                        "Target {}\n{}\n\n{SELECT_HELP}",
                        targets[ti], target_names[ti]
                    ),
                    Hit::Source(si) => format!(
                        "Source {}\n{}\n\n{SELECT_HELP}",
                        sources[si], source_names[si]
                    ),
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
                        txt += if anchor_cell.is_some() {
                            "\nclick to toggle · shift+click: select block to here"
                        } else {
                            "\nclick to toggle · shift+click: start block selection"
                        };
                        txt
                    }
                };
                resp.on_hover_text_at_pointer(text);
            }
        });

    // ---- handle clicks -----------------------------------------------------
    match clicked {
        Some(Hit::Target(ti)) => header_click(
            &mut mu.targets_sel,
            &mut mu.anchor_t,
            &mut mu.sel_target,
            &targets,
            ti,
            mods,
        ),
        Some(Hit::Source(si)) => header_click(
            &mut mu.sources_sel,
            &mut mu.anchor_s,
            &mut mu.sel_source,
            &sources,
            si,
            mods,
        ),
        Some(Hit::Cross(ti, si)) if mods.shift => {
            block_click(&mut mu, &targets, &sources, ti, si, mods.command);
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

const SELECT_HELP: &str =
    "click: select · ctrl+click: add/remove · shift+click: range · Esc: clear";

/// Shift+click on a crosspoint: the first click marks one corner, the second selects the
/// block of targets × sources between the two corners. Ctrl adds to the current selection.
fn block_click(
    mu: &mut MatrixUi,
    targets: &[u32],
    sources: &[u32],
    ti: usize,
    si: usize,
    add: bool,
) {
    match mu.block_anchor.take() {
        None => {
            if !add {
                mu.targets_sel.clear();
                mu.sources_sel.clear();
            }
            mu.targets_sel.insert(targets[ti]);
            mu.sources_sel.insert(sources[si]);
            mu.block_anchor = Some((ti, si));
        }
        Some((at, as_)) => {
            let bt = index_range(targets, at, ti);
            let bs = index_range(sources, as_, si);
            if add {
                mu.targets_sel.extend(bt);
                mu.sources_sel.extend(bs);
            } else {
                mu.targets_sel = bt;
                mu.sources_sel = bs;
            }
            mu.anchor_t = Some(ti);
            mu.anchor_s = Some(si);
        }
    }
    mu.sel_target = Some(targets[ti]);
    mu.sel_source = Some(sources[si]);
}

/// Signals at display indices `a..=b` (either order).
fn index_range(list: &[u32], a: usize, b: usize) -> BTreeSet<u32> {
    let (lo, hi) = (a.min(b), a.max(b).min(list.len().saturating_sub(1)));
    list.get(lo..=hi).unwrap_or(&[]).iter().copied().collect()
}

/// Selected signals in display order.
fn ordered(sel: &BTreeSet<u32>, list: &[u32]) -> Vec<u32> {
    list.iter().filter(|x| sel.contains(x)).copied().collect()
}

/// Header click with the usual list-selection modifiers.
fn header_click(
    set: &mut BTreeSet<u32>,
    anchor: &mut Option<usize>,
    focus: &mut Option<u32>,
    list: &[u32],
    idx: usize,
    mods: egui::Modifiers,
) {
    let n = list[idx];
    if mods.shift {
        let range = index_range(list, anchor.unwrap_or(idx), idx);
        if mods.command {
            set.extend(range);
        } else {
            *set = range;
        }
        *focus = Some(n);
    } else if mods.command {
        if !set.remove(&n) {
            set.insert(n);
        }
        *anchor = Some(idx);
        *focus = set.contains(&n).then_some(n).or(*focus);
    } else if set.len() == 1 && set.contains(&n) {
        set.clear();
        *focus = None;
        *anchor = None;
    } else {
        *set = BTreeSet::from([n]);
        *focus = Some(n);
        *anchor = Some(idx);
    }
}

/// Whether a target may have more than one source.
fn multi_allowed(m: &MatrixState) -> bool {
    m.matrix_type() == MatrixType::NToN && m.contents.maximum_connects_per_target != Some(1)
}

/// Planned (target, sources) assignments for the current multi-selection.
fn bulk_plan(
    m: &MatrixState,
    mu: &MatrixUi,
    targets: &[u32],
    sources: &[u32],
) -> Vec<(u32, Vec<u32>)> {
    let ts = ordered(&mu.targets_sel, targets);
    let ss = ordered(&mu.sources_sel, sources);
    if ts.is_empty() || ss.is_empty() {
        return vec![];
    }
    let fan_out = mu.bulk_mode == BulkMode::FanOut && multi_allowed(m);
    ts.iter()
        .enumerate()
        .filter_map(|(i, t)| {
            if fan_out {
                Some((*t, ss.clone()))
            } else if i < ss.len() {
                Some((*t, vec![ss[i]]))
            } else if mu.wrap_sources {
                Some((*t, vec![ss[i % ss.len()]]))
            } else {
                None
            }
        })
        .collect()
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
    bulk_panel(ui, ctx, path, m, mu, targets, sources, &name_t, &name_s);
    ui.separator();
    ui.strong("Focus");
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

#[allow(clippy::too_many_arguments)]
fn bulk_panel(
    ui: &mut egui::Ui,
    ctx: &mut Ctx,
    path: &[u32],
    m: &MatrixState,
    mu: &mut MatrixUi,
    targets: &[u32],
    sources: &[u32],
    name_t: &dyn Fn(u32) -> String,
    name_s: &dyn Fn(u32) -> String,
) {
    let ts = ordered(&mu.targets_sel, targets);
    let ss = ordered(&mu.sources_sel, sources);
    let multi = multi_allowed(m);

    ui.horizontal(|ui| {
        ui.strong("Bulk connect");
        ui.label(RichText::new(format!("{} targets × {} sources", ts.len(), ss.len())).weak());
    });
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("All targets").clicked() {
            mu.targets_sel = targets.iter().copied().collect();
        }
        if ui.small_button("All sources").clicked() {
            mu.sources_sel = sources.iter().copied().collect();
        }
        if ui
            .add_enabled(
                !ts.is_empty() || !ss.is_empty(),
                egui::Button::new("Clear selection").small(),
            )
            .clicked()
        {
            mu.targets_sel.clear();
            mu.sources_sel.clear();
            mu.block_anchor = None;
        }
    });
    if mu.block_anchor.is_some() {
        ui.colored_label(
            Color32::from_rgb(230, 170, 40),
            "Shift+click the opposite corner crosspoint to select the block.",
        );
    }
    if ts.is_empty() && ss.is_empty() {
        ui.label(
            RichText::new(
                "Select several targets and sources: shift+click a crosspoint, then shift+click \
                 the opposite corner to select the block between them. Headers: ctrl+click to \
                 add/remove, shift+click for a range.",
            )
            .weak(),
        );
        return;
    }

    ui.horizontal(|ui| {
        ui.radio_value(&mut mu.bulk_mode, BulkMode::Pairs, "1:1 in order")
            .on_hover_text("1st selected target ← 1st selected source, 2nd ← 2nd, …");
        ui.add_enabled_ui(multi, |ui| {
            ui.radio_value(&mut mu.bulk_mode, BulkMode::FanOut, "Each ← all sources")
                .on_hover_text("Every selected target gets all selected sources (nToN matrices)")
                .on_disabled_hover_text(
                    "Only for nToN matrices that allow several sources per target",
                );
        });
    });
    if !multi {
        mu.bulk_mode = BulkMode::Pairs;
    }
    if mu.bulk_mode == BulkMode::Pairs {
        ui.checkbox(&mut mu.wrap_sources, "Repeat sources")
            .on_hover_text("With fewer sources than targets, start again at the first source.\nOne source + many targets = route it to all of them.");
    }
    if multi {
        ui.checkbox(&mut mu.replace, "Replace existing connections")
            .on_hover_text("On: absolute (targets get exactly the planned sources).\nOff: add to the targets' current sources.");
    }
    ui.checkbox(&mut mu.preview, "Preview in grid");

    let plan = bulk_plan(m, mu, targets, sources);
    if !plan.is_empty() {
        egui::CollapsingHeader::new(format!("Plan: {} target(s)", plan.len()))
            .id_salt(("bulk-plan", path.to_vec()))
            .show(ui, |ui| {
                for (t, srcs) in plan.iter().take(32) {
                    let names: Vec<String> = srcs.iter().map(|s| name_s(*s)).collect();
                    ui.label(
                        RichText::new(format!("{} ← {}", name_t(*t), names.join(", "))).small(),
                    );
                }
                if plan.len() > 32 {
                    ui.label(
                        RichText::new(format!("… {} more", plan.len() - 32))
                            .weak()
                            .small(),
                    );
                }
            });
    }
    if mu.bulk_mode == BulkMode::Pairs && !mu.wrap_sources && ts.len() > ss.len() && !ss.is_empty()
    {
        ui.colored_label(
            Color32::from_rgb(230, 170, 40),
            format!(
                "{} target(s) without a source are skipped.",
                ts.len() - ss.len()
            ),
        );
    }
    if mu.bulk_mode == BulkMode::Pairs && ss.len() > ts.len() && !ts.is_empty() {
        ui.colored_label(
            Color32::from_rgb(230, 170, 40),
            format!(
                "{} source(s) beyond the number of targets are unused.",
                ss.len() - ts.len()
            ),
        );
    }

    let mut send: Vec<Connection> = vec![];
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!plan.is_empty(), egui::Button::new("Connect"))
            .on_hover_text("Send the planned connections in one message")
            .clicked()
        {
            let op = if !multi || mu.replace {
                ConnectionOperation::Absolute
            } else {
                ConnectionOperation::Connect
            };
            send = plan
                .iter()
                .map(|(t, srcs)| Connection {
                    target: *t,
                    sources: Some(srcs.clone()),
                    operation: Some(op),
                    disposition: None,
                })
                .collect();
        }
        if ui
            .add_enabled(
                !ts.is_empty() && !ss.is_empty(),
                egui::Button::new("Disconnect"),
            )
            .on_hover_text("Disconnect the selected sources from the selected targets")
            .clicked()
        {
            send = ts
                .iter()
                .filter_map(|t| {
                    let srcs: Vec<u32> = ss
                        .iter()
                        .copied()
                        .filter(|s| m.is_connected(*t, *s))
                        .collect();
                    (!srcs.is_empty()).then_some(Connection {
                        target: *t,
                        sources: Some(srcs),
                        operation: Some(ConnectionOperation::Disconnect),
                        disposition: None,
                    })
                })
                .collect();
        }
        if ui
            .add_enabled(!ts.is_empty(), egui::Button::new("Clear targets"))
            .on_hover_text("Remove all sources from the selected targets (absolute, empty)")
            .clicked()
        {
            send = ts
                .iter()
                .map(|t| Connection {
                    target: *t,
                    sources: Some(vec![]),
                    operation: Some(ConnectionOperation::Absolute),
                    disposition: None,
                })
                .collect();
        }
    });
    if !send.is_empty() {
        ctx.client.send(Request::MatrixConnectMany {
            path: path.to_vec(),
            connections: send,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ember::glow::MatrixContents;

    fn matrix(t: MatrixType) -> MatrixState {
        MatrixState {
            contents: MatrixContents {
                matrix_type: Some(t),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn header_click_modifiers() {
        let list = [1, 3, 5, 7, 9];
        let (mut set, mut anchor, mut focus) = (BTreeSet::new(), None, None);
        let none = egui::Modifiers::NONE;
        let ctrl = egui::Modifiers {
            command: true,
            ctrl: true,
            ..Default::default()
        };
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        header_click(&mut set, &mut anchor, &mut focus, &list, 1, none);
        assert_eq!(set, BTreeSet::from([3]));
        header_click(&mut set, &mut anchor, &mut focus, &list, 3, shift);
        assert_eq!(set, BTreeSet::from([3, 5, 7]));
        header_click(&mut set, &mut anchor, &mut focus, &list, 0, ctrl);
        assert_eq!(set, BTreeSet::from([1, 3, 5, 7]));
        header_click(&mut set, &mut anchor, &mut focus, &list, 2, ctrl);
        assert_eq!(set, BTreeSet::from([1, 3, 7]));
        header_click(&mut set, &mut anchor, &mut focus, &list, 4, none);
        assert_eq!(set, BTreeSet::from([9]));
        header_click(&mut set, &mut anchor, &mut focus, &list, 4, none);
        assert!(set.is_empty() && focus.is_none());
    }

    #[test]
    fn shift_click_block() {
        let targets = [0, 1, 2, 3, 4];
        let sources = [10, 11, 12, 13];
        let mut mu = MatrixUi::default();
        block_click(&mut mu, &targets, &sources, 3, 2, false);
        assert_eq!(mu.block_anchor, Some((3, 2)));
        assert_eq!((mu.targets_sel.len(), mu.sources_sel.len()), (1, 1));
        // Opposite corner, in either direction.
        block_click(&mut mu, &targets, &sources, 1, 0, false);
        assert_eq!(mu.block_anchor, None);
        assert_eq!(mu.targets_sel, BTreeSet::from([1, 2, 3]));
        assert_eq!(mu.sources_sel, BTreeSet::from([10, 11, 12]));
        // A new shift+click starts a new block; with ctrl it adds.
        block_click(&mut mu, &targets, &sources, 4, 3, true);
        block_click(&mut mu, &targets, &sources, 4, 3, true);
        assert_eq!(mu.targets_sel, BTreeSet::from([1, 2, 3, 4]));
        block_click(&mut mu, &targets, &sources, 0, 0, false);
        assert_eq!(mu.targets_sel, BTreeSet::from([0]));
    }

    #[test]
    fn plans() {
        let targets = [0, 1, 2, 3];
        let sources = [10, 11, 12];
        let mut mu = MatrixUi {
            targets_sel: BTreeSet::from([0, 1, 2, 3]),
            sources_sel: BTreeSet::from([10, 11]),
            ..Default::default()
        };
        let one = matrix(MatrixType::OneToN);
        assert_eq!(
            bulk_plan(&one, &mu, &targets, &sources),
            vec![(0, vec![10]), (1, vec![11]), (2, vec![10]), (3, vec![11])]
        );
        mu.wrap_sources = false;
        assert_eq!(
            bulk_plan(&one, &mu, &targets, &sources),
            vec![(0, vec![10]), (1, vec![11])]
        );
        // Fan-out is ignored for oneToN, used for nToN.
        mu.bulk_mode = BulkMode::FanOut;
        assert_eq!(bulk_plan(&one, &mu, &targets, &sources).len(), 2);
        let n = matrix(MatrixType::NToN);
        assert_eq!(bulk_plan(&n, &mu, &targets, &sources)[3], (3, vec![10, 11]));
        assert_eq!(index_range(&targets, 3, 1), BTreeSet::from([1, 2, 3]));
    }
}
