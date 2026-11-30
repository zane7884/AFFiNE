//! Focused tests for Edgeless Element Toolbar first-frame appearance after quick-connect / note
//! slice / MindMap branch creation, viewport-clamped & wrapped toolbar geometry, and dark-mode
//! default brush `{dark, light}` CRDT color serialization.

use std::path::PathBuf;

use serde_json::json;
use ui::{AppContext, audit_frame_snapshot};

use crate::theme::PlaygroundTheme;

use super::edgeless_toolbar_tests::start_edgeless_toolbar_view;

#[test]
fn first_frame_element_toolbar_after_quick_connect_note_slice_and_mindmap() {
    // 1. Default Edgeless showcase: quick-connect click + drag onto empty canvas mount Element
    //    Toolbar on Frame 1 immediately without waiting for a second frame.
    let platform = ui::HeadlessPlatform::new(1280, 800, 1.0);
    let app = ui::Application::with_platform(platform.clone()).run_embedded(|cx| {
        crate::register_bundled_fonts(cx).unwrap();
    });
    let win = app
        .update(|cx| {
            cx.open_window(ui::WindowOptions::default(), |_window, cx| {
                cx.new(|cx| {
                    crate::PlaygroundView::with_options(
                        crate::PlaygroundOptions {
                            mode: crate::PlaygroundMode::Edgeless,
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
        })
        .unwrap();
    let hw = platform.windows().into_iter().next().unwrap();
    app.update(|cx| {
        win.update(cx, |v, _w, cx| {
            v.set_edgeless_camera(0.0, 0.0, 1.0, cx);
            v.edgeless_set_selection(["collect".to_string()], cx);
        })
    })
    .unwrap();
    hw.request_frame();

    let created = app
        .update(|cx| {
            win.update(cx, |v, _w, cx| {
                v.edgeless_quick_connect_click("collect", super::QuickConnectDirection::East, cx)
            })
        })
        .unwrap();
    assert!(
        created.is_some(),
        "quick-connect click should create a new shape"
    );
    hw.request_frame();
    let snap = app
        .update(|cx| win.update(cx, |_, w, _| w.frame_snapshot().clone()))
        .unwrap();
    assert!(
        snap.elements
            .contains_key("chrome.edgeless_element_toolbar"),
        "Element Toolbar must appear on Frame 1 immediately after quick-connect"
    );
    if let Ok(dir) = std::env::var("EDGELESS_EVIDENCE_DIR") {
        let out_dir = PathBuf::from(&dir);
        std::fs::create_dir_all(&out_dir).unwrap();
        let img = app
            .update(|cx| win.update(cx, |_, window, _| window.render_to_image()))
            .unwrap()
            .expect("render_to_image failed");
        img.save(out_dir.join("edgeless-quick-connect-frame1-toolbar.png"))
            .expect("save png failed");
    }

    // 2. Unconditional Note slice & MindMap branch creation on `start_edgeless_toolbar_view`
    //    (which seeds 3-paragraph `note-main` and `mm-1` with `mm-root` / `mm-c1` / `mm-c2`).
    let (_tb_platform, tb_app, tb_win, tb_hw) = start_edgeless_toolbar_view();
    let sliced = tb_app
        .update(|cx| {
            tb_win.update(cx, |v, _w, cx| {
                v.edgeless_set_selection(["note-main".to_string()], cx);
                v.edgeless_slice_selected_note(1, cx)
            })
        })
        .unwrap()
        .expect("note slice at index 1 must succeed on 3-paragraph note-main");
    tb_hw.request_frame();
    let snap_note = tb_app
        .update(|cx| tb_win.update(cx, |_, w, _| w.frame_snapshot().clone()))
        .unwrap();
    assert!(
        snap_note
            .elements
            .contains_key("chrome.edgeless_element_toolbar"),
        "Element Toolbar must appear on Frame 1 immediately after note slice (note-main -> {sliced})"
    );

    tb_app
        .update(|cx| {
            tb_win.update(cx, |v, _w, cx| {
                v.edgeless_set_selection(["mm-c1".to_string()], cx);
                v.apply_edgeless_element_action(super::EdgelessElementAction::AddMindmapChild, cx);
            })
        })
        .unwrap();
    tb_hw.request_frame();
    let snap_mm = tb_app
        .update(|cx| tb_win.update(cx, |_, w, _| w.frame_snapshot().clone()))
        .unwrap();
    assert!(
        snap_mm
            .elements
            .contains_key("chrome.edgeless_element_toolbar"),
        "Element Toolbar must appear on Frame 1 immediately after MindMap child creation"
    );
}

#[test]
fn element_toolbar_flipped_below_clears_south_quick_connect_and_narrow_viewports() {
    // 1. Top-edge shape forces Element Toolbar to flip below and clear the south quick-connect arrow.
    let platform = ui::HeadlessPlatform::new(1280, 800, 1.0);
    let app = ui::Application::with_platform(platform.clone()).run_embedded(|cx| {
        crate::register_bundled_fonts(cx).unwrap();
    });
    let win = app
        .update(|cx| {
            cx.open_window(ui::WindowOptions::default(), |_window, cx| {
                cx.new(|cx| {
                    crate::PlaygroundView::with_options(
                        crate::PlaygroundOptions {
                            mode: crate::PlaygroundMode::Edgeless,
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
        })
        .unwrap();
    let hw = platform.windows().into_iter().next().unwrap();
    // Shape "collect" is at y=522, h=82 (bottom=604). Pan camera y=510 so shape top is 12px from top.
    app.update(|cx| {
        win.update(cx, |v, _w, cx| {
            v.set_edgeless_camera(600.0, 510.0, 1.0, cx);
            v.edgeless_set_selection(["collect".to_string()], cx);
        })
    })
    .unwrap();
    hw.request_frame();
    let snap = app
        .update(|cx| win.update(cx, |_, w, _| w.frame_snapshot().clone()))
        .unwrap();
    let tb = snap
        .elements
        .get("chrome.edgeless_element_toolbar")
        .expect("element toolbar must mount when flipped below");
    let shape_bottom_screen = crate::TOPBAR_HEIGHT + (522.0 + 82.0 - 510.0);
    assert!(
        tb.bounds.y >= shape_bottom_screen + 40.0 - 1.0,
        "flipped Element Toolbar y={} must clear south quick-connect arrow below shape_bottom={shape_bottom_screen}",
        tb.bounds.y
    );

    // 2. Narrow 390x844 viewport passes frame audit with zero clipped/overlapping controls.
    let narrow_platform = ui::HeadlessPlatform::new(390, 844, 1.0);
    let narrow_app = ui::Application::with_platform(narrow_platform.clone()).run_embedded(|cx| {
        crate::register_bundled_fonts(cx).unwrap();
    });
    let narrow_win = narrow_app
        .update(|cx| {
            cx.open_window(ui::WindowOptions::default(), |_window, cx| {
                cx.new(|cx| {
                    crate::PlaygroundView::with_options(
                        crate::PlaygroundOptions {
                            mode: crate::PlaygroundMode::Edgeless,
                            form_factor: crate::block_flow::FormFactor::Tablet,
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
        })
        .unwrap();
    let narrow_hw = narrow_platform.windows().into_iter().next().unwrap();
    narrow_app
        .update(|cx| {
            narrow_win.update(cx, |v, _w, cx| {
                v.set_edgeless_camera(700.0, 300.0, 1.0, cx);
                v.edgeless_set_selection(["collect".to_string()], cx);
            })
        })
        .unwrap();
    narrow_hw.request_frame();
    let narrow_snap = narrow_app
        .update(|cx| narrow_win.update(cx, |_, w, _| w.frame_snapshot().clone()))
        .unwrap();
    let narrow_viols = audit_frame_snapshot(&narrow_snap);
    assert!(
        narrow_viols.is_empty(),
        "narrow 390x844 Element Toolbar frame audit violations: {narrow_viols:#?}"
    );
    let narrow_tb = narrow_snap
        .elements
        .get("chrome.edgeless_element_toolbar")
        .expect("narrow viewport element toolbar must mount");
    assert!(
        narrow_tb.bounds.x >= 0.0 && narrow_tb.bounds.x + narrow_tb.bounds.width <= 390.5,
        "narrow Element Toolbar must stay within 390px viewport, got {:?}",
        narrow_tb.bounds
    );
    let mut row_counts = std::collections::BTreeMap::<i32, usize>::new();
    for (id, el) in &narrow_snap.elements {
        if id.starts_with("chrome.edgeless_element_toolbar.") {
            let bucket = (el.bounds.y / 10.0).round() as i32;
            *row_counts.entry(bucket).or_default() += 1;
        }
    }
    for (bucket, count) in &row_counts {
        assert!(
            *count >= 4,
            "narrow Element Toolbar row {bucket} has orphan count {count}: {row_counts:?}"
        );
    }
    if let Ok(dir) = std::env::var("EDGELESS_EVIDENCE_DIR") {
        let out_dir = PathBuf::from(&dir);
        std::fs::create_dir_all(&out_dir).unwrap();
        let img = narrow_app
            .update(|cx| narrow_win.update(cx, |_, window, _| window.render_to_image()))
            .unwrap()
            .expect("render_to_image failed");
        img.save(out_dir.join("edgeless-narrow-390-toolbar.png"))
            .expect("save png failed");
    }

    // 3. Phone 320x568 viewport passes frame audit with zero clipped/overlapping toolbar controls.
    let phone320_platform = ui::HeadlessPlatform::new(320, 568, 1.0);
    let phone320_app =
        ui::Application::with_platform(phone320_platform.clone()).run_embedded(|cx| {
            crate::register_bundled_fonts(cx).unwrap();
        });
    let phone320_win = phone320_app
        .update(|cx| {
            cx.open_window(ui::WindowOptions::default(), |_window, cx| {
                cx.new(|cx| {
                    crate::PlaygroundView::with_options(
                        crate::PlaygroundOptions {
                            mode: crate::PlaygroundMode::Edgeless,
                            form_factor: crate::block_flow::FormFactor::Phone,
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
        })
        .unwrap();
    let phone320_hw = phone320_platform.windows().into_iter().next().unwrap();
    phone320_app
        .update(|cx| {
            phone320_win.update(cx, |v, _w, cx| {
                v.set_edgeless_camera(700.0, 300.0, 1.0, cx);
                v.edgeless_set_selection(["collect".to_string()], cx);
            })
        })
        .unwrap();
    phone320_hw.request_frame();
    let phone320_snap = phone320_app
        .update(|cx| phone320_win.update(cx, |_, w, _| w.frame_snapshot().clone()))
        .unwrap();
    let phone320_viols = audit_frame_snapshot(&phone320_snap);
    assert!(
        phone320_viols.is_empty(),
        "320x568 Element Toolbar frame audit violations: {phone320_viols:#?}"
    );
}

#[test]
fn dark_mode_default_brush_color_writes_theme_object_and_renders_bright_ink() {
    let light_default = PlaygroundTheme::Light
        .css_color(super::DEFAULT_BRUSH_COLOR)
        .expect("light default brush color");
    let dark_default = PlaygroundTheme::Dark
        .css_color(super::DEFAULT_BRUSH_COLOR)
        .expect("dark default brush color");
    assert!(
        light_default.l < 0.2,
        "light default brush must be dark ink, got l={}",
        light_default.l
    );
    assert!(
        dark_default.l > 0.85,
        "dark default brush must invert to bright ink, got l={}",
        dark_default.l
    );

    let legacy_dark =
        super::resolve_edgeless_color(&json!("--affine-palette-line-black"), PlaygroundTheme::Dark)
            .expect("legacy line-black in dark theme");
    assert!(
        legacy_dark.l < 0.2,
        "legacy --affine-palette-line-black in dark theme must preserve Web ui-tokens rgb(35,35,35), got l={}",
        legacy_dark.l
    );

    let platform = ui::HeadlessPlatform::new(1280, 800, 1.0);
    let app = ui::Application::with_platform(platform.clone()).run_embedded(|cx| {
        crate::register_bundled_fonts(cx).unwrap();
    });
    let win = app
        .update(|cx| {
            cx.open_window(ui::WindowOptions::default(), |_window, cx| {
                cx.new(|cx| {
                    crate::PlaygroundView::with_options(
                        crate::PlaygroundOptions {
                            theme: PlaygroundTheme::Dark,
                            mode: crate::PlaygroundMode::Edgeless,
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
        })
        .unwrap();
    let hw = platform.windows().into_iter().next().unwrap();
    app.update(|cx| {
        win.update(cx, |v, w, cx| {
            v.set_edgeless_camera(0.0, 0.0, 1.0, cx);
            v.edgeless_select_tool(super::EdgelessTool::Brush, w, cx);
        })
    })
    .unwrap();
    hw.request_frame();
    hw.dispatch_input(ui::PlatformInput::MouseDown(ui::MouseDownEvent {
        position: ui::point(ui::px(260.0), ui::px(220.0)),
        button: ui::MouseButton::Left,
        modifiers: ui::Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    }));
    hw.dispatch_input(ui::PlatformInput::MouseMove(ui::MouseMoveEvent {
        position: ui::point(ui::px(420.0), ui::px(250.0)),
        pressed_button: Some(ui::MouseButton::Left),
        modifiers: ui::Modifiers::default(),
    }));
    hw.dispatch_input(ui::PlatformInput::MouseMove(ui::MouseMoveEvent {
        position: ui::point(ui::px(580.0), ui::px(210.0)),
        pressed_button: Some(ui::MouseButton::Left),
        modifiers: ui::Modifiers::default(),
    }));
    hw.dispatch_input(ui::PlatformInput::MouseUp(ui::MouseUpEvent {
        position: ui::point(ui::px(580.0), ui::px(210.0)),
        button: ui::MouseButton::Left,
        modifiers: ui::Modifiers::default(),
        click_count: 1,
    }));
    platform.run_until_parked();
    hw.request_frame();

    let brush_color_ok = app
        .update(|cx| {
            win.update(cx, |v, _, _| {
                let root = v.snapshot.as_ref()?.root.as_ref()?;
                for node in root.walk() {
                    if let blocksuite_playground_doc::read::BlockContent::Surface {
                        elements, ..
                    } = &node.content
                    {
                        for el in elements.iter().rev() {
                            if el.id.starts_with("brush:")
                                && let blocksuite_playground_doc::read::SurfaceElementKind::Brush(
                                    b,
                                ) = &el.kind
                            {
                                return Some(matches!(
                                    &b.color,
                                    blocksuite_playground_doc::read::ColorValue::Themed {
                                        dark,
                                        light,
                                    } if dark.eq_ignore_ascii_case("#ffffff")
                                        && light.eq_ignore_ascii_case("#000000")
                                ));
                            }
                        }
                    }
                }
                None
            })
        })
        .unwrap();
    assert_eq!(
        brush_color_ok,
        Some(true),
        "default-black brush stroke must persist `{{\"dark\":\"#ffffff\",\"light\":\"#000000\"}}` for JS 0.27.5 interoperability"
    );

    if let Ok(dir) = std::env::var("EDGELESS_EVIDENCE_DIR") {
        let out_dir = PathBuf::from(&dir);
        std::fs::create_dir_all(&out_dir).unwrap();
        let img = app
            .update(|cx| win.update(cx, |_, window, _| window.render_to_image()))
            .unwrap()
            .expect("render_to_image failed");
        img.save(out_dir.join("edgeless-dark-brush-panel.png"))
            .expect("save png failed");
    }
}
