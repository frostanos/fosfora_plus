use crate::ui::theme::tokens::SMALL_SIZE;
use std::collections::{HashMap, HashSet};

use egui::{
    Color32, Context, Id, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    epaint::CubicBezierShape, pos2,
};

use crate::bindings::bus::BindingBus;
use crate::bindings::templates;
use crate::bindings::types::*;
use crate::ui::theme::colors::theme_colors;

use super::binding_helpers::*;

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum ScopeTab {
    Effect,
    Global,
}

/// Which layer the matrix is about. The default follows the stack's selected
/// layer; "All layers" is the old everything-at-once view; a pinned layer
/// keeps showing one layer even when the stack moves on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LayerFilter {
    /// The stack's active layer — the default.
    #[default]
    Active,
    /// Every layer's cards and targets.
    All,
    /// One fixed layer, independent of the stack selection.
    Pinned(usize),
}

/// One end of a binding the user has clicked, waiting for the other.
///
/// The two side columns used to be read-only meters: the only way to make a
/// binding was to scroll the middle column to the bottom, press "+ New Binding",
/// then pick both ends from combo boxes that re-listed all ~330 sources and
/// ~150 targets with no filter. Clicking a row on either side now arms it, and
/// clicking a row on the other side completes the binding.
#[derive(Clone, PartialEq, Debug)]
pub enum ArmedEnd {
    Source(String),
    Target(BindingTarget),
}

pub struct BindingMatrixState {
    pub open: bool,
    pub scope_tab: ScopeTab,
    pub layer_filter: LayerFilter,
    /// Row index of a transform being drag-reordered in the expanded card.
    /// Lives across frames while the pointer is held; cleared on release and
    /// whenever the matrix closes.
    pub xf_drag: Option<usize>,
    /// Half-finished binding: click a source then a target, or the reverse.
    pub armed: Option<ArmedEnd>,
    /// Case-insensitive row filters for the two side columns. Without these the
    /// only way through the list was scrolling.
    pub source_filter: String,
    pub target_filter: String,
    pub collapsed_source_groups: HashSet<String>,
    /// What the collapse-all button reports. Tracked explicitly because the source
    /// list now starts with the long groups collapsed, so "is the collapsed set empty"
    /// is no longer the same question.
    pub source_groups_collapsed: bool,
    /// Target groups the user has opened. Inverted relative to the source side,
    /// and deliberately: target group ids are partly dynamic (`Layer 2 • Raster`),
    /// so a *collapsed* set could only ever be filled from a hardcoded list of the
    /// seven fixed ones — which is exactly how "Collapse all" came to silently
    /// skip the per-layer param groups, the biggest ones on screen. Tracking what
    /// is open needs no such list: collapse-all is `clear()`.
    pub expanded_target_groups: HashSet<String>,
    pub expanded_binding_id: Option<String>,
    // Position tracking for connection lines (rebuilt each frame)
    pub source_positions: HashMap<String, Pos2>,
    pub target_positions: HashMap<BindingTarget, Pos2>,
    pub card_positions: HashMap<String, (Pos2, Pos2)>,
    /// Visible band of each column's scroll area this frame — curve endpoints
    /// are clamped into these so scrolled-off rows don't paint cables across
    /// the header/footer.
    pub source_viewport: Rect,
    pub card_viewport: Rect,
    pub target_viewport: Rect,
    /// Card under the pointer this frame — its cables brighten, others dim.
    pub hovered_binding_id: Option<String>,
    pub flow_phase: f32,
    /// Cached texture handles for WS bridge preview thumbnails.
    pub preview_textures: HashMap<String, egui::TextureHandle>,
    /// A tour opened it, and it goes away when the tour does.
    pub held_by_tour: bool,
    /// The binding of a tour step that picks a source
    /// ([`crate::ui::tour::Matrix::PickSource`]): while that step shows, a
    /// source click changes its source instead of starting another.
    pub tour_binding: Option<BindingId>,
    /// This frame: the target a source click binds straight away, without
    /// arming the source first (the tour binding's, on its step).
    repoint: Option<BindingTarget>,
    /// Where the cards column was laid out this frame, at the width it was
    /// given.
    pub(crate) cards_rect: Rect,
}

impl BindingMatrixState {
    pub fn new() -> Self {
        Self {
            open: false,
            scope_tab: ScopeTab::Effect,
            layer_filter: LayerFilter::Active,
            xf_drag: None,
            armed: None,
            source_filter: String::new(),
            target_filter: String::new(),
            // Bands, Features and Beat stay open — they are what most patches start
            // from. The rest would push 74 sources' worth of rows above the fold.
            collapsed_source_groups: [
                "audio_loudness",
                "audio_timbre",
                "audio_structure",
                "audio_harmonic",
                "audio_stereo",
                "audio_pitch",
                "audio_key",
                "audio_mfcc",
                "audio_chroma",
                "audio_mel",
                "audio_dmfcc",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            source_groups_collapsed: false,
            // Empty = everything collapsed. A 3-layer session lists 90-150 targets
            // and they used to all render on first open in a 240px column.
            expanded_target_groups: HashSet::new(),
            expanded_binding_id: None,
            source_positions: HashMap::new(),
            target_positions: HashMap::new(),
            card_positions: HashMap::new(),
            source_viewport: Rect::NOTHING,
            card_viewport: Rect::NOTHING,
            target_viewport: Rect::NOTHING,
            hovered_binding_id: None,
            flow_phase: 0.0,
            preview_textures: HashMap::new(),
            held_by_tour: false,
            tour_binding: None,
            repoint: None,
            cards_rect: Rect::NOTHING,
        }
    }

    /// The layer the filter resolves to right now: `None` = every layer.
    pub fn resolved_layer_filter(&self, info: &BindingPanelInfo) -> Option<usize> {
        match self.layer_filter {
            LayerFilter::All => None,
            LayerFilter::Active => Some(info.active_layer),
            LayerFilter::Pinned(i) => Some(i),
        }
    }
}

/// Whether a binding or target option survives the layer filter: targets
/// with no layer of their own (post-FX, particles, uniforms, transport…)
/// always show; layer-bound ones only on their layer.
fn target_in_layer_view(target: &BindingTarget, layer: Option<usize>) -> bool {
    layer.map_or(true, |l| target.layer().map_or(true, |tl| tl == l))
}

// ---------------------------------------------------------------------------
// Main draw function
// ---------------------------------------------------------------------------

/// One frame of the matrix, as the app runs it: take the requests to open
/// it, then draw it if it is open. `main.rs` and the shell tests both call
/// this, so the tests open and drive the matrix the way the app does.
/// `info` is built only when the matrix shows.
///
/// The requests, all from the interface drawn earlier in the frame:
/// - `open_binding_matrix`: open it.
/// - `bind_param` (layer, control): a control's Bind. Open its binding if
///   it has one, else pick it as the target, so one click on a source
///   finishes the binding.
/// - a tour step: the tour holds the matrix open or shut while it shows
///   ([`crate::ui::tour::matrix_wanted`]), and may ask for the selected
///   layer's first control as the target. A matrix the tour opened closes
///   when the tour ends.
pub fn frame(
    ctx: &Context,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    info: impl FnOnce() -> BindingPanelInfo,
) {
    let (open_requested, bind_param, arm_first) = ctx.data_mut(|d| {
        (
            d.remove_temp::<bool>(Id::new("open_binding_matrix"))
                .unwrap_or(false),
            d.remove_temp::<(usize, String)>(Id::new("bind_param")),
            d.remove_temp::<bool>(Id::new(crate::ui::tour::ARM_FIRST_PARAM))
                .unwrap_or(false),
        )
    });
    if open_requested || bind_param.is_some() {
        state.open = true;
        ctx.data_mut(|d| d.insert_temp(Id::new("binding_matrix_just_opened"), true));
    }
    match crate::ui::tour::matrix_wanted(ctx) {
        Some(want) => {
            state.held_by_tour = want;
            state.open = want;
        }
        // Skipped or ended on a step inside it: the tour opened it, so
        // leaving the tour puts it away, as Esc in main.rs would.
        None if state.held_by_tour => {
            state.held_by_tour = false;
            state.open = false;
        }
        None => {}
    }
    if !state.open {
        // A drag that outlived the matrix would otherwise commit a phantom
        // move the next time it opens.
        state.xf_drag = None;
        return;
    }
    let info = info();
    let param = bind_param.or_else(|| {
        arm_first
            .then(|| info.active_param_names().first().cloned())
            .flatten()
            .map(|p| (info.active_layer, p))
    });
    if let Some((layer, param)) = param {
        let effect = info
            .layers
            .iter()
            .find(|l| l.index == layer)
            .map(|l| l.effect_name.clone())
            .unwrap_or_default();
        let target = BindingTarget::Param {
            layer,
            effect,
            param,
        };
        let opened = focus_target(state, bus, &info, target);
        if arm_first {
            // The tour's pick-a-source step: its binding is the one the
            // control already has (back on the step, or made before the
            // tour), else the one the first click makes.
            state.tour_binding = opened;
        }
    }
    draw_binding_matrix(ctx, state, bus, &info);
}

/// Show `target`: its binding's card open if something drives it, else the
/// target picked, waiting for a source. Either way its group is open in the
/// right-hand column. Returns the binding it opened, if it opened one.
fn focus_target(
    state: &mut BindingMatrixState,
    bus: &BindingBus,
    info: &BindingPanelInfo,
    target: BindingTarget,
) -> Option<BindingId> {
    state.source_filter.clear();
    state.target_filter.clear();
    // A layer-bound target the filter hides would focus an invisible card:
    // pin the filter to that layer, so what the click asked for is what shows.
    if let Some(l) = target.layer() {
        let shown = match state.layer_filter {
            LayerFilter::All => true,
            LayerFilter::Active => info.active_layer == l,
            LayerFilter::Pinned(p) => p == l,
        };
        if !shown {
            state.layer_filter = LayerFilter::Pinned(l);
        }
    }
    if let BindingTarget::Param { layer, effect, .. } = &target {
        state
            .expanded_target_groups
            .insert(param_group_label(*layer, effect));
    }
    match bus
        .bindings
        .iter()
        .find(|b| !b.source.is_empty() && b.target.same_destination(&target))
    {
        Some(b) => {
            state.scope_tab = match b.scope {
                BindingScope::Preset => ScopeTab::Effect,
                BindingScope::Global => ScopeTab::Global,
            };
            state.expanded_binding_id = Some(b.id.clone());
            state.armed = None;
            Some(b.id.clone())
        }
        None => {
            // A layer's control belongs with the preset.
            state.scope_tab = ScopeTab::Effect;
            state.armed = Some(ArmedEnd::Target(target));
            None
        }
    }
}

pub fn draw_binding_matrix(
    ctx: &Context,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    info: &BindingPanelInfo,
) {
    if !state.open {
        return;
    }

    ctx.request_repaint();

    // Advance flow phase
    let dt = ctx.input(|i| i.predicted_dt);
    state.flow_phase = (state.flow_phase + dt * 0.8) % 1.0;

    // Clear position maps
    state.source_positions.clear();
    state.target_positions.clear();
    state.card_positions.clear();
    state.hovered_binding_id = None;

    // A tour holds the matrix open while a step points into it (#3127): the
    // ways to close it are off, and it draws under the tour's dimming.
    let touring = crate::ui::tour::is_running(ctx);

    // In the workspace the matrix covers Build's stack and inspector and stops
    // at the output column (#3125); without one it has the whole window.
    let bounded = crate::ui::modal::bounds(ctx);
    #[allow(deprecated)]
    let screen = bounded.unwrap_or_else(|| ctx.input(|i| i.screen_rect()));
    let tc = theme_colors(ctx);

    // Backdrop: dims what the matrix covers. In the workspace it also takes
    // the clicks, so nothing under the matrix reacts to them.
    let mut backdrop_layer = None;
    if bounded.is_some() {
        let r = crate::ui::modal::backdrop(ctx, "matrix_backdrop", screen);
        backdrop_layer = Some(r.layer_id);
    } else {
        let backdrop_layer = egui::LayerId::new(Order::Middle, Id::new("matrix_backdrop"));
        let painter = ctx.layer_painter(backdrop_layer);
        painter.rect_filled(screen, 0.0, tc.backdrop);
    }

    // Reads LAST frame's popup state (sampled before this frame's widgets),
    // so the click/Esc that dismisses a popup — source picker, target combo,
    // "+ Add", all of which overhang the panel — can't also close the overlay.
    let popup_was_open = egui::Popup::is_any_open(ctx);

    // Escape closes (egui itself closes an open popup on Escape)
    let esc_pressed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if esc_pressed && !popup_was_open {
        state.open = false;
        return;
    }

    // Area for the matrix content — centered on window width, max width capped
    let margin = if bounded.is_some() { 12.0 } else { 40.0 };
    let frame_pad = 12.0; // inner_margin on the frame below
    let max_w = 1200.0;
    let actual_w = (screen.width() - margin * 2.0).min(max_w);
    let x_offset = (screen.width() - actual_w) / 2.0;
    let content_rect = Rect::from_min_max(
        pos2(screen.min.x + x_offset, screen.min.y + margin),
        pos2(screen.min.x + x_offset + actual_w, screen.max.y - margin),
    );

    // Foreground, over its backdrop; during a tour, Middle, where the tour's
    // dimming can cover it. Middle is also where the backdrop is, so the
    // matrix is made the backdrop's sublayer: egui puts it directly above
    // the backdrop and leaves the dimming over both.
    let order = if touring {
        Order::Middle
    } else {
        Order::Foreground
    };
    let area_resp = egui::Area::new(Id::new("binding_matrix_area"))
        .order(order)
        .fixed_pos(content_rect.min)
        .show(ctx, |ui| {
            // Solid, like every other surface of the interface: the output
            // behind it is dimmed by the backdrop, not read through it.
            let frame = egui::Frame::new()
                .fill(tc.panel)
                .stroke(egui::Stroke::new(1.0_f32, tc.card_border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(12));

            frame.show(ui, |ui| {
                // Subtract frame inner margin so the outer Area matches content_rect exactly
                let inner_size = content_rect.size() - egui::vec2(frame_pad * 2.0, frame_pad * 2.0);
                ui.set_min_size(inner_size);
                ui.set_max_size(inner_size);

                // Ensure all popup/select list backgrounds are fully opaque
                ui.visuals_mut().window_fill = tc.card_bg;
                ui.visuals_mut().extreme_bg_color = tc.meter_bg;

                // Header
                draw_header(ui, state, bus, info);
                ui.add_space(8.0);

                // One target-option build per frame, shared by both columns —
                // narrowed by the layer filter, so the target column and the
                // card pickers only offer what the current view is about.
                let layer_view = state.resolved_layer_filter(info);
                let targets: Vec<_> = build_target_options(info)
                    .into_iter()
                    .filter(|o| target_in_layer_view(&o.id, layer_view))
                    .collect();

                // On the tour's pick-a-source step, once its binding exists,
                // a source click is that binding's new source.
                let picking = crate::ui::tour::picks_source(ui.ctx());
                let tour_binding = state
                    .tour_binding
                    .clone()
                    .filter(|id| picking && bus.get_binding(id).is_some());
                state.repoint = tour_binding
                    .as_ref()
                    .and_then(|id| bus.get_binding(id))
                    .map(|b| b.target.clone());

                // Three columns
                let avail = ui.available_size();
                let col_source_w = 240.0;
                let col_target_w = 240.0;
                let col_center_w = (avail.x - col_source_w - col_target_w - 24.0).max(200.0);

                // The three columns are cards on the frame.
                let side_bg = tc.card_bg;
                let side_pad = 6.0;

                // Set by whichever column completed a click-to-bind this frame;
                // both borrow the bus immutably for their meters, so the insert
                // happens once, after the columns are done.
                let mut pending_bind: Option<(String, BindingTarget)> = None;

                ui.horizontal(|ui| {
                    // Left: Sources — padded with bg
                    let left_bg_idx = ui.painter().add(egui::Shape::Noop);
                    let left_resp = ui.vertical(|ui| {
                        ui.set_width(col_source_w + side_pad * 2.0);
                        ui.set_height(avail.y - 60.0);
                        ui.add_space(side_pad);
                        ui.indent(Id::new("src_pad"), |ui| {
                            ui.set_width(col_source_w);
                            if let Some(b) = draw_source_column(ui, state, bus) {
                                pending_bind = Some(b);
                            }
                        });
                    });
                    let col = left_resp.response.rect;
                    crate::ui::tour::anchor(ui, crate::ui::tour::Anchor::MatrixSources, col);
                    ui.painter().set(
                        left_bg_idx,
                        egui::Shape::rect_filled(left_resp.response.rect, 6.0, side_bg),
                    );

                    ui.add_space(8.0);

                    // Center: Binding cards
                    let center_bg_idx = ui.painter().add(egui::Shape::Noop);
                    let center_resp = ui.vertical(|ui| {
                        ui.set_width(col_center_w);
                        ui.set_height(avail.y - 60.0);
                        draw_center_column(ui, state, bus, info, &targets);
                    });
                    let col = center_resp.response.rect;
                    // The width it is given: a row too wide for it widens
                    // the response instead of stopping at the edge.
                    state.cards_rect =
                        Rect::from_min_size(col.min, egui::vec2(col_center_w, col.height()));
                    crate::ui::tour::anchor(ui, crate::ui::tour::Anchor::MatrixCards, col);
                    ui.painter().set(
                        center_bg_idx,
                        egui::Shape::rect_filled(center_resp.response.rect, 6.0, side_bg),
                    );

                    ui.add_space(8.0);

                    // Right: Targets — padded with bg
                    let right_bg_idx = ui.painter().add(egui::Shape::Noop);
                    let right_resp = ui.vertical(|ui| {
                        ui.set_width(col_target_w + side_pad * 2.0);
                        ui.set_height(avail.y - 60.0);
                        ui.add_space(side_pad);
                        ui.indent(Id::new("tgt_pad"), |ui| {
                            ui.set_width(col_target_w);
                            if let Some(b) = draw_target_column(ui, state, bus, &targets) {
                                pending_bind = Some(b);
                            }
                        });
                    });
                    let col = right_resp.response.rect;
                    crate::ui::tour::anchor(ui, crate::ui::tour::Anchor::MatrixTargets, col);
                    ui.painter().set(
                        right_bg_idx,
                        egui::Shape::rect_filled(right_resp.response.rect, 6.0, side_bg),
                    );
                });

                // A click-to-bind completed: create it and open its card, so the
                // transforms and the name are one click away rather than a hunt.
                if let Some((source, target)) = pending_bind {
                    let id = match tour_binding {
                        Some(id) => {
                            if let Some(b) = bus.get_binding_mut(&id) {
                                b.source = source;
                            }
                            id
                        }
                        None => {
                            let scope = match state.scope_tab {
                                ScopeTab::Effect => BindingScope::Preset,
                                ScopeTab::Global => BindingScope::Global,
                            };
                            let id = bus.add_binding(source, target, scope);
                            if picking {
                                state.tour_binding = Some(id.clone());
                            }
                            id
                        }
                    };
                    state.expanded_binding_id = Some(id);
                }

                // Footer
                draw_footer(ui, state, bus);
            });
        });

    if touring && let Some(backdrop) = backdrop_layer {
        ctx.set_sublayer(backdrop, area_resp.response.layer_id);
    }

    // Close on click outside the content area (skip on the frame the matrix was just opened)
    let just_opened = ctx.data_mut(|d| {
        d.get_temp::<bool>(egui::Id::new("binding_matrix_just_opened"))
            .unwrap_or(false)
    });
    if just_opened {
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("binding_matrix_just_opened"), false);
        });
    } else {
        // Beside the matrix, but not on the output column it leaves open.
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_click()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    !area_resp.response.rect.contains(pos) && screen.contains(pos)
                })
        });
        if clicked_outside && !popup_was_open && !touring {
            state.open = false;
        }
    }

    // Draw connection lines (Pass 2 — after layout), over the columns on
    // the matrix's own layer, so whatever covers the matrix covers them.
    draw_connections(ctx, area_resp.response.layer_id, state, bus);
}

