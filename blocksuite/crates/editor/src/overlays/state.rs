use blocksuite_playground_doc::read::BlockContent;
use ui::Keystroke;
use y_octo::Any;

use crate::block_flow::FlowRect;

use super::*;

impl Overlays {
    pub(super) fn open_slash_mut(&mut self) -> Option<&mut SlashMenu> {
        self.slash.as_mut().filter(|menu| !menu.presence.closing)
    }

    /// Dismiss the slash menu. Returns whether one was open.
    pub fn close_slash(&mut self, now_ms: f64) -> bool {
        match self.open_slash_mut() {
            Some(menu) => {
                menu.presence.close(now_ms);
                true
            }
            None => false,
        }
    }

    /// The primary button went down on the page: the slash menu, linked-doc menu, the link
    /// field, context menu, and a block drag end.
    pub fn pointer_pressed(&mut self, now_ms: f64) {
        self.close_slash(now_ms);
        self.close_linked_doc(now_ms);
        self.close_link_popup(now_ms);
        self.close_context_menu(now_ms);
        self.close_block_menu(now_ms);
        self.close_link_field();
        self.close_equation_editor_at(now_ms);
        self.close_bookmark_prompt_at(now_ms);
        self.close_code_lang_picker(now_ms);
        self.callout_icon_picker_block = None;
        self.drag = None;
        self.drop_indicator_motion = None;
        self.marquee = None;
    }

    pub(super) fn open_slash(
        &mut self,
        block_id: String,
        utf16_offset: usize,
        anchor_world: Option<FlowRect>,
        in_document: bool,
        now_ms: f64,
    ) {
        let presence = match self.slash.take() {
            Some(menu) => menu.presence.reopened(now_ms),
            None => Presence::opening(now_ms),
        };
        self.slash = Some(SlashMenu {
            block_id,
            utf16_offset,
            query: String::new(),
            selected: 0,
            submenu_open: false,
            submenu_selected: 0,
            query_in_document: in_document,
            context: SlashContext::default(),
            hover_since_ms: now_ms,
            anchor_world,
            scroll: 0.0,
            reveal_selected: true,
            presence,
            rect: None,
            submenu_rect: None,
            preview_rect: None,
        });
    }

    /// Open the slash menu at a `/` the editor just typed into a block; the text after it
    /// is the filter.
    pub fn open_typed_slash(&mut self, block_id: String, slash_offset: usize, now_ms: f64) {
        self.open_slash(block_id, slash_offset, None, true, now_ms);
    }

    /// The `/` of the open menu now sits at `slash_offset` of its block, with `query` typed
    /// after it.
    pub fn set_typed_slash(&mut self, slash_offset: usize, query: String) {
        if let Some(menu) = self.open_slash_mut() {
            menu.utf16_offset = slash_offset;
        }
        self.set_slash_query(query, true);
    }

    /// Update the container context (`disableWhen` flags) of an open slash menu.
    pub fn set_slash_context(&mut self, context: SlashContext) {
        if let Some(menu) = self.open_slash_mut() {
            menu.context = context;
        }
    }

    /// Replace the open menu's filter.
    pub fn set_slash_query(&mut self, query: String, in_document: bool) -> bool {
        match self.open_slash_mut() {
            Some(menu) => {
                if menu.query != query || menu.query_in_document != in_document {
                    menu.query = query;
                    menu.query_in_document = in_document;
                    menu.selected = 0;
                    menu.submenu_open = false;
                    menu.submenu_selected = 0;
                    menu.reveal_selected = true;
                }
                true
            }
            None => false,
        }
    }

