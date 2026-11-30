//! PlaygroundView glue for `blocksuite_editor::edgeless`.

mod align_ops;
mod commands;
mod commit;
mod connector_edit;
mod copy_cut;
#[cfg(test)]
mod edgeless_element_toolbar_tests;
#[cfg(test)]
mod edgeless_guards_tests;
#[cfg(test)]
mod edgeless_toolbar_tests;
mod element_toolbar;
mod gestures;
mod group_ops;
mod inline_edit;
mod label_hit;
mod mindmap_ops;
mod note_slicer;
mod paste;
pub(crate) mod paste_convert;
mod quick_connect;
mod remote_presence;
mod shape_picker;

pub use blocksuite_editor::edgeless::*;

pub(crate) use commands::find_surface_element;
use commands::{
    find_block, max_spatial_index, next_index_after, next_spatial_index, prev_index_before,
};

impl EdgelessToolbarHost for crate::PlaygroundView {
    fn edgeless_active_tool(&self) -> EdgelessTool {
        self.edgeless.authoring.tool
    }

    fn edgeless_active_shape_type(&self) -> ShapePreset {
        self.edgeless.authoring.active_shape_type()
    }

    fn edgeless_toggle_shape_picker(
        &mut self,
        window: &mut ui::Window,
        cx: &mut ui::Context<Self>,
    ) {
        crate::PlaygroundView::edgeless_toggle_shape_picker(self, window, cx);
    }

    fn edgeless_select_tool(
        &mut self,
        tool: EdgelessTool,
        window: &mut ui::Window,
        cx: &mut ui::Context<Self>,
    ) {
        crate::PlaygroundView::edgeless_select_tool(self, tool, window, cx);
    }

    fn edgeless_set_brush_color(
        &mut self,
        highlighter: bool,
        color: String,
        _window: &mut ui::Window,
        cx: &mut ui::Context<Self>,
    ) {
        if highlighter {
            self.edgeless.authoring.highlighter_color = color;
        } else {
            self.edgeless.authoring.brush_color = color;
        }
        cx.notify();
    }

    fn edgeless_set_brush_width(
        &mut self,
        highlighter: bool,
        width: f64,
        _window: &mut ui::Window,
        cx: &mut ui::Context<Self>,
    ) {
        if highlighter {
            self.edgeless.authoring.highlighter_width = width;
        } else {
            self.edgeless.authoring.brush_width = width;
        }
        cx.notify();
    }
}

impl crate::PlaygroundView {
    /// True when Edgeless canvas writes and authoring mutations are disabled.
    pub(crate) fn is_edgeless_write_readonly(&self) -> bool {
        self.edgeless_readonly
    }

    /// True when Page-mode block writes are disabled.
    pub(crate) fn is_page_write_readonly(&self) -> bool {
        self.page_readonly
    }

    /// Dismiss any open `element_toolbar` color picker or secondary sub-menu popover.
    /// Returns `true` if a popover was open and dismissed.
    pub(crate) fn dismiss_edgeless_element_popovers(&mut self) -> bool {
        let had = self.edgeless_element_color_picker.is_some()
            || self.edgeless.authoring.open_sub_menu.is_some();
        self.edgeless_element_color_picker = None;
        self.edgeless.authoring.open_sub_menu = None;
        had
    }

    /// Transform window coordinates `(x, y)` into an inline-edited Edgeless Note/EdgelessText
    /// block's local flow coordinates `(flow_x, flow_y)` when `(x, y)` lies inside the card.
    pub(crate) fn edgeless_screen_to_spatial_flow(
        &self,
        x: f32,
        y: f32,
        editing_id: &str,
        is_note: bool,
    ) -> Option<(f32, f32)> {
        let info = self
            .edgeless
            .authoring
            .painted_items
            .iter()
            .find(|i| i.id == editing_id)?;
        let vp_origin = ui::point(ui::px(0.0), ui::px(crate::TOPBAR_HEIGHT));
        let world_pt = self
            .edgeless
            .camera
            .screen_to_world(ui::point(ui::px(x), ui::px(y)), vp_origin);
        let wx = f32::from(world_pt.x);
        let wy = f32::from(world_pt.y);
        if !point_in_rotated_rect(wx, wy, info.rect, info.rotate_deg) {
            return None;
        }
        let (cx_w, cy_w) = info.rect.center();
        let (lx, ly) = rotate_point_around(wx, wy, cx_w, cy_w, -info.rotate_deg);
        let pad = if is_note { NOTE_CARD_PADDING } else { 0.0 };
        let flow_x = (lx - info.rect.x) / info.scale - pad;
        let flow_y = (ly - info.rect.y) / info.scale - pad;
        Some((flow_x, flow_y))
    }

