//! `PlaygroundView` integration for `affine:attachment` floating toolbar (`Card view` / `Embed view`)
//! and the independent `CenterPeek` multi-page virtual-scroll `PDFViewer` modal/sheet.

mod cache;
mod render;

pub(crate) use render::GRABBER_DISMISS_THRESHOLD_PT;

use std::{collections::HashMap, rc::Rc};

use blocksuite_playground_doc::read::BlockContent;
use ui::{
    AnyElement, ClickEvent, Context, FontWeight, KeyDownEvent, MouseButton, Window, canvas, div,
    prelude::*, px,
};

use crate::{
    PlaygroundMode, PlaygroundView,
    block_flow::{
        EmbeddedPdfDocument, FlowKind, FlowLayout, InlineAlign, InlineBaseline, InlineStyle,
        PdfPreviewPage, format_attachment_byte_size, layout_inline,
    },
    theme::{FONT_SANS, IconPaint, Palette, TYPOGRAPHY},
};

use super::{
    AttachmentToolbarAction, BlockMenuAction, DocEdit, OverlayEvent, PdfViewerEvent,
    PdfViewerLayout, PdfViewerState, PdfViewerStatus, compute_pdf_thumbnail_layout,
    compute_pdf_viewer_layout, current_page_for_scroll, scroll_y_for_page,
};
use cache::{SharedPdfLookup, pdf_viewer_scale_tier};

/// Encapsulated view-layer state, shared parsed document handles, and bounded multi-scale texture
/// caches for the `CenterPeek` PDF viewer.
#[derive(Default)]
pub(crate) struct PdfViewerOverlay {
    pub(crate) state: Option<PdfViewerState>,
    pub(super) doc_sessions: HashMap<String, (usize, Rc<EmbeddedPdfDocument>)>,
    pub(super) pages: HashMap<(usize, u16), (PdfPreviewPage, usize)>,
    pub(super) total_page_bytes: usize,
    pub(super) thumbs: HashMap<usize, PdfPreviewPage>,
    pub(crate) page_sizes: HashMap<usize, (f32, f32)>,
    pub(crate) grabber_drag_start_y: Option<f32>,
    pub(crate) grabber_drag_delta_y: f32,
    pub(crate) pan_drag_last: Option<(f32, f32)>,
    pub(crate) thumb_drag_last: Option<f32>,
}

impl PdfViewerOverlay {
    pub(crate) fn is_open(&self) -> bool {
        self.state.is_some()
    }

    /// Close the active `CenterPeek` modal while preserving parsed `doc_sessions` for the page.
    pub(crate) fn close_modal(&mut self) {
        self.state = None;
        self.pages.clear();
        self.total_page_bytes = 0;
        self.thumbs.clear();
        self.page_sizes.clear();
        self.grabber_drag_start_y = None;
        self.grabber_drag_delta_y = 0.0;
        self.pan_drag_last = None;
        self.thumb_drag_last = None;
    }

    /// Clear all viewer state and cached `EmbeddedPdfDocument` sessions on document replacement.
    pub(crate) fn clear(&mut self) {
        self.close_modal();
        self.doc_sessions.clear();
    }
}

pub(crate) const PDF_VIEWER_DESKTOP_HEADER_H: f32 = 48.0;
pub(crate) const PDF_VIEWER_PHONE_HEADER_H: f32 = 52.0;
pub(crate) const PDF_VIEWER_PHONE_GRABBER_H: f32 = 15.0;
pub(super) const PDF_VIEWER_SUBBAR_H: f32 = 40.0;
pub(super) const PDF_VIEWER_TOUCH_SUBBAR_H: f32 = 48.0;
pub(super) const PDF_VIEWER_INDICATOR_HEIGHT: f32 = 36.0;
pub(super) const PDF_VIEWER_TOUCH_INDICATOR_H: f32 = 48.0;
const PDF_DEFAULT_PAGE_PT: (f32, f32) = (595.0, 842.0);