/// A row's dot in the side columns: filled in `color` when the row is bound,
/// an outline in the dim text color when not, so bound reads without hue.
fn bound_dot(ui: &egui::Ui, center: egui::Pos2, radius: f32, bound: bool, color: Color32) {
    let tc = theme_colors(ui.ctx());
    if bound {
        ui.painter().circle_filled(center, radius, color);
    } else {
        ui.painter().circle_stroke(
            center,
            radius - 0.5,
            egui::Stroke::new(1.0_f32, tc.text_dim),
        );
    }
}

// ---------------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------------

fn draw_header(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    info: &BindingPanelInfo,
) {
    let tc = theme_colors(ui.ctx());

    ui.horizontal(|ui| {
        // Title
        ui.label(
            RichText::new("BINDING MATRIX")
                .size(14.0)
                .strong()
                .color(tc.text_primary),
        );

        ui.add_space(10.0);

        // WHAT AM I EDITING. Templates land on the active layer and every target
        // is pinned to a layer index, but nothing on screen said which layer that
        // was — so with a stack loaded it was guesswork.
        {
            let active = info.layers.iter().find(|l| l.index == info.active_layer);
            let (label, known) = match active {
                Some(l) if !l.effect_name.is_empty() => (
                    format!("Layer {} \u{2022} {}", l.index + 1, l.effect_name),
                    true,
                ),
                _ => (
                    format!("Layer {} \u{2022} no effect", info.active_layer + 1),
                    false,
                ),
            };
            let fg = if known { tc.accent } else { tc.text_dim };
            let galley = ui.painter().layout_no_wrap(
                label.clone(),
                egui::FontId::proportional(SMALL_SIZE),
                fg,
            );
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(galley.size().x + 16.0, 22.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, 4.0, fg.linear_multiply(0.16));
            ui.painter().rect_stroke(
                rect,
                4.0,
                Stroke::new(1.0_f32, fg.linear_multiply(0.5)),
                StrokeKind::Inside,
            );
            ui.painter().galley(
                pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
                galley,
                fg,
            );
            resp.on_hover_text(if known {
                "Templates apply here, and the Params group below belongs to this layer.\n\
                 Select a different layer in the stack to bind that one."
            } else {
                "This layer has no effect loaded, so it has no parameters to bind."
            });
        }

        ui.add_space(12.0);

        // Source type legend dots
        let legend = |ui: &mut egui::Ui, color: Color32, label: &str| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.0, color);
                ui.label(
                    RichText::new(label)
                        .size(SMALL_SIZE)
                        .color(tc.text_secondary),
                );
            });
        };
        legend(ui, AUDIO_COLOR, "Audio");
        legend(ui, MIDI_COLOR, "MIDI");
        legend(ui, OSC_COLOR, "OSC");
        legend(ui, WS_COLOR, "WS");

        ui.add_space(12.0);

        // Scope tabs
        // The active tab is the inverted selection fill (#3125).
        let tab_btn = |ui: &mut egui::Ui, label: &str, active: bool| -> egui::Response {
            let color = if active {
                tc.on_selection
            } else {
                tc.text_secondary
            };
            let fill = if active {
                tc.selection
            } else {
                Color32::TRANSPARENT
            };
            ui.add(
                egui::Button::new(RichText::new(label).size(SMALL_SIZE).color(color))
                    .fill(fill)
                    .corner_radius(4.0)
                    .min_size(egui::vec2(60.0, 20.0)),
            )
        };
        // Tab counts follow the layer filter: the number is what clicking
        // the tab would show, not a global total.
        let layer_view = state.resolved_layer_filter(info);
        let (fx_on, gl_on) = bus
            .bindings
            .iter()
            .filter(|b| b.enabled && target_in_layer_view(&b.target, layer_view))
            .fold((0usize, 0usize), |(f, g), b| {
                if b.scope == BindingScope::Preset {
                    (f + 1, g)
                } else {
                    (f, g + 1)
                }
            });
        // "Preset", not "Effect": these are saved with the preset, whichever
        // effects it runs (the scope has always been BindingScope::Preset).
        let fx_label = if fx_on > 0 {
            format!("Preset ({fx_on})")
        } else {
            "Preset".to_string()
        };
        let gl_label = if gl_on > 0 {
            format!("Global ({gl_on})")
        } else {
            "Global".to_string()
        };
        let fx = tab_btn(ui, &fx_label, state.scope_tab == ScopeTab::Effect)
            .on_hover_text("Saved with the preset when you save it");
        if fx.clicked() {
            state.scope_tab = ScopeTab::Effect;
        }
        let gl = tab_btn(ui, &gl_label, state.scope_tab == ScopeTab::Global)
            .on_hover_text("Kept whichever preset is loaded");
        if gl.clicked() {
            state.scope_tab = ScopeTab::Global;
        }

        // Templates
        ui.add_space(8.0);
        let templates = egui::ComboBox::from_id_salt("matrix_templates")
            .selected_text(RichText::new("Templates").size(SMALL_SIZE))
            .width(100.0)
            .show_ui(ui, |ui| {
                for tmpl in templates::builtin_templates() {
                    if ui
                        .button(RichText::new(tmpl.name).size(SMALL_SIZE))
                        .on_hover_text(tmpl.description)
                        .clicked()
                    {
                        bus.apply_template(
                            tmpl,
                            info.active_layer,
                            info.active_effect_name(),
                            info.active_param_names(),
                        );
                        // Templates are Preset-scoped; land the user where the
                        // new cards actually are instead of a silent no-op view.
                        state.scope_tab = ScopeTab::Effect;
                    }
                }
            });

        // Layer filter — whose cards and targets the matrix is about.
        ui.add_space(8.0);
        {
            let selected_label = match state.layer_filter {
                LayerFilter::Active => "Active layer".to_string(),
                LayerFilter::All => "All layers".to_string(),
                LayerFilter::Pinned(i) => match info.layers.iter().find(|l| l.index == i) {
                    Some(l) if !l.effect_name.is_empty() => {
                        format!("Layer {} \u{2022} {}", i + 1, l.effect_name)
                    }
                    _ => format!("Layer {}", i + 1),
                },
            };
            let mut sel = state.layer_filter;
            egui::ComboBox::from_id_salt("matrix_layer_filter")
                .selected_text(RichText::new(&selected_label).size(SMALL_SIZE))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut sel, LayerFilter::Active, "Active layer")
                        .on_hover_text("Follow the stack: show the selected layer's bindings");
                    ui.selectable_value(&mut sel, LayerFilter::All, "All layers")
                        .on_hover_text("Every layer's bindings and targets at once");
                    ui.separator();
                    for l in &info.layers {
                        let label = if l.effect_name.is_empty() {
                            format!("Layer {} \u{2022} no effect", l.index + 1)
                        } else {
                            format!("Layer {} \u{2022} {}", l.index + 1, l.effect_name)
                        };
                        ui.selectable_value(&mut sel, LayerFilter::Pinned(l.index), label)
                            .on_hover_text("Pin the view to this layer");
                    }
                });
            state.layer_filter = sel;
        }
        let scope = fx.rect.union(gl.rect).union(templates.response.rect);
        crate::ui::tour::anchor(ui, crate::ui::tour::Anchor::MatrixScope, scope);

        // Right: close button
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let touring = crate::ui::tour::is_running(ui.ctx());
            if ui
                .add_enabled(
                    !touring,
                    egui::Button::new(
                        RichText::new("\u{00d7}")
                            .size(16.0)
                            .color(tc.text_secondary),
                    )
                    .frame(false),
                )
                .on_disabled_hover_text(crate::ui::tour::NOT_DURING)
                .clicked()
            {
                state.open = false;
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Source column (left)
// ---------------------------------------------------------------------------

/// A one-line filter with a clear button, shared by both side columns.
fn draw_filter_box(ui: &mut egui::Ui, filter: &mut String, id: &str) {
    let tc = theme_colors(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let width = ui.available_width() - if filter.is_empty() { 0.0 } else { 16.0 };
        ui.add(
            egui::TextEdit::singleline(filter)
                .id_salt(id)
                .hint_text(RichText::new("filter").size(SMALL_SIZE))
                .desired_width(width)
                .font(egui::FontId::proportional(SMALL_SIZE)),
        );
        if !filter.is_empty()
            && ui
                .add(
                    egui::Button::new(
                        RichText::new("\u{00d7}")
                            .size(SMALL_SIZE)
                            .color(tc.text_dim),
                    )
                    .frame(false)
                    .min_size(egui::vec2(14.0, 14.0)),
                )
                .on_hover_text("Clear filter")
                .clicked()
        {
            filter.clear();
        }
    });
}