    /// Handle one event. `scene` is absent while no page is laid out; events that need the
    /// page are then dropped.
    pub fn handle(
        &mut self,
        event: OverlayEvent,
        scene: Option<&OverlayScene<'_>>,
        now_ms: f64,
    ) -> OverlayEffects {
        let mut effects = OverlayEffects::default();
        match event {
            OverlayEvent::PointerMoved { x, y, pressed } => {
                let Some(scene) = scene else {
                    return effects;
                };
                // The button was released where no release event reached the page.
                if !pressed && (self.drag.take().is_some() || self.marquee.take().is_some()) {
                    self.drop_indicator_motion = None;
                    effects.redraw = true;
                }
                if self.marquee.is_some() {
                    self.handle_marquee_move(scene, x, y, &mut effects);
                } else if let Some(drag) = self.drag.as_mut() {
                    if !drag.moved
                        && let Some((sx, sy)) = drag.start_screen
                        && (x - sx).hypot(y - sy) >= DRAG_START_THRESHOLD_PX
                    {
                        drag.moved = true;
                        effects.redraw = true;
                    }
                    if drag.moved {
                        drag.pointer_screen = Some((x, y));
                        let (world_x, world_y) = scene.screen_to_world(x, y);
                        let slot =
                            resolve_tree_drop_target(scene, &drag.dragged_ids, world_x, world_y);
                        let visible_slot = slot
                            .as_ref()
                            .filter(|s| {
                                !scene
                                    .snapshot
                                    .root
                                    .as_ref()
                                    .is_some_and(|root| s.is_noop_for(root, &drag.dragged_ids))
                            })
                            .cloned();
                        drag.slot = slot;
                        self.update_drop_indicator_motion(visible_slot.as_ref(), now_ms);
                        effects.redraw = true;
                    }
                } else {
                    // A pointer on an open popover does not reach the blocks under it.
                    let shielded = [
                        self.slash_menu().and_then(|menu| menu.rect),
                        self.slash_menu().and_then(|menu| menu.submenu_rect),
                        self.slash_menu().and_then(|menu| menu.preview_rect),
                        self.linked_doc_menu().and_then(|menu| menu.rect),
                        self.link_popup().and_then(|popup| popup.rect),
                        self.open_toolbar().and_then(|toolbar| toolbar.rect),
                        self.open_toolbar().and_then(|toolbar| toolbar.submenu_rect),
                        self.image_toolbar_rect,
                        self.attachment_toolbar_rect,
                        self.bookmark_toolbar_rect,
                        self.callout_toolbar_rect,
                        self.callout_icon_picker_rect,
                        self.code_lang_picker().and_then(|p| p.rect),
                        self.equation_editor().and_then(|editor| editor.rect),
                        self.bookmark_prompt().and_then(|prompt| prompt.rect),
                        self.context_menu().and_then(|menu| menu.rect),
                        self.block_menu().and_then(|menu| menu.rect),
                        self.block_menu().and_then(|menu| menu.submenu_rect),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|rect| rect.contains(x, y));
                    let hovered = if shielded {
                        self.hovered.clone()
                    } else {
                        hover_block(scene, x, y)
                    };
                    let (world_x, world_y) = scene.screen_to_world(x, y);
                    let handle_hot = !shielded
                        && !scene.page_readonly
                        && hovered
                            .as_deref()
                            .and_then(|block_id| scene.layout.block(block_id))
                            .and_then(|block| {
                                drag_handle_rect(
                                    block,
                                    scene.geometry.column_x,
                                    scene.window.0,
                                    scene.direction,
                                )
                            })
                            .is_some_and(|handle| handle.contains(world_x, world_y));
                    if hovered != self.hovered || handle_hot != self.handle_hot {
                        self.hovered = hovered;
                        self.set_handle_hot(handle_hot, now_ms);
                        effects.redraw = true;
                    }
                }
            }
            OverlayEvent::PointerUp => {
                if self.marquee.take().is_some() {
                    effects.redraw = true;
                }
                if let Some(drag) = self.drag.take() {
                    self.drop_indicator_motion = None;
                    if !drag.moved
                        && let Some(anchor) = drag.start_screen
                    {
                        if drag.menu_was_open_for_self
                            || self
                                .block_menu()
                                .is_some_and(|m| m.block_id == drag.block_id)
                        {
                            self.close_block_menu(now_ms);
                        } else {
                            let (can_up, can_down) = scene
                                .and_then(|s| s.snapshot.root.as_ref())
                                .and_then(|root| find_parent(root, &drag.block_id))
                                .map_or((false, false), |(parent, idx)| {
                                    let next_unit =
                                        blocksuite_playground_doc::read::slot_after_collapsed_heading(
                                            parent, idx,
                                        );
                                    (idx > 0, next_unit < parent.children.len())
                                });
                            let handle_screen_rect = scene.and_then(|s| {
                                let block = s.layout.block(&drag.block_id)?;
                                let world = drag_handle_rect(
                                    block,
                                    s.geometry.column_x,
                                    s.window.0,
                                    s.direction,
                                )?;
                                Some(s.world_to_screen(&world))
                            });
                            effects.select_block = Some(drag.block_id.clone());
                            self.open_block_menu(drag.block_id, anchor, can_up, can_down, now_ms);
                            if let Some(menu) = self.block_menu_mut() {
                                menu.handle_screen_rect = handle_screen_rect;
                            }
                        }
                    } else if let Some(slot) = drag.slot {
                        let noop = scene
                            .and_then(|s| s.snapshot.root.as_ref())
                            .is_some_and(|root| slot.is_noop_for(root, &drag.dragged_ids));
                        if !noop {
                            effects.edits.push(DocEdit::ReorderMany {
                                parent_id: slot.parent_id,
                                child_ids: drag.dragged_ids,
                                insert_index: slot.insert_index,
                            });
                        }
                    }
                    effects.redraw = true;
                }
            }
            OverlayEvent::OpenSlashMenu {
                block_id,
                utf16_offset,
                anchor,
            } => {
                let Some(scene) = scene else {
                    return effects;
                };
                if scene.layout.block(&block_id).is_none() {
                    return effects;
                }
                let anchor_world = anchor.map(|anchor| {
                    let (x, y) = scene.screen_to_world(anchor.x, anchor.y);
                    FlowRect::new(x, y, anchor.w, anchor.h)
                });
                let utf16_offset = utf16_offset.min(text_len(scene, &block_id));
                self.open_slash(block_id, utf16_offset, anchor_world, false, now_ms);
                if let Some(menu) = self.open_slash_mut() {
                    menu.context.flatten_submenus = scene.form_factor.is_touch_form_factor();
                }
                effects.slash_preview_timer = true;
                effects.redraw = true;
            }
            OverlayEvent::SetSlashQuery { query, in_document } => {
                if self.set_slash_query(query, in_document) {
                    if let Some(menu) = self.open_slash_mut() {
                        menu.hover_since_ms = now_ms;
                    }
                    effects.slash_preview_timer = true;
                    effects.redraw = true;
                }
            }
            OverlayEvent::CloseSlashMenu => {
                effects.redraw = self.close_slash(now_ms);
            }
            OverlayEvent::SlashHover(index) => self.slash_hover(index, now_ms, &mut effects),
            OverlayEvent::SlashExecute(index) => {
                self.execute_slash(Some(index), now_ms, &mut effects);
            }
            OverlayEvent::SlashSubmenuHover(index) => {
                self.slash_submenu_hover(index, now_ms, &mut effects);
            }
            OverlayEvent::SlashSubmenuExecute(index) => {
                self.execute_slash_submenu(Some(index), now_ms, &mut effects);
            }
            OverlayEvent::SlashScroll(delta) => {
                if let Some(menu) = self.open_slash_mut() {
                    // Clamped to the list when the menu is laid out.
                    menu.scroll = (menu.scroll - delta).max(0.0);
                    effects.redraw = true;
                }
            }
            // The selection is the editor's; the view sets it there.
            OverlayEvent::SetSelection(_) => {}
            OverlayEvent::Format(action) => self.format(action, &mut effects),
            OverlayEvent::FormatTurnInto(command) => {
                self.close_toolbar_submenu();
                effects.edits.push(DocEdit::TurnInto(command));
                effects.redraw = true;
            }
            OverlayEvent::FormatTextColor(color) => {
                self.close_toolbar_submenu();
                effects.edits.push(DocEdit::ColorMark {
                    key: "color",
                    value: color.fg_css_var(),
                });
                effects.redraw = true;
            }
            OverlayEvent::FormatBgColor(color) => {
                self.close_toolbar_submenu();
                effects.edits.push(DocEdit::ColorMark {
                    key: "background",
                    value: color.bg_css_var(),
                });
                effects.redraw = true;
            }
            OverlayEvent::FormatMore(action) => {
                self.close_toolbar_submenu();
                effects.edits.push(DocEdit::FormatMore(action));
                effects.redraw = true;
            }
            OverlayEvent::FocusLinkField(field) => {
                effects.redraw = self.focus_link_field(field);
            }
            OverlayEvent::LinkApply => self.apply_link(false, &mut effects),
            OverlayEvent::LinkRemove => self.apply_link(true, &mut effects),
            OverlayEvent::Paste(text) => effects.redraw = self.link_insert(&text),
            OverlayEvent::ToggleChecked(block_id) => {
                if let Some(scene) = scene
                    && let Some(BlockContent::List { checked, .. }) =
                        scene.snapshot.block(&block_id).map(|node| &node.content)
                {
                    if !*checked {
                        self.todo_pulses.insert(
                            block_id.clone(),
                            Motion::new(0.0, 1.0, MotionCurve::Linear, now_ms, TODO_PULSE_MS),
                        );
                    } else {
                        self.todo_pulses.remove(&block_id);
                    }
                    effects.edits.push(DocEdit::SetProp {
                        block_id,
                        key: "prop:checked",
                        value: if *checked { Any::False } else { Any::True },
                    });
                    effects.redraw = true;
                }
            }
            OverlayEvent::ToggleCollapsed(block_id) => {
                let Some(scene) = scene else {
                    return effects;
                };
                let Some(node) = scene.snapshot.block(&block_id) else {
                    return effects;
                };
                let is_local_paragraph = matches!(
                    node.content,
                    BlockContent::Paragraph {
                        kind: blocksuite_playground_doc::schema::ParagraphType::Text
                            | blocksuite_playground_doc::schema::ParagraphType::Quote,
                        ..
                    }
                );
                if is_local_paragraph {
                    // Non-heading Paragraph/Quote collapse is stored strictly in local view state
                    // (zero CRDT `prop:collapsed` writeback) to prevent Web collaborative ping-pong.
                    if node.children.is_empty() {
                        return effects;
                    }
                    let collapsed = scene.local_collapsed.contains(&block_id);
                    let rest = |c: bool| if c { 0.0 } else { 1.0 };
                    let from = self
                        .chevrons
                        .get(&block_id)
                        .map_or(rest(collapsed), |motion| motion.value_at(now_ms));
                    self.chevrons.insert(
                        block_id.clone(),
                        EaseOut::new(from, rest(!collapsed), now_ms),
                    );
                    effects.toggle_local_collapse = Some(block_id);
                    effects.redraw = true;
                    return effects;
                }
                // A toggle without children shows no state to turn between.
                let (collapsed, animated) = match &node.content {
                    BlockContent::List { collapsed, .. } => (*collapsed, !node.children.is_empty()),
                    BlockContent::Paragraph { collapsed, .. } => (*collapsed, true),
                    _ => return effects,
                };
                if animated {
                    let rest = |collapsed: bool| if collapsed { 0.0 } else { 1.0 };
                    let from = self
                        .chevrons
                        .get(&block_id)
                        .map_or(rest(collapsed), |motion| motion.value_at(now_ms));
                    self.chevrons.insert(
                        block_id.clone(),
                        EaseOut::new(from, rest(!collapsed), now_ms),
                    );
                }
                effects.edits.push(DocEdit::SetProp {
                    block_id,
                    key: "prop:collapsed",
                    value: if collapsed { Any::False } else { Any::True },
                });
            }
            OverlayEvent::CopyCode(block_id) => {
                if let Some(scene) = scene
                    && let Some(BlockContent::Code { text, .. }) =
                        scene.snapshot.block(&block_id).map(|node| &node.content)
                {
                    self.copied_generation += 1;
                    self.copied = Some((block_id, self.copied_generation));
                    effects.clipboard = Some(text.clone());
                    effects.copied_timer = Some(self.copied_generation);
                    effects.redraw = true;
                }
            }
            OverlayEvent::ToggleCodeWrap(block_id) => {
                super::helpers::push_toggle_code_wrap(block_id, scene, &mut effects);
            }
            OverlayEvent::SetCodeLanguage { block_id, language } => {
                self.close_code_lang_picker(now_ms);
                effects.edits.push(DocEdit::SetProp {
                    block_id,
                    key: "prop:language",
                    value: super::helpers::normalize_code_language(&language),
                });
                effects.redraw = true;
            }
            OverlayEvent::OpenCodeLangPicker(_)
            | OverlayEvent::CodeLangPickerScroll(_)
            | OverlayEvent::CloseCodeLangPicker
            | OverlayEvent::ToggleCodeLineNumber(_)
            | OverlayEvent::ToggleCodeCollapsed(_)
            | OverlayEvent::OpenImageLightbox(_)
            | OverlayEvent::ImageLightboxZoom(_)
            | OverlayEvent::ImageLightboxPan { .. }
            | OverlayEvent::CloseImageLightbox
            | OverlayEvent::CalloutAction { .. }
            | OverlayEvent::CloseCalloutIconPicker => {
                self.handle_code_and_media_event(&event, scene, now_ms, &mut effects);
            }
            OverlayEvent::ToggleCodePreview(_) | OverlayEvent::ExternalEmbedInteract { .. } => {}
            OverlayEvent::DragStart(block_id) => {
                self.start_drag(block_id, Vec::new(), now_ms);
                effects.redraw = true;
            }
            OverlayEvent::DragHandlePress { block_id, anchor } => {
                self.start_drag_with_anchor(block_id, Vec::new(), Some(anchor), now_ms);
                effects.redraw = true;
            }
            OverlayEvent::AddBlockBelow(block_id) => {
                self.close_block_menu(now_ms);
                effects
                    .edits
                    .push(DocEdit::InsertParagraphBelow { block_id });
                effects.redraw = true;
            }
            OverlayEvent::MarqueeStart { x, y } => {
                if let Some(scene) = scene {
                    self.handle_marquee_start(scene, x, y, now_ms, &mut effects);
                }
            }
            OverlayEvent::BlockMenuToggleTurnInto => {
                if let Some(menu) = self.block_menu_mut() {
                    menu.turn_into_open = !menu.turn_into_open;
                    effects.redraw = true;
                }
            }
            OverlayEvent::CloseBlockMenu => {
                effects.redraw = self.close_block_menu(now_ms);
            }
            OverlayEvent::BlockMenuAction { block_id, action } => {
                self.close_block_menu(now_ms);
                effects.block_menu_action = Some((block_id, action));
                effects.redraw = true;
            }
            OverlayEvent::OpenEquationEditor { target, initial } => {
                self.open_equation_editor(target, initial, now_ms);
                effects.redraw = true;
            }
            OverlayEvent::EquationApply => self.apply_equation(now_ms, &mut effects),
            OverlayEvent::EquationClick { x, y, shift } => {
                if let Some(editor) = self.equation_editor_mut()
                    && editor.click_at(x, y, shift)
                {
                    effects.redraw = true;
                }
            }
            OverlayEvent::CloseEquationEditor => {
                if self.close_equation_editor_at(now_ms) {
                    effects.redraw = true;
                }
            }
            OverlayEvent::OpenBookmarkPrompt { block_id } => {
                self.open_bookmark_prompt(block_id.clone(), now_ms);
                effects.redraw = true;
            }
            OverlayEvent::OpenCaptionPrompt { block_id } => {
                self.open_caption_for_block(block_id, scene, now_ms);
                effects.redraw = true;
            }
            OverlayEvent::BookmarkApply => self.apply_bookmark(now_ms, &mut effects),
            OverlayEvent::CloseBookmarkPrompt => {
                if self.close_bookmark_prompt_at(now_ms) {
                    effects.redraw = true;
                }
            }
            OverlayEvent::KeyboardToolbarScroll(delta_x) => {
                if let Some(s) = scene
                    && self.scroll_keyboard_toolbar_strip(s, delta_x)
                {
                    effects.redraw = true;
                }
            }
            OverlayEvent::KeyboardToolbarPanelScroll(delta_y) => {
                if let Some(s) = scene
                    && self.scroll_active_keyboard_tool_panel(s, delta_y)
                {
                    effects.redraw = true;
                }
            }
            OverlayEvent::LinkedDocScroll(delta) => {
                if let Some(menu) = self.linked_doc_menu_mut() {
                    menu.scroll = (menu.scroll - delta).max(0.0);
                    effects.redraw = true;
                }
            }
            OverlayEvent::CloseLinkPopup => {
                effects.redraw = self.close_link_popup(now_ms);
            }
            OverlayEvent::CloseContextMenu => {
                effects.redraw = self.close_context_menu(now_ms);
            }
            OverlayEvent::OpenLinkedDocMenu { .. }
            | OverlayEvent::SetLinkedDocQuery(_)
            | OverlayEvent::LinkedDocHover(_)
            | OverlayEvent::LinkedDocSelect(_)
            | OverlayEvent::LinkedDocExpandMore
            | OverlayEvent::CloseLinkedDocMenu
            | OverlayEvent::CreateLinkedDoc { .. }
            | OverlayEvent::LinkPopupAction(_)
            | OverlayEvent::KeyboardToolbar(_)
            | OverlayEvent::InsertImageBytes { .. }
            | OverlayEvent::InsertAttachmentBytes { .. }
            | OverlayEvent::SelectImageBlock(_)
            | OverlayEvent::SelectBlock(_)
            | OverlayEvent::OpenBookmarkUrl(_)
            | OverlayEvent::BookmarkToolbarAction { .. }
            | OverlayEvent::ImageResizeStart { .. }
            | OverlayEvent::ImageToolbarAction { .. }
            | OverlayEvent::FocusTableCell { .. }
            | OverlayEvent::TableCellMouseDown { .. }
            | OverlayEvent::AttachmentPdfPage { .. }
            | OverlayEvent::SelectAttachmentBlock(_)
            | OverlayEvent::AttachmentToolbarAction { .. }
            | OverlayEvent::PdfViewer(_)
            | OverlayEvent::OpenEmbedDoc { .. }
            | OverlayEvent::JumpToSurfaceRef { .. }
            | OverlayEvent::LongPressWord { .. }
            | OverlayEvent::OpenContextMenu { .. }
            | OverlayEvent::ContextMenuAction(_) => {}
        }
        effects
    }

