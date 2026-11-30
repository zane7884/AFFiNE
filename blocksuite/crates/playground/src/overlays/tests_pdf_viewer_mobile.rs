//! Mobile 360x800 touch target (`>= 44x44pt`), Android Back / Edgeless mode lifecycle,
//! and corrupt PDF Card-view fallback tests for `attachment_toolbar` and `CenterPeek` PDF viewer.

use std::sync::{Arc, atomic::AtomicUsize};

use crate::{
    PlaygroundMode, PlaygroundOptions,
    block_flow::{page_geometry, register_pdf_page_provider},
    overlays::{OverlayEvent, PdfViewerEvent},
};

use super::tests_pdf_viewer::{ResetPdfProvider, SizedMockPdfProvider, make_pdf_doc, open};

#[test]
fn phone_360_pdf_viewer_44pt_controls_back_edgeless_and_corrupt_fallback() {
    let _lock = crate::GLOBAL_PREVIEW_PROVIDER_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _reset = ResetPdfProvider;

    register_pdf_page_provider(Some(Arc::new(SizedMockPdfProvider {
        page_count: 4,
        width_pt: 595.0,
        height_pt: 842.0,
        count_calls: Arc::new(AtomicUsize::new(0)),
        render_calls: Arc::new(AtomicUsize::new(0)),
    })));

    let phone = open(
        360,
        800,
        PlaygroundOptions {
            form_factor: crate::FormFactor::Phone,
            ..Default::default()
        },
    );
    phone.view(|v, cx| v.set_document(make_pdf_doc(false), cx));
    let _ = phone.frame();
    phone.app.update(|cx| {
        phone
            .window
            .update(cx, |v, w, cx| {
                v.dispatch_overlay(OverlayEvent::SelectAttachmentBlock("b-pdf".into()), w, cx);
            })
            .unwrap();
    });
    let snap_phone_tb = phone.frame();
    let tb_viols = ui::audit_frame_snapshot(&snap_phone_tb);
    assert!(
        tb_viols.is_empty(),
        "360x800 phone attachment_toolbar audit violations: {tb_viols:#?}"
    );
    let tb_bounds = &snap_phone_tb.elements["overlay.attachment_toolbar"].bounds;
    assert!(
        tb_bounds.x >= 0.0 && tb_bounds.x + tb_bounds.width <= 360.0,
        "360x800 phone attachment_toolbar must fit horizontally: {tb_bounds:?}"
    );
    for (id, el) in &snap_phone_tb.elements {
        if id.starts_with("overlay.attachment_toolbar.") {
            assert!(
                el.bounds.width >= 44.0 && el.bounds.height >= 44.0,
                "phone attachment toolbar control {id} below 44x44pt: {:?}",
                el.bounds
            );
        }
    }

    phone.app.update(|cx| {
        phone
            .window
            .update(cx, |v, w, cx| {
                v.dispatch_overlay(
                    OverlayEvent::PdfViewer(PdfViewerEvent::Open {
                        block_id: "b-pdf".into(),
                    }),
                    w,
                    cx,
                );
            })
            .unwrap();
    });
    let snap_phone_sheet = phone.frame();
    let sheet_viols = ui::audit_frame_snapshot(&snap_phone_sheet);
    assert!(
        sheet_viols.is_empty(),
        "360x800 phone pdf_viewer sheet audit violations: {sheet_viols:#?}"
    );
    assert_eq!(
        snap_phone_sheet.elements["overlay.pdf_viewer.header_title"]
            .text
            .as_deref(),
        Some("PDF Preview")
    );
    for id in [
        "overlay.pdf_viewer.close",
        "overlay.pdf_viewer.zoom_out",
        "overlay.pdf_viewer.zoom_reset",
        "overlay.pdf_viewer.zoom_in",
        "overlay.pdf_viewer.thumbnails_toggle",
    ] {
        let b = snap_phone_sheet.elements[id].bounds;
        assert!(
            b.width >= 44.0 && b.height >= 44.0,
            "phone pdf_viewer control {id} below 44x44pt: {b:?}"
        );
    }

    // Touch pan & pinch inside open PDF viewer scroll/zoom the viewer and never leak to Page behind it.
    let page_scroll_before = phone.view(|v, _| v.scroll_y);
    for (phase, y) in [
        (ui::TouchPhase::Started, 480.0_f32),
        (ui::TouchPhase::Moved, 410.0),
        (ui::TouchPhase::Moved, 260.0),
        (ui::TouchPhase::Ended, 260.0),
    ] {
        phone
            .headless
            .dispatch_input(ui::PlatformInput::Touch(ui::TouchEvent {
                id: ui::TouchId(1),
                phase,
                position: ui::point(ui::px(180.0), ui::px(y)),
                predicted_position: None,
                force: None,
            }));
        let _ = phone.frame();
    }
    // Two-finger pinch-out (`TouchId(10)` + `TouchId(11)`) widens distance 80px -> 140px.
    for (phase, dy) in [
        (ui::TouchPhase::Started, 40.0_f32),
        (ui::TouchPhase::Moved, 55.0),
        (ui::TouchPhase::Moved, 75.0),
        (ui::TouchPhase::Ended, 75.0),
    ] {
        for (id, y) in [(ui::TouchId(10), 420.0 - dy), (ui::TouchId(11), 420.0 + dy)] {
            phone
                .headless
                .dispatch_input(ui::PlatformInput::Touch(ui::TouchEvent {
                    id,
                    phase,
                    position: ui::point(ui::px(180.0), ui::px(y)),
                    predicted_position: None,
                    force: None,
                }));
        }
        let _ = phone.frame();
    }
    let (viewer_scroll_y, viewer_zoom, page_scroll_after) = phone.view(|v, _| {
        let st = v.pdf_viewer().expect("pdf viewer stays open");
        (st.scroll_y, st.zoom, v.scroll_y)
    });
    assert!(
        viewer_scroll_y > 80.0 && viewer_zoom > 1.05,
        "touch pan/pinch must scroll and zoom PDF viewer, got scroll_y={viewer_scroll_y}, zoom={viewer_zoom}"
    );
    assert_eq!(
        page_scroll_after, page_scroll_before,
        "touch pan inside PDF viewer must never scroll underlying page"
    );

    // Android Back (`handle_back`) closes the open PDF viewer sheet; `set_mode(Edgeless)` also closes it.
    let back_closed = phone
        .app
        .update(|cx| phone.window.update(cx, |v, w, cx| v.handle_back(w, cx)))
        .unwrap();
    assert!(back_closed && phone.view(|v, _| v.pdf_viewer().is_none()));

    phone.app.update(|cx| {
        phone
            .window
            .update(cx, |v, w, cx| {
                v.dispatch_overlay(
                    OverlayEvent::PdfViewer(PdfViewerEvent::Open {
                        block_id: "b-pdf".into(),
                    }),
                    w,
                    cx,
                );
                v.set_mode(PlaygroundMode::Edgeless, w, cx);
            })
            .unwrap();
    });
    assert!(
        phone.view(|v, _| v.pdf_viewer().is_none()),
        "switching to PlaygroundMode::Edgeless must close CenterPeek PDF viewer"
    );

    // Corrupt PDF (`page_count == 0` -> `PdfPageCount::Invalid`) falls back to 64px Card view
    // instead of hanging forever on `"Loading PDF..."`.
    register_pdf_page_provider(Some(Arc::new(SizedMockPdfProvider {
        page_count: 0,
        width_pt: 595.0,
        height_pt: 842.0,
        count_calls: Arc::new(AtomicUsize::new(0)),
        render_calls: Arc::new(AtomicUsize::new(0)),
    })));
    let corrupt_sess = open(1280, 800, PlaygroundOptions::default());
    corrupt_sess.view(|v, cx| v.set_document(make_pdf_doc(true), cx));
    let _ = corrupt_sess.frame();
    let corrupt_h = corrupt_sess.app.update(|cx| {
        corrupt_sess
            .window
            .update(cx, |v, w, _| {
                let col_w = page_geometry(f32::from(w.viewport_size().width)).column_width;
                v.ensure_layout(col_w, w)
                    .unwrap()
                    .block("b-pdf")
                    .unwrap()
                    .body
                    .height
            })
            .unwrap()
    });
    assert!(
        (corrupt_h - 64.0).abs() < 1.0,
        "corrupt embedded PDF must fall back to 64px Card view instead of hanging on Loading skeleton, got {corrupt_h}"
    );
}
