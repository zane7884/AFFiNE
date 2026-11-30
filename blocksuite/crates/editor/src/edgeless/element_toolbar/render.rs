use blocksuite_playground_doc::read::{ConnectorMode, PageSnapshot, StrokeStyle, TextAlign};
use ui::{
    AnyElement, BorderStyle, Bounds, Context, Corners, Edges, MouseButton, div, point, prelude::*,
    px, size,
};

use crate::{
    block_flow::FlowRect,
    theme::{Palette, PlaygroundTheme},
};

use super::{
    EDGELESS_VIEWPORT_ID, EdgelessAuthoringState, EdgelessCamera, EdgelessElementAction,
    EdgelessElementToolbarHost, ElementColorSlot, ElementSubMenu, FONT_SIZE_TIERS,
    STROKE_WIDTH_TIERS, ShapePreset,
    popovers::{build_color_picker_pill, build_sub_menu_pill, place_clearing_frame_pills},
    summarize_element_toolbar,
    widgets::{
        align_action_btn, icon_action_btn, stroke_style_btn, swatch_btn, text_action_btn,
        text_color_btn,
    },
};

fn next_stroke_style(current: StrokeStyle) -> StrokeStyle {
    match current {
        StrokeStyle::Solid => StrokeStyle::Dash,
        StrokeStyle::Dash => StrokeStyle::None,
        StrokeStyle::None => StrokeStyle::Solid,
    }
}

fn next_connector_mode(current: ConnectorMode) -> ConnectorMode {
    match current {
        ConnectorMode::Curve => ConnectorMode::Orthogonal,
        ConnectorMode::Orthogonal => ConnectorMode::Straight,
        ConnectorMode::Straight => ConnectorMode::Curve,
    }
}

fn next_text_align(current: TextAlign) -> TextAlign {
    match current {
        TextAlign::Left => TextAlign::Center,
        TextAlign::Center => TextAlign::Right,
        TextAlign::Right => TextAlign::Left,
    }
}

fn next_tier(current: f64, tiers: &[f64]) -> f64 {
    tiers
        .iter()
        .copied()
        .find(|&t| t > current + 0.5)
        .unwrap_or(tiers[0])
}

fn shape_preset_icon(preset: ShapePreset) -> &'static str {
    match preset {
        ShapePreset::Rect => "SquareIcon",
        ShapePreset::Ellipse => "ShapeIcon",
        ShapePreset::Diamond => "DiamondIcon",
        ShapePreset::Triangle => "TriangleIcon",
        ShapePreset::RoundedRect => "RoundedRectangleIcon",
    }
}

fn connector_mode_icon(mode: ConnectorMode) -> &'static str {
    match mode {
        ConnectorMode::Straight => "ConnectorLIcon",
        ConnectorMode::Orthogonal => "ConnectorEIcon",
        ConnectorMode::Curve => "ConnectorCIcon",
    }
}