    /// A key went down in the editor. The link field, while open, takes every key but the
    /// ones that type text, which reach it through the input handler; the slash menu takes
    /// its navigation keys, and the filter keys as well when the filter is its own rather
    /// than text in the document. `secondary` is the platform's command modifier.
    pub fn key_down(
        &mut self,
        keystroke: &Keystroke,
        secondary: bool,
        now_ms: f64,
    ) -> OverlayEffects {
        let mut effects = OverlayEffects::default();
        let key = keystroke.key.as_str();
        let shift = keystroke.modifiers.shift;

        if key == "escape" {
            let cancelled_drag = self.drag.take().is_some();
            let cancelled_marquee = self.marquee.take();
            if cancelled_drag || cancelled_marquee.is_some() {
                self.drop_indicator_motion = None;
                if cancelled_marquee.is_some_and(|m| m.active) {
                    effects.set_block_selection = Some(Vec::new());
                }
                effects.handled = true;
                effects.redraw = true;
                return effects;
            }
        }

        if let Some((close, action)) = self
            .block_menu
            .as_mut()
            .and_then(|menu| menu.handle_key(key))
        {
            if close {
                self.close_block_menu(now_ms);
            }
            effects.block_menu_action = action;
            effects.handled = true;
            effects.redraw = true;
            return effects;
        }

        if let Some((close, action)) = self
            .context_menu
            .as_mut()
            .and_then(|menu| menu.handle_key(key))
        {
            if close {
                self.close_context_menu(now_ms);
            }
            effects.context_menu_action = action;
            effects.handled = true;
            effects.redraw = true;
            return effects;
        }

        if self.image_lightbox().is_some() {
            match key {
                "escape" => effects.redraw = self.close_image_lightbox(now_ms),
                "+" | "=" => effects.redraw = self.set_image_lightbox_zoom(0.25),
                "-" | "_" => effects.redraw = self.set_image_lightbox_zoom(-0.25),
                "0" => effects.redraw = self.set_image_lightbox_zoom(0.0),
                _ => {}
            }
            effects.handled = true;
            return effects;
        }
        if key == "escape" && self.close_callout_icon_picker() {
            effects.handled = true;
            effects.redraw = true;
            return effects;
        }
        if self.code_lang_picker().is_some()
            && self.handle_code_lang_picker_key(key, now_ms, &mut effects)
        {
            return effects;
        }
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ActiveFieldKind {
            Equation,
            Bookmark,
            CodeLang,
            Link,
        }
        let active_kind = if self.equation_editor().is_some() {
            Some(ActiveFieldKind::Equation)
        } else if self.bookmark_prompt().is_some() {
            Some(ActiveFieldKind::Bookmark)
        } else if self.code_lang_picker().is_some() {
            Some(ActiveFieldKind::CodeLang)
        } else if self.link_field().is_some() {
            Some(ActiveFieldKind::Link)
        } else {
            None
        };
        if let Some(field_kind) = active_kind {
            if self.active_text_field().is_some_and(LinkBar::composing) {
                if key == "escape"
                    && let Some(field) = self.active_text_field_mut()
                {
                    field.mark(None, "", None);
                    effects.handled = true;
                    effects.redraw = true;
                }
                return effects;
            }
            effects.handled = true;
            effects.redraw = true;
            match key {
                "enter" => match field_kind {
                    ActiveFieldKind::Equation => {
                        if shift {
                            if let Some(field) = self.active_text_field_mut() {
                                field.replace(None, "\n");
                            }
                        } else {
                            self.apply_equation(now_ms, &mut effects);
                        }
                    }
                    ActiveFieldKind::Bookmark => self.apply_bookmark(now_ms, &mut effects),
                    ActiveFieldKind::CodeLang => {}
                    ActiveFieldKind::Link => self.apply_link(false, &mut effects),
                },
                "tab" if field_kind == ActiveFieldKind::Link && !secondary => {
                    let next = if self
                        .open_toolbar()
                        .is_some_and(|t| t.active_link_field == LinkEditField::Text)
                    {
                        LinkEditField::Url
                    } else {
                        LinkEditField::Text
                    };
                    self.focus_link_field(next);
                }
                "up" | "down" if field_kind == ActiveFieldKind::Equation && !secondary => {
                    if let Some(editor) = self.equation_editor_mut() {
                        editor.move_vertical_line(key == "down", shift);
                    }
                }
                "escape" => match field_kind {
                    ActiveFieldKind::Equation => {
                        let _ = self.close_equation_editor_at(now_ms);
                    }
                    ActiveFieldKind::Bookmark => {
                        let _ = self.close_bookmark_prompt_at(now_ms);
                    }
                    ActiveFieldKind::CodeLang => {
                        let _ = self.close_code_lang_picker(now_ms);
                    }
                    ActiveFieldKind::Link => self.close_link_field(),
                },
                "v" if secondary => effects.paste = true,
                "c" | "x" if secondary => {
                    if let Some(field) = self.active_text_field_mut()
                        && !field.input.selection.is_empty()
                    {
                        effects.clipboard = Some(field.selected_text().to_string());
                        if key == "x" {
                            field.replace(None, "");
                        }
                    }
                }
                _ => {
                    if let Some(field) = self.active_text_field_mut()
                        && !field.key(key, shift, secondary)
                        && typed_text(keystroke, secondary).is_some()
                    {
                        effects.handled = false;
                        effects.redraw = false;
                    }
                }
            }
            return effects;
        }

        if key == "escape" && self.close_toolbar_submenu() {
            effects.handled = true;
            effects.redraw = true;
            return effects;
        }

        if key == "escape" && self.close_link_popup(now_ms) {
            effects.handled = true;
            effects.redraw = true;
            return effects;
        }

        self.slash_key_down(keystroke, secondary, now_ms, &mut effects);
        if !effects.handled && self.hovered.is_some() && typed_text(keystroke, secondary).is_some()
        {
            self.hide_hover();
            effects.redraw = true;
        }
        effects
    }
}