/// Returns `(source, target)` when a click here completed a binding.
fn draw_source_column(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &BindingBus,
) -> Option<(String, BindingTarget)> {
    let tc = theme_colors(ui.ctx());

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("SOURCES")
                .size(SMALL_SIZE)
                .strong()
                .color(tc.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Explicit flag rather than `!collapsed_source_groups.is_empty()`: with the
            // long groups collapsed by default the set is non-empty on first open, and
            // deriving from emptiness showed "Expand all" with the wrong caret.
            let all_collapsed = state.source_groups_collapsed;
            let icon = if all_collapsed {
                "\u{25bc}"
            } else {
                "\u{25b6}"
            };
            let hint = if all_collapsed {
                "Expand all"
            } else {
                "Collapse all"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(icon).size(SMALL_SIZE).color(tc.text_dim))
                        .frame(false)
                        .min_size(egui::vec2(14.0, 14.0)),
                )
                .on_hover_text(hint)
                .clicked()
            {
                state.source_groups_collapsed = !all_collapsed;
                if all_collapsed {
                    state.collapsed_source_groups.clear();
                } else {
                    // Every group actually present, so nothing is missed the way
                    // the target side used to miss its per-layer groups.
                    for g in all_source_groups(&bus.last_snapshot) {
                        state.collapsed_source_groups.insert(g.id);
                    }
                }
            }
        });
    });
    ui.add_space(2.0);
    draw_filter_box(ui, &mut state.source_filter, "matrix_source_filter");
    ui.add_space(4.0);

    // A live filter opens every group with a hit, so a match cannot hide inside
    // a collapsed group.
    let filtering = !state.source_filter.trim().is_empty();

    ScrollArea::vertical()
        .id_salt("matrix_sources")
        .show(ui, |ui| {
            state.source_viewport = ui.clip_rect();
            ui.set_width(ui.available_width());

            let mut pending_bind: Option<(String, BindingTarget)> = None;

            let bound_sources: HashSet<&str> = bus
                .bindings
                .iter()
                .filter(|b| !b.source.is_empty())
                .map(|b| b.source.as_str())
                .collect();

            // One list, shared with the expanded-card picker. The two used to be
            // built separately and drifted, leaving 28 collected features listed
            // in neither.
            let groups = all_source_groups(&bus.last_snapshot);
            let mut any_row = false;

            for group in &groups {
                let keys = filter_source_keys(group, &state.source_filter);
                if keys.is_empty() {
                    continue;
                }
                any_row = true;
                let mapped = keys.iter().filter(|k| bound_sources.contains(*k)).count();
                if let Some(bind) = draw_source_group(
                    ui,
                    state,
                    bus,
                    &group.label,
                    &group.id,
                    group.color,
                    &keys,
                    mapped,
                    &bound_sources,
                    filtering,
                ) {
                    pending_bind = Some(bind);
                }
            }

            if !any_row {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if filtering {
                        "no sources match"
                    } else {
                        "no sources yet"
                    })
                    .size(SMALL_SIZE)
                    .color(tc.text_dim),
                );
            }

            // Drop cached preview textures for bridges that stopped reporting.
            let live: HashSet<String> = groups
                .iter()
                .filter_map(|g| g.id.strip_prefix("ws.").map(|s| s.to_string()))
                .collect();
            state.preview_textures.retain(|k, _| live.contains(k));

            pending_bind
        })
        .inner
}

/// Returns `(source, target)` when a click here completed a binding.
#[allow(clippy::too_many_arguments)]
fn draw_source_group(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &BindingBus,
    label: &str,
    group_id: &str,
    color: Color32,
    keys: &[&str],
    mapped_count: usize,
    bound_sources: &HashSet<&str>,
    filtering: bool,
) -> Option<(String, BindingTarget)> {
    let tc = theme_colors(ui.ctx());
    let mut pending_bind: Option<(String, BindingTarget)> = None;
    // While filtering, a group with a surviving row is shown open — otherwise the
    // hit would sit inside a collapsed group and the column would look empty.
    let collapsed = !filtering && state.collapsed_source_groups.contains(group_id);

    // Group header — full-width clickable bar with dark bg
    let avail_w = ui.available_width();
    let (header_rect, header_resp) =
        ui.allocate_exact_size(egui::vec2(avail_w, 20.0), Sense::click());
    let hovered = header_resp.hovered();

    // Dark background + subtle border
    let bg = if hovered {
        tc.hover_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        header_rect,
        3.0,
        bg,
        Stroke::new(
            1.0_f32,
            if hovered {
                tc.card_border
            } else {
                tc.hover_border
            },
        ),
        StrokeKind::Inside,
    );

    // Left color accent bar
    let accent_rect = Rect::from_min_size(header_rect.min, egui::vec2(3.0, header_rect.height()));
    ui.painter().rect_filled(
        accent_rect,
        egui::CornerRadius {
            nw: 3,
            sw: 3,
            ..Default::default()
        },
        color.linear_multiply(0.6),
    );

    // Draw contents manually positioned
    let cy = header_rect.center().y;
    let mut x = header_rect.left() + 8.0;

    // Caret
    let caret = if collapsed { "\u{25b6}" } else { "\u{25bc}" };
    ui.painter().text(
        Pos2::new(x, cy),
        egui::Align2::LEFT_CENTER,
        caret,
        egui::FontId::proportional(SMALL_SIZE),
        tc.text_secondary,
    );
    x += 12.0;

    // Label
    let label_galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(SMALL_SIZE),
        tc.text_primary,
    );
    ui.painter().galley(
        Pos2::new(x, cy - label_galley.size().y * 0.5),
        label_galley,
        tc.text_primary,
    );

    // Mapped count badge (right-aligned)
    if mapped_count > 0 {
        ui.painter().text(
            Pos2::new(header_rect.right() - 6.0, cy),
            egui::Align2::RIGHT_CENTER,
            format!("{mapped_count}"),
            egui::FontId::proportional(SMALL_SIZE),
            color,
        );
    }

    // Toggle on click
    if header_resp.clicked() {
        if state.collapsed_source_groups.contains(group_id) {
            state.collapsed_source_groups.remove(group_id);
        } else {
            state.collapsed_source_groups.insert(group_id.to_string());
        }
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // Record group header position for collapsed-group line anchoring
    if collapsed {
        let anchor = pos2(header_rect.right(), header_rect.center().y);
        for &key in keys {
            state.source_positions.insert(key.to_string(), anchor);
        }
    } else {
        // Preview thumbnail for WS bridge sources
        if let Some(source_name) = group_id.strip_prefix("ws.") {
            if let Some(jpeg_data) = bus.ws_preview_images.get(source_name) {
                draw_ws_preview(ui, state, source_name, jpeg_data);
            }
        }

        // Draw individual source rows
        for &key in keys {
            let is_bound = bound_sources.contains(key);
            let val = bus.last_snapshot.get(key).map(|(v, _)| *v).unwrap_or(0.0);

            let friendly = friendly_source_label(key);
            let armed_here = state.armed.as_ref() == Some(&ArmedEnd::Source(key.to_string()));

            let row_resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(12.0); // indent

                // Mapped dot: filled when bound, a ring when not (#3125).
                let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
                bound_dot(ui, dot_rect.center(), 2.5, is_bound, source_color(key));

                // Label
                let label_color = if is_bound {
                    tc.text_primary
                } else {
                    tc.text_secondary
                };
                ui.label(RichText::new(&friendly).size(SMALL_SIZE).color(label_color));

                // Mini bar (32x3)
                let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 3.0), Sense::hover());
                ui.painter().rect_filled(bar_rect, 1.0, tc.meter_bg);
                let fill_w = 32.0 * val.clamp(0.0, 1.0);
                if fill_w > 0.5 {
                    let fill_rect =
                        egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, 3.0));
                    ui.painter().rect_filled(
                        fill_rect,
                        1.0,
                        source_color(key).linear_multiply(0.6),
                    );
                }

                // Value
                ui.label(
                    RichText::new(format!("{val:.2}"))
                        .size(SMALL_SIZE)
                        .color(tc.text_dim),
                );

                // Right anchor dot for bezier lines
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (anchor_rect, _) =
                        ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
                    bound_dot(ui, anchor_rect.center(), 3.0, is_bound, source_color(key));
                    // Store anchor position for bezier
                    state
                        .source_positions
                        .insert(key.to_string(), anchor_rect.center());
                });
            });

            // Clicking a source arms it, or completes a binding from an armed
            // target. Both side columns were read-only meters before this.
            let rect = row_resp.response.rect;
            let click = ui.interact(
                rect,
                ui.make_persistent_id(("matrix_source_row", key)),
                Sense::click(),
            );
            if armed_here || click.hovered() {
                let fill = if armed_here {
                    tc.accent.linear_multiply(0.22)
                } else {
                    tc.hover_fill
                };
                ui.painter()
                    .rect_filled(rect.expand2(egui::vec2(2.0, 1.0)), 3.0, fill);
            }
            if click.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if click.clicked() {
                // The tour's binding takes the source; otherwise the click
                // finishes an armed target, or arms this source.
                match state
                    .repoint
                    .clone()
                    .map(ArmedEnd::Target)
                    .or(state.armed.clone())
                {
                    Some(ArmedEnd::Target(t)) => {
                        pending_bind = Some((key.to_string(), t));
                        state.armed = None;
                    }
                    Some(ArmedEnd::Source(s)) if s == key => state.armed = None,
                    _ => state.armed = Some(ArmedEnd::Source(key.to_string())),
                }
            }
        }
    }

    ui.add_space(2.0);
    pending_bind
}

/// Render a WS bridge preview thumbnail inline in the source column.
fn draw_ws_preview(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    source_name: &str,
    jpeg_data: &[u8],
) {
    // Decode JPEG → egui ColorImage, then create/update texture
    let color_image = match image::load_from_memory(jpeg_data) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba)
        }
        Err(_) => return,
    };

    let tex_id = format!("ws_preview_{source_name}");
    let handle = state
        .preview_textures
        .entry(source_name.to_string())
        .or_insert_with(|| {
            ui.ctx()
                .load_texture(&tex_id, color_image.clone(), egui::TextureOptions::LINEAR)
        });
    handle.set(color_image, egui::TextureOptions::LINEAR);

    // Size to fit panel width, maintaining aspect ratio
    let avail_w = ui.available_width() - 12.0; // match indent
    let aspect = 160.0 / 120.0;
    let img_w = avail_w.min(160.0);
    let img_h = img_w / aspect;

    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let img = egui::Image::new(handle as &egui::TextureHandle)
            .fit_to_exact_size(egui::vec2(img_w, img_h))
            .corner_radius(3.0);
        ui.add(img);
    });
    ui.add_space(2.0);
}

// ---------------------------------------------------------------------------
// Target column (right)
// ---------------------------------------------------------------------------

/// Returns `(source, target)` when a click here completed a binding — the bus is
/// borrowed immutably for the meters, so the caller does the insert.
fn draw_target_column(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &BindingBus,
    targets: &[TargetOption],
) -> Option<(String, BindingTarget)> {
    let tc = theme_colors(ui.ctx());

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("TARGETS")
                .size(SMALL_SIZE)
                .strong()
                .color(tc.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let any_open = !state.expanded_target_groups.is_empty();
            let icon = if any_open { "\u{25b6}" } else { "\u{25bc}" };
            let hint = if any_open {
                "Collapse all"
            } else {
                "Expand all"
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(icon).size(SMALL_SIZE).color(tc.text_dim))
                        .frame(false)
                        .min_size(egui::vec2(14.0, 14.0)),
                )
                .on_hover_text(hint)
                .clicked()
            {
                if any_open {
                    // No hardcoded id list, so the per-layer groups cannot be missed.
                    state.expanded_target_groups.clear();
                } else {
                    for opt in targets {
                        state
                            .expanded_target_groups
                            .insert(opt.group.as_ref().to_string());
                    }
                }
            }
        });
    });
    ui.add_space(2.0);
    draw_filter_box(ui, &mut state.target_filter, "matrix_target_filter");
    ui.add_space(4.0);

    // A live filter opens every group with a hit — otherwise a match could sit
    // inside a collapsed group and the column would look empty.
    let filtering = !state.target_filter.trim().is_empty();

    ScrollArea::vertical()
        .id_salt("matrix_targets")
        .show(ui, |ui| {
            state.target_viewport = ui.clip_rect();
            ui.set_width(ui.available_width());

            let mut pending_bind: Option<(String, BindingTarget)> = None;
            let mut current_group: &str = "";

            // Which sources drive each target, by identity rather than by a
            // string reverse-map rebuilt every frame. `same_destination` bridges
            // the legacy indexless param form.
            let mut target_bindings: HashMap<&BindingTarget, Vec<Color32>> = HashMap::new();
            for b in &bus.bindings {
                if b.target.is_unset() {
                    continue;
                }
                let color = source_color(&b.source);
                if let Some(opt) = targets.iter().find(|o| o.id.same_destination(&b.target)) {
                    target_bindings.entry(&opt.id).or_default().push(color);
                }
            }

            let mut last_header_rect: Option<Rect> = None;

            // Groups with no surviving row are dropped entirely while filtering,
            // so the column shows hits rather than a list of empty headers.
            let visible: Vec<&TargetOption> = targets
                .iter()
                .filter(|opt| target_matches(opt, &state.target_filter))
                .collect();
            if filtering && visible.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("no targets match")
                        .size(SMALL_SIZE)
                        .color(tc.text_dim),
                );
            }

            for opt in visible {
                if opt.group != current_group {
                    current_group = opt.group.as_ref();
                    let collapsed =
                        !filtering && !state.expanded_target_groups.contains(current_group);
                    let caret = if collapsed { "\u{25b6}" } else { "\u{25bc}" };

                    // Full-width clickable header bar
                    let avail_w = ui.available_width();
                    let (hdr_rect, hdr_resp) =
                        ui.allocate_exact_size(egui::vec2(avail_w, 20.0), Sense::click());
                    let hovered = hdr_resp.hovered();

                    let bg = if hovered {
                        tc.hover_fill
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect(
                        hdr_rect,
                        3.0,
                        bg,
                        Stroke::new(
                            1.0_f32,
                            if hovered {
                                tc.card_border
                            } else {
                                tc.hover_border
                            },
                        ),
                        StrokeKind::Inside,
                    );

                    let cy = hdr_rect.center().y;
                    let mut x = hdr_rect.left() + 6.0;

                    ui.painter().text(
                        Pos2::new(x, cy),
                        egui::Align2::LEFT_CENTER,
                        caret,
                        egui::FontId::proportional(SMALL_SIZE),
                        tc.text_secondary,
                    );
                    x += 12.0;

                    let label_galley = ui.painter().layout_no_wrap(
                        current_group.to_string(),
                        egui::FontId::proportional(SMALL_SIZE),
                        tc.text_primary,
                    );
                    ui.painter().galley(
                        Pos2::new(x, cy - label_galley.size().y * 0.5),
                        label_galley,
                        tc.text_primary,
                    );

                    if hdr_resp.clicked() {
                        if state.expanded_target_groups.contains(current_group) {
                            state.expanded_target_groups.remove(current_group);
                        } else {
                            state
                                .expanded_target_groups
                                .insert(current_group.to_string());
                        }
                    }
                    if hovered {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }

                    last_header_rect = Some(hdr_rect);
                }

                if !filtering && !state.expanded_target_groups.contains(opt.group.as_ref()) {
                    // Record position at group header for collapsed targets
                    if let Some(hr) = last_header_rect {
                        let anchor = pos2(hr.left(), hr.center().y);
                        state.target_positions.insert(opt.id.clone(), anchor);
                    }
                    continue;
                }

                let colors = target_bindings.get(&opt.id);
                let is_bound = colors.is_some_and(|c| !c.is_empty());
                let armed_here = state.armed.as_ref() == Some(&ArmedEnd::Target(opt.id.clone()));

                let row_resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    // Multi-source colored dots
                    if let Some(colors) = colors {
                        for (i, &c) in colors.iter().take(4).enumerate() {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(egui::vec2(5.0, 5.0), Sense::hover());
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                2.0,
                                c.linear_multiply(0.8),
                            );
                            if i > 0 {
                                // tiny overlap offset handled by spacing
                            }
                        }
                    } else {
                        let (dot_rect, _) =
                            ui.allocate_exact_size(egui::vec2(5.0, 5.0), Sense::hover());
                        bound_dot(ui, dot_rect.center(), 2.5, false, tc.text_dim);
                    }

                    // Label
                    let label_color = if is_bound {
                        tc.text_primary
                    } else {
                        tc.text_secondary
                    };
                    ui.label(
                        RichText::new(&opt.label)
                            .size(SMALL_SIZE)
                            .color(label_color),
                    );

                    // Output bar — show last value from any binding targeting this
                    // Match both new-format (param.0.Effect.name) and old-format (param.Effect.name)
                    let output_val = bus
                        .bindings
                        .iter()
                        .filter(|b| b.enabled && opt.id.same_destination(&b.target))
                        .filter_map(|b| bus.runtime(&b.id).and_then(|r| r.last_output))
                        .next_back()
                        .unwrap_or(0.0);
                    if output_val > 0.001 || is_bound {
                        let (bar_rect, _) =
                            ui.allocate_exact_size(egui::vec2(28.0, 3.0), Sense::hover());
                        ui.painter().rect_filled(bar_rect, 1.0, tc.meter_bg);
                        let fill_w = 28.0 * output_val.clamp(0.0, 1.0);
                        if fill_w > 0.5 {
                            let fill_rect =
                                egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, 3.0));
                            ui.painter().rect_filled(fill_rect, 1.0, tc.text_secondary);
                        }
                    }
                });

                // Clicking a target arms it, or completes a binding from an armed
                // source. This row used to be a read-only meter — the only way in
                // was two unfiltered combo boxes inside a card.
                let rect = row_resp.response.rect;
                let click = ui.interact(
                    rect,
                    ui.make_persistent_id(("matrix_target_row", &opt.id)),
                    Sense::click(),
                );
                if armed_here || click.hovered() {
                    let fill = if armed_here {
                        tc.accent.linear_multiply(0.22)
                    } else {
                        tc.hover_fill
                    };
                    ui.painter()
                        .rect_filled(rect.expand2(egui::vec2(2.0, 1.0)), 3.0, fill);
                }
                if click.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if click.clicked() {
                    match state.armed.clone() {
                        Some(ArmedEnd::Source(src)) => {
                            pending_bind = Some((src, opt.id.clone()));
                            state.armed = None;
                        }
                        Some(ArmedEnd::Target(t)) if t == opt.id => state.armed = None,
                        _ => state.armed = Some(ArmedEnd::Target(opt.id.clone())),
                    }
                }

                // Record position: left-center of the row
                let pos = pos2(rect.left(), rect.center().y);
                state.target_positions.insert(opt.id.clone(), pos);
            }
            pending_bind
        })
        .inner
}

