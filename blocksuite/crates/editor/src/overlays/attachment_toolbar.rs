//! Floating selection toolbar for Page-mode `affine:attachment` blocks,
//! matching BlockSuite `0.27.5` `blocks/attachment/src/configs/toolbar.ts`.

use blocksuite_playground_doc::read::BlockContent;
use ui::{
    AnyElement, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, SharedString, div,
    prelude::*, px,
};

use crate::{
    block_flow::FlowRect,
    theme::{FONT_SANS, Palette, TYPOGRAPHY},
};

use super::{
    OverlayEvent, OverlayHost, OverlayScene, Overlays, POPOVER_BORDER, POPOVER_EDGE_MARGIN,
    POPOVER_GAP, Placement, TOOLBAR_BUTTON, TOOLBAR_GAP, TOOLBAR_PADDING, TOOLBAR_RADIUS,
    TOOLBAR_SEPARATOR_MARGIN, emit, icon, place, place_popover,
};

/// Actions offered by the floating `overlay.attachment_toolbar` above a selected `affine:attachment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentToolbarAction {
    CardView,
    EmbedView,
    OpenViewer,
    Caption,
    Copy,
    Duplicate,
    Delete,
}

impl Overlays {
    pub(super) fn render_attachment_toolbar<V: OverlayHost>(
        &mut self,
        scene: &OverlayScene<'_>,
        palette: &Palette,
        cx: &mut Context<V>,
    ) -> Option<AnyElement> {
        self.attachment_toolbar_rect = None;
        let block_id = scene.selected_attachment_block?;
        if self
            .bookmark_prompt()
            .is_some_and(|p| p.block_id == block_id)
        {
            return None;
        }
        let flow_block = scene.layout.block(block_id)?;
        let block_world = flow_block.rect();
        if !scene.anchor_visible(&block_world) {
            return None;
        }
        let (is_pdf, embed, has_source, has_caption) =
            scene
                .snapshot
                .block(block_id)
                .and_then(|n| match &n.content {
                    BlockContent::Attachment {
                        name,
                        mime_type,
                        source_id,
                        caption,
                        embed,
                        ..
                    } => {
                        let is_pdf = mime_type.eq_ignore_ascii_case("application/pdf")
                            || name.to_ascii_lowercase().ends_with(".pdf");
                        Some((is_pdf, *embed, !source_id.is_empty(), !caption.is_empty()))
                    }
                    _ => None,
                })?;

        if scene.page_readonly && (!is_pdf || !has_source) {
            return None;
        }

        let vp = scene.popover_viewport();
        let touch = scene.form_factor.is_touch_form_factor();
        let btn_size = if touch { 44.0_f32 } else { TOOLBAR_BUTTON };
        let gap = if touch { 2.0_f32 } else { TOOLBAR_GAP };
        let card_pill_w = if touch {
            46.0_f32
        } else if vp.w < 420.0 {
            62.0_f32
        } else {
            74.0_f32
        };
        let embed_pill_w = if touch {
            52.0_f32
        } else if vp.w < 420.0 {
            62.0_f32
        } else {
            74.0_f32
        };
        let peek_pill_w = if touch {
            52.0_f32
        } else if vp.w < 420.0 {
            48.0_f32
        } else {
            58.0_f32
        };
        let sep_margin = if vp.w < 420.0 {
            4.0_f32
        } else {
            TOOLBAR_SEPARATOR_MARGIN
        };

        let mut inner_w = 0.0_f32;
        if scene.page_readonly {
            inner_w += peek_pill_w;
        } else {
            if is_pdf {
                inner_w += card_pill_w + gap + embed_pill_w;
                if has_source {
                    if touch {
                        inner_w += gap + peek_pill_w;
                    } else {
                        inner_w += 2.0 * sep_margin + 1.0 + peek_pill_w;
                    }
                }
                if touch {
                    inner_w += gap;
                } else {
                    inner_w += 2.0 * sep_margin + 1.0;
                }
            }
            inner_w += 4.0 * btn_size + 3.0 * gap;
        }

        let width = inner_w + 2.0 * (TOOLBAR_PADDING + POPOVER_BORDER);
        let height = btn_size + 2.0 * (TOOLBAR_PADDING + POPOVER_BORDER);

        let rect = if touch {
            let edge = 6.0_f32;
            let x = (vp.x + ((vp.w - width) * 0.5).max(edge)).round();
            let y = (vp.bottom() - height - POPOVER_EDGE_MARGIN)
                .max(vp.y + POPOVER_EDGE_MARGIN)
                .round();
            FlowRect::new(x, y, width.min((vp.w - 2.0 * edge).max(width)), height)
        } else {
            let anchor_screen = scene.world_to_screen(&block_world);
            let mut placed = place_popover(
                anchor_screen,
                (width, height),
                vp,
                Placement::Above,
                POPOVER_GAP,
                POPOVER_EDGE_MARGIN,
            );
            let vp_min_x = vp.x + POPOVER_EDGE_MARGIN;
            let vp_max_x = (vp.right() - POPOVER_EDGE_MARGIN - width).max(vp_min_x);
            placed.rect.x = placed.rect.x.clamp(vp_min_x, vp_max_x);
            placed.rect
        };
        self.attachment_toolbar_rect = Some(rect);

        let hover_bg = palette.hover;
        let sep = || {
            div()
                .flex_none()
                .mx(px(sep_margin))
                .w(px(1.0))
                .h(px(16.0))
                .bg(palette.divider)
        };

        let make_pill = |id_suffix: &'static str,
                         label: &'static str,
                         pill_w: f32,
                         active: bool,
                         disabled: bool,
                         action: AttachmentToolbarAction,
                         cx: &mut Context<V>| {
            let ev = OverlayEvent::AttachmentToolbarAction {
                block_id: block_id.to_string(),
                action,
            };
            let text_color = if active {
                palette.brand
            } else if disabled {
                palette.text_secondary.opacity(0.45)
            } else {
                palette.text_primary
            };
            let mut btn = div()
                .id(SharedString::from(format!("att-tb-{id_suffix}")))
                .flex_none()
                .w(px(pill_w))
                .h(px(btn_size))
                .rounded(px(if touch { 8.0 } else { 4.0 }))
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT_SANS)
                .text_size(px(TYPOGRAPHY.font_xs_px))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(text_color)
                .bg(if active {
                    palette.brand.opacity(0.14)
                } else {
                    ui::transparent_black()
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .snapshot(
                    SharedString::from(format!("overlay.attachment_toolbar.{id_suffix}")),
                    Some("overlay.attachment_toolbar"),
                )
                .snapshot_text(label)
                .snapshot_focused(active);
            if !disabled {
                btn = btn
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(emit(cx, move |_: &ClickEvent| ev.clone()));
            }
            btn.child(label).into_any_element()
        };

        let make_icon_btn = |id_suffix: &'static str,
                             active: bool,
                             action: AttachmentToolbarAction,
                             glyph: AnyElement,
                             cx: &mut Context<V>| {
            let ev = OverlayEvent::AttachmentToolbarAction {
                block_id: block_id.to_string(),
                action,
            };
            div()
                .id(SharedString::from(format!("att-tb-{id_suffix}")))
                .flex_none()
                .w(px(btn_size))
                .h(px(btn_size))
                .rounded(px(if touch { 8.0 } else { 4.0 }))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(if active {
                    palette.brand.opacity(0.14)
                } else {
                    ui::transparent_black()
                })
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(emit(cx, move |_: &ClickEvent| ev.clone()))
                .snapshot(
                    SharedString::from(format!("overlay.attachment_toolbar.{id_suffix}")),
                    Some("overlay.attachment_toolbar"),
                )
                .snapshot_focused(active)
                .child(glyph)
                .into_any_element()
        };

        let mut row = div().flex().items_center().gap(px(gap));
        if scene.page_readonly {
            row = row.child(make_pill(
                "open_viewer",
                "Peek \u{2197}",
                peek_pill_w,
                false,
                false,
                AttachmentToolbarAction::OpenViewer,
                cx,
            ));
        } else {
            if is_pdf {
                row = row.child(make_pill(
                    "card_view",
                    if touch { "Card" } else { "Card view" },
                    card_pill_w,
                    !embed,
                    !embed,
                    AttachmentToolbarAction::CardView,
                    cx,
                ));
                row = row.child(make_pill(
                    "embed_view",
                    if touch { "Embed" } else { "Embed view" },
                    embed_pill_w,
                    embed,
                    embed || !has_source,
                    AttachmentToolbarAction::EmbedView,
                    cx,
                ));
                if has_source {
                    if !touch {
                        row = row.child(sep());
                    }
                    row = row.child(make_pill(
                        "open_viewer",
                        "Peek \u{2197}",
                        peek_pill_w,
                        false,
                        false,
                        AttachmentToolbarAction::OpenViewer,
                        cx,
                    ));
                }
                if !touch {
                    row = row.child(sep());
                }
            }

            let icon_sz = if touch { 18.0 } else { 16.0 };
            row = row.child(make_icon_btn(
                "caption",
                has_caption,
                AttachmentToolbarAction::Caption,
                icon(
                    "AddTextIcon",
                    icon_sz,
                    if has_caption {
                        palette.brand
                    } else {
                        palette.icon
                    },
                )
                .into_any_element(),
                cx,
            ));
            row = row.child(make_icon_btn(
                "copy",
                false,
                AttachmentToolbarAction::Copy,
                icon("CopyIcon", icon_sz, palette.icon).into_any_element(),
                cx,
            ));
            row = row.child(make_icon_btn(
                "duplicate",
                false,
                AttachmentToolbarAction::Duplicate,
                icon("DuplicateIcon", icon_sz, palette.icon).into_any_element(),
                cx,
            ));
            let danger = palette
                .theme
                .css_var("--affine-error-color")
                .unwrap_or(palette.icon);
            row = row.child(make_icon_btn(
                "delete",
                false,
                AttachmentToolbarAction::Delete,
                icon("DeleteIcon", icon_sz, danger).into_any_element(),
                cx,
            ));
        }

        let root = place(rect)
            .id("attachment-toolbar")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(|_: &MouseDownEvent, _, _| {})
            .p(px(TOOLBAR_PADDING))
            .rounded(px(if touch { 14.0 } else { TOOLBAR_RADIUS }))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .shadow(palette.theme.shadows("--affine-toolbar-shadow").into())
            .flex()
            .items_center()
            .snapshot("overlay.attachment_toolbar", Some("root.canvas"))
            .child(row);
        Some(root.into_any_element())
    }
}