/// Build the floating Edgeless `Element Toolbar` anchored above the selected rotated AABB
/// (flipping below when near the top edge of the viewport).
#[allow(clippy::too_many_arguments)]
pub fn build_edgeless_element_toolbar<V: EdgelessElementToolbarHost>(
    snapshot: &PageSnapshot,
    authoring: &EdgelessAuthoringState,
    camera: EdgelessCamera,
    viewport_width: f32,
    viewport_height: f32,
    open_color_picker: Option<ElementColorSlot>,
    palette: &Palette,
    theme: PlaygroundTheme,
    cx: &mut Context<V>,
) -> Option<AnyElement> {
    if authoring.inline_edit.is_some() || authoring.gesture.is_some() {
        return None;
    }
    let summary = summarize_element_toolbar(snapshot, authoring, theme, palette)?;
    let sel_box = authoring.selection_world_aabb()?;
    let vp_origin = point(px(0.0), px(0.0));
    let tl = camera.world_to_screen(point(px(sel_box.x), px(sel_box.y)), vp_origin);
    let br = camera.world_to_screen(point(px(sel_box.right()), px(sel_box.bottom())), vp_origin);
    let has_rotate = !summary.is_locked
        && authoring
            .single_selected()
            .is_some_and(|s| s.kind.is_rotatable());
    let has_quick_connect = !summary.is_locked
        && authoring
            .single_selected()
            .is_some_and(|s| s.kind == super::SpatialItemKind::Shape && !s.in_mindmap);
    let has_top_header_pill = summary.note_in_page || summary.has_frame_actions;
    let top_pad = if has_quick_connect {
        54.0
    } else if has_top_header_pill {
        38.0
    } else if has_rotate {
        28.0
    } else {
        0.0
    };
    let bottom_pad = if has_quick_connect { 40.0 } else { 0.0 };
    let anchor = FlowRect::new(
        f32::from(tl.x),
        f32::from(tl.y) - top_pad,
        (f32::from(br.x) - f32::from(tl.x)).max(2.0),
        (f32::from(br.y) - f32::from(tl.y)).max(2.0) + top_pad + bottom_pad,
    );

    const PAD: f32 = 4.0;
    const BTN: f32 = 28.0;
    const WIDE_BTN: f32 = 36.0;
    const PILL_BTN: f32 = 52.0;
    const GAP: f32 = 2.0;
    const SEP_W: f32 = 9.0;
    const RADIUS: f32 = 8.0;

    let shadows = theme.shadows("--affine-toolbar-shadow");
    let hover_bg = palette.hover;
    let border_col = palette.border;
    let danger_col = theme
        .css_color("--affine-error-color")
        .unwrap_or(palette.text_primary);
    let open_sub = authoring.open_sub_menu;

    // Locked element: render a single `Unlock` pill matching BlockSuite's `Click to unlock`.
    if summary.is_locked {
        let bar_w = 108.0_f32;
        let bar_h = BTN + 2.0 * PAD + 2.0;
        let vp_rect = FlowRect::new(0.0, 0.0, viewport_width, viewport_height);
        let placed = place_clearing_frame_pills(
            authoring,
            camera,
            vp_origin,
            anchor,
            (bar_w, bar_h),
            vp_rect,
        );
        let mut bar = div()
            .absolute()
            .left(px(placed.rect.x))
            .top(px(placed.rect.y))
            .p(px(PAD))
            .rounded(px(RADIUS))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .flex()
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .snapshot(
                "chrome.edgeless_element_toolbar",
                Some(EDGELESS_VIEWPORT_ID),
            )
            .child(text_action_btn(
                "el-tb-unlock",
                "chrome.edgeless_element_toolbar.unlock",
                "Unlock".to_string(),
                98.0,
                true,
                palette,
                EdgelessElementAction::ToggleLock,
                cx,
            ));
        if !shadows.is_empty() {
            bar = bar.shadow(shadows.into());
        }
        return Some(div().size_full().child(bar).into_any_element());
    }

    let mut item_widths: Vec<f32> = Vec::with_capacity(20);
    {
        let mut add_w = |w: f32| {
            item_widths.push(w);
        };
        if summary.can_group {
            add_w(PILL_BTN);
        }
        if summary.can_align {
            add_w(PILL_BTN);
        }
        if summary.has_frame_actions {
            add_w(PILL_BTN); // Rename
            add_w(64.0); // To Page
            add_w(PILL_BTN); // Ungroup
        } else if summary.has_group_actions {
            add_w(PILL_BTN); // Rename
            add_w(PILL_BTN); // Ungroup
        }
        if let Some(mm) = &summary.mindmap {
            add_w(PILL_BTN); // Style
            add_w(PILL_BTN); // Layout
            if mm.has_children {
                add_w(PILL_BTN); // Fold/Unfold
            }
        }
        if summary.has_shape_type {
            add_w(BTN);
        }
        if summary.has_fill {
            add_w(BTN);
        }
        if summary.has_stroke {
            add_w(BTN);
        }
        if summary.has_text_color {
            add_w(BTN);
        }
        if summary.has_stroke_style {
            add_w(BTN);
        }
        if summary.has_stroke_width {
            add_w(WIDE_BTN);
        }
        if summary.has_rough_style {
            add_w(BTN);
        }
        if summary.has_connector_props {
            add_w(BTN); // Mode
            add_w(WIDE_BTN); // Caps
            add_w(BTN); // Label
        }
        if summary.has_font_size {
            add_w(WIDE_BTN);
        }
        if summary.has_text_align {
            add_w(BTN);
        }
        if summary.has_note_shadow {
            add_w(PILL_BTN);
        }
        if summary.has_note_display {
            add_w(PILL_BTN);
        }
    }
    // Common trailing actions: separator (only when leading items exist) + Lock + Z-order (2) + Copy + Duplicate + Delete.
    let has_leading = !item_widths.is_empty();
    if has_leading {
        item_widths.push(SEP_W);
    }
    item_widths.extend_from_slice(&[WIDE_BTN, BTN, BTN, BTN, BTN, BTN]);
    let content_w = 2.0 * PAD
        + 2.0
        + item_widths.iter().sum::<f32>()
        + GAP * (item_widths.len().saturating_sub(1) as f32);

    let max_bar_w = (viewport_width - 16.0).max(80.0);
    let wraps = content_w > max_bar_w;
    let usable_row_max = (max_bar_w - 2.0 * PAD - 2.0).max(BTN);
    let est_rows = if wraps {
        (content_w / usable_row_max).ceil().max(2.0)
    } else {
        1.0
    };
    // Balance row widths when wrapping so narrow screens (e.g. 390px) split evenly
    // into balanced rows instead of stranding 1-2 orphan buttons on the final row.
    let bar_w = if wraps {
        let target_w = (content_w / est_rows) + WIDE_BTN + 2.0 * PAD + 2.0;
        target_w.ceil().min(max_bar_w)
    } else {
        content_w.ceil()
    };
    // Simulate exact greedy flex-wrap row breaks against `bar_w` so `bar_h` matches layout 1:1.
    let rows = if wraps {
        let inner_max = (bar_w - 2.0 * PAD - 2.0).max(BTN);
        let mut actual_rows = 1usize;
        let mut row_used = 0.0_f32;
        for &w in &item_widths {
            let needed = if row_used == 0.0 { w } else { GAP + w };
            if row_used > 0.0 && row_used + needed > inner_max + 0.01 {
                actual_rows += 1;
                row_used = w;
            } else {
                row_used += needed;
            }
        }
        actual_rows as f32
    } else {
        1.0
    };
    let bar_h = rows * BTN + (rows - 1.0) * GAP + 2.0 * PAD + 2.0;
    let vp_rect = FlowRect::new(0.0, 0.0, viewport_width, viewport_height);
    let placed = place_clearing_frame_pills(
        authoring,
        camera,
        vp_origin,
        anchor,
        (bar_w, bar_h),
        vp_rect,
    );

    let mut bar = div()
        .absolute()
        .left(px(placed.rect.x))
        .top(px(placed.rect.y))
        .p(px(PAD))
        .rounded(px(RADIUS))
        .bg(palette.panel)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(GAP));
    if wraps {
        bar = bar.w(px(bar_w)).flex_wrap();
    }
    let mut bar = bar
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .snapshot(
            "chrome.edgeless_element_toolbar",
            Some(EDGELESS_VIEWPORT_ID),
        );

    // Multi-select leading controls: Group & Align.
    if summary.can_group {
        bar = bar.child(text_action_btn(
            "el-tb-group",
            "chrome.edgeless_element_toolbar.group",
            "Group".to_string(),
            PILL_BTN,
            false,
            palette,
            EdgelessElementAction::Group,
            cx,
        ));
    }
    if summary.can_align {
        bar = bar.child(text_action_btn(
            "el-tb-align",
            "chrome.edgeless_element_toolbar.align",
            "Align".to_string(),
            PILL_BTN,
            open_sub == Some(ElementSubMenu::Align),
            palette,
            EdgelessElementAction::ToggleSubMenu(ElementSubMenu::Align),
            cx,
        ));
    }

    // Frame / Group specific actions.
    if summary.has_frame_actions {
        bar = bar
            .child(text_action_btn(
                "el-tb-rename",
                "chrome.edgeless_element_toolbar.rename",
                "Rename".to_string(),
                PILL_BTN,
                false,
                palette,
                EdgelessElementAction::Rename,
                cx,
            ))
            .child(text_action_btn(
                "el-tb-insert-page",
                "chrome.edgeless_element_toolbar.insert_page",
                "To Page".to_string(),
                64.0,
                false,
                palette,
                EdgelessElementAction::InsertFrameIntoPage,
                cx,
            ))
            .child(text_action_btn(
                "el-tb-ungroup",
                "chrome.edgeless_element_toolbar.ungroup",
                "Ungroup".to_string(),
                PILL_BTN,
                false,
                palette,
                EdgelessElementAction::Ungroup,
                cx,
            ));
    } else if summary.has_group_actions {
        bar = bar
            .child(text_action_btn(
                "el-tb-rename",
                "chrome.edgeless_element_toolbar.rename",
                "Rename".to_string(),
                PILL_BTN,
                false,
                palette,
                EdgelessElementAction::Rename,
                cx,
            ))
            .child(text_action_btn(
                "el-tb-ungroup",
                "chrome.edgeless_element_toolbar.ungroup",
                "Ungroup".to_string(),
                PILL_BTN,
                false,
                palette,
                EdgelessElementAction::Ungroup,
                cx,
            ));
    }

    // Mindmap node actions.
    if let Some(mm) = &summary.mindmap {
        bar = bar
            .child(text_action_btn(
                "el-tb-mm-style",
                "chrome.edgeless_element_toolbar.mindmap_style",
                format!("Style {}", mm.style as u8),
                PILL_BTN,
                open_sub == Some(ElementSubMenu::MindmapStyle),
                palette,
                EdgelessElementAction::ToggleSubMenu(ElementSubMenu::MindmapStyle),
                cx,
            ))
            .child(text_action_btn(
                "el-tb-mm-layout",
                "chrome.edgeless_element_toolbar.mindmap_layout",
                "Layout".to_string(),
                PILL_BTN,
                open_sub == Some(ElementSubMenu::MindmapLayout),
                palette,
                EdgelessElementAction::ToggleSubMenu(ElementSubMenu::MindmapLayout),
                cx,
            ));
        if mm.has_children {
            bar = bar.child(text_action_btn(
                "el-tb-mm-fold",
                "chrome.edgeless_element_toolbar.mindmap_collapse",
                if mm.collapsed { "Expand" } else { "Fold" }.to_string(),
                PILL_BTN,
                mm.collapsed,
                palette,
                EdgelessElementAction::ToggleMindmapCollapse,
                cx,
            ));
        }
    }

    if summary.has_shape_type {
        let next_preset = summary.shape_preset.next();
        bar = bar.child(icon_action_btn(
            "el-tb-shape-type",
            "chrome.edgeless_element_toolbar.shape_type",
            summary.shape_preset.as_spec_str(),
            shape_preset_icon(summary.shape_preset),
            palette.icon,
            hover_bg,
            EdgelessElementAction::SetShapeType(next_preset),
            cx,
        ));
    }

    if summary.has_fill {
        let active = open_color_picker == Some(ElementColorSlot::Fill);
        let fill = summary.fill_color;
        bar = bar.child(swatch_btn(
            "el-tb-fill",
            "chrome.edgeless_element_toolbar.fill",
            "Fill",
            active,
            hover_bg,
            palette.brand,
            ElementColorSlot::Fill,
            move |bounds, window| {
                let inset = 5.0;
                let side = (f32::from(bounds.size.width) - 2.0 * inset).max(10.0);
                window.paint_quad(ui::quad(
                    Bounds::new(
                        point(bounds.origin.x + px(inset), bounds.origin.y + px(inset)),
                        size(px(side), px(side)),
                    ),
                    Corners::all(px(side * 0.5)),
                    fill,
                    Edges::all(px(1.0)),
                    border_col,
                    BorderStyle::Solid,
                ));
            },
            cx,
        ));
    }

    if summary.has_stroke {
        let active = open_color_picker == Some(ElementColorSlot::Stroke);
        let stroke = summary.stroke_color;
        let bg = palette.panel;
        bar = bar.child(swatch_btn(
            "el-tb-stroke",
            "chrome.edgeless_element_toolbar.stroke",
            "Stroke",
            active,
            hover_bg,
            palette.brand,
            ElementColorSlot::Stroke,
            move |bounds, window| {
                let inset = 5.0;
                let side = (f32::from(bounds.size.width) - 2.0 * inset).max(10.0);
                window.paint_quad(ui::quad(
                    Bounds::new(
                        point(bounds.origin.x + px(inset), bounds.origin.y + px(inset)),
                        size(px(side), px(side)),
                    ),
                    Corners::all(px(side * 0.5)),
                    bg,
                    Edges::all(px(2.5)),
                    stroke,
                    BorderStyle::Solid,
                ));
            },
            cx,
        ));
    }

    if summary.has_text_color {
        let active = open_color_picker == Some(ElementColorSlot::Text);
        bar = bar.child(text_color_btn(active, summary.text_color, palette, cx));
    }

    if summary.has_stroke_style {
        bar = bar.child(stroke_style_btn(
            summary.stroke_style,
            next_stroke_style(summary.stroke_style),
            palette.icon,
            hover_bg,
            cx,
        ));
    }

    if summary.has_stroke_width {
        let next_w = next_tier(summary.stroke_width, &STROKE_WIDTH_TIERS);
        bar = bar.child(text_action_btn(
            "el-tb-stroke-width",
            "chrome.edgeless_element_toolbar.stroke_width",
            format!("{}px", summary.stroke_width.round() as i32),
            WIDE_BTN,
            false,
            palette,
            EdgelessElementAction::SetStrokeWidth(next_w),
            cx,
        ));
    }

    if summary.has_rough_style {
        let scribbled = summary.scribbled;
        bar = bar.child(
            icon_action_btn(
                "el-tb-rough",
                "chrome.edgeless_element_toolbar.rough_style",
                if scribbled { "Scribbled" } else { "General" },
                if scribbled { "PenIcon" } else { "SquareIcon" },
                if scribbled {
                    palette.brand
                } else {
                    palette.icon
                },
                hover_bg,
                EdgelessElementAction::ToggleRoughStyle,
                cx,
            )
            .when(scribbled, |el| el.bg(palette.brand.opacity(0.14))),
        );
    }

    if summary.has_connector_props {
        let next_mode = next_connector_mode(summary.connector_mode);
        let mode_label = match summary.connector_mode {
            ConnectorMode::Straight => "Straight",
            ConnectorMode::Orthogonal => "Elbowed",
            ConnectorMode::Curve => "Curve",
        };
        bar = bar
            .child(icon_action_btn(
                "el-tb-conn-mode",
                "chrome.edgeless_element_toolbar.connector_mode",
                mode_label,
                connector_mode_icon(summary.connector_mode),
                palette.icon,
                hover_bg,
                EdgelessElementAction::SetConnectorMode(next_mode),
                cx,
            ))
            .child(text_action_btn(
                "el-tb-conn-caps",
                "chrome.edgeless_element_toolbar.connector_caps",
                "Caps".to_string(),
                WIDE_BTN,
                open_sub == Some(ElementSubMenu::ConnectorCaps),
                palette,
                EdgelessElementAction::ToggleSubMenu(ElementSubMenu::ConnectorCaps),
                cx,
            ))
            .child(icon_action_btn(
                "el-tb-conn-label",
                "chrome.edgeless_element_toolbar.connector_label",
                "Label",
                "AddTextIcon",
                palette.icon,
                hover_bg,
                EdgelessElementAction::AddConnectorLabel,
                cx,
            ));
    }

    if summary.has_font_size {
        let next_fs = next_tier(summary.font_size, &FONT_SIZE_TIERS);
        bar = bar.child(text_action_btn(
            "el-tb-font-size",
            "chrome.edgeless_element_toolbar.font_size",
            format!("{}px", summary.font_size.round() as i32),
            WIDE_BTN,
            false,
            palette,
            EdgelessElementAction::SetFontSize(next_fs),
            cx,
        ));
    }

    if summary.has_text_align {
        let next_a = next_text_align(summary.text_align);
        bar = bar.child(align_action_btn(
            summary.text_align,
            next_a,
            palette.icon,
            hover_bg,
            cx,
        ));
    }

    if summary.has_note_shadow {
        bar = bar.child(text_action_btn(
            "el-tb-note-shadow",
            "chrome.edgeless_element_toolbar.note_shadow",
            "Shadow".to_string(),
            PILL_BTN,
            open_sub == Some(ElementSubMenu::NoteShadow),
            palette,
            EdgelessElementAction::ToggleSubMenu(ElementSubMenu::NoteShadow),
            cx,
        ));
    }

    if summary.has_note_display {
        let label = if summary.note_in_page {
            "Page"
        } else {
            "Board"
        };
        bar = bar.child(text_action_btn(
            "el-tb-note-display",
            "chrome.edgeless_element_toolbar.note_display",
            label.to_string(),
            PILL_BTN,
            summary.note_in_page,
            palette,
            EdgelessElementAction::ToggleNoteDisplayMode,
            cx,
        ));
    }

    // Trailing separator (omitted when no leading controls precede it) + Lock / Z-order / Copy / Duplicate / Delete.
    if has_leading {
        bar = bar.child(div().w(px(1.0)).h(px(16.0)).mx(px(3.0)).bg(palette.border));
    }
    bar = bar
        .child(text_action_btn(
            "el-tb-lock",
            "chrome.edgeless_element_toolbar.lock",
            "Lock".to_string(),
            WIDE_BTN,
            false,
            palette,
            EdgelessElementAction::ToggleLock,
            cx,
        ))
        .child(text_action_btn(
            "el-tb-z-back",
            "chrome.edgeless_element_toolbar.send_to_back",
            "\u{2193}".to_string(),
            BTN,
            false,
            palette,
            EdgelessElementAction::SendToBack,
            cx,
        ))
        .child(text_action_btn(
            "el-tb-z-front",
            "chrome.edgeless_element_toolbar.bring_to_front",
            "\u{2191}".to_string(),
            BTN,
            false,
            palette,
            EdgelessElementAction::BringToFront,
            cx,
        ))
        .child(icon_action_btn(
            "el-tb-copy",
            "chrome.edgeless_element_toolbar.copy",
            "Copy",
            "CopyIcon",
            palette.icon,
            hover_bg,
            EdgelessElementAction::Copy,
            cx,
        ))
        .child(icon_action_btn(
            "el-tb-duplicate",
            "chrome.edgeless_element_toolbar.duplicate",
            "Duplicate",
            "DuplicateIcon",
            palette.icon,
            hover_bg,
            EdgelessElementAction::Duplicate,
            cx,
        ))
        .child(icon_action_btn(
            "el-tb-delete",
            "chrome.edgeless_element_toolbar.delete",
            "Delete",
            "DeleteIcon",
            danger_col,
            hover_bg,
            EdgelessElementAction::Delete,
            cx,
        ));

    if !shadows.is_empty() {
        bar = bar.shadow(shadows.clone().into());
    }

    let mut wrapper = div().size_full().child(bar);
    if let Some(slot) = open_color_picker
        && ((slot == ElementColorSlot::Fill && summary.has_fill)
            || (slot == ElementColorSlot::Stroke && summary.has_stroke)
            || (slot == ElementColorSlot::Text && summary.has_text_color))
    {
        wrapper = wrapper.child(build_color_picker_pill(
            slot,
            placed.rect,
            viewport_width,
            viewport_height,
            palette,
            theme,
            shadows,
            cx,
        ));
    } else if let Some(menu) = open_sub
        && let Some(sub_el) = build_sub_menu_pill(
            menu,
            &summary,
            placed.rect,
            viewport_width,
            viewport_height,
            palette,
            shadows,
            cx,
        )
    {
        wrapper = wrapper.child(sub_el);
    }
    Some(wrapper.into_any_element())
}