// ---------------------------------------------------------------------------
// Center column — binding cards
// ---------------------------------------------------------------------------

fn draw_center_column(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    info: &BindingPanelInfo,
    targets: &[TargetOption],
) {
    let tc = theme_colors(ui.ctx());

    ui.label(
        RichText::new("BINDINGS")
            .size(SMALL_SIZE)
            .strong()
            .color(tc.text_secondary),
    );
    ui.add_space(4.0);

    // Pending delete state for two-stage confirmation
    let now = ui.input(|i| i.time);
    let pending_delete: Option<(String, f64)> = ui
        .ctx()
        .data_mut(|d| d.get_temp(Id::new("pending_delete_binding")));
    let pending_delete = pending_delete.filter(|(_, t)| now - *t < 3.0);
    let mut new_pending: Option<(String, f64)> = pending_delete.clone();

    ScrollArea::vertical()
        .id_salt("matrix_bindings")
        .show(ui, |ui| {
            state.card_viewport = ui.clip_rect();
            ui.set_width(ui.available_width());

            let scope_filter = match state.scope_tab {
                ScopeTab::Effect => BindingScope::Preset,
                ScopeTab::Global => BindingScope::Global,
            };

            // Group cards by target (untargeted last) so multiple bindings
            // driving one parameter sit together; ties keep id order.
            let layer_view = state.resolved_layer_filter(info);
            let mut binding_meta: Vec<(bool, BindingTarget, String)> = bus
                .bindings
                .iter()
                .filter(|b| b.scope == scope_filter && target_in_layer_view(&b.target, layer_view))
                .map(|b| (b.target.is_unset(), b.target.clone(), b.id.clone()))
                .collect();
            binding_meta.sort();
            let binding_ids: Vec<String> = binding_meta.into_iter().map(|(_, _, id)| id).collect();

            if binding_ids.is_empty() {
                ui.add_space(20.0);
                let msg = if layer_view.is_some() {
                    "No bindings for this layer"
                } else {
                    "No bindings in this scope"
                };
                ui.label(RichText::new(msg).size(SMALL_SIZE).color(tc.text_secondary));
                ui.add_space(8.0);
            }

            let expanded_id = state.expanded_binding_id.clone();
            let mut to_remove: Vec<String> = Vec::new();

            for id in &binding_ids {
                let is_expanded = expanded_id.as_deref() == Some(id.as_str());
                let is_armed = new_pending.as_ref().map_or(false, |(pid, _)| pid == id);
                let result =
                    draw_binding_card(ui, state, bus, id, is_expanded, is_armed, info, targets);
                match result {
                    CardAction::Expand => {
                        state.expanded_binding_id = Some(id.clone());
                    }
                    CardAction::Collapse => {
                        state.expanded_binding_id = None;
                    }
                    CardAction::Delete => {
                        to_remove.push(id.clone());
                        new_pending = None;
                    }
                    CardAction::ArmDelete => {
                        new_pending = Some((id.clone(), now));
                    }
                    CardAction::Duplicate => {
                        if let Some(new_id) = bus.duplicate_binding(id) {
                            state.expanded_binding_id = Some(new_id);
                        }
                    }
                    CardAction::None => {}
                }
            }

            for id in to_remove {
                bus.remove_binding(&id);
                if state.expanded_binding_id.as_deref() == Some(id.as_str()) {
                    state.expanded_binding_id = None;
                }
            }

            // "+ New Binding" dashed button
            ui.add_space(8.0);
            let btn_rect = ui.available_rect_before_wrap();
            let btn_rect = Rect::from_min_size(btn_rect.min, egui::vec2(btn_rect.width(), 32.0));
            let btn_resp = ui.allocate_rect(btn_rect, Sense::click());
            let btn_fill = if btn_resp.hovered() {
                tc.hover_fill
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect(
                btn_rect,
                6.0,
                btn_fill,
                Stroke::new(
                    1.0_f32,
                    if btn_resp.hovered() {
                        tc.card_border
                    } else {
                        tc.hover_border
                    },
                ),
                StrokeKind::Outside,
            );
            ui.painter().text(
                btn_rect.center(),
                egui::Align2::CENTER_CENTER,
                "+ New Binding",
                egui::FontId::proportional(SMALL_SIZE),
                if btn_resp.hovered() {
                    tc.text_primary
                } else {
                    tc.text_secondary
                },
            );
            if btn_resp.clicked() {
                let scope = match state.scope_tab {
                    ScopeTab::Effect => BindingScope::Preset,
                    ScopeTab::Global => BindingScope::Global,
                };
                let new_id = bus.add_binding(String::new(), BindingTarget::Unset, scope);
                state.expanded_binding_id = Some(new_id);
            }
        });

    // Persist pending delete state
    ui.ctx().data_mut(|d| {
        if let Some(pd) = new_pending {
            d.insert_temp(Id::new("pending_delete_binding"), pd);
        } else {
            d.remove_temp::<(String, f64)>(Id::new("pending_delete_binding"));
        }
    });
}

enum CardAction {
    None,
    Expand,
    Collapse,
    Delete,
    ArmDelete,
    Duplicate,
}

/// Short icon for a transform type (matching JSX mockup).
/// Move the transform at `from` to index `to`. Dragging downward lands the
/// row *after* the row it was hovered over, upward *before* — what
/// `remove` + `insert` at the hovered index gives for free.
fn move_transform<T>(transforms: &mut Vec<T>, from: usize, to: usize) {
    if from >= transforms.len() || to >= transforms.len() || from == to {
        return;
    }
    let item = transforms.remove(from);
    transforms.insert(to.min(transforms.len()), item);
}

/// The row a drag should drop onto: the one nearest the pointer's y, never
/// the dragged row itself, and only while the pointer stays within the
/// list's vertical extent (with a little slack). `None` = no move.
fn transform_drop_target(pointer_y: f32, rows: &[Rect], from: usize) -> Option<usize> {
    let first = rows.first()?;
    let last = rows.last()?;
    if pointer_y < first.min.y - 6.0 || pointer_y > last.max.y + 6.0 {
        return None;
    }
    // Over the dragged row's own band: stay put.
    if let Some(r) = rows.get(from) {
        if r.min.y <= pointer_y && pointer_y < r.max.y {
            return None;
        }
    }
    let mut best: Option<(f32, usize)> = None;
    for (i, r) in rows.iter().enumerate() {
        if i == from {
            continue;
        }
        let d = (r.center().y - pointer_y).abs();
        if best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
}

fn transform_icon(t: &TransformDef) -> &'static str {
    match t {
        TransformDef::Smooth { .. } => "~",
        TransformDef::Remap { .. } => "\u{2194}", // ↔
        TransformDef::Gate { .. } => "\u{25a3}",  // ▣  (was ⊞)
        TransformDef::Invert => "\u{21c5}",       // ⇅  (was ⊘)
        TransformDef::Quantize { .. } => "#",
        TransformDef::Deadzone { .. } => "\u{2013}", // –
        TransformDef::Scale { .. } => "\u{00d7}",    // ×
        TransformDef::Clamp { .. } => "[ ]",
        TransformDef::Offset { .. } => "+",
        TransformDef::Curve { .. } => "S",
        TransformDef::CustomCurve { .. } => "S",
    }
}

fn transform_tooltip(t: &TransformDef) -> &'static str {
    match t {
        TransformDef::Smooth { .. } => {
            "Exponential smoothing (low-pass filter). Higher factor = smoother/slower."
        }
        TransformDef::Remap { .. } => "Remap input range to output range (linear interpolation).",
        TransformDef::Gate { .. } => "Output 0 when input is below threshold, pass through above.",
        TransformDef::Invert => "Flip the value: output = 1 - input.",
        TransformDef::Quantize { .. } => "Snap to N discrete steps (staircase).",
        TransformDef::Deadzone { .. } => "Output 0 when input is between lo and hi.",
        TransformDef::Scale { .. } => "Multiply the value by a constant factor.",
        TransformDef::Clamp { .. } => "Clamp output to [lo, hi] range.",
        TransformDef::Offset { .. } => "Add a constant offset to the value.",
        TransformDef::Curve { .. } => "Apply an S-curve to shape the response.",
        TransformDef::CustomCurve { .. } => {
            "Hand-drawn response curve: drag the points in the editor."
        }
    }
}

/// Short label for a transform type (no params).
fn transform_type_label(t: &TransformDef) -> &'static str {
    match t {
        TransformDef::Smooth { .. } => "Smooth",
        TransformDef::Remap { .. } => "Remap",
        TransformDef::Gate { .. } => "Gate",
        TransformDef::Invert => "Invert",
        TransformDef::Quantize { .. } => "Quantize",
        TransformDef::Deadzone { .. } => "Deadzone",
        TransformDef::Scale { .. } => "Scale",
        TransformDef::Clamp { .. } => "Clamp",
        TransformDef::Offset { .. } => "Offset",
        TransformDef::Curve { .. } => "Curve",
        TransformDef::CustomCurve { .. } => "Custom",
    }
}

#[allow(dead_code)]
fn transform_detail(t: &TransformDef) -> String {
    match t {
        TransformDef::Smooth { factor } => format!("{factor:.1}"),
        TransformDef::Remap { out_lo, out_hi, .. } => format!("{out_lo:.1}\u{2013}{out_hi:.1}"),
        TransformDef::Gate { threshold } => format!(">{threshold:.1}"),
        TransformDef::Scale { factor } => format!("\u{00d7}{factor:.1}"),
        TransformDef::Quantize { steps } => format!("{steps}"),
        TransformDef::Clamp { lo, hi } => format!("{lo:.1}\u{2013}{hi:.1}"),
        TransformDef::Deadzone { lo, hi } => format!("{lo:.2}\u{2013}{hi:.2}"),
        TransformDef::Offset { value } => format!("{value:+.2}"),
        TransformDef::Curve { curve_type } => curve_type.clone(),
        TransformDef::CustomCurve { points } => format!("{} pts", points.len()),
        TransformDef::Invert => String::new(),
    }
}

