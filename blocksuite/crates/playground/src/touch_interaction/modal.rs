//! Modal touch-gesture routing for `database_record_sheet`, `pdf_viewer`, and text-input modal
//! overlays so underlying `Page` / `Edgeless` surfaces never scroll or pan behind an open modal.

use ui::{Context, InertialDecay, TouchGesture, Window};

use crate::{
    PlaygroundView,
    overlays::{
        GRABBER_DISMISS_THRESHOLD_PT, OverlayEvent, PDF_THUMBNAIL_PANEL_WIDTH,
        PDF_VIEWER_DESKTOP_HEADER_H, PDF_VIEWER_PHONE_GRABBER_H, PDF_VIEWER_PHONE_HEADER_H,
        PdfViewerEvent, compute_pdf_thumbnail_layout,
    },
};

use super::{FLING_FRICTION, FLING_MIN_VELOCITY, TouchStrokeOwner};

impl PlaygroundView {
    pub(crate) fn has_live_modal_touch_overlay(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.database_record_sheet.is_some() {
            if self.record_sheet_geometry(window).is_some() {
                return true;
            }
            self.database_record_sheet = None;
            cx.notify();
        }
        self.pdf_viewer.is_open()
            || self.overlays.bookmark_prompt().is_some()
            || self.overlays.equation_editor().is_some()
            || self.overlays.link_field().is_some()
    }

    pub(super) fn handle_modal_touch_gestures(
        &mut self,
        sheet_geom: Option<(f32, f32, f32, f32, f32)>,
        now_ms: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_flings();
        for gesture in window.take_touch_gestures() {
            if self.pdf_viewer.is_open() {
                self.handle_pdf_viewer_touch_gesture(gesture, window, cx);
                continue;
            }
            match gesture {
                TouchGesture::PanStart { origin, .. } => {
                    self.active_touch_owner = TouchStrokeOwner::ModalOverlay;
                    if let Some((sheet_left, sheet_top, sheet_w, _, _)) = sheet_geom {
                        let (x, y) = (f32::from(origin.x), f32::from(origin.y));
                        if let Some(s) = self.database_record_sheet.as_mut() {
                            s.scroll_fling = None;
                            let in_sheet_x = x >= sheet_left && x <= sheet_left + sheet_w;
                            if in_sheet_x && y >= sheet_top && y <= sheet_top + 68.0 {
                                s.grabber_drag_start_y.get_or_insert(y);
                                s.touch_body_drag = false;
                            } else if in_sheet_x && y > sheet_top + 68.0 {
                                s.grabber_drag_start_y = None;
                                s.touch_body_drag = true;
                            } else {
                                s.grabber_drag_start_y = None;
                                s.touch_body_drag = false;
                            }
                        }
                    }
                }
                TouchGesture::Tap { position, count: 1 } => {
                    if let Some((sheet_left, sheet_top, sheet_w, _, _)) = sheet_geom {
                        let (x, y) = (f32::from(position.x), f32::from(position.y));
                        let outside = y < sheet_top || x < sheet_left || x > sheet_left + sheet_w;
                        if outside {
                            self.close_database_record_sheet(cx);
                        }
                    }
                }
                TouchGesture::PanUpdate { position, .. } => {
                    let y = f32::from(position.y);
                    let start_y = self
                        .database_record_sheet
                        .as_ref()
                        .and_then(|s| s.grabber_drag_start_y);
                    if let Some(y0) = start_y
                        && y - y0 >= 56.0
                    {
                        self.close_database_record_sheet(cx);
                    }
                }
                TouchGesture::PanEnd {
                    position,
                    velocity,
                    cancelled,
                    ..
                } => {
                    self.touch_scroll_axis_lock = None;
                    let y = f32::from(position.y);
                    let vy = f32::from(velocity.y);
                    let header_start = self
                        .database_record_sheet
                        .as_mut()
                        .and_then(|s| s.grabber_drag_start_y.take());
                    let was_body = self
                        .database_record_sheet
                        .as_mut()
                        .is_some_and(|s| std::mem::take(&mut s.touch_body_drag));
                    if let Some(y0) = header_start {
                        if !cancelled && y - y0 >= 56.0 {
                            self.close_database_record_sheet(cx);
                        }
                    } else if was_body
                        && !cancelled
                        && vy.abs() >= FLING_MIN_VELOCITY
                        && let Some((_, _, _, _, max_scroll)) = sheet_geom
                        && max_scroll > 0.0
                        && let Some(s) = self.database_record_sheet.as_mut()
                    {
                        s.scroll_fling = Some(InertialDecay::new(
                            f64::from(s.scroll_y),
                            -f64::from(vy),
                            FLING_FRICTION,
                            now_ms,
                        ));
                        window.request_animation_frame();
                    }
                }
                _ => {}
            }
        }
        if window.active_touch_count() == 0 {
            if self.active_touch_owner == TouchStrokeOwner::ImageResize
                && self.image_resize_drag.is_some()
            {
                self.cancel_image_resize_drag();
                cx.notify();
            }
            self.touch_long_press_anchor = None;
            self.touch_scroll_axis_lock = None;
            self.active_touch_owner = TouchStrokeOwner::None;
        }
    }

