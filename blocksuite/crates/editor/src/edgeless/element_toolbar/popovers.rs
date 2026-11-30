//! Sub-popovers anchored above `chrome.edgeless_element_toolbar`:
//! color swatches, multi-select Align & Distribute, Connector endpoints, Note shadow, and Mindmap style/layout.

use blocksuite_playground_doc::read::{EndpointStyle, MindmapLayoutType, MindmapStyle};
use ui::{
    AnyElement, BorderStyle, Bounds, Context, Corners, Edges, FontWeight, MouseButton,
    SharedString, canvas, div, point, prelude::*, px, size,
};

use crate::{
    block_flow::FlowRect,
    overlays::{PlacedPopover, Placement, place_popover},
    theme::{Palette, PlaygroundTheme, TYPOGRAPHY},
};

use super::{
    AlignOp, EDGELESS_VIEWPORT_ID, EdgelessAuthoringState, EdgelessCamera, EdgelessElementAction,
    EdgelessElementToolbarHost, ElementColorSlot, ElementSubMenu, ElementToolbarSummary,
    FILL_PALETTE, NOTE_SHADOW_PRESETS, STROKE_PALETTE, SpatialItemKind,
};

/// Place the floating toolbar above `anchor` while clearing any visible Frame header pill
/// or Frame top border that overlaps or crowds the candidate toolbar box.
pub(super) fn place_clearing_frame_pills(
    authoring: &EdgelessAuthoringState,
    camera: EdgelessCamera,
    vp_origin: ui::Point<ui::Pixels>,
    anchor: FlowRect,
    bar_size: (f32, f32),
    vp_rect: FlowRect,
) -> PlacedPopover {
    let placed = place_popover(anchor, bar_size, vp_rect, Placement::Above, 10.0, 8.0);
    let mut min_clear_y: Option<f32> = None;
    for item in authoring.painted_items.iter() {
        if item.kind != SpatialItemKind::Frame {
            continue;
        }
        let ftl = camera.world_to_screen(point(px(item.rect.x), px(item.rect.y)), vp_origin);
        let fbr = camera.world_to_screen(
            point(px(item.rect.right()), px(item.rect.bottom())),
            vp_origin,
        );
        let fx0 = f32::from(ftl.x);
        let fy0 = f32::from(ftl.y);
        let fx1 = f32::from(fbr.x);
        let mut clear_top = fy0;
        let mut collides = placed.rect.x < fx1
            && placed.rect.right() > fx0
            && placed.rect.y < fy0 + 36.0
            && placed.rect.bottom() > fy0 - 4.0;
        if let Some(pill) = item.title_pill_rect {
            let ptl = camera.world_to_screen(point(px(pill.x), px(pill.y)), vp_origin);
            let pbr = camera.world_to_screen(point(px(pill.right()), px(pill.bottom())), vp_origin);
            let pill_top = f32::from(ptl.y);
            clear_top = clear_top.min(pill_top);
            let px0 = f32::from(ptl.x) - 2.0;
            let py0 = pill_top - 2.0;
            let px1 = f32::from(pbr.x) + 2.0;
            let py1 = f32::from(pbr.y) + 2.0;
            if placed.rect.x < px1
                && placed.rect.right() > px0
                && placed.rect.y < py1
                && placed.rect.bottom() > py0
            {
                collides = true;
            }
        }
        if collides {
            min_clear_y = Some(min_clear_y.map_or(clear_top, |cur| cur.min(clear_top)));
        }
    }
    if let Some(clear_top) = min_clear_y
        && clear_top < anchor.y
    {
        let lift = anchor.y - clear_top;
        let lifted = FlowRect::new(anchor.x, clear_top, anchor.w, anchor.h + lift);
        return place_popover(lifted, bar_size, vp_rect, Placement::Above, 10.0, 8.0);
    }
    placed
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_color_picker_pill<V: EdgelessElementToolbarHost>(
    slot: ElementColorSlot,
    bar_rect: FlowRect,
    viewport_width: f32,
    viewport_height: f32,
    palette: &Palette,
    theme: PlaygroundTheme,
    shadows: Vec<ui::BoxShadow>,
    cx: &mut Context<V>,
) -> AnyElement {
    let swatches = match slot {
        ElementColorSlot::Fill => &FILL_PALETTE,
        ElementColorSlot::Stroke | ElementColorSlot::Text => &STROKE_PALETTE,
    };
    let sub_w = swatches.len() as f32 * 24.0 + (swatches.len() - 1) as f32 * 4.0 + 12.0;
    let sub_h = 34.0;
    let vp_rect = FlowRect::new(0.0, 0.0, viewport_width, viewport_height);
    let placed_sub = place_popover(
        bar_rect,
        (sub_w, sub_h),
        vp_rect,
        Placement::Above,
        6.0,
        8.0,
    );
    let hover_bg = palette.hover;
    let border_col = palette.border;
    let mut sub = div()
        .absolute()
        .left(px(placed_sub.rect.x))
        .top(px(placed_sub.rect.y))
        .p(px(5.0))
        .rounded(px(8.0))
        .bg(palette.panel)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(4.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .snapshot(
            "chrome.edgeless_element_toolbar.color_picker",
            Some(EDGELESS_VIEWPORT_ID),
        );
    for (name, token) in swatches {
        let color = theme.css_color(token).unwrap_or(palette.brand);
        let token_owned = (*token).to_string();
        let slot_tag = match slot {
            ElementColorSlot::Fill => "fill",
            ElementColorSlot::Stroke => "stroke",
            ElementColorSlot::Text => "text",
        };
        let snap_id = SharedString::from(format!(
            "chrome.edgeless_element_toolbar.color.{slot_tag}.{name}"
        ));
        sub = sub.child(
            div()
                .id(SharedString::from(format!(
                    "el-tb-swatch-{slot_tag}-{name}"
                )))
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let act = match slot {
                            ElementColorSlot::Fill => {
                                EdgelessElementAction::SetFillColor(token_owned.clone())
                            }
                            ElementColorSlot::Stroke => {
                                EdgelessElementAction::SetStrokeColor(token_owned.clone())
                            }
                            ElementColorSlot::Text => {
                                EdgelessElementAction::SetTextColor(token_owned.clone())
                            }
                        };
                        this.edgeless_element_action(act, window, cx);
                    }),
                )
                .snapshot(
                    snap_id,
                    Some("chrome.edgeless_element_toolbar.color_picker"),
                )
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let inset = 3.0;
                            let side = (f32::from(bounds.size.width) - 2.0 * inset).max(12.0);
                            let ring_col = if theme == PlaygroundTheme::Dark && color.l < 0.25 {
                                ui::hsla(0.0, 0.0, 1.0, 0.38)
                            } else {
                                border_col
                            };
                            window.paint_quad(ui::quad(
                                Bounds::new(
                                    point(bounds.origin.x + px(inset), bounds.origin.y + px(inset)),
                                    size(px(side), px(side)),
                                ),
                                Corners::all(px(side * 0.5)),
                                color,
                                Edges::all(px(1.0)),
                                ring_col,
                                BorderStyle::Solid,
                            ));
                        },
                    )
                    .w(px(22.0))
                    .h(px(22.0)),
                ),
        );
    }
    if !shadows.is_empty() {
        sub = sub.shadow(shadows.into());
    }
    sub.into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_sub_menu_pill<V: EdgelessElementToolbarHost>(
    menu: ElementSubMenu,
    summary: &ElementToolbarSummary,
    bar_rect: FlowRect,
    viewport_width: f32,
    viewport_height: f32,
    palette: &Palette,
    shadows: Vec<ui::BoxShadow>,
    cx: &mut Context<V>,
) -> Option<AnyElement> {
    let vp_rect = FlowRect::new(0.0, 0.0, viewport_width, viewport_height);
    let hover_bg = palette.hover;
    let items: Vec<(&'static str, &'static str, bool, EdgelessElementAction)> = match menu {
        ElementSubMenu::Align if summary.can_align => {
            let mut list = vec![
                (
                    "left",
                    "Left",
                    false,
                    EdgelessElementAction::Align(AlignOp::Left),
                ),
                (
                    "center_h",
                    "Center",
                    false,
                    EdgelessElementAction::Align(AlignOp::CenterH),
                ),
                (
                    "right",
                    "Right",
                    false,
                    EdgelessElementAction::Align(AlignOp::Right),
                ),
                (
                    "top",
                    "Top",
                    false,
                    EdgelessElementAction::Align(AlignOp::Top),
                ),
                (
                    "center_v",
                    "Middle",
                    false,
                    EdgelessElementAction::Align(AlignOp::CenterV),
                ),
                (
                    "bottom",
                    "Bottom",
                    false,
                    EdgelessElementAction::Align(AlignOp::Bottom),
                ),
            ];
            if summary.can_distribute {
                list.push((
                    "dist_h",
                    "Dist H",
                    false,
                    EdgelessElementAction::Align(AlignOp::DistributeH),
                ));
                list.push((
                    "dist_v",
                    "Dist V",
                    false,
                    EdgelessElementAction::Align(AlignOp::DistributeV),
                ));
            }
            list
        }
        ElementSubMenu::ConnectorCaps if summary.has_connector_props => {
            let next_ep = |cur: EndpointStyle| match cur {
                EndpointStyle::None => EndpointStyle::Arrow,
                EndpointStyle::Arrow => EndpointStyle::Triangle,
                EndpointStyle::Triangle => EndpointStyle::Circle,
                EndpointStyle::Circle => EndpointStyle::Diamond,
                EndpointStyle::Diamond => EndpointStyle::None,
            };
            vec![
                (
                    "front",
                    "Start",
                    summary.front_endpoint != EndpointStyle::None,
                    EdgelessElementAction::SetConnectorFrontEndpoint(next_ep(
                        summary.front_endpoint,
                    )),
                ),
                (
                    "flip",
                    "Flip",
                    false,
                    EdgelessElementAction::FlipConnectorDirection,
                ),
                (
                    "rear",
                    "End",
                    summary.rear_endpoint != EndpointStyle::None,
                    EdgelessElementAction::SetConnectorRearEndpoint(next_ep(summary.rear_endpoint)),
                ),
            ]
        }
        ElementSubMenu::NoteShadow if summary.has_note_shadow => NOTE_SHADOW_PRESETS
            .iter()
            .map(|&(id, label, token)| {
                let active = summary.note_shadow == token;
                (
                    id,
                    label,
                    active,
                    EdgelessElementAction::SetNoteShadow(token.to_string()),
                )
            })
            .collect(),
        ElementSubMenu::MindmapStyle => {
            let Some(mm) = summary.mindmap.as_ref() else {
                return None;
            };
            let cur = mm.style;
            vec![
                (
                    "s1",
                    "Style 1",
                    cur == MindmapStyle::One,
                    EdgelessElementAction::SetMindmapStyle(MindmapStyle::One),
                ),
                (
                    "s2",
                    "Style 2",
                    cur == MindmapStyle::Two,
                    EdgelessElementAction::SetMindmapStyle(MindmapStyle::Two),
                ),
                (
                    "s3",
                    "Style 3",
                    cur == MindmapStyle::Three,
                    EdgelessElementAction::SetMindmapStyle(MindmapStyle::Three),
                ),
                (
                    "s4",
                    "Style 4",
                    cur == MindmapStyle::Four,
                    EdgelessElementAction::SetMindmapStyle(MindmapStyle::Four),
                ),
            ]
        }
        ElementSubMenu::MindmapLayout => {
            let Some(mm) = summary.mindmap.as_ref() else {
                return None;
            };
            let cur = mm.layout_type;
            vec![
                (
                    "right",
                    "Right",
                    cur == MindmapLayoutType::Right,
                    EdgelessElementAction::SetMindmapLayout(MindmapLayoutType::Right),
                ),
                (
                    "balance",
                    "Balance",
                    cur == MindmapLayoutType::Balance,
                    EdgelessElementAction::SetMindmapLayout(MindmapLayoutType::Balance),
                ),
                (
                    "left",
                    "Left",
                    cur == MindmapLayoutType::Left,
                    EdgelessElementAction::SetMindmapLayout(MindmapLayoutType::Left),
                ),
            ]
        }
        _ => return None,
    };

    let btn_w = 50.0_f32;
    let sub_w = (items.len() as f32 * btn_w + (items.len().saturating_sub(1)) as f32 * 2.0 + 10.0)
        .min((viewport_width - 16.0).max(80.0));
    let sub_h = 34.0;
    let placed_sub = place_popover(
        bar_rect,
        (sub_w, sub_h),
        vp_rect,
        Placement::Above,
        6.0,
        8.0,
    );
    let mut sub = div()
        .absolute()
        .left(px(placed_sub.rect.x))
        .top(px(placed_sub.rect.y))
        .p(px(4.0))
        .rounded(px(8.0))
        .bg(palette.panel)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .snapshot(
            "chrome.edgeless_element_toolbar.sub_menu",
            Some(EDGELESS_VIEWPORT_ID),
        );
    for (id, label, active, action) in items {
        let text_col = if active {
            palette.brand
        } else {
            palette.text_primary
        };
        sub = sub.child(
            div()
                .id(SharedString::from(format!("el-tb-sub-{id}")))
                .px(px(6.0))
                .h(px(26.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(TYPOGRAPHY.font_xs_px))
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_col)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .when(active, |el| el.bg(palette.brand.opacity(0.14)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.edgeless_element_action(action.clone(), window, cx);
                    }),
                )
                .snapshot(
                    SharedString::from(format!("chrome.edgeless_element_toolbar.sub.{id}")),
                    Some("chrome.edgeless_element_toolbar.sub_menu"),
                )
                .snapshot_text(label)
                .child(label),
        );
    }
    if !shadows.is_empty() {
        sub = sub.shadow(shadows.into());
    }
    Some(sub.into_any_element())
}