/// Helper: tint a source color to an RGBA with given alpha byte.
fn src_rgba(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Draw a unified binding card (compact + optionally expanded).
fn draw_binding_card(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    id: &str,
    expanded: bool,
    is_armed: bool,
    _info: &BindingPanelInfo,
    targets: &[TargetOption],
) -> CardAction {
    let tc = theme_colors(ui.ctx());
    let mut action = CardAction::None;

    let Some(binding) = bus.get_binding(id) else {
        return CardAction::None;
    };

    let src_color = source_color(&binding.source);
    let runtime = bus.runtime(id);
    let last_output = runtime.and_then(|r| r.last_output).unwrap_or(0.0);
    let last_input = runtime.and_then(|r| r.last_input).unwrap_or(0.0);
    let enabled = binding.enabled;
    let binding_source = binding.source.clone();
    let binding_target = binding.target.clone();
    let binding_name = binding.name.clone();
    let binding_scope = binding.scope.clone();
    let binding_transforms = binding.transforms.clone();

    // Card container: source-colored background & border
    // Expanded: fully opaque panel bg + tint overlay
    // Collapsed: semi-transparent panel bg + subtle tint
    let border_color = if expanded {
        src_rgba(src_color, 80) // ${color}50
    } else {
        src_rgba(src_color, 32) // ${color}20
    };

    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .corner_radius(6.0)
        .stroke(Stroke::new(1.0_f32, border_color))
        .inner_margin(egui::Margin::ZERO);

    // Paint card background before frame content
    let card_bg_rect_idx = ui.painter().add(egui::Shape::Noop);

    let frame_resp = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !enabled {
            ui.multiply_opacity(0.4);
        }

        // ─── Compact row (always visible) ───
        let compact_resp = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let margin = egui::Margin::symmetric(10, 6);
            ui.add_space(margin.left as f32);

            // Enable dot (clickable)
            let dot_size = 8.0;
            let (dot_rect, dot_resp) =
                ui.allocate_exact_size(egui::vec2(dot_size, dot_size), Sense::click());
            if enabled {
                // Filled dot with glow
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.5, src_color);
                ui.painter().circle_stroke(
                    dot_rect.center(),
                    4.0,
                    Stroke::new(1.0_f32, src_rgba(src_color, 100)),
                );
            } else {
                ui.painter().circle_stroke(
                    dot_rect.center(),
                    3.5,
                    Stroke::new(1.0_f32, tc.text_dim),
                );
            }
            if dot_resp.clicked() {
                if let Some(b) = bus.get_binding_mut(id) {
                    b.enabled = !b.enabled;
                }
            }
            dot_resp.on_hover_text(if enabled { "Disable" } else { "Enable" });

            // Identity: the custom name, or the auto "Source \u{2192} Target".
            // Without this an unnamed collapsed card reads as just its pills.
            let display = if binding_name.is_empty() {
                make_display_name(&binding_source, &binding_target)
            } else {
                binding_name.clone()
            };
            ui.label(
                RichText::new(crate::ui::widgets::truncate_chars(&display, 24))
                    .size(SMALL_SIZE)
                    .strong()
                    .color(tc.text_primary),
            )
            .on_hover_text(&display);

            // Dead-source warning: an enabled binding whose source key isn't in
            // the live snapshot (unplugged device, un-substituted template).
            if enabled
                && !binding_source.is_empty()
                && !bus.last_snapshot.contains_key(binding_source.as_str())
            {
                ui.label(RichText::new("\u{26a0}").size(SMALL_SIZE).color(tc.warning))
                    .on_hover_text(
                        "Source not currently available \u{2014} check the device or re-Learn",
                    );
            }

            // Dead-TARGET warning, the symmetric case and the one that actually
            // bites: change a layer's effect and every binding onto its params
            // stops resolving, while still rendering a perfectly plausible label.
            if enabled && !binding_target.is_unset() && !target_is_live(&binding_target, targets) {
                ui.label(RichText::new("\u{2717}").size(SMALL_SIZE).color(tc.warning))
                    .on_hover_text(format!(
                        "Target no longer exists \u{2014} \u{201c}{binding_target}\u{201d}.\n\
                         The layer it names has a different effect now, or is gone.\n\
                         Pick a new target, or delete this binding.",
                    ));
            }

            // Transform chain summary pills
            if binding_transforms.is_empty() {
                ui.label(
                    RichText::new("passthrough")
                        .size(SMALL_SIZE)
                        .color(tc.text_dim),
                );
            } else {
                for t in &binding_transforms {
                    let icon = transform_icon(t);
                    let label = transform_type_label(t);
                    // Colored pill: icon + label
                    let pill_text = format!("{icon} {label}");
                    ui.add(
                        egui::Button::new(
                            RichText::new(pill_text)
                                .size(SMALL_SIZE)
                                .color(src_rgba(src_color, 170)),
                        )
                        .fill(src_rgba(src_color, 20))
                        .corner_radius(2.0)
                        .min_size(egui::vec2(0.0, 16.0))
                        .sense(Sense::hover()),
                    );
                }
            }

            // Right-aligned: chevron + input value → [transforms] → output bar + value
            // (right-to-left layout, so output first, then input)
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);

                // Collapse/expand chevron
                let chevron = if expanded { "\u{25b2}" } else { "\u{25bc}" };
                ui.label(
                    RichText::new(chevron)
                        .size(SMALL_SIZE)
                        .color(tc.text_secondary),
                );

                // Output value + bar
                if enabled && last_output > 0.001 {
                    ui.label(
                        RichText::new(format!("{:.2}", last_output))
                            .size(SMALL_SIZE)
                            .color(src_rgba(src_color, 145)),
                    );

                    let (bar_rect, _) =
                        ui.allocate_exact_size(egui::vec2(28.0, 3.0), Sense::hover());
                    ui.painter().rect_filled(bar_rect, 2.0, tc.meter_bg);
                    let fill_w = 28.0 * last_output.clamp(0.0, 1.0);
                    if fill_w > 0.5 {
                        let fill_rect =
                            egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, 3.0));
                        ui.painter().rect_filled(fill_rect, 2.0, src_color);
                    }
                }

                ui.add_space(6.0);

                // Input value (dimmer, to the left of transforms)
                if enabled && last_input > 0.001 {
                    ui.label(
                        RichText::new(format!("{:.2}", last_input))
                            .size(SMALL_SIZE)
                            .color(tc.text_dim),
                    );

                    let (bar_rect, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 3.0), Sense::hover());
                    ui.painter().rect_filled(bar_rect, 2.0, tc.hover_border);
                    let fill_w = 20.0 * last_input.clamp(0.0, 1.0);
                    if fill_w > 0.5 {
                        let fill_rect =
                            egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, 3.0));
                        ui.painter().rect_filled(fill_rect, 2.0, tc.text_dim);
                    }
                }
            });
        });

        // Click compact row to expand/collapse
        if compact_resp.response.interact(Sense::click()).clicked() {
            action = if expanded {
                CardAction::Collapse
            } else {
                CardAction::Expand
            };
        }

        // ─── Expanded details ───
        if expanded {
            // Separator line
            let sep_rect = ui.available_rect_before_wrap();
            let sep_y = sep_rect.min.y;
            ui.painter().line_segment(
                [
                    pos2(sep_rect.min.x + 10.0, sep_y),
                    pos2(sep_rect.max.x - 10.0, sep_y),
                ],
                Stroke::new(1.0_f32, src_rgba(src_color, 32)),
            );

            ui.add_space(4.0);

            // Expanded content with padding
            let expanded_margin = egui::Margin::symmetric(10, 4);
            egui::Frame::new()
                .inner_margin(expanded_margin)
                .show(ui, |ui| {
                    draw_expanded_content(
                        ui,
                        state,
                        bus,
                        id,
                        &binding_source,
                        &binding_target,
                        &binding_name,
                        enabled,
                        &binding_scope,
                        &binding_transforms,
                        src_color,
                        targets,
                        &tc,
                        is_armed,
                        &mut action,
                    );
                });

            ui.add_space(6.0);
        }
    });

    // Paint card background (behind frame content via reserved index)
    {
        let card_rect = frame_resp.response.rect;
        if expanded {
            // Opaque panel bg + source tint
            ui.painter().set(
                card_bg_rect_idx,
                egui::Shape::rect_filled(card_rect, 6.0, tc.panel),
            );
            // Tint overlay on top (painted after, so it's above the opaque bg)
            ui.painter()
                .rect_filled(card_rect, 6.0, src_rgba(src_color, 20));
        } else {
            // Semi-transparent panel bg + subtle tint
            let semi_panel =
                Color32::from_rgba_unmultiplied(tc.panel.r(), tc.panel.g(), tc.panel.b(), 128);
            ui.painter().set(
                card_bg_rect_idx,
                egui::Shape::rect_filled(card_rect, 6.0, semi_panel),
            );
            ui.painter()
                .rect_filled(card_rect, 6.0, src_rgba(src_color, 8));
        }
    }

    if frame_resp.response.contains_pointer() {
        state.hovered_binding_id = Some(id.to_string());
    }

    // Record card position for bezier lines
    let rect = frame_resp.response.rect;
    state.card_positions.insert(
        id.to_string(),
        (
            pos2(rect.left(), rect.center().y),
            pos2(rect.right(), rect.center().y),
        ),
    );

    ui.add_space(4.0);
    action
}

#[allow(clippy::too_many_arguments)]
fn draw_expanded_content(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    id: &str,
    source_init: &str,
    target_init: &BindingTarget,
    name_init: &str,
    enabled: bool,
    _scope_init: &BindingScope,
    transforms: &[TransformDef],
    src_color: Color32,
    targets: &[TargetOption],
    tc: &crate::ui::theme::colors::ThemeColors,
    is_armed: bool,
    action: &mut CardAction,
) {
    let mut source = source_init.to_string();
    let mut target = target_init.clone();
    let mut name = name_init.to_string();
    let mut enabled_val = enabled;

    // ─── The name, the whole width: it holds "Source → Layer n param" ───
    let auto_name = make_display_name(&source, &target);
    ui.add(
        egui::TextEdit::singleline(&mut name)
            .desired_width(ui.available_width())
            .font(egui::TextStyle::Small)
            .hint_text(&auto_name),
    );
    ui.add_space(2.0);

    // ─── Enabled, and Duplicate and Delete on the right ───
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.checkbox(&mut enabled_val, RichText::new("Enabled").size(SMALL_SIZE));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Delete — two-stage confirmation
            let warning_color = Color32::from_rgb(0xE0, 0x60, 0x60);
            let (del_label, del_color) = if is_armed {
                ("Confirm?", warning_color)
            } else {
                ("Delete", warning_color)
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(del_label).size(SMALL_SIZE).color(del_color))
                        .fill(if is_armed {
                            Color32::from_rgba_unmultiplied(0xE0, 0x60, 0x60, 30)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .frame(is_armed),
                )
                .clicked()
            {
                if is_armed {
                    *action = CardAction::Delete;
                } else {
                    *action = CardAction::ArmDelete;
                }
            }

            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Duplicate")
                            .size(SMALL_SIZE)
                            .color(tc.text_secondary),
                    )
                    .frame(false),
                )
                .on_hover_text("Clone this binding (same source/target/transforms)")
                .clicked()
            {
                *action = CardAction::Duplicate;
            }
        });
    });

    ui.add_space(6.0);

    // ─── Source, then Target, a line each (above the dark inset) ───
    // One line each, labeled: side by side, the target was cut to a few
    // letters in a card of ordinary width.
    let label_w = ["Source", "Target"]
        .iter()
        .map(|t| {
            ui.painter()
                .layout_no_wrap(
                    t.to_string(),
                    egui::FontId::proportional(SMALL_SIZE),
                    Color32::WHITE,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let picker_label = |ui: &mut egui::Ui, text: &str| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(label_w, 18.0), Sense::hover());
        ui.painter().text(
            pos2(r.left(), r.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(SMALL_SIZE),
            tc.text_secondary,
        );
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        picker_label(ui, "Source");
        draw_matrix_source_picker(ui, state, bus, id, &mut source, tc);
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        picker_label(ui, "Target");
        let current_label = target_display_label(&target, targets);
        egui::ComboBox::from_id_salt(format!("matrix_target_{id}"))
            .selected_text(RichText::new(&current_label).size(SMALL_SIZE))
            .width(ui.available_width().max(80.0))
            .show_ui(ui, |ui| {
                // Same filter the target column uses, so this popup narrows too
                // instead of re-listing every param of every effect on every layer.
                draw_filter_box(ui, &mut state.target_filter, "matrix_tpicker_filter");
                ui.add_space(2.0);

                let mut current_group: &str = "";
                let mut any = false;
                for opt in targets
                    .iter()
                    .filter(|o| target_matches(o, &state.target_filter))
                {
                    any = true;
                    if opt.group != current_group {
                        current_group = opt.group.as_ref();
                        ui.label(
                            RichText::new(current_group)
                                .size(SMALL_SIZE)
                                .strong()
                                .color(tc.text_secondary),
                        );
                    }
                    let selected = target == opt.id;
                    if ui
                        .selectable_label(selected, RichText::new(&opt.label).size(SMALL_SIZE))
                        .clicked()
                    {
                        target = opt.id.clone();
                    }
                }
                if !any {
                    ui.label(
                        RichText::new("no targets match")
                            .size(SMALL_SIZE)
                            .color(tc.text_dim),
                    );
                }
            });
    });

    ui.add_space(4.0);

    // ─── Full-width dark inset: Source preview | Transforms | Output ───
    let inset_frame = egui::Frame::new()
        .fill(tc.meter_bg)
        .corner_radius(egui::CornerRadius {
            sw: 6,
            se: 6,
            ..Default::default()
        })
        .inner_margin(egui::Margin::symmetric(8, 6));
    inset_frame.show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Three columns inside the inset
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let total_w = ui.available_width();
            let source_w = 160.0;
            let target_w = 120.0;
            let transforms_w = (total_w - source_w - target_w - 16.0).max(160.0);

            // ── Source preview ──
            ui.vertical(|ui| {
                ui.set_width(source_w);
                if let Some(runtime) = bus.runtime(id) {
                    if let Some(ref raw) = runtime.last_raw {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Raw").size(SMALL_SIZE).color(tc.text_dim));
                            ui.label(
                                RichText::new(raw.to_string())
                                    .size(SMALL_SIZE)
                                    .color(tc.text_secondary),
                            );
                        });
                    }
                    if let Some(input) = runtime.last_input {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Norm").size(SMALL_SIZE).color(tc.text_dim));
                            draw_inline_bar(ui, input, 40.0, 3.0, tc.text_dim, tc.meter_bg);
                            ui.label(
                                RichText::new(format!("{:.3}", input))
                                    .size(SMALL_SIZE)
                                    .color(tc.text_secondary),
                            );
                        });
                    }
                } else {
                    ui.label(RichText::new("--").size(SMALL_SIZE).color(tc.text_dim));
                }
            });

            ui.add_space(8.0);

            // ── Transforms ──
            ui.vertical(|ui| {
                ui.set_width(transforms_w);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Transforms")
                            .size(SMALL_SIZE)
                            .strong()
                            .color(tc.text_secondary),
                    );

                    // "+ Transform" add button
                    let add_resp = ui.add(
                        egui::Button::new(
                            RichText::new("+ Add")
                                .size(SMALL_SIZE)
                                .color(tc.text_secondary),
                        )
                        .fill(tc.hover_fill)
                        .corner_radius(3.0)
                        .min_size(egui::vec2(0.0, 16.0)),
                    );

                    let popup_id = Id::new(format!("matrix_add_xform_popup_{id}"));
                    egui::Popup::from_toggle_button_response(&add_resp)
                        .id(popup_id)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
                        .show(|ui| {
                            ui.set_min_width(110.0);
                            let items = [
                                ("~ Smooth", TransformDef::Smooth { factor: 0.8 }),
                                (
                                    "\u{2194} Remap",
                                    TransformDef::Remap {
                                        in_lo: 0.0,
                                        in_hi: 1.0,
                                        out_lo: 0.0,
                                        out_hi: 1.0,
                                    },
                                ),
                                ("\u{25a3} Gate", TransformDef::Gate { threshold: 0.5 }),
                                ("\u{00d7} Scale", TransformDef::Scale { factor: 1.0 }),
                                ("+ Offset", TransformDef::Offset { value: 0.0 }),
                                ("# Quantize", TransformDef::Quantize { steps: 4 }),
                                ("\u{21c5} Invert", TransformDef::Invert),
                                ("[ ] Clamp", TransformDef::Clamp { lo: 0.0, hi: 1.0 }),
                                (
                                    "\u{2013} Deadzone",
                                    TransformDef::Deadzone { lo: 0.45, hi: 0.55 },
                                ),
                                (
                                    "S Curve",
                                    TransformDef::Curve {
                                        curve_type: "ease_in_out".into(),
                                    },
                                ),
                                (
                                    "S Custom",
                                    TransformDef::CustomCurve {
                                        points: crate::bindings::transforms::curve_to_points(
                                            "ease_in_out",
                                        ),
                                    },
                                ),
                            ];
                            for (label, default) in items {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(label)
                                                .size(SMALL_SIZE)
                                                .color(tc.text_primary),
                                        )
                                        .frame(false)
                                        .min_size(egui::vec2(100.0, 22.0)),
                                    )
                                    .clicked()
                                {
                                    if let Some(b) = bus.get_binding_mut(id) {
                                        b.transforms.push(default);
                                    }
                                }
                            }
                        });
                });

                ui.add_space(2.0);

                let label_w = 60.0;
                if transforms.is_empty() {
                    ui.label(
                        RichText::new("passthrough")
                            .size(SMALL_SIZE)
                            .color(tc.text_dim),
                    );
                } else {
                    let mut to_remove: Option<usize> = None;
                    let mut row_rects: Vec<Rect> = Vec::with_capacity(transforms.len());
                    for (i, t) in transforms.iter().enumerate() {
                        let icon = transform_icon(t);
                        let label = transform_type_label(t);
                        let tooltip = transform_tooltip(t);

                        // Around the row's widgets (and the Remap second
                        // line), for drag-reorder hit-testing.
                        let row_pos = ui.next_widget_position();
                        let row_w = ui.available_width();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;

                            // Fixed-width icon + label column
                            let (label_rect, _) =
                                ui.allocate_exact_size(egui::vec2(label_w, 18.0), Sense::hover());
                            let label_resp = ui.interact(
                                label_rect,
                                Id::new(format!("xf_label_{id}_{i}")),
                                // The label is the drag handle: grab the word
                                // itself to reorder the chain.
                                Sense::drag(),
                            );
                            if label_resp.drag_started() {
                                state.xf_drag = Some(i);
                            }
                            ui.painter().text(
                                Pos2::new(label_rect.left() + 2.0, label_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                format!("{icon} {label}"),
                                egui::FontId::proportional(SMALL_SIZE),
                                tc.text_secondary,
                            );
                            if label_resp.hovered() && state.xf_drag.is_none() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            }
                            if transforms.len() > 1 {
                                label_resp.on_hover_text(format!("{tooltip}\n\nDrag to reorder."));
                            } else {
                                label_resp.on_hover_text(tooltip);
                            }

                            // Editable params
                            draw_transform_params_inline(ui, bus, id, i, t);

                            // × remove button (right aligned)
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("\u{00d7}")
                                                    .size(SMALL_SIZE)
                                                    .color(tc.text_dim),
                                            )
                                            .frame(false)
                                            .min_size(egui::vec2(12.0, 12.0)),
                                        )
                                        .on_hover_text("Remove")
                                        .clicked()
                                    {
                                        to_remove = Some(i);
                                    }
                                },
                            );
                        });
                        // Remap second line: out_lo, out_hi
                        if matches!(t, TransformDef::Remap { .. }) {
                            let remap_out: Option<(f32, f32)> = ui.memory(|m| {
                                m.data.get_temp(Id::new(format!("remap_out_{id}_{i}")))
                            });
                            if let Some((out_lo, out_hi)) = remap_out {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.add_space(label_w + 4.0);
                                    let small_drag = |ui: &mut egui::Ui,
                                                      val: f32,
                                                      lo: f32,
                                                      hi: f32,
                                                      lbl: &str|
                                     -> f32 {
                                        let mut v = val;
                                        let resp = ui.add(
                                            egui::DragValue::new(&mut v)
                                                .range(lo..=hi)
                                                .speed(0.01)
                                                .max_decimals(2)
                                                .prefix(format!("{lbl}: "))
                                                .min_decimals(1)
                                                .update_while_editing(true),
                                        );
                                        crate::ui::widgets::alt_scroll_drag(
                                            ui,
                                            resp.rect,
                                            &mut v,
                                            lo,
                                            hi,
                                            (hi - lo) / 50.0,
                                        );
                                        v
                                    };
                                    let new_olo = small_drag(ui, out_lo, 0.0, 1.0, "out_lo");
                                    let new_ohi = small_drag(ui, out_hi, 0.0, 1.0, "out_hi");
                                    if (new_olo - out_lo).abs() > 0.001
                                        || (new_ohi - out_hi).abs() > 0.001
                                    {
                                        if let Some(b) = bus.get_binding_mut(id) {
                                            if let TransformDef::Remap {
                                                ref mut out_lo,
                                                ref mut out_hi,
                                                ..
                                            } = b.transforms[i]
                                            {
                                                *out_lo = new_olo;
                                                *out_hi = new_ohi;
                                            }
                                        }
                                    }
                                });
                            }
                        }
                        row_rects.push(Rect::from_min_max(
                            row_pos,
                            Pos2::new(row_pos.x + row_w, ui.next_widget_position().y),
                        ));
                    }

                    // Drag-reorder feedback and commit: while the pointer is
                    // held, outline the dragged row and mark the insertion
                    // line; on release, move the row there.
                    let pointer_down =
                        ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
                    if let Some(from) = state.xf_drag {
                        if pointer_down {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                                if let Some(to) = transform_drop_target(p.y, &row_rects, from) {
                                    if let Some(r) = row_rects.get(from) {
                                        ui.painter().rect_stroke(
                                            *r,
                                            3.0,
                                            Stroke::new(1.5_f32, tc.accent),
                                            StrokeKind::Outside,
                                        );
                                    }
                                    let y = if to > from {
                                        row_rects[to].max.y
                                    } else {
                                        row_rects[to].min.y
                                    };
                                    ui.painter().rect_filled(
                                        Rect::from_min_max(
                                            Pos2::new(row_rects[0].min.x, y - 1.0),
                                            Pos2::new(row_rects[0].max.x, y + 1.0),
                                        ),
                                        1.0,
                                        tc.accent,
                                    );
                                }
                            }
                        } else {
                            // Released (or the drag was lost): commit at the
                            // last hovered target, if any.
                            state.xf_drag = None;
                            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                                if let Some(to) = transform_drop_target(p.y, &row_rects, from) {
                                    if let Some(b) = bus.get_binding_mut(id) {
                                        move_transform(&mut b.transforms, from, to);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(idx) = to_remove {
                        if let Some(b) = bus.get_binding_mut(id) {
                            b.transforms.remove(idx);
                        }
                    }
                }
            });

            ui.add_space(8.0);

            // ── Output preview ──
            ui.vertical(|ui| {
                ui.set_width(target_w);
                if let Some(runtime) = bus.runtime(id) {
                    if let Some(output) = runtime.last_output {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Out").size(SMALL_SIZE).color(tc.text_dim));
                            draw_inline_bar(ui, output, 40.0, 3.0, src_color, tc.meter_bg);
                            ui.label(
                                RichText::new(format!("{:.3}", output))
                                    .size(SMALL_SIZE)
                                    .color(src_color),
                            );
                        });
                    }
                } else {
                    ui.label(RichText::new("--").size(SMALL_SIZE).color(tc.text_dim));
                }
            });
        });
    });

    // Apply changes back — only on a real change: get_binding_mut marks the
    // bus dirty, and an unconditional write meant a rewrite of the bindings
    // file every debounce interval for as long as a card sat expanded.
    if source != source_init
        || &target != target_init
        || name != name_init
        || enabled_val != enabled
    {
        if let Some(b) = bus.get_binding_mut(id) {
            b.source = source;
            b.target = target;
            b.name = name;
            b.enabled = enabled_val;
        }
    }
}