    fn handle_pdf_viewer_touch_gesture(
        &mut self,
        gesture: TouchGesture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let geom = self.pdf_viewer_geometry();
        let header_total = if geom.is_phone {
            PDF_VIEWER_PHONE_GRABBER_H + PDF_VIEWER_PHONE_HEADER_H + geom.subbar_h + 1.0
        } else {
            PDF_VIEWER_DESKTOP_HEADER_H + geom.subbar_h + 2.0
        };
        let body_top = geom.modal_y + header_total;
        match gesture {
            TouchGesture::PanStart { origin, .. } => {
                self.active_touch_owner = TouchStrokeOwner::ModalOverlay;
                let (x, y) = (f32::from(origin.x), f32::from(origin.y));
                let in_modal_x = x >= geom.modal_x && x <= geom.modal_x + geom.modal_w;
                if geom.is_phone
                    && in_modal_x
                    && y >= geom.modal_y
                    && y <= geom.modal_y + PDF_VIEWER_PHONE_GRABBER_H + 16.0
                {
                    self.pdf_viewer.grabber_drag_start_y = Some(y);
                    self.pdf_viewer.grabber_drag_delta_y = 0.0;
                    self.pdf_viewer.pan_drag_last = None;
                    self.pdf_viewer.thumb_drag_last = None;
                } else if in_modal_x && y >= body_top && y <= geom.modal_y + geom.modal_h {
                    self.pdf_viewer.grabber_drag_start_y = None;
                    let hit_thumbs = self
                        .pdf_viewer
                        .state
                        .as_ref()
                        .filter(|s| s.thumbnails_open && s.page_count > 0)
                        .is_some_and(|s| {
                            let inset = if geom.is_phone { 12.0 } else { 24.0 };
                            let panel_w = if geom.touch_ui {
                                132.0
                            } else {
                                PDF_THUMBNAIL_PANEL_WIDTH
                            };
                            let thumb_layout = compute_pdf_thumbnail_layout(
                                geom.thumb_list_max_h,
                                s.page_count,
                                &self.pdf_viewer.page_sizes,
                                self.pdf_viewer_default_size(),
                            );
                            let strip_h = thumb_layout.total_height.min(geom.thumb_list_max_h);
                            let right = geom.modal_x + geom.modal_w - inset;
                            let left = right - panel_w;
                            let bottom = geom.modal_y + geom.modal_h - inset - geom.indicator_h;
                            let top = bottom - strip_h;
                            x >= left && x <= right && y >= top && y <= bottom
                        });
                    if hit_thumbs {
                        self.pdf_viewer.thumb_drag_last = Some(y);
                        self.pdf_viewer.pan_drag_last = None;
                    } else {
                        self.pdf_viewer.pan_drag_last = Some((x, y));
                        self.pdf_viewer.thumb_drag_last = None;
                    }
                }
            }
            TouchGesture::PanUpdate { position, .. } => {
                let (nx, ny) = (f32::from(position.x), f32::from(position.y));
                if let Some(y0) = self.pdf_viewer.grabber_drag_start_y {
                    self.pdf_viewer.grabber_drag_delta_y = (ny - y0).max(0.0);
                    cx.notify();
                } else if let Some(ly) = self.pdf_viewer.thumb_drag_last {
                    self.pdf_viewer.thumb_drag_last = Some(ny);
                    self.dispatch_overlay(
                        OverlayEvent::PdfViewer(PdfViewerEvent::ThumbScroll { delta_y: ly - ny }),
                        window,
                        cx,
                    );
                } else if let Some((lx, ly)) = self.pdf_viewer.pan_drag_last {
                    self.pdf_viewer.pan_drag_last = Some((nx, ny));
                    self.dispatch_overlay(
                        OverlayEvent::PdfViewer(PdfViewerEvent::Scroll {
                            delta_x: lx - nx,
                            delta_y: ly - ny,
                        }),
                        window,
                        cx,
                    );
                }
            }
            TouchGesture::PanEnd {
                position,
                cancelled,
                ..
            } => {
                self.touch_scroll_axis_lock = None;
                self.pdf_viewer.pan_drag_last = None;
                self.pdf_viewer.thumb_drag_last = None;
                if let Some(y0) = self.pdf_viewer.grabber_drag_start_y.take() {
                    let dy = (f32::from(position.y) - y0).max(0.0);
                    self.pdf_viewer.grabber_drag_delta_y = 0.0;
                    if !cancelled && dy >= GRABBER_DISMISS_THRESHOLD_PT {
                        self.close_pdf_viewer(cx);
                    } else {
                        cx.notify();
                    }
                }
            }
            TouchGesture::PinchStart { .. } => {
                self.active_touch_owner = TouchStrokeOwner::ModalOverlay;
                self.pdf_viewer.pan_drag_last = None;
                self.pdf_viewer.thumb_drag_last = None;
            }
            TouchGesture::PinchUpdate { scale_delta, .. } => {
                if (scale_delta - 1.0).abs() >= 1e-4 {
                    self.dispatch_overlay(
                        OverlayEvent::PdfViewer(PdfViewerEvent::ZoomFactor(
                            scale_delta.clamp(0.2, 5.0),
                        )),
                        window,
                        cx,
                    );
                }
            }
            TouchGesture::Tap { position, count: 1 } => {
                let (x, y) = (f32::from(position.x), f32::from(position.y));
                let outside = x < geom.modal_x
                    || x > geom.modal_x + geom.modal_w
                    || y < geom.modal_y
                    || y > geom.modal_y + geom.modal_h;
                if outside {
                    self.dispatch_overlay(
                        OverlayEvent::PdfViewer(PdfViewerEvent::Close),
                        window,
                        cx,
                    );
                }
            }
            _ => {}
        }
    }
}