    pub(super) fn create_edgeless_text_at(
        &mut self,
        wx: f32,
        wy: f32,
        window: &mut ui::Window,
        cx: &mut ui::Context<Self>,
    ) {
        if self.is_edgeless_write_readonly() {
            return;
        }
        let now_ms = self.now_ms(cx) as u64;
        let Ok(next_idx) = self
            .snapshot
            .as_deref()
            .map(next_spatial_index)
            .unwrap_or_else(|| next_index_after(None))
        else {
            return;
        };
        let cid = self.page().map(|p| p.client_id());
        let ids = cid.map(|c| {
            (
                self.edgeless.authoring.next_id("edgeless-text", c),
                self.edgeless.authoring.next_id("para", c),
            )
        });
        let Some((text_id, para_id)) = ids else {
            return;
        };
        let text_id_clone = text_id.clone();
        let para_id_clone = para_id.clone();
        let commit = self.page_mut().ok().and_then(|page| {
            page.add_edgeless_text(
                None,
                &text_id_clone,
                &para_id_clone,
                &next_idx,
                [wx as f64, wy as f64, 160.0, 26.0],
                "",
                now_ms,
            )
            .ok()
            .flatten()
        });
        if let Some(commit) = commit {
            self.did_edgeless_doc_commit(commit, cx);
            self.edgeless.authoring.selection.clear();
            self.edgeless.authoring.selection.insert(text_id.clone());
            self.edgeless.authoring.tool = EdgelessTool::Select;
            self.edgeless.authoring.inline_edit = Some(EdgelessInlineEdit::SpatialBlock {
                block_id: text_id,
                is_note: false,
                created_new: true,
            });
            let pt = crate::editor_session::DocPoint::new(&para_id, 0);
            self.editor.selection = Some(crate::editor_session::DocumentSelection {
                anchor: pt.clone(),
                focus: pt,
            });
            if let Ok(page) = self.page_mut() {
                let _ = page.stop_capturing();
            }
            window.notify_text_input_changed(&self.editor_focus);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use ui::AppContext;

    #[test]
    fn frame_one_zoom_badge_matches_fitted_camera_zoom() {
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
        hw.request_frame();
        // Frame 1 must already display the fitted zoom percentage (not stale "100%").
        let snap = app
            .update(|cx| win.update(cx, |_, window, _| window.frame_snapshot().clone()))
            .unwrap();
        let badge = snap
            .elements
            .get("chrome.edgeless_zoom.reset")
            .expect("chrome.edgeless_zoom.reset missing on frame 1");
        let text = badge.text.as_deref().unwrap_or("");
        assert_ne!(
            text, "100%",
            "Frame 1 zoom badge must reflect fitted camera, got {text}"
        );
        assert!(text.ends_with('%'), "expected percentage badge, got {text}");
        assert!(
            snap.elements.contains_key("chrome.edgeless_toolbar"),
            "chrome.edgeless_toolbar must be mounted on Frame 1"
        );
    }

    #[test]
    fn edgeless_edge_resize_outer_corner_rotate_and_hover_cursor() {
        use ui::{
            CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
            point, px,
        };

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
        // Set a deterministic 1.0x camera with pan (0, 0) and select shape "collect" [818, 522, 150, 82].
        app.update(|cx| {
            win.update(cx, |v, _w, cx| {
                v.set_edgeless_camera(0.0, 0.0, 1.0, cx);
                v.edgeless_set_selection(["collect".to_string()], cx);
            })
        })
        .unwrap();
        hw.request_frame();

        let topbar = crate::TOPBAR_HEIGHT;
        // Hover at 30% along the top edge of "collect": x = 818 + 45 = 863, y = topbar + 522.
        hw.dispatch_input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(863.0), px(topbar + 522.0)),
            pressed_button: None,
            modifiers: ui::Modifiers::default(),
        }));
        platform.run_until_parked();
        let hover_top = app
            .update(|cx| win.update(cx, |v, _, _| v.edgeless.authoring.hover_cursor))
            .unwrap();
        assert_eq!(hover_top, Some(CursorStyle::ResizeUpDown));

        // Drag east edge at 30% from top (x = 968, y = topbar + 546) rightward by +40px -> width grows 150 -> 190.
        hw.dispatch_input(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(968.0), px(topbar + 546.0)),
            modifiers: ui::Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }));
        hw.dispatch_input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(1008.0), px(topbar + 546.0)),
            pressed_button: Some(MouseButton::Left),
            modifiers: ui::Modifiers::default(),
        }));
        hw.dispatch_input(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(1008.0), px(topbar + 546.0)),
            modifiers: ui::Modifiers::default(),
            click_count: 1,
        }));
        platform.run_until_parked();
        hw.request_frame();
        let resized_w = app
            .update(|cx| {
                win.update(cx, |v, _, _| {
                    v.edgeless.authoring.single_selected().unwrap().rect.w
                })
            })
            .unwrap();
        assert!(
            (resized_w - 190.0).abs() < 1.0,
            "expected width ~190, got {resized_w}"
        );

        // Hover 8px outside NW corner (810, topbar + 514) -> OpenHand rotation cursor, then drag to rotate.
        hw.dispatch_input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(810.0), px(topbar + 514.0)),
            pressed_button: None,
            modifiers: ui::Modifiers::default(),
        }));
        platform.run_until_parked();
        let hover_rot = app
            .update(|cx| win.update(cx, |v, _, _| v.edgeless.authoring.hover_cursor))
            .unwrap();
        assert_eq!(hover_rot, Some(CursorStyle::OpenHand));

        hw.dispatch_input(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(810.0), px(topbar + 514.0)),
            modifiers: ui::Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }));
        hw.dispatch_input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(913.0), px(topbar + 460.0)),
            pressed_button: Some(MouseButton::Left),
            modifiers: ui::Modifiers::default(),
        }));
        hw.dispatch_input(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(913.0), px(topbar + 460.0)),
            modifiers: ui::Modifiers::default(),
            click_count: 1,
        }));
        platform.run_until_parked();
        hw.request_frame();
        let rotated_deg = app
            .update(|cx| {
                win.update(cx, |v, _, _| {
                    v.edgeless.authoring.single_selected().unwrap().rotate_deg
                })
            })
            .unwrap();
        assert!(
            rotated_deg.abs() > 10.0,
            "expected outer-corner drag to rotate, got {rotated_deg}"
        );
    }
}