/// Draw inline editable params for a transform
fn draw_transform_params_inline(
    ui: &mut egui::Ui,
    bus: &mut BindingBus,
    binding_id: &str,
    transform_idx: usize,
    t: &TransformDef,
) {
    let small_drag = |ui: &mut egui::Ui, val: f32, lo: f32, hi: f32, label: &str| -> f32 {
        let mut v = val;
        let resp = ui.add(
            egui::DragValue::new(&mut v)
                .range(lo..=hi)
                .speed(0.01)
                .max_decimals(2)
                .prefix(format!("{label}: "))
                .min_decimals(1)
                .update_while_editing(true),
        );
        crate::ui::widgets::alt_scroll_drag(ui, resp.rect, &mut v, lo, hi, (hi - lo) / 50.0);
        resp.on_hover_text(label);
        v
    };

    let small_drag_int = |ui: &mut egui::Ui, val: u32, lo: u32, hi: u32, label: &str| -> u32 {
        let mut v = val as i32;
        let resp = ui.add(
            egui::DragValue::new(&mut v)
                .range(lo as i32..=hi as i32)
                .speed(0.1)
                .prefix(format!("{label}: "))
                .update_while_editing(true),
        );
        crate::ui::widgets::alt_scroll_drag_i32(ui, resp.rect, &mut v, lo as i32, hi as i32, 1);
        resp.on_hover_text(label);
        v.max(lo as i32) as u32
    };

    match t {
        TransformDef::Smooth { factor } => {
            let new_f = small_drag(ui, *factor, 0.0, 1.0, "factor");
            if (new_f - factor).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Smooth { factor: new_f };
                }
            }
        }
        TransformDef::Gate { threshold } => {
            let new_t = small_drag(ui, *threshold, 0.0, 1.0, "thresh");
            if (new_t - threshold).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Gate { threshold: new_t };
                }
            }
        }
        TransformDef::Scale { factor } => {
            let new_f = small_drag(ui, *factor, -10.0, 10.0, "factor");
            if (new_f - factor).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Scale { factor: new_f };
                }
            }
        }
        TransformDef::Offset { value } => {
            let new_v = small_drag(ui, *value, -10.0, 10.0, "value");
            if (new_v - value).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Offset { value: new_v };
                }
            }
        }
        TransformDef::Quantize { steps } => {
            let new_s = small_drag_int(ui, *steps, 2, 128, "steps");
            if new_s != *steps {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Quantize { steps: new_s };
                }
            }
        }
        TransformDef::Clamp { lo, hi } => {
            let new_lo = small_drag(ui, *lo, 0.0, 1.0, "lo");
            let new_hi = small_drag(ui, *hi, 0.0, 1.0, "hi");
            if (new_lo - lo).abs() > 0.001 || (new_hi - hi).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Clamp {
                        lo: new_lo,
                        hi: new_hi,
                    };
                }
            }
        }
        TransformDef::Deadzone { lo, hi } => {
            let new_lo = small_drag(ui, *lo, 0.0, 1.0, "lo");
            let new_hi = small_drag(ui, *hi, 0.0, 1.0, "hi");
            if (new_lo - lo).abs() > 0.001 || (new_hi - hi).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Deadzone {
                        lo: new_lo,
                        hi: new_hi,
                    };
                }
            }
        }
        TransformDef::Remap {
            in_lo,
            in_hi,
            out_lo,
            out_hi,
        } => {
            let new_ilo = small_drag(ui, *in_lo, 0.0, 1.0, "in_lo");
            let new_ihi = small_drag(ui, *in_hi, 0.0, 1.0, "in_hi");
            // out_lo / out_hi drawn on second line via remap_second_line flag
            if (new_ilo - in_lo).abs() > 0.001 || (new_ihi - in_hi).abs() > 0.001 {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    if let TransformDef::Remap {
                        ref mut in_lo,
                        ref mut in_hi,
                        ..
                    } = b.transforms[transform_idx]
                    {
                        *in_lo = new_ilo;
                        *in_hi = new_ihi;
                    }
                }
            }
            // Store out values for second line
            ui.memory_mut(|m| {
                m.data.insert_temp(
                    Id::new(format!("remap_out_{binding_id}_{transform_idx}")),
                    (*out_lo, *out_hi),
                );
            });
        }
        TransformDef::Curve { curve_type } => {
            // Sourced from transforms.rs so the picker cannot offer a curve
            // `apply_curve` does not implement — four of the seven it used to list
            // evaluated to identity.
            let curves = crate::bindings::transforms::CURVE_TYPES;
            let mut selected = curve_type.clone();
            let mut go_custom = false;
            egui::ComboBox::from_id_salt(format!("xf_curve_{binding_id}_{transform_idx}"))
                .selected_text(RichText::new(&selected).size(SMALL_SIZE))
                .width(100.0)
                .show_ui(ui, |ui| {
                    for &ct in curves {
                        if ui
                            .selectable_label(selected == ct, RichText::new(ct).size(SMALL_SIZE))
                            .clicked()
                        {
                            selected = ct.to_string();
                        }
                    }
                    ui.separator();
                    if ui
                        .selectable_label(false, RichText::new("custom\u{2026}").size(SMALL_SIZE))
                        .clicked()
                    {
                        go_custom = true;
                    }
                });
            if go_custom {
                // Named curves are presets of the hand-drawn editor: start
                // from the current shape, then bend it.
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::CustomCurve {
                        points: crate::bindings::transforms::curve_to_points(curve_type),
                    };
                }
            } else if selected != *curve_type {
                if let Some(b) = bus.get_binding_mut(binding_id) {
                    b.transforms[transform_idx] = TransformDef::Curve {
                        curve_type: selected,
                    };
                }
            }
        }
        TransformDef::CustomCurve { .. } => {
            draw_custom_curve_editor(ui, bus, binding_id, transform_idx);
        }
        TransformDef::Invert => {
            // No params
        }
    }
}