pub(crate) struct PdfViewerGeometry {
    pub(crate) is_phone: bool,
    pub(crate) touch_ui: bool,
    pub(crate) modal_x: f32,
    pub(crate) modal_y: f32,
    pub(crate) modal_w: f32,
    pub(crate) modal_h: f32,
    pub(crate) subbar_h: f32,
    pub(crate) indicator_h: f32,
    pub(crate) body_w: f32,
    pub(crate) body_h: f32,
    pub(crate) thumb_list_max_h: f32,
}

impl PlaygroundView {
    /// Block id of a singly selected `affine:attachment` block in Page mode, if any.
    pub(super) fn selected_attachment_block_id<'a>(
        &self,
        layout: &'a FlowLayout,
    ) -> Option<&'a str> {
        if self.pdf_viewer.is_open()
            || self.editor.selection.is_some()
            || self.editor.block_selection.len() != 1
        {
            return None;
        }
        layout
            .block(&self.editor.block_selection[0])
            .filter(|b| matches!(b.body.kind, FlowKind::Attachment))
            .map(|b| b.block_id.as_str())
    }

    /// Active `CenterPeek` PDF viewer state, if open.
    pub fn pdf_viewer(&self) -> Option<&PdfViewerState> {
        self.pdf_viewer.state.as_ref()
    }

    pub(super) fn render_pdf_viewer_subbar(
        &self,
        geom: &PdfViewerGeometry,
        state: &PdfViewerState,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let measure_w = |text: &str, style: &InlineStyle| -> f32 {
            layout_inline(
                text,
                style,
                10_000.0,
                20.0,
                InlineBaseline::Of(style),
                InlineAlign::Left,
                window,
            )
            .content_width()
        };
        let zoom_pct = format!("{}%", (state.zoom * 100.0).round() as i32);
        let size_str = format_attachment_byte_size(state.size_bytes);
        let title_style = InlineStyle::new(
            FONT_SANS,
            TYPOGRAPHY.font_xs_px,
            600.0,
            palette.text_primary,
        );
        let size_style = InlineStyle::new(
            FONT_SANS,
            TYPOGRAPHY.font_xs_px,
            400.0,
            palette.text_secondary,
        );
        let zoom_btn_sz = if geom.touch_ui { 44.0_f32 } else { 28.0_f32 };
        let zoom_reset_w = if geom.touch_ui { 52.0_f32 } else { 46.0_f32 };
        let zoom_cluster_w = zoom_btn_sz * 2.0 + zoom_reset_w + 16.0;
        let size_w = measure_w(&size_str, &size_style).ceil();
        let avail_name_w = (geom.body_w - 36.0 - 24.0 - size_w - zoom_cluster_w).max(40.0);
        let fitted_name = if avail_name_w <= 12.0 {
            String::new()
        } else if measure_w(&state.title, &title_style) <= avail_name_w {
            state.title.clone()
        } else {
            let ellipsis = "\u{2026}";
            let mut acc = String::new();
            for ch in state.title.chars() {
                let mut candidate = acc.clone();
                candidate.push(ch);
                candidate.push_str(ellipsis);
                if measure_w(&candidate, &title_style) > avail_name_w {
                    break;
                }
                acc.push(ch);
            }
            format!("{acc}{ellipsis}")
        };
        let header_icon = IconPaint::named("AttachmentIcon");
        let zoom_minus_icon = IconPaint::named("MinusIcon");
        let zoom_plus_icon = IconPaint::named("PlusIcon");
        let icon_color = palette.icon;
        let hover_bg = palette.hover;
        div()
            .id("pdf-viewer-titlebar")
            .flex_none()
            .w_full()
            .h(px(geom.subbar_h))
            .pl(px(16.0))
            .pr(px(if geom.touch_ui { 8.0 } else { 16.0 }))
            .border_b_1()
            .border_color(palette.border)
            .bg(palette.panel)
            .flex()
            .items_center()
            .gap(px(8.0))
            .snapshot("overlay.pdf_viewer.titlebar", Some("overlay.pdf_viewer"))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, cx| {
                                header_icon.paint(bounds, icon_color, window, cx);
                            },
                        )
                        .w(px(15.0))
                        .h(px(15.0))
                        .flex_none(),
                    )
                    .child(
                        div()
                            .font_family(FONT_SANS)
                            .text_size(px(TYPOGRAPHY.font_xs_px))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .snapshot(
                                "overlay.pdf_viewer.filename",
                                Some("overlay.pdf_viewer.titlebar"),
                            )
                            .snapshot_text(fitted_name.clone())
                            .child(fitted_name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(FONT_SANS)
                            .text_size(px(TYPOGRAPHY.font_xs_px))
                            .text_color(palette.text_secondary)
                            .child(size_str),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(if geom.touch_ui { 2.0 } else { 4.0 }))
                    .child(
                        div()
                            .id("pdf-viewer-zoom-out")
                            .w(px(zoom_btn_sz))
                            .h(px(zoom_btn_sz))
                            .rounded(px(if geom.touch_ui { 8.0 } else { 6.0 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                this.dispatch_overlay(
                                    OverlayEvent::PdfViewer(PdfViewerEvent::ZoomDelta(-0.25)),
                                    w,
                                    cx,
                                );
                            }))
                            .snapshot(
                                "overlay.pdf_viewer.zoom_out",
                                Some("overlay.pdf_viewer.titlebar"),
                            )
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, cx| {
                                        zoom_minus_icon.paint(bounds, icon_color, window, cx);
                                    },
                                )
                                .w(px(14.0))
                                .h(px(14.0)),
                            ),
                    )
                    .child(
                        div()
                            .id("pdf-viewer-zoom-reset")
                            .w(px(zoom_reset_w))
                            .h(px(zoom_btn_sz))
                            .rounded(px(if geom.touch_ui { 8.0 } else { 6.0 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .font_family(FONT_SANS)
                            .text_size(px(TYPOGRAPHY.font_xs_px))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text_secondary)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                this.dispatch_overlay(
                                    OverlayEvent::PdfViewer(PdfViewerEvent::ResetZoom),
                                    w,
                                    cx,
                                );
                            }))
                            .snapshot(
                                "overlay.pdf_viewer.zoom_reset",
                                Some("overlay.pdf_viewer.titlebar"),
                            )
                            .snapshot_text(zoom_pct.clone())
                            .child(zoom_pct),
                    )
                    .child(
                        div()
                            .id("pdf-viewer-zoom-in")
                            .w(px(zoom_btn_sz))
                            .h(px(zoom_btn_sz))
                            .rounded(px(if geom.touch_ui { 8.0 } else { 6.0 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                this.dispatch_overlay(
                                    OverlayEvent::PdfViewer(PdfViewerEvent::ZoomDelta(0.25)),
                                    w,
                                    cx,
                                );
                            }))
                            .snapshot(
                                "overlay.pdf_viewer.zoom_in",
                                Some("overlay.pdf_viewer.titlebar"),
                            )
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, cx| {
                                        zoom_plus_icon.paint(bounds, icon_color, window, cx);
                                    },
                                )
                                .w(px(14.0))
                                .h(px(14.0)),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn pdf_viewer_geometry(&self) -> PdfViewerGeometry {
        let (win_w, win_h) = self.window_size;
        let touch_ui = self.is_touch_host();
        let is_phone = self.form_factor == crate::FormFactor::Phone || (touch_ui && win_w < 600.0);
        let subbar_h = if touch_ui {
            PDF_VIEWER_TOUCH_SUBBAR_H
        } else {
            PDF_VIEWER_SUBBAR_H
        };
        let indicator_h = if touch_ui {
            PDF_VIEWER_TOUCH_INDICATOR_H
        } else {
            PDF_VIEWER_INDICATOR_HEIGHT
        };
        let (modal_x, modal_y, modal_w, modal_h, header_total_h) = if is_phone {
            let w = win_w.max(280.0).round();
            let top = 36.0_f32.min((win_h * 0.1).round());
            let h = (win_h - top).max(280.0).round();
            (
                0.0,
                top,
                w,
                h,
                PDF_VIEWER_PHONE_GRABBER_H + PDF_VIEWER_PHONE_HEADER_H + subbar_h + 1.0,
            )
        } else {
            let max_avail_w = (win_w - 32.0).max(280.0);
            let w = (win_w - 80.0).clamp(320.0, 960.0).min(max_avail_w).round();
            let max_avail_h = (win_h - 32.0).max(260.0);
            let h = (win_h - 64.0).clamp(320.0, 860.0).min(max_avail_h).round();
            (
                ((win_w - w) / 2.0).round().max(16.0),
                ((win_h - h) / 2.0).round().max(16.0),
                w,
                h,
                PDF_VIEWER_DESKTOP_HEADER_H + subbar_h + 2.0,
            )
        };
        let body_w = (modal_w - if is_phone { 0.0 } else { 2.0 }).max(200.0);
        let body_h = (modal_h - header_total_h).max(160.0);
        let thumb_list_max_h = (body_h - indicator_h - 64.0).max(120.0);
        PdfViewerGeometry {
            is_phone,
            touch_ui,
            modal_x,
            modal_y,
            modal_w,
            modal_h,
            subbar_h,
            indicator_h,
            body_w,
            body_h,
            thumb_list_max_h,
        }
    }

    pub(crate) fn pdf_viewer_default_size(&self) -> (f32, f32) {
        self.pdf_viewer
            .page_sizes
            .get(&0)
            .copied()
            .or_else(|| self.pdf_viewer.page_sizes.values().next().copied())
            .unwrap_or(PDF_DEFAULT_PAGE_PT)
    }

    pub(super) fn pdf_viewer_layout(
        &self,
        geom: &PdfViewerGeometry,
        state: &PdfViewerState,
    ) -> PdfViewerLayout {
        compute_pdf_viewer_layout(
            geom.body_w,
            geom.body_h,
            state.page_count,
            &self.pdf_viewer.page_sizes,
            self.pdf_viewer_default_size(),
            state.zoom,
        )
    }

    fn open_pdf_viewer(&mut self, block_id: &str, cx: &mut Context<Self>) {
        let Some((title, size_bytes, source_id)) = self.snapshot.as_ref().and_then(|snap| {
            snap.block(block_id).and_then(|n| match &n.content {
                BlockContent::Attachment {
                    name,
                    size,
                    source_id,
                    ..
                } if !source_id.is_empty() => {
                    let title = if name.is_empty() {
                        "Untitled.pdf".to_string()
                    } else {
                        name.clone()
                    };
                    Some((title, *size, source_id.clone()))
                }
                _ => None,
            })
        }) else {
            return;
        };

        let existing_preview = self
            .pdf_previews
            .get(block_id)
            .filter(|p| p.page_count > 0)
            .cloned();
        let (page_count, status) = if let Some(ref p) = existing_preview {
            (p.page_count, PdfViewerStatus::Ready)
        } else {
            match self.resolve_shared_pdf_doc(&source_id) {
                SharedPdfLookup::Ready(doc) => (doc.page_count(), PdfViewerStatus::Ready),
                SharedPdfLookup::Pending | SharedPdfLookup::MissingBlob => {
                    (0, PdfViewerStatus::Loading)
                }
                SharedPdfLookup::Invalid => (0, PdfViewerStatus::Invalid),
            }
        };
        let initial_page = self.pdf_page_indices.get(block_id).copied().unwrap_or(0);

        self.pdf_viewer.close_modal();
        if let Some(preview) = existing_preview {
            let (tier, _) = pdf_viewer_scale_tier(1.0);
            let px_sz = preview.image.size(0);
            let bytes = (i32::from(px_sz.width).max(1) as usize)
                .saturating_mul(i32::from(px_sz.height).max(1) as usize)
                .saturating_mul(4);
            self.pdf_viewer
                .page_sizes
                .insert(preview.page_index, (preview.width_pt, preview.height_pt));
            self.pdf_viewer.total_page_bytes = bytes;
            self.pdf_viewer
                .pages
                .insert((preview.page_index, tier), (preview, bytes));
        }

        let mut state = PdfViewerState::new(
            block_id.to_string(),
            source_id,
            title,
            size_bytes,
            page_count,
            initial_page,
            status,
        );
        let geom = self.pdf_viewer_geometry();
        let layout = self.pdf_viewer_layout(&geom, &state);
        state.scroll_y = scroll_y_for_page(&layout, state.current_page, geom.body_h);
        self.pdf_viewer.state = Some(state);
        self.refresh_pdf_viewer_pages();
        cx.notify();
    }

    pub(crate) fn close_pdf_viewer(&mut self, cx: &mut Context<Self>) {
        if self.pdf_viewer.is_open() {
            self.pdf_viewer.close_modal();
            cx.notify();
        }
    }

    pub(crate) fn pdf_viewer_key_down(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.pdf_viewer.state.clone() else {
            return false;
        };
        let geom = self.pdf_viewer_geometry();
        let layout = self.pdf_viewer_layout(&geom, &state);
        match e.keystroke.key.as_str() {
            "escape" => self.close_pdf_viewer(cx),
            "down" | "pagedown" => {
                let next = (state.current_page + 1).min(state.page_count.saturating_sub(1));
                self.jump_pdf_viewer_to_page(next, cx);
            }
            "up" | "pageup" => {
                let prev = state.current_page.saturating_sub(1);
                self.jump_pdf_viewer_to_page(prev, cx);
            }
            "right" => {
                if layout.max_scroll_x > 0.0 {
                    self.scroll_pdf_viewer(80.0, 0.0, cx);
                } else {
                    let next = (state.current_page + 1).min(state.page_count.saturating_sub(1));
                    self.jump_pdf_viewer_to_page(next, cx);
                }
            }
            "left" => {
                if layout.max_scroll_x > 0.0 {
                    self.scroll_pdf_viewer(-80.0, 0.0, cx);
                } else {
                    let prev = state.current_page.saturating_sub(1);
                    self.jump_pdf_viewer_to_page(prev, cx);
                }
            }
            "+" | "=" => self.set_pdf_viewer_zoom(state.zoom + 0.25, cx),
            "-" => self.set_pdf_viewer_zoom(state.zoom - 0.25, cx),
            "0" => self.set_pdf_viewer_zoom(1.0, cx),
            _ => {}
        }
        true
    }

    pub(super) fn scroll_pdf_viewer(&mut self, delta_x: f32, delta_y: f32, cx: &mut Context<Self>) {
        let geom = self.pdf_viewer_geometry();
        let Some(mut state) = self.pdf_viewer.state.clone() else {
            return;
        };
        let layout = self.pdf_viewer_layout(&geom, &state);
        let next_x = (state.scroll_x + delta_x).clamp(0.0, layout.max_scroll_x);
        let next_y = (state.scroll_y + delta_y).clamp(0.0, layout.max_scroll);
        if (next_x - state.scroll_x).abs() < 0.01 && (next_y - state.scroll_y).abs() < 0.01 {
            return;
        }
        state.scroll_x = next_x;
        state.scroll_y = next_y;
        state.current_page = current_page_for_scroll(&layout, state.scroll_y, geom.body_h);
        self.pdf_viewer.state = Some(state);
        self.refresh_pdf_viewer_pages();
        cx.notify();
    }

    pub(super) fn set_pdf_viewer_zoom(&mut self, next_zoom: f32, cx: &mut Context<Self>) {
        let geom = self.pdf_viewer_geometry();
        let Some(mut state) = self.pdf_viewer.state.clone() else {
            return;
        };
        let clamped = ((next_zoom * 100.0).round() / 100.0).clamp(0.5, 3.0);
        if (clamped - state.zoom).abs() < 0.001 {
            return;
        }
        let prev_layout = self.pdf_viewer_layout(&geom, &state);
        let x_ratio = if prev_layout.max_scroll_x > 0.0 {
            (state.scroll_x / prev_layout.max_scroll_x).clamp(0.0, 1.0)
        } else {
            0.5
        };
        state.zoom = clamped;
        let layout = self.pdf_viewer_layout(&geom, &state);
        state.scroll_x = if layout.max_scroll_x > 0.0 {
            (layout.max_scroll_x * x_ratio).round()
        } else {
            0.0
        };
        state.scroll_y = scroll_y_for_page(&layout, state.current_page, geom.body_h);
        self.pdf_viewer.state = Some(state);
        self.refresh_pdf_viewer_pages();
        cx.notify();
    }

    fn jump_pdf_viewer_to_page(&mut self, page_index: usize, cx: &mut Context<Self>) {
        let geom = self.pdf_viewer_geometry();
        let Some(mut state) = self.pdf_viewer.state.clone() else {
            return;
        };
        if state.page_count == 0 {
            return;
        }
        let target = page_index.min(state.page_count - 1);
        let layout = self.pdf_viewer_layout(&geom, &state);
        state.current_page = target;
        state.scroll_x = 0.0;
        state.scroll_y = scroll_y_for_page(&layout, target, geom.body_h);
        if state.thumbnails_open {
            let thumb_layout = compute_pdf_thumbnail_layout(
                geom.thumb_list_max_h,
                state.page_count,
                &self.pdf_viewer.page_sizes,
                self.pdf_viewer_default_size(),
            );
            let thumb_h = thumb_layout.total_height.min(geom.thumb_list_max_h);
            state.thumb_scroll_y = scroll_y_for_page(&thumb_layout, target, thumb_h);
        }
        self.pdf_viewer.state = Some(state);
        self.refresh_pdf_viewer_pages();
        cx.notify();
    }

    pub(super) fn handle_attachment_and_pdf_viewer_event(
        &mut self,
        event: &OverlayEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            OverlayEvent::SelectAttachmentBlock(block_id) => {
                self.finish_inline_targets(
                    super::InlineTargetEnd::CommitPreedit,
                    Some(window),
                    Some(cx),
                );
                self.editor_focus.focus(window, cx);
                self.set_block_selection(vec![block_id.clone()], false, window, cx);
                true
            }
            OverlayEvent::AttachmentToolbarAction { block_id, action } => {
                let readonly = self.mode == PlaygroundMode::Page && self.page_readonly;
                match action {
                    AttachmentToolbarAction::CardView if !readonly => {
                        let is_embed = self
                            .snapshot
                            .as_ref()
                            .and_then(|s| s.block(block_id))
                            .is_some_and(|n| {
                                matches!(n.content, BlockContent::Attachment { embed: true, .. })
                            });
                        if is_embed {
                            let _ = self.run_overlay_edit(
                                DocEdit::SetProp {
                                    block_id: block_id.clone(),
                                    key: "prop:embed",
                                    value: y_octo::Any::False,
                                },
                                window,
                                cx,
                            );
                            self.set_block_selection(vec![block_id.clone()], false, window, cx);
                        }
                    }
                    AttachmentToolbarAction::EmbedView if !readonly => {
                        let is_card = self
                            .snapshot
                            .as_ref()
                            .and_then(|s| s.block(block_id))
                            .is_some_and(|n| {
                                matches!(
                                    n.content,
                                    BlockContent::Attachment {
                                        embed: false,
                                        ref source_id,
                                        ..
                                    } if !source_id.is_empty()
                                )
                            });
                        if is_card {
                            let _ = self.run_overlay_edit(
                                DocEdit::SetProp {
                                    block_id: block_id.clone(),
                                    key: "prop:embed",
                                    value: y_octo::Any::True,
                                },
                                window,
                                cx,
                            );
                            let attachments = self.active_pdf_attachments();
                            self.refresh_pdf_previews(&attachments);
                            self.set_block_selection(vec![block_id.clone()], false, window, cx);
                        }
                    }
                    AttachmentToolbarAction::OpenViewer => self.open_pdf_viewer(block_id, cx),
                    AttachmentToolbarAction::Caption if !readonly => {
                        self.dispatch_overlay(
                            OverlayEvent::OpenCaptionPrompt {
                                block_id: block_id.clone(),
                            },
                            window,
                            cx,
                        );
                    }
                    AttachmentToolbarAction::Copy if !readonly => {
                        let _ = self.execute_block_menu_action(
                            block_id,
                            BlockMenuAction::Copy,
                            window,
                            cx,
                        );
                    }
                    AttachmentToolbarAction::Duplicate if !readonly => {
                        let _ = self.execute_block_menu_action(
                            block_id,
                            BlockMenuAction::Duplicate,
                            window,
                            cx,
                        );
                    }
                    AttachmentToolbarAction::Delete if !readonly => {
                        let _ = self.execute_block_menu_action(
                            block_id,
                            BlockMenuAction::Delete,
                            window,
                            cx,
                        );
                    }
                    _ => {}
                }
                true
            }
            OverlayEvent::PdfViewer(ev) => {
                match ev {
                    PdfViewerEvent::Open { block_id } => self.open_pdf_viewer(block_id, cx),
                    PdfViewerEvent::Close => self.close_pdf_viewer(cx),
                    PdfViewerEvent::Scroll { delta_x, delta_y } => {
                        self.scroll_pdf_viewer(*delta_x, *delta_y, cx);
                    }
                    PdfViewerEvent::ThumbScroll { delta_y } => {
                        let geom = self.pdf_viewer_geometry();
                        if let Some(mut state) = self.pdf_viewer.state.clone() {
                            let thumb_layout = compute_pdf_thumbnail_layout(
                                geom.thumb_list_max_h,
                                state.page_count,
                                &self.pdf_viewer.page_sizes,
                                self.pdf_viewer_default_size(),
                            );
                            state.thumb_scroll_y = (state.thumb_scroll_y + *delta_y)
                                .clamp(0.0, thumb_layout.max_scroll);
                            self.pdf_viewer.state = Some(state);
                            self.refresh_pdf_viewer_pages();
                            cx.notify();
                        }
                    }
                    PdfViewerEvent::JumpToPage(page_index) => {
                        self.jump_pdf_viewer_to_page(*page_index, cx);
                    }
                    PdfViewerEvent::ToggleThumbnails => {
                        let geom = self.pdf_viewer_geometry();
                        if let Some(mut state) = self.pdf_viewer.state.clone() {
                            state.thumbnails_open = !state.thumbnails_open;
                            if state.thumbnails_open {
                                let thumb_layout = compute_pdf_thumbnail_layout(
                                    geom.thumb_list_max_h,
                                    state.page_count,
                                    &self.pdf_viewer.page_sizes,
                                    self.pdf_viewer_default_size(),
                                );
                                let thumb_h = thumb_layout.total_height.min(geom.thumb_list_max_h);
                                state.thumb_scroll_y =
                                    scroll_y_for_page(&thumb_layout, state.current_page, thumb_h);
                            }
                            self.pdf_viewer.state = Some(state);
                            self.refresh_pdf_viewer_pages();
                            cx.notify();
                        }
                    }
                    PdfViewerEvent::ZoomDelta(delta) => {
                        if let Some(cur) = self.pdf_viewer.state.as_ref().map(|s| s.zoom) {
                            self.set_pdf_viewer_zoom(cur + *delta, cx);
                        }
                    }
                    PdfViewerEvent::ZoomFactor(factor) => {
                        if let Some(cur) = self.pdf_viewer.state.as_ref().map(|s| s.zoom) {
                            self.set_pdf_viewer_zoom(cur * *factor, cx);
                        }
                    }
                    PdfViewerEvent::ResetZoom => self.set_pdf_viewer_zoom(1.0, cx),
                }
                true
            }
            _ => false,
        }
    }
}
