mod controls;
mod geometry;
mod handle;
mod media_controls;

pub(crate) use geometry::align_glyph;
pub(super) use geometry::{
    add_block_button_rect, caret_world_rect, drag_handle_rect, emit, hover_block, icon,
    icon_rotated, place, text_len,
};
pub use geometry::{
    block_selection_visual_rects, block_text, bounding_rect, find_parent, shared_alignment,
};

use blocksuite_playground_doc::{read::BlockContent, schema::ListType};
use ui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, canvas,
    point, prelude::*, px, size,
};

use crate::{
    block_flow::{
        FlowKind, FlowRect, PAGE_SURFACE_ID, PagePaint, heading_marker_rect_for_direction,
        paint_chevron, paragraph_spec,
    },
    rich_text::DecorationKind,
    theme::Palette,
};

use super::*;

impl Overlays {
    /// Build what the overlays draw inside the page viewport, in the viewport element's
    /// coordinates and above every block: block controls, the drag handle and the drop
    /// indicator. Also returns the per-block paint state of the frame.
    pub fn page_layer<V: OverlayHost>(
        &mut self,
        scene: &OverlayScene<'_>,
        palette: &Palette,
        now_ms: f64,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> (PagePaint, Vec<AnyElement>) {
        self.reconcile(scene, now_ms);
        if self.in_flight(now_ms) {
            window.request_animation_frame();
        }

        let mut paint = PagePaint::default();
        for (block_id, motion) in &self.chevrons {
            paint.blocks.entry(block_id.clone()).or_default().chevron =
                Some(motion.value_at(now_ms) as f32);
        }
        for block in &scene.layout.blocks {
            if let Some(code) = block.body.code_scroll
                && code.initial_x > 0.0
                && !self.code_scroll.contains_key(&block.block_id)
            {
                paint
                    .blocks
                    .entry(block.block_id.clone())
                    .or_default()
                    .code_scroll_x = code.initial_x;
            }
        }
        for (block_id, scroll) in &self.code_scroll {
            paint
                .blocks
                .entry(block_id.clone())
                .or_default()
                .code_scroll_x = *scroll;
        }

        let direction = scene.direction;
        let viewport = scene.page_viewport();
        let layout = scene.layout;
        let mut elements = Vec::new();

        self.push_drag_source_feedback(scene, viewport, palette, now_ms, &mut elements);

        let hover_filled = palette
            .theme
            .css_var("--affine-hover-color-filled")
            .unwrap_or(palette.background_secondary);
        for block in &layout.blocks {
            let rect = block.rect();
            if !viewport.intersects(&rect) {
                continue;
            }
            let hovered = self.hovered.as_deref() == Some(block.block_id.as_str());
            if block.has_gutter_chevron {
                let own_marker = block.body.chevron();
                let turning = paint
                    .blocks
                    .get(&block.block_id)
                    .and_then(|state| state.chevron);
                if own_marker.is_some() || hovered || turning.is_some() {
                    let line_height = match block.body.kind {
                        FlowKind::Paragraph(paragraph) => paragraph_spec(paragraph).line_height,
                        _ => {
                            paragraph_spec(blocksuite_playground_doc::schema::ParagraphType::Text)
                                .line_height
                        }
                    };
                    let marker = heading_marker_rect_for_direction(line_height, rect.w, direction);
                    let target = FlowRect::new(
                        rect.x + marker.x + (marker.w - CONTROL_HIT_SIZE) / 2.0,
                        rect.y + marker.y + (marker.h - CONTROL_HIT_SIZE) / 2.0,
                        CONTROL_HIT_SIZE,
                        CONTROL_HIT_SIZE,
                    );
                    let event = OverlayEvent::ToggleCollapsed(block.block_id.clone());
                    let mut element = place(viewport.to_local(&target))
                        .id(SharedString::from(format!("collapse-{}", block.block_id)))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(emit(cx, move |_: &ClickEvent| event.clone()));
                    if viewport.fully_visible(&target) {
                        element = element.snapshot(
                            SharedString::from(format!("{}.collapse", block.snapshot_id)),
                            Some(PAGE_SURFACE_ID),
                        );
                    }
                    if own_marker.is_none() {
                        let progress = turning.unwrap_or(1.0);
                        let color = palette.icon;
                        let inset = (CONTROL_HIT_SIZE - marker.w) / 2.0;
                        element = element.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, window, cx| {
                                    let glyph = ui::Bounds::new(
                                        point(
                                            bounds.origin.x + px(inset),
                                            bounds.origin.y + px(inset),
                                        ),
                                        size(px(marker.w), px(marker.h)),
                                    );
                                    paint_chevron(glyph, progress, color, window, cx);
                                },
                            )
                            .size_full(),
                        );
                    }
                    elements.push(element.into_any_element());
                }
            }
            match block.body.kind {
                FlowKind::List(kind @ (ListType::Todo | ListType::Toggle)) => {
                    let Some(prefix) = block.body.prefix else {
                        continue;
                    };
                    let target_x = match direction {
                        ui::Direction::Ltr => rect.x,
                        ui::Direction::Rtl => rect.right() - CONTROL_HIT_SIZE,
                    };
                    let target = FlowRect::new(
                        target_x,
                        rect.y + prefix.y + (prefix.h - CONTROL_HIT_SIZE) / 2.0,
                        CONTROL_HIT_SIZE,
                        CONTROL_HIT_SIZE,
                    );
                    let (suffix, event) = match kind {
                        ListType::Todo => (
                            "checkbox",
                            OverlayEvent::ToggleChecked(block.block_id.clone()),
                        ),
                        _ => (
                            "toggle",
                            OverlayEvent::ToggleCollapsed(block.block_id.clone()),
                        ),
                    };
                    let mut element = place(viewport.to_local(&target))
                        .id(SharedString::from(format!("{suffix}-{}", block.block_id)))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(emit(cx, move |_: &ClickEvent| event.clone()));
                    if viewport.fully_visible(&target) {
                        element = element.snapshot(
                            SharedString::from(format!("{}.{suffix}", block.snapshot_id)),
                            Some(PAGE_SURFACE_ID),
                        );
                    }
                    elements.push(element.into_any_element());
                    if kind == ListType::Todo {
                        self.push_todo_burst(
                            &block.block_id,
                            target,
                            viewport,
                            palette,
                            now_ms,
                            &mut elements,
                        );
                    }
                }
                FlowKind::Code => self.push_code_controls(
                    block,
                    rect,
                    hovered,
                    scene,
                    viewport,
                    palette,
                    hover_filled,
                    cx,
                    &mut elements,
                ),
                FlowKind::Image => self.push_image_controls(
                    block,
                    rect,
                    scene,
                    viewport,
                    palette,
                    cx,
                    &mut elements,
                ),
                FlowKind::Latex => {
                    let initial = scene
                        .snapshot
                        .root
                        .as_ref()
                        .and_then(|root| find_parent(root, &block.block_id))
                        .and_then(|(parent, idx)| parent.children.get(idx))
                        .and_then(|node| match &node.content {
                            BlockContent::Latex { latex } => Some(latex.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let already_selected =
                        scene.selected_latex_block == Some(block.block_id.as_str());
                    let select_ev = OverlayEvent::SelectBlock(block.block_id.clone());
                    let open_ev = OverlayEvent::OpenEquationEditor {
                        target: EquationTarget::Block {
                            block_id: block.block_id.clone(),
                        },
                        initial,
                    };
                    let hover_bg = palette.hover;
                    let mut element = place(viewport.to_local(&rect))
                        .id(SharedString::from(format!("latex-{}", block.block_id)))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(emit(cx, move |ev: &ClickEvent| {
                            if already_selected || ev.click_count() >= 2 {
                                open_ev.clone()
                            } else {
                                select_ev.clone()
                            }
                        }));
                    if hovered {
                        element = element.bg(hover_bg);
                    }
                    elements.push(element.into_any_element());
                }
                FlowKind::Bookmark => self.push_bookmark_controls(
                    block,
                    rect,
                    scene,
                    viewport,
                    palette,
                    cx,
                    &mut elements,
                ),
                FlowKind::Callout => self.push_callout_controls(
                    block,
                    rect,
                    scene,
                    viewport,
                    palette,
                    cx,
                    &mut elements,
                ),
                FlowKind::Table => {
                    let table_cells = scene.snapshot.block(&block.block_id).and_then(|n| match &n
                        .content
                    {
                        BlockContent::Table(t) => Some(&t.cells),
                        _ => None,
                    });
                    let table_scroll_x = self.code_scroll_x(&block.block_id);
                    let vis_left = rect.x;
                    let vis_right = rect.right();
                    for cell in &block.body.table_cells {
                        let raw_target = cell.rect.translated(rect.x - table_scroll_x, rect.y);
                        let left = raw_target.x.max(vis_left);
                        let right = raw_target.right().min(vis_right);
                        if right <= left {
                            continue;
                        }
                        let target = FlowRect::new(left, raw_target.y, right - left, raw_target.h);
                        if !viewport.intersects(&target) {
                            continue;
                        }
                        let initial = table_cells
                            .and_then(|cells| {
                                cells
                                    .get(&(cell.row_id.clone(), cell.column_id.clone()))
                                    .map(|c| c.text.plain.clone())
                            })
                            .unwrap_or_default();
                        let (bid, rid, cid) = (
                            block.block_id.clone(),
                            cell.row_id.clone(),
                            cell.column_id.clone(),
                        );
                        let mut element = place(viewport.to_local(&target))
                            .id(SharedString::from(format!("table-cell-{bid}-{rid}-{cid}")))
                            .cursor(ui::CursorStyle::IBeam)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view: &mut V, ev: &MouseDownEvent, w, cx| {
                                    cx.stop_propagation();
                                    let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                                    view.dispatch_overlay(
                                        OverlayEvent::TableCellMouseDown {
                                            block_id: bid.clone(),
                                            row_id: rid.clone(),
                                            column_id: cid.clone(),
                                            screen_pos: pos,
                                            click_count: ev.click_count,
                                            shift: ev.modifiers.shift,
                                        },
                                        w,
                                        cx,
                                    );
                                }),
                            );
                        if viewport.fully_visible(&target) {
                            let id = format!(
                                "{}.cell.{}.{}",
                                block.snapshot_id, cell.row_id, cell.column_id
                            );
                            element = element
                                .snapshot(SharedString::from(id), Some(PAGE_SURFACE_ID))
                                .snapshot_text(initial);
                        }
                        elements.push(element.into_any_element());
                    }
                }
                FlowKind::Attachment => {
                    let selected = scene.selected_attachment_block == Some(block.block_id.as_str());
                    let can_open_pdf_viewer = block.body.pdf_controls.is_some()
                        || scene.snapshot.block(&block.block_id).is_some_and(|n| {
                            matches!(
                                &n.content,
                                blocksuite_playground_doc::read::BlockContent::Attachment {
                                    name,
                                    mime_type,
                                    source_id,
                                    ..
                                } if !source_id.is_empty()
                                    && (mime_type.eq_ignore_ascii_case("application/pdf")
                                        || name.to_ascii_lowercase().ends_with(".pdf"))
                            )
                        });
                    if viewport.intersects(&rect) {
                        let bid = block.block_id.clone();
                        let mut card = place(viewport.to_local(&rect))
                            .id(SharedString::from(format!(
                                "attachment-card-{}",
                                block.block_id
                            )))
                            .cursor_pointer()
                            .when(selected, |el| {
                                el.rounded(px(8.0)).border_2().border_color(palette.brand)
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view, ev: &MouseDownEvent, w, cx| {
                                    cx.stop_propagation();
                                    let event = if can_open_pdf_viewer && ev.click_count >= 2 {
                                        OverlayEvent::PdfViewer(PdfViewerEvent::Open {
                                            block_id: bid.clone(),
                                        })
                                    } else {
                                        OverlayEvent::SelectAttachmentBlock(bid.clone())
                                    };
                                    view.dispatch_overlay(event, w, cx);
                                }),
                            );
                        if viewport.fully_visible(&rect) {
                            card = card
                                .snapshot(
                                    SharedString::from(format!(
                                        "{}.attachment_card",
                                        block.snapshot_id
                                    )),
                                    Some(PAGE_SURFACE_ID),
                                )
                                .snapshot_focused(selected);
                        }
                        elements.push(card.into_any_element());
                    }
                    if let Some(pdf) = block.body.pdf_controls {
                        let expand_hit = |r: FlowRect| -> FlowRect {
                            if scene.form_factor.is_touch_form_factor() {
                                let pad = ((44.0 - r.w).max(0.0) / 2.0).round();
                                FlowRect::new(
                                    r.x - pad,
                                    r.y - pad,
                                    r.w + 2.0 * pad,
                                    r.h + 2.0 * pad,
                                )
                            } else {
                                r
                            }
                        };
                        let prev_disabled = pdf.page_index == 0;
                        let next_disabled =
                            pdf.page_count == 0 || pdf.page_index + 1 >= pdf.page_count;
                        let controls = [
                            (
                                "pdf_prev",
                                pdf.prev,
                                prev_disabled,
                                OverlayEvent::AttachmentPdfPage {
                                    block_id: block.block_id.clone(),
                                    delta: -1,
                                },
                                "Prev",
                            ),
                            (
                                "pdf_next",
                                pdf.next,
                                next_disabled,
                                OverlayEvent::AttachmentPdfPage {
                                    block_id: block.block_id.clone(),
                                    delta: 1,
                                },
                                "Next",
                            ),
                            (
                                "pdf_peek",
                                pdf.peek,
                                false,
                                OverlayEvent::PdfViewer(PdfViewerEvent::Open {
                                    block_id: block.block_id.clone(),
                                }),
                                "CenterPeek",
                            ),
                        ];
                        for (suffix, local_rect, disabled, event, label) in controls {
                            let target = expand_hit(local_rect).translated(rect.x, rect.y);
                            if !viewport.intersects(&target) {
                                continue;
                            }
                            let mut element = place(viewport.to_local(&target))
                                .id(SharedString::from(format!("{suffix}-{}", block.block_id)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                            if !disabled {
                                element = element
                                    .cursor_pointer()
                                    .on_click(emit(cx, move |_: &ClickEvent| event.clone()));
                            }
                            if viewport.fully_visible(&target) {
                                element = element
                                    .snapshot(
                                        SharedString::from(format!(
                                            "{}.{suffix}",
                                            block.snapshot_id
                                        )),
                                        Some(PAGE_SURFACE_ID),
                                    )
                                    .snapshot_text(label);
                            }
                            elements.push(element.into_any_element());
                        }
                    }
                }
                FlowKind::EmbedLinkedDoc | FlowKind::EmbedSyncedDoc => {
                    if let Some(page_id) =
                        scene
                            .snapshot
                            .block(&block.block_id)
                            .and_then(|n| match &n.content {
                                BlockContent::EmbedLinkedDoc { page_id, .. }
                                | BlockContent::EmbedSyncedDoc { page_id, .. } => {
                                    Some(page_id.clone())
                                }
                                _ => None,
                            })
                    {
                        let event = OverlayEvent::OpenEmbedDoc { page_id };
                        let hovered_synced = matches!(block.body.kind, FlowKind::EmbedSyncedDoc)
                            && self.hovered.as_deref() == Some(block.block_id.as_str());
                        let mut element = place(viewport.to_local(&rect))
                            .id(SharedString::from(format!("embed-doc-{}", block.block_id)))
                            .cursor_pointer()
                            .when(hovered_synced, |el| {
                                el.rounded(px(8.0)).border_1().border_color(palette.border)
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(emit(cx, move |_: &ClickEvent| event.clone()));
                        if matches!(block.body.kind, FlowKind::EmbedSyncedDoc) {
                            let border = palette.border;
                            element = element
                                .hover(move |s| s.rounded(px(8.0)).border_1().border_color(border));
                        }
                        elements.push(element.into_any_element());
                    }
                }
                FlowKind::SurfaceRef => {
                    if let Some(reference) =
                        scene
                            .snapshot
                            .block(&block.block_id)
                            .and_then(|n| match &n.content {
                                BlockContent::SurfaceRef { reference, .. }
                                    if !reference.is_empty() =>
                                {
                                    Some(reference.clone())
                                }
                                _ => None,
                            })
                    {
                        let event = OverlayEvent::JumpToSurfaceRef { reference };
                        let element = place(viewport.to_local(&rect))
                            .id(SharedString::from(format!(
                                "surface-ref-{}",
                                block.block_id
                            )))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(emit(cx, move |_: &ClickEvent| event.clone()));
                        elements.push(element.into_any_element());
                    }
                }
                FlowKind::ExternalEmbed => {
                    self.push_external_embed_controls(
                        block,
                        rect,
                        scene,
                        viewport,
                        cx,
                        &mut elements,
                    );
                }
                _ => {}
            }
            if let Some(body_text) = &block.body.text {
                let is_desktop = scene.form_factor == crate::block_flow::FormFactor::Desktop;
                for (deco_idx, deco) in body_text.layout.decorations().iter().enumerate() {
                    let chip_rect = FlowRect::new(
                        rect.x + body_text.x + f32::from(deco.bounds.origin.x),
                        rect.y + body_text.y + f32::from(deco.bounds.origin.y),
                        f32::from(deco.bounds.size.width),
                        f32::from(deco.bounds.size.height),
                    );
                    if !viewport.intersects(&chip_rect) {
                        continue;
                    }
                    match &deco.kind {
                        DecorationKind::LatexChip(latex) => {
                            let event = OverlayEvent::OpenEquationEditor {
                                target: EquationTarget::Inline {
                                    block_id: block.block_id.clone(),
                                    utf16_offset: deco.source_utf16.start,
                                },
                                initial: latex.clone(),
                            };
                            let element = place(viewport.to_local(&chip_rect))
                                .id(SharedString::from(format!(
                                    "inline-latex-{}-{}-{deco_idx}",
                                    block.block_id, deco.source_utf16.start
                                )))
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(emit(cx, move |_: &ClickEvent| event.clone()));
                            elements.push(element.into_any_element());
                        }
                        DecorationKind::Link(_) if is_desktop => {
                            let element = place(viewport.to_local(&chip_rect))
                                .id(SharedString::from(format!(
                                    "inline-link-hover-{}-{}-{deco_idx}",
                                    block.block_id, deco.source_utf16.start
                                )))
                                .cursor_pointer();
                            elements.push(element.into_any_element());
                        }
                        DecorationKind::ReferenceChip(_) if is_desktop => {
                            let hover_bg = palette.hover;
                            let border_hot = palette.icon;
                            let element = place(viewport.to_local(&chip_rect))
                                .id(SharedString::from(format!(
                                    "inline-ref-hover-{}-{}-{deco_idx}",
                                    block.block_id, deco.source_utf16.start
                                )))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.bg(hover_bg).border_b_1().border_color(border_hot)
                                });
                            elements.push(element.into_any_element());
                        }
                        _ => {}
                    }
                }
            }
        }

        self.push_handle_and_drag_layers(
            scene,
            viewport,
            palette,
            now_ms,
            window,
            cx,
            &mut elements,
        );

        (paint, elements)
    }
}