/// Hand-drawn curve editor: an "Edit\u{2026}" button opens a popup canvas
/// where points can be dragged, added (double-click) and removed
/// (right-click). Every change goes through `get_binding_mut`, so the bus
/// marks dirty and the autosave picks the new points up like any other
/// transform edit.
fn draw_custom_curve_editor(
    ui: &mut egui::Ui,
    bus: &mut BindingBus,
    binding_id: &str,
    transform_idx: usize,
) {
    let edit_resp = ui.add(
        egui::Button::new(RichText::new("Edit\u{2026}").size(SMALL_SIZE))
            .min_size(egui::vec2(46.0, 18.0)),
    );

    let popup_id = Id::new(format!("xf_curve_edit_{binding_id}_{transform_idx}"));
    let drag_id = Id::new(format!("xf_curve_drag_{binding_id}_{transform_idx}"));
    egui::Popup::from_toggle_button_response(&edit_resp)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let tc = theme_colors(ui.ctx());
            ui.set_width(236.0);

            // Current points, fresh from the bus every frame.
            let points: Vec<[f32; 2]> = bus
                .get_binding(binding_id)
                .and_then(|b| match b.transforms.get(transform_idx) {
                    Some(TransformDef::CustomCurve { points }) => Some(points.clone()),
                    _ => None,
                })
                .unwrap_or_default();

            let (canvas, resp) =
                ui.allocate_at_least(egui::vec2(236.0, 200.0), egui::Sense::drag());
            let to_screen = |p: &[f32; 2]| {
                egui::pos2(
                    canvas.left() + p[0] * canvas.width(),
                    canvas.bottom() - p[1] * canvas.height(),
                )
            };

            // Inset background, quarter grid, border.
            ui.painter()
                .rect_filled(canvas, 4.0, ui.visuals().extreme_bg_color);
            let grid = egui::Stroke::new(1.0_f32, egui::Color32::from_gray(58));
            for k in 1..4 {
                let fx = k as f32 / 4.0;
                ui.painter().line_segment(
                    [
                        egui::pos2(canvas.left() + fx * canvas.width(), canvas.top()),
                        egui::pos2(canvas.left() + fx * canvas.width(), canvas.bottom()),
                    ],
                    grid,
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(canvas.left(), canvas.top() + fx * canvas.height()),
                        egui::pos2(canvas.right(), canvas.top() + fx * canvas.height()),
                    ],
                    grid,
                );
            }
            ui.painter().rect_stroke(
                canvas,
                4.0,
                egui::Stroke::new(1.0_f32, egui::Color32::from_gray(96)),
                egui::StrokeKind::Outside,
            );

            // The curve itself, sampled densely enough to look smooth.
            let mut line: Vec<egui::Pos2> = Vec::with_capacity(65);
            for k in 0..=64 {
                let x = k as f32 / 64.0;
                line.push(to_screen(&[
                    x,
                    crate::bindings::transforms::eval_custom_curve(&points, x),
                ]));
            }
            ui.painter().add(egui::Shape::line(
                line,
                egui::Stroke::new(1.5_f32, tc.accent),
            ));

            // Control points on top.
            for p in &points {
                ui.painter().circle(
                    to_screen(p),
                    4.0,
                    tc.accent,
                    egui::Stroke::new(1.0_f32, egui::Color32::from_gray(20)),
                );
            }

            // Dragging: the nearest point within grab radius becomes the
            // anchor (remembered across frames), and follows the pointer.
            let pointer_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
            let mut drag_idx: Option<usize> = ui
                .memory(|m| m.data.get_temp(drag_id))
                .filter(|&k| k != usize::MAX);
            if resp.drag_started() {
                if let Some(ptr) = resp.interact_pointer_pos() {
                    let k = points
                        .iter()
                        .enumerate()
                        .map(|(k, p)| (to_screen(p).distance(ptr), k))
                        .filter(|(d, _)| *d < 14.0)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, k)| k)
                        .unwrap_or(usize::MAX);
                    ui.memory_mut(|m| m.data.insert_temp(drag_id, k));
                    drag_idx = (k != usize::MAX).then_some(k);
                }
            }
            if let Some(k) = drag_idx {
                if pointer_down {
                    if let Some(ptr) = resp.interact_pointer_pos() {
                        let cx = ((ptr.x - canvas.left()) / canvas.width()).clamp(0.0, 1.0);
                        let cy = ((canvas.bottom() - ptr.y) / canvas.height()).clamp(0.0, 1.0);
                        if let Some(b) = bus.get_binding_mut(binding_id) {
                            if let Some(TransformDef::CustomCurve { points }) =
                                b.transforms.get_mut(transform_idx)
                            {
                                // x stays strictly between the neighbours.
                                let lo = if k == 0 { 0.0 } else { points[k - 1][0] + 0.01 };
                                let hi = if k + 1 == points.len() {
                                    1.0
                                } else {
                                    points[k + 1][0] - 0.01
                                };
                                if let Some(pt) = points.get_mut(k) {
                                    pt[0] = if lo > hi {
                                        f32::midpoint(lo, hi)
                                    } else {
                                        cx.clamp(lo, hi)
                                    };
                                    pt[1] = cy;
                                }
                            }
                        }
                    }
                } else {
                    // Released: drop the anchor.
                    ui.memory_mut(|m| m.data.insert_temp(drag_id, usize::MAX));
                }
            }

            // Double-click adds a point at the cursor (sorted by x).
            if resp.double_clicked() {
                if let Some(ptr) = resp.interact_pointer_pos() {
                    if let Some(b) = bus.get_binding_mut(binding_id) {
                        if let Some(TransformDef::CustomCurve { points }) =
                            b.transforms.get_mut(transform_idx)
                        {
                            if points.len() < 24 {
                                let cx =
                                    ((ptr.x - canvas.left()) / canvas.width()).clamp(0.02, 0.98);
                                let cy =
                                    ((canvas.bottom() - ptr.y) / canvas.height()).clamp(0.0, 1.0);
                                let k = points.partition_point(|p| p[0] < cx);
                                points.insert(k, [cx, cy]);
                            }
                        }
                    }
                }
            }

            // Right-click removes the nearest point (keeps at least two).
            if resp.secondary_clicked() {
                if let Some(ptr) = resp.interact_pointer_pos() {
                    if let Some(b) = bus.get_binding_mut(binding_id) {
                        if let Some(TransformDef::CustomCurve { points }) =
                            b.transforms.get_mut(transform_idx)
                        {
                            if points.len() > 2 {
                                if let Some(k) = points
                                    .iter()
                                    .enumerate()
                                    .map(|(k, p)| (to_screen(p).distance(ptr), k))
                                    .filter(|(d, _)| *d < 14.0)
                                    .min_by(|a, b| a.0.total_cmp(&b.0))
                                    .map(|(_, k)| k)
                                {
                                    points.remove(k);
                                }
                            }
                        }
                    }
                }
            }

            ui.label(
                RichText::new("drag \u{00b7} dbl-click adds \u{00b7} right-click removes")
                    .size(SMALL_SIZE)
                    .color(tc.text_dim),
            );
        });
}

// ---------------------------------------------------------------------------
// Matrix source picker (simplified for the expanded card)
// ---------------------------------------------------------------------------

/// The shader uniform an audio source also reaches, shown beside it in the
/// picker; nothing for the others.
fn source_uniform(key: &str) -> String {
    if key.starts_with("audio.") {
        audio_source_info(key).uniform
    } else {
        String::new()
    }
}

fn draw_matrix_source_picker(
    ui: &mut egui::Ui,
    state: &mut BindingMatrixState,
    bus: &mut BindingBus,
    id: &str,
    source: &mut String,
    _tc: &crate::ui::theme::colors::ThemeColors,
) {
    ui.horizontal(|ui| {
        let current_display = if source.is_empty() {
            "(select source)".to_string()
        } else {
            friendly_source_label(source)
        };

        // The combo takes the row, less the Learn button beside it.
        let learn_w = ui
            .painter()
            .layout_no_wrap(
                "Learn".to_string(),
                egui::FontId::proportional(SMALL_SIZE),
                Color32::WHITE,
            )
            .size()
            .x
            + 2.0 * ui.spacing().button_padding.x
            + ui.spacing().item_spacing.x;
        egui::ComboBox::from_id_salt(format!("matrix_source_{id}"))
            .selected_text(RichText::new(&current_display).size(SMALL_SIZE))
            .width((ui.available_width() - learn_w).max(80.0))
            .height(350.0)
            .show_ui(ui, |ui| {
                // As wide as its widest row, measured: names, meters, values
                // and uniforms each in their own column.
                let groups = all_source_groups(&bus.last_snapshot);
                let rows: Vec<(String, String)> = groups
                    .iter()
                    .flat_map(|g| g.keys.iter())
                    .map(|k| (friendly_source_label(k), source_uniform(k)))
                    .collect();
                let cols = SourceRowColumns::measure(
                    ui,
                    rows.iter().map(|(n, u)| (n.as_str(), u.as_str())),
                );
                ui.set_min_width(cols.width(ui));
                ui.spacing_mut().item_spacing.y = 1.0;

                // Same filter the column uses, so typing "kick" here narrows the
                // popup instead of leaving ~330 rows to scroll.
                draw_filter_box(ui, &mut state.source_filter, "matrix_picker_filter");
                ui.add_space(2.0);

                let tc = theme_colors(ui.ctx());
                let mut any = false;
                // One list, shared with the column — see all_source_groups.
                for group in groups {
                    let keys = filter_source_keys(&group, &state.source_filter);
                    if keys.is_empty() {
                        continue;
                    }
                    any = true;
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&group.label)
                            .size(SMALL_SIZE)
                            .strong()
                            .color(group.color.linear_multiply(0.7)),
                    );
                    ui.add_space(1.0);
                    for key in keys {
                        let val = bus.last_snapshot.get(key).map(|(v, _)| *v).unwrap_or(0.0);
                        let friendly = friendly_source_label(key);
                        let uniform = source_uniform(key);
                        draw_source_row(
                            ui,
                            &cols,
                            key,
                            &friendly,
                            &uniform,
                            val,
                            group.color,
                            source.as_str() == key,
                            source,
                        );
                    }
                }
                if !any {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("no sources match")
                            .size(SMALL_SIZE)
                            .color(tc.text_dim),
                    );
                }
            });

        // Learn button
        let is_learning = bus
            .learn_target
            .as_ref()
            .is_some_and(|l| l.binding_id == id && l.field == LearnField::Source);
        if is_learning {
            let t = ui.input(|i| i.time) as f32;
            let alpha = ((t * 4.0).sin() * 0.3 + 0.7).clamp(0.4, 1.0);
            let color = Color32::from_rgba_unmultiplied(0xE0, 0xA0, 0x40, (alpha * 255.0) as u8);
            if ui
                .add(egui::Button::new(
                    RichText::new("..").color(color).size(SMALL_SIZE),
                ))
                .on_hover_text("Cancel learn")
                .clicked()
            {
                bus.learn_target = None;
            }
            ui.ctx().request_repaint();
        } else if ui
            .add(egui::Button::new(RichText::new("Learn").size(SMALL_SIZE)))
            .on_hover_text("Learn from next MIDI/OSC")
            .clicked()
        {
            bus.learn_target = Some(LearnState {
                binding_id: id.to_string(),
                field: LearnField::Source,
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Connection lines (bezier curves)
// ---------------------------------------------------------------------------

fn draw_connections(
    ctx: &Context,
    line_layer: egui::LayerId,
    state: &BindingMatrixState,
    bus: &BindingBus,
) {
    let tc = theme_colors(ctx);
    // Hard-stop all cables at the column area (union covers the inter-column
    // gaps the curves cross) so nothing paints over the header or footer.
    let clip = state
        .source_viewport
        .union(state.card_viewport)
        .union(state.target_viewport)
        .expand(4.0);
    let painter = ctx.layer_painter(line_layer).with_clip_rect(clip);

    let hovered_id = state.hovered_binding_id.as_deref();
    for binding in &bus.bindings {
        let src_pos = state.source_positions.get(&binding.source);
        let card_pos = state.card_positions.get(&binding.id);
        let tgt_pos = state.target_positions.get(&binding.target);

        let src_color = source_color(&binding.source);
        let is_hovered = hovered_id == Some(binding.id.as_str());
        // Hovering a card spotlights its cables and dims every other cable.
        let (stroke_width, alpha) = if is_hovered {
            (2.0_f32, 0.9_f32)
        } else if binding.enabled {
            (1.5_f32, if hovered_id.is_some() { 0.15 } else { 0.6 })
        } else {
            (1.0_f32, if hovered_id.is_some() { 0.06 } else { 0.12 })
        };

        let stroke_color = if binding.enabled {
            Color32::from_rgba_unmultiplied(
                src_color.r(),
                src_color.g(),
                src_color.b(),
                (alpha * 255.0) as u8,
            )
        } else {
            Color32::from_rgba_unmultiplied(
                tc.text_dim.r(),
                tc.text_dim.g(),
                tc.text_dim.b(),
                (alpha * 255.0) as u8,
            )
        };
        let stroke = Stroke::new(stroke_width, stroke_color);

        // A clamped (scrolled-off) endpoint draws as a faded stub — mirrors the
        // collapsed-group behavior of snapping to a fixed anchor — and its
        // segment skips the flow dot (an animated dot on a stub reads wrong).
        let faded = Stroke::new(stroke_width, stroke_color.gamma_multiply(0.4));

        // Source → card left edge
        if let (Some(&from), Some(&(card_left, _))) = (src_pos, card_pos) {
            let (from_c, fe) = clamp_endpoint(from, state.source_viewport);
            let (to_c, te) = clamp_endpoint(card_left, state.card_viewport);
            // Both endpoints off the same edge: nothing of the curve is visible.
            if fe == 0 || fe != te {
                let visible = fe == 0 && te == 0;
                draw_bezier_connection(
                    &painter,
                    from_c,
                    to_c,
                    if visible { stroke } else { faded },
                );

                // Flow dot for enabled bindings with nonzero output
                if visible && binding.enabled {
                    let runtime = bus.runtime(&binding.id);
                    let output = runtime.and_then(|r| r.last_output).unwrap_or(0.0);
                    if output > 0.001 {
                        let t = state.flow_phase;
                        let dot_pos = eval_cubic_bezier(from_c, to_c, t);
                        painter.circle_filled(dot_pos, 3.0, src_color.linear_multiply(0.8));
                    }
                }
            }
        }

        // Card right edge → target
        if let (Some(&(_, card_right)), Some(&to)) = (card_pos, tgt_pos) {
            let (from_c, fe) = clamp_endpoint(card_right, state.card_viewport);
            let (to_c, te) = clamp_endpoint(to, state.target_viewport);
            if fe == 0 || fe != te {
                let visible = fe == 0 && te == 0;
                draw_bezier_connection(
                    &painter,
                    from_c,
                    to_c,
                    if visible { stroke } else { faded },
                );

                // Flow dot
                if visible && binding.enabled {
                    let runtime = bus.runtime(&binding.id);
                    let output = runtime.and_then(|r| r.last_output).unwrap_or(0.0);
                    if output > 0.001 {
                        let t = (state.flow_phase + 0.3) % 1.0;
                        let dot_pos = eval_cubic_bezier(from_c, to_c, t);
                        painter.circle_filled(dot_pos, 3.0, src_color.linear_multiply(0.8));
                    }
                }
            }
        }
    }
}

/// Clamp a curve endpoint's y into its column's visible band.
/// Returns the clamped point and where the original sat: -1 above, 0 inside,
/// +1 below the viewport.
fn clamp_endpoint(pos: Pos2, viewport: Rect) -> (Pos2, i8) {
    let top = viewport.top() + 4.0;
    let bottom = viewport.bottom() - 4.0;
    if pos.y < top {
        (pos2(pos.x, top), -1)
    } else if pos.y > bottom {
        (pos2(pos.x, bottom), 1)
    } else {
        (pos, 0)
    }
}

fn draw_bezier_connection(painter: &egui::Painter, from: Pos2, to: Pos2, stroke: Stroke) {
    let dx = (to.x - from.x).abs() * 0.4;
    let cp1 = pos2(from.x + dx, from.y);
    let cp2 = pos2(to.x - dx, to.y);
    painter.add(CubicBezierShape::from_points_stroke(
        [from, cp1, cp2, to],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
}

fn eval_cubic_bezier(from: Pos2, to: Pos2, t: f32) -> Pos2 {
    let dx = (to.x - from.x).abs() * 0.4;
    let cp1 = pos2(from.x + dx, from.y);
    let cp2 = pos2(to.x - dx, to.y);

    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;

    pos2(
        uuu * from.x + 3.0 * uu * t * cp1.x + 3.0 * u * tt * cp2.x + ttt * to.x,
        uuu * from.y + 3.0 * uu * t * cp1.y + 3.0 * u * tt * cp2.y + ttt * to.y,
    )
}

// ---------------------------------------------------------------------------
// Footer
// ---------------------------------------------------------------------------

fn draw_footer(ui: &mut egui::Ui, state: &BindingMatrixState, bus: &BindingBus) {
    let tc = theme_colors(ui.ctx());
    let unique_targets: HashSet<&BindingTarget> = bus
        .bindings
        .iter()
        .filter(|b| !b.target.is_unset())
        .map(|b| &b.target)
        .collect();

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} sources \u{00b7} {} bindings \u{00b7} {} targets",
                bus.last_snapshot.len(),
                bus.bindings.len(),
                unique_targets.len(),
            ))
            .size(SMALL_SIZE)
            .color(tc.text_secondary),
        );
        // Click-to-bind is only discoverable if the half-finished state says so.
        if let Some(armed) = &state.armed {
            let (what, name) = match armed {
                ArmedEnd::Source(s) => ("source", friendly_source_label(s)),
                ArmedEnd::Target(t) => ("target", friendly_target(t)),
            };
            let other = if matches!(armed, ArmedEnd::Source(_)) {
                "target"
            } else {
                "source"
            };
            ui.label(
                RichText::new(format!(
                    "\u{2014}  {what} \u{201c}{name}\u{201d} armed \u{00b7} pick a {other} to bind, Esc to cancel"
                ))
                .size(SMALL_SIZE)
                .color(tc.accent),
            );
        }
    });
}

#[cfg(test)]
mod layout_tests {
    use crate::bindings::types::{BindingScope, BindingTarget};
    use crate::ui::shell_harness::{PARAMS, ShellHarness};
    use egui::{Id, Rect};

    /// Texts that collide: any two whose boxes overlap, or any cut by its clip.
    fn collisions(texts: &[(String, Rect, Rect)]) -> Vec<String> {
        let mut bad = Vec::new();
        for (i, (a, ra, ca)) in texts.iter().enumerate() {
            if !ca.expand(0.5).contains_rect(*ra) {
                bad.push(format!("{a:?} is cut off: {ra:?} in {ca:?}"));
            }
            for (b, rb, _) in &texts[i + 1..] {
                if ra.shrink(0.5).intersects(rb.shrink(0.5)) {
                    bad.push(format!("{a:?} {ra:?} overlaps {b:?} {rb:?}"));
                }
            }
        }
        bad
    }

    /// The matrix open on one binding's card, at a window where the card
    /// column is narrow.
    fn open_card() -> (ShellHarness, Rect) {
        let mut h = ShellHarness::new(egui::vec2(1206.0, 760.0));
        h.active_layer = ShellHarness::EFFECT_LAYER;
        let id = h.bindings.add_binding(
            "audio.loudness_trend".into(),
            BindingTarget::Param {
                layer: ShellHarness::EFFECT_LAYER,
                effect: "Effect 0".into(),
                param: PARAMS[2].into(),
            },
            BindingScope::Preset,
        );
        h.matrix.expanded_binding_id = Some(id);
        h.ctx
            .data_mut(|d| d.insert_temp(Id::new("open_binding_matrix"), true));
        h.settle(5);
        let cards = h.matrix.card_viewport;
        assert!(cards.is_positive());
        (h, cards)
    }

    // Kevin's live check: the name box, Enabled, and the Source and Target
    // pickers were squeezed onto shared rows and cut each other off: the
    // name's hint clipped in a 140 px box, the target cut to "bea".
    #[test]
    fn an_open_card_cuts_nothing_off() {
        let (mut h, _) = open_card();
        let column = h.matrix.cards_rect;
        // Paint order is layer order: from the title on, the matrix and
        // what is over it, not the workspace under it.
        let texts: Vec<_> = h
            .texts()
            .into_iter()
            .skip_while(|(t, _, _)| t != "BINDING MATRIX")
            .filter(|(_, r, _)| column.intersects(*r))
            .collect();
        assert!(!texts.is_empty(), "the matrix is drawn");
        let whole = |want: &str| {
            texts
                .iter()
                .find(|(t, _, _)| t == want)
                // Inside its clip, and inside the column: a row wider than
                // the column spills past its edge, clipped or not.
                .map(|(_, r, c)| {
                    c.expand(0.5).contains_rect(*r) && column.expand(0.5).contains_rect(*r)
                })
        };
        for want in [
            "Enabled",
            "Duplicate",
            "Delete",
            "Source",
            "Target",
            // The name box's hint, the source and the target, unshortened.
            "Loudness Trend \u{2192} L2 flow_stretch",
            "Loudness Trend",
            PARAMS[2],
        ] {
            assert_eq!(whole(want), Some(true), "{want:?} is missing or cut off");
        }
        let bad = collisions(&texts);
        assert!(bad.is_empty(), "{bad:#?}");
    }

    // And the source list: long uniforms ran over the value and the meter.
    #[test]
    fn the_source_list_keeps_its_columns_apart() {
        let (mut h, cards) = open_card();
        let label = h
            .texts()
            .into_iter()
            .find(|(t, _, c)| t == "Source" && *c == cards)
            .map(|(_, r, _)| r)
            .expect("the Source line");
        h.click(egui::pos2(label.right() + 60.0, label.center().y));
        h.settle(3);
        let texts = h.texts();
        let clip = texts
            .iter()
            .find(|(t, _, _)| t == "u.loudness_trend")
            .map(|(_, _, c)| *c)
            .expect("the list is open and shows the uniforms");
        let list: Vec<_> = texts
            .into_iter()
            .filter(|(_, r, c)| *c == clip && clip.contains_rect(*r))
            .collect();
        assert!(list.len() > 30, "only {} texts in the list", list.len());
        let bad = collisions(&list);
        assert!(bad.is_empty(), "{bad:#?}");
    }
}

#[cfg(test)]
mod layer_filter_tests {
    use super::*;
    use crate::ui::shell_harness::ShellHarness;
    use egui::{Id, Vec2};

    fn info_with(active: usize) -> BindingPanelInfo {
        BindingPanelInfo {
            layers: vec![
                LayerParamInfo {
                    index: 0,
                    effect_name: String::new(),
                    param_names: vec![],
                },
                LayerParamInfo {
                    index: 1,
                    effect_name: "Effect 0".into(),
                    param_names: vec!["flow_stretch".into()],
                },
            ],
            active_layer: active,
            layer_count: 2,
            preset_name: String::new(),
        }
    }

    #[test]
    fn resolved_layer_filter_maps_the_three_modes() {
        let info = info_with(1);
        let mut state = BindingMatrixState::new();
        assert_eq!(state.resolved_layer_filter(&info), Some(1)); // Active
        state.layer_filter = LayerFilter::All;
        assert_eq!(state.resolved_layer_filter(&info), None);
        state.layer_filter = LayerFilter::Pinned(0);
        assert_eq!(state.resolved_layer_filter(&info), Some(0));
    }

    #[test]
    fn layerless_targets_survive_every_filter() {
        let layerless = BindingTarget::GlobalMasterOpacity;
        let on_layer = BindingTarget::Layer {
            layer: 1,
            field: LayerField::Opacity,
        };
        assert!(target_in_layer_view(&layerless, None));
        assert!(target_in_layer_view(&layerless, Some(0)));
        assert!(target_in_layer_view(&on_layer, Some(1)));
        assert!(!target_in_layer_view(&on_layer, Some(0)));
    }

    #[test]
    fn focusing_a_hidden_layer_pins_the_filter() {
        let bus = BindingBus::new_isolated();
        let info = info_with(0);
        let mut state = BindingMatrixState::new();
        let on_layer_two = BindingTarget::Param {
            layer: 1,
            effect: "Effect 0".into(),
            param: "flow_stretch".into(),
        };
        let _ = focus_target(&mut state, &bus, &info, on_layer_two);
        assert_eq!(state.layer_filter, LayerFilter::Pinned(1));

        // A target on the active layer leaves the default alone.
        let mut state2 = BindingMatrixState::new();
        let own = BindingTarget::Layer {
            layer: 0,
            field: LayerField::Opacity,
        };
        let _ = focus_target(&mut state2, &bus, &info, own);
        assert_eq!(state2.layer_filter, LayerFilter::Active);
    }

    #[test]
    fn the_matrix_only_draws_the_filtered_layer() {
        let mut harness = ShellHarness::new(Vec2::new(1206.0, 760.0));
        harness.active_layer = ShellHarness::EFFECT_LAYER;
        let on_layer_one = harness.bindings.add_binding(
            "audio.loudness_trend".into(),
            BindingTarget::Layer {
                layer: 0,
                field: LayerField::Opacity,
            },
            BindingScope::Preset,
        );
        let on_layer_two = harness.bindings.add_binding(
            "audio.loudness_trend".into(),
            BindingTarget::Param {
                layer: 1,
                effect: "Effect 0".into(),
                param: "flow_stretch".into(),
            },
            BindingScope::Preset,
        );
        harness
            .ctx
            .data_mut(|d| d.insert_temp(Id::new("open_binding_matrix"), true));
        harness.settle(5);

        let drawn = |h: &mut ShellHarness| -> Vec<String> {
            h.texts().into_iter().map(|(t, _, _)| t).collect()
        };

        // Default: the stack sits on layer 2, so only its card shows.
        harness.matrix.expanded_binding_id = Some(on_layer_two);
        harness.settle(3);
        let texts = drawn(&mut harness);
        assert!(
            texts.contains(&"Loudness Trend \u{2192} L2 flow_stretch".to_string()),
            "expanded card's name missing: {texts:?}"
        );
        assert!(!texts.contains(&"Loudness Trend \u{2192} L1 opacity".to_string()));

        // Pinned to layer 1: the other card, and the first is gone.
        harness.matrix.layer_filter = LayerFilter::Pinned(0);
        harness.matrix.expanded_binding_id = Some(on_layer_one);
        harness.settle(3);
        let texts = drawn(&mut harness);
        assert!(
            texts.contains(&"Loudness Trend \u{2192} L1 opacity".to_string()),
            "{texts:?}"
        );
        assert!(!texts.contains(&"Loudness Trend \u{2192} L2 flow_stretch".to_string()));

        // All layers: both cards (compact rows truncate, so match prefixes).
        harness.matrix.layer_filter = LayerFilter::All;
        harness.matrix.expanded_binding_id = None;
        harness.settle(3);
        let texts = drawn(&mut harness);
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("Loudness Trend \u{2192} L1")),
            "{texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("Loudness Trend \u{2192} L2")),
            "{texts:?}"
        );
    }
}

#[cfg(test)]
mod xf_reorder_tests {
    use super::*;
    use crate::ui::shell_harness::{PARAMS, ShellHarness};

    fn rows(ys: [(f32, f32); 3]) -> Vec<Rect> {
        ys.into_iter()
            .map(|(a, b)| Rect::from_min_max(Pos2::new(0.0, a), Pos2::new(100.0, b)))
            .collect()
    }

    #[test]
    fn move_transform_lands_after_when_dragging_down() {
        let mut v = vec![0, 1, 2, 3];
        move_transform(&mut v, 0, 2);
        assert_eq!(v, vec![1, 2, 0, 3]);
    }

    #[test]
    fn move_transform_lands_before_when_dragging_up() {
        let mut v = vec![0, 1, 2, 3];
        move_transform(&mut v, 3, 1);
        assert_eq!(v, vec![0, 3, 1, 2]);
    }

    #[test]
    fn move_transform_ignores_bad_indices() {
        let mut v = vec![10, 20];
        move_transform(&mut v, 5, 0);
        move_transform(&mut v, 0, 0);
        move_transform(&mut v, 1, 9);
        assert_eq!(v, vec![10, 20]);
    }

    #[test]
    fn drop_target_picks_nearest_other_row() {
        let r = rows([(0.0, 20.0), (20.0, 40.0), (40.0, 60.0)]);
        // Pointer in row 1's band, dragging row 0 -> target row 1.
        assert_eq!(transform_drop_target(30.0, &r, 0), Some(1));
        // Over the dragged row's own band: stay put.
        assert_eq!(transform_drop_target(10.0, &r, 0), None);
        // Outside the list's extent (slack included): no move.
        assert_eq!(transform_drop_target(200.0, &r, 0), None);
        assert_eq!(transform_drop_target(-50.0, &r, 0), None);
        // Dragging the middle row, pointer at the top: row 0.
        assert_eq!(transform_drop_target(5.0, &r, 1), Some(0));
    }

    #[test]
    fn expanded_card_renders_every_transform_row() {
        let mut h = ShellHarness::new(egui::vec2(1206.0, 760.0));
        h.active_layer = ShellHarness::EFFECT_LAYER;
        let id = h.bindings.add_binding(
            "audio.loudness_trend".into(),
            BindingTarget::Param {
                layer: ShellHarness::EFFECT_LAYER,
                effect: "Effect 0".into(),
                param: PARAMS[2].into(),
            },
            BindingScope::Preset,
        );
        if let Some(b) = h.bindings.get_binding_mut(&id) {
            b.transforms.push(TransformDef::Smooth { factor: 0.8 });
            b.transforms.push(TransformDef::Scale { factor: 1.0 });
        }
        h.matrix.expanded_binding_id = Some(id);
        h.ctx
            .data_mut(|d| d.insert_temp(egui::Id::new("open_binding_matrix"), true));
        h.settle(5);
        let texts: Vec<String> = h.texts().into_iter().map(|(t, _, _)| t).collect();
        // Rows paint "{icon} {label}": "~ Smooth" and "\u{d7} Scale".
        assert!(texts.iter().any(|t| t == "~ Smooth"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "\u{d7} Scale"), "{texts:?}");
    }
}

#[cfg(test)]
mod custom_curve_tests {
    use crate::bindings::types::{BindingScope, BindingTarget, TransformDef};
    use crate::ui::shell_harness::{PARAMS, ShellHarness};

    #[test]
    fn custom_curve_editor_opens_from_the_row() {
        let mut h = ShellHarness::new(egui::vec2(1206.0, 760.0));
        h.active_layer = ShellHarness::EFFECT_LAYER;
        let id = h.bindings.add_binding(
            "audio.loudness_trend".into(),
            BindingTarget::Param {
                layer: ShellHarness::EFFECT_LAYER,
                effect: "Effect 0".into(),
                param: PARAMS[2].into(),
            },
            BindingScope::Preset,
        );
        h.bindings
            .get_binding_mut(&id)
            .unwrap()
            .transforms
            .push(TransformDef::CustomCurve {
                points: vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]],
            });
        h.matrix.expanded_binding_id = Some(id);
        h.ctx
            .data_mut(|d| d.insert_temp(egui::Id::new("open_binding_matrix"), true));
        h.settle(5);
        let texts = h.texts();
        assert!(
            texts.iter().any(|(t, _, _)| t == "S Custom"),
            "the row was drawn: {texts:?}"
        );
        let edit = texts
            .iter()
            .find(|(t, _, _)| t.starts_with("Edit"))
            .map(|(_, r, _)| *r)
            .expect("an Edit button");
        h.click(edit.center());
        h.settle(2);
        let texts = h.texts();
        assert!(
            texts.iter().any(|(t, _, _)| t.contains("dbl-click")),
            "the editor popup opened: {texts:?}"
        );
    }
}
