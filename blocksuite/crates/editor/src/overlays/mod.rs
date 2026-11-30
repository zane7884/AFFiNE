//! Screen-space overlays and interactive block controls of the Page view (`Overlays`).
//!
//! State transitions are pure functions of `OverlayScene` and scheduler time `now_ms`,
//! emitting `OverlayEffects` (single-undo-step `DocEdit`s, clipboard writes, and timers).
//! Popovers mount at `>= 0.01` opacity while opening and drop listeners while fading out.

mod attachment_toolbar;
mod block_menu;
mod bookmark_prompt;
mod bookmark_toolbar;
mod callout_bar;
mod code_lang_picker;
mod context_menu;
mod drag;
mod embed_url;
mod equation;
mod helpers;
mod image_lightbox;
mod image_toolbar;
mod keyboard_toolbar;
mod link_popup;
mod motion;
mod paint_linked_doc;
mod paint_page;
mod paint_popovers;
mod paint_slash;
mod paint_toolbar;
mod pdf_viewer;
mod scrollbar;
mod slash;
mod slash_items;
mod slash_preview;
mod state;
mod table_cell;
mod toolbar;
mod transform;

pub use attachment_toolbar::AttachmentToolbarAction;
pub use block_menu::{BLOCK_MENU_WIDTH, BlockMenuAction, BlockMenuState};
pub use bookmark_prompt::{BookmarkPrompt, BookmarkPromptKind};
pub use bookmark_toolbar::{BookmarkCardStyle, BookmarkToolbarAction};
pub use callout_bar::{CALLOUT_BG_COLORS, CALLOUT_ICON_PRESETS, CalloutAction};
pub use code_lang_picker::{
    CODE_LANGUAGES, CodeLangPicker, display_code_language, filter_code_languages,
};
pub use context_menu::{
    CONTEXT_MENU_PADDING, CONTEXT_MENU_RADIUS, CONTEXT_MENU_ROW_HEIGHT, CONTEXT_MENU_WIDTH,
    CONTEXT_TOAST_MS, ContextMenuAction, ContextMenuState, ContextToast, TOAST_MOTION_MS,
    place_context_menu,
};
pub use drag::{
    ADD_BLOCK_BUTTON_GAP, ADD_BLOCK_BUTTON_SIZE, DATABASE_HEADER_HOVER_HEIGHT,
    DRAG_START_THRESHOLD_PX, DROP_INDICATOR_MOTION_MS, EDGE_AUTO_SCROLL_MAX_DELTA_PX,
    EDGE_AUTO_SCROLL_SPEED, EDGE_AUTO_SCROLL_THRESHOLD_PX, HANDLE_STRETCH_MS,
    MARQUEE_START_THRESHOLD_PX, TreeDropTarget, can_accept_nested_child,
    covering_collapsed_headings_for_slot, edge_auto_scroll_delta, is_valid_reparent_target,
    resolve_marquee_selection, resolve_tree_drop_target,
};
use drag::{BlockDrag, DropIndicatorMotion, PageMarquee};
pub use embed_url::{card_embed_kind_for_url, embed_view_kind_for_url};
pub use equation::{EquationEditor, EquationTarget};
use helpers::typed_text;
pub use image_lightbox::ImageLightboxState;
pub use image_toolbar::{ImageResizeSide, ImageToolbarAction};
pub use keyboard_toolbar::{
    DEFAULT_KEYBOARD_TOOLBAR_ITEMS, HighlightColor, KEYBOARD_TOOL_PANEL_HEIGHT,
    KEYBOARD_TOOLBAR_BUTTON, KEYBOARD_TOOLBAR_HEIGHT, KeyboardToolbarAction,
    KeyboardToolbarCapabilities, KeyboardToolbarDateKind, KeyboardToolbarLevel,
    KeyboardToolbarPanel, KeyboardToolbarState, MORE_TOOL_PANEL_GROUPS, TEXT_SUB_TOOLBAR_ITEMS,
    TURN_INTO_PANEL_ITEMS, ToolPanelGroupSpec, ToolbarActionSpec, ToolbarItemSpec,
    is_flavour_supported,
};
pub use link_popup::{
    LINK_HOVER_DELAY_MS, LinkPopupAction, LinkPopupState, LinkPopupTarget, domain_preview,
};
pub use motion::{EaseOut, Presence, ease_out_cubic};
pub use paint_linked_doc::{
    LinkedDocJournalItem, LinkedDocMenuState, LinkedDocRowKind, linked_doc_journal_entries,
};
pub use paint_page::{
    block_selection_visual_rects, block_text, bounding_rect, find_parent, shared_alignment,
};
pub use paint_popovers::{PlacedPopover, Placement, PopoverSide, place_popover};
pub use pdf_viewer::{
    PDF_THUMBNAIL_GAP, PDF_THUMBNAIL_PANEL_WIDTH, PDF_THUMBNAIL_WIDTH, PDF_VIEWER_LIST_PADDING,
    PDF_VIEWER_PAGE_GAP, PdfPageSlot, PdfViewerEvent, PdfViewerLayout, PdfViewerState,
    PdfViewerStatus, compute_pdf_thumbnail_layout, compute_pdf_viewer_layout,
    current_page_for_scroll, fit_pdf_page_contain, scroll_y_for_page, visible_page_range,
};
pub use scrollbar::{
    SCROLLBAR_EDGE_INSET, SCROLLBAR_HIT_WIDTH, SCROLLBAR_MIN_THUMB, SCROLLBAR_VERTICAL_INSET,
    SCROLLBAR_WIDTH, ScrollbarDrag, ScrollbarMetrics, build_page_scrollbar,
};
pub use slash::{
    FORMAT_TURN_INTO_IDS, OTHER_HEADINGS_SUBMENU_ID, SLASH_ITEMS, SLASH_PREVIEW_DELAY_MS,
    SlashCommand, SlashContext, SlashEmbedKind, SlashEntry, SlashItem, SlashMenu, SlashRow,
    filter_slash_items, filter_slash_items_for, filter_slash_items_in_context,
    filter_slash_items_with_caps, slash_entries_for, slash_entries_in_context,
    slash_entries_with_caps, slash_item_by_id, slash_item_const, slash_rows,
    slash_rows_for_entries, slash_rows_for_query, slash_submenu_items,
};
pub use table_cell::{InlineTableCell, TableAxisMenu, TableCellDragMode, TableColResizeDrag};
pub use toolbar::LinkBar;
pub use toolbar::{
    ActiveSelection, FormatAction, FormatMoreAction, LinkEditField, MarkState, SelectionFormat,
    ToolbarSubmenu, marks_in_range, normalize_url,
};
pub use transform::OverlayScreenTransform;

pub(crate) use paint_page::align_glyph;
use paint_page::{
    caret_world_rect, drag_handle_rect, emit, hover_block, icon, icon_rotated, place, text_len,
};
use toolbar::{FormatToolbar, utf16_to_byte};

use std::collections::{BTreeSet, HashMap};

use blocksuite_playground_doc::read::{PageSnapshot, TextAlign as BlockAlign};
use ui::{Context, Motion, MotionCurve, Window};

/// Host callbacks required by [`Overlays`] page-layer and popover builders.
pub trait OverlayHost: 'static + Sized {
    fn dispatch_overlay(
        &mut self,
        event: OverlayEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}
use y_octo::Any;

use crate::{
    TOPBAR_HEIGHT,
    block_flow::{FlowLayout, FlowRect, PageGeometry, PageViewport},
    editor_session::DocumentSelection,
};

/// Duration of every overlay transition.
pub const OVERLAY_MOTION_MS: f64 = 150.0;
/// Duration of the to-do checkbox 6-dot radial pulse feedback in milliseconds.
pub const TODO_PULSE_MS: f64 = 600.0;
/// How long a code block's copy button reads `Copied`.
pub const COPIED_MS: u64 = 1_500;

/// Gap between a popover and the text it is anchored to.
pub const POPOVER_GAP: f32 = 8.0;
/// Closest a popover comes to the edges of its viewport.
pub const POPOVER_EDGE_MARGIN: f32 = 8.0;

/// Width of the slash menu on viewports that have room for it.
pub const SLASH_MENU_WIDTH: f32 = 280.0;
/// Maximum outer height of the slash menu container before internal scrolling kicks in.
pub const SLASH_MENU_MAX_HEIGHT: f32 = 390.0;
/// Tallest the slash menu's list grows before it scrolls (390 px container minus 8 px padding).
pub const SLASH_LIST_MAX_HEIGHT: f32 = 382.0;
/// Corner radius of the slash menu, as in BlockSuite. The menu has no border; its shadow
/// lifts it off the page.
pub const SLASH_MENU_RADIUS: f32 = 8.0;
/// Padding between the slash menu's edge and its rows. BlockSuite pads `8px 4px 8px 8px`;
/// 4 px all around keeps the 4 px row radius concentric with the menu's 8 px.
pub const SLASH_MENU_PADDING: f32 = 4.0;
/// Height of an item row: its 28 px icon box alongside title and description subtitle.
pub const SLASH_ITEM_HEIGHT: f32 = 44.0;
/// Side of the bordered box around an item's icon.
pub(super) const SLASH_ICON_BOX: f32 = 28.0;
/// Gap between an item's icon box and its title.
pub(super) const SLASH_ICON_GAP: f32 = 10.0;
pub(super) const SLASH_HEADER_HEIGHT: f32 = 28.0;
pub(super) const SLASH_GROUP_GAP: f32 = 4.0;
pub(super) const SLASH_QUERY_HEIGHT: f32 = 28.0;
pub(super) const SLASH_SCROLL_GUTTER: f32 = 6.0;

/// Side of a formatting toolbar button.
pub const TOOLBAR_BUTTON: f32 = 28.0;
/// Corner radius of the formatting toolbar.
pub const TOOLBAR_RADIUS: f32 = 8.0;
/// Padding between the toolbar's edge and its buttons.
pub const TOOLBAR_PADDING: f32 = 4.0;
pub(super) const TOOLBAR_GAP: f32 = 2.0;
pub(super) const TOOLBAR_ROW_GAP: f32 = 4.0;
/// Space on either side of the line between the mark buttons and the alignment buttons.
pub(super) const TOOLBAR_SEPARATOR_MARGIN: f32 = 8.0;
pub(super) const LINK_APPLY_WIDTH: f32 = 52.0;
pub(super) const LINK_REMOVE_WIDTH: f32 = 64.0;
pub(super) const LINK_GAP: f32 = 4.0;
pub(super) const POPOVER_BORDER: f32 = 1.0;

/// Side of the gutter drag handle's hit target.
pub const DRAG_HANDLE_SIZE: f32 = 24.0;
/// The Page-mode handle at rest: BlockSuite's 4 × 12 px upright grabber bar.
pub(super) const DRAG_GRABBER_WIDTH: f32 = 4.0;
/// The Page-mode handle under the pointer or in a drag: narrows to a 2 × 12 px vertical bar
/// (the 2 × 3 six-dot pill is reserved for Edgeless `gfx` drag handles).
pub(super) const DRAG_GRABBER_HOT_WIDTH: f32 = 2.0;
pub(super) const DRAG_GRABBER_HEIGHT: f32 = 12.0;
/// Closest the drag handle comes to the left window edge.
pub const DRAG_HANDLE_MIN_X: f32 = 4.0;
/// Thickness of the drop indicator line (aligned with BlockSuite `3px`).
pub const DROP_INDICATOR_THICKNESS: f32 = 3.0;
/// Side of the hit target of a to-do box, a toggle chevron and a heading chevron.
pub const CONTROL_HIT_SIZE: f32 = 24.0;
pub(super) const COPY_BUTTON_SIZE: f32 = 28.0;
pub(super) const COPY_BUTTON_INSET: f32 = 4.0;
/// A pointer this close to a block's row still counts as hovering it.
pub(super) const HOVER_SLACK: f32 = 9.0;

/// A document edit an overlay asks the view for. The view carries each out through the
/// editor's document session as one undo step.
#[derive(Clone, Debug, PartialEq)]
pub enum DocEdit {
    SetProp {
        block_id: String,
        key: &'static str,
        value: Any,
    },
    /// Reorder one or more blocks as one atomic undo step before `insert_index` in `parent_id`.
    ReorderMany {
        parent_id: String,
        child_ids: Vec<String>,
        insert_index: usize,
    },
    /// Insert an empty sibling paragraph below `block_id` (after a collapsed heading section).
    InsertParagraphBelow { block_id: String },
    Slash {
        block_id: String,
        command: SlashCommand,
        /// Whether the command was typed into the block after a `/`, which goes first.
        typed: bool,
    },
    /// Toggle an inline mark over the text selection.
    Mark(&'static str),
    /// Convert the selected block(s) via desktop `FormatToolbar`'s `Turn into ▾` dropdown.
    TurnInto(SlashCommand),
    /// Set or clear a rich-text `color` or `background` highlight mark over the selection.
    ColorMark {
        key: &'static str,
        value: Option<&'static str>,
    },
    /// Align the selected blocks.
    Align(BlockAlign),
    /// Link the text selection to a URL, or clear its link, optionally updating display text.
    Link {
        url: Option<String>,
        /// When editing an existing uniform link, preserves peer edits outside sub-ranges still
        /// matching `expected_prev_url`.
        expected_prev_url: Option<String>,
        /// Original selected text when the dual-field `Text` + `Link` editor opened, used to
        /// abort stale display-text replacement if a peer modified or partially unlinked the span.
        expected_prev_text: Option<String>,
        /// Optional updated display text from the dual-field `Text` + `Link` editor.
        display_text: Option<String>,
    },
    /// Convert the current text selection into an inline LaTeX equation and open `EquationEditor`.
    InlineEquationFromSelection,
    /// Create a linked document from the current text selection and replace it with an `@reference`.
    CreateLinkedDocFromSelection,
    /// Execute a command from the desktop formatting toolbar's `More (...)` dropdown.
    FormatMore(FormatMoreAction),
    /// Commit a LaTeX equation string to a block or inline target.
    Equation {
        target: EquationTarget,
        latex: String,
    },
    /// Insert a validated `affine:bookmark` block below `block_id`.
    Bookmark {
        block_id: String,
        url: String,
        remove_empty_block: bool,
    },
    /// Update `prop:caption` on `block_id` as one undo step.
    SetCaption { block_id: String, caption: String },
    /// Set or clear `prop:icon` (`IconData` Map `{"type":"emoji","unicode":...}` or `Null`) on a Callout.
    SetCalloutIcon { block_id: String, unicode: String },
    /// Update custom alias (`reference.title`) on an inline `@reference` chip as one undo step.
    SetReferenceAlias {
        block_id: String,
        utf16_offset: usize,
        page_id: String,
        alias: Option<String>,
    },
}

/// Something that happened to the overlays: input routed by the view, or a call of the
/// public API (`PlaygroundView::dispatch_overlay`). Pointer positions are in window space.
#[derive(Clone, Debug, PartialEq)]
pub enum OverlayEvent {
    PointerMoved {
        x: f32,
        y: f32,
        /// Whether the primary button is held.
        pressed: bool,
    },
    PointerUp,
    /// Open the slash menu for a block with a filter of its own. `anchor` is a
    /// screen-space rectangle to hang the menu from; the caret of `utf16_offset` when
    /// absent.
    OpenSlashMenu {
        block_id: String,
        utf16_offset: usize,
        anchor: Option<FlowRect>,
    },
    /// Replace the slash menu's filter. `in_document` says the filter is text typed into
    /// the block after its `/`.
    SetSlashQuery {
        query: String,
        in_document: bool,
    },
    CloseSlashMenu,
    SlashHover(usize),
    SlashExecute(usize),
    SlashSubmenuHover(usize),
    SlashSubmenuExecute(usize),
    SlashScroll(f32),
    /// Set or clear the editor's text selection.
    SetSelection(Option<ActiveSelection>),
    Format(FormatAction),
    /// Execute a block conversion from desktop `FormatToolbar`'s `Turn into ▾` dropdown.
    FormatTurnInto(SlashCommand),
    /// Apply or clear a foreground text color from desktop `FormatToolbar`'s `Highlight` palette.
    FormatTextColor(HighlightColor),
    /// Apply or clear a background highlight color from desktop `FormatToolbar`'s `Highlight` palette.
    FormatBgColor(HighlightColor),
    /// Execute a command from desktop `FormatToolbar`'s `More (...)` dropdown.
    FormatMore(FormatMoreAction),
    /// Focus either the `Text` or `Url` input inside the dual-field `LinkBar`.
    FocusLinkField(LinkEditField),
    LinkApply,
    LinkRemove,
    /// Text pasted into the link field.
    Paste(String),
    ToggleChecked(String),
    ToggleCollapsed(String),
    CopyCode(String),
    /// Toggle `prop:wrap` on an `affine:code` block as one undo step.
    ToggleCodeWrap(String),
    /// Cycle or update `prop:language` on an `affine:code` block as one undo step.
    SetCodeLanguage {
        block_id: String,
        language: String,
    },
    /// Open or toggle the searchable code-block language picker.
    OpenCodeLangPicker(String),
    /// Scroll the searchable code-block language picker list by `delta_rows`.
    CodeLangPickerScroll(isize),
    /// Dismiss the searchable code-block language picker.
    CloseCodeLangPicker,
    /// Toggle `prop:lineNumber` on an `affine:code` block as one undo step.
    ToggleCodeLineNumber(String),
    /// Toggle `prop:collapsed` (8-line fold) on an `affine:code` block as one undo step.
    ToggleCodeCollapsed(String),
    /// Select a single block into `block_selection` (e.g., first click on block LaTeX / Bookmark / Callout).
    SelectBlock(String),
    /// Open the fullscreen image Lightbox for `block_id`.
    OpenImageLightbox(String),
    /// Adjust image Lightbox zoom (`0.0` resets to `100%`).
    ImageLightboxZoom(f32),
    /// Pan the zoomed image inside the open Lightbox by `(dx, dy)` logical px.
    ImageLightboxPan {
        dx: f32,
        dy: f32,
    },
    /// Close the fullscreen image Lightbox.
    CloseImageLightbox,
    /// Open a Bookmark block's external URL.
    OpenBookmarkUrl(String),
    /// Execute a command from `overlay.bookmark_toolbar`.
    BookmarkToolbarAction {
        block_id: String,
        action: BookmarkToolbarAction,
    },
    /// Execute a command from `overlay.callout_toolbar` or `overlay.callout_icon_picker`.
    CalloutAction {
        block_id: String,
        action: CalloutAction,
    },
    /// Dismiss the Callout emoji/icon picker.
    CloseCalloutIconPicker,
    /// Toggle transient visual preview mode on a `mermaid`, `typst`, or `html` code block.
    ToggleCodePreview(String),
    /// Click or activate an external embed card (`Idle` -> `Selected` -> `Active`).
    ExternalEmbedInteract {
        block_id: String,
        activate: bool,
    },
    DragStart(String),
    /// Pointer press on the gutter drag handle: drag after threshold, or click to toggle block menu.
    DragHandlePress {
        block_id: String,
        anchor: (f32, f32),
    },
    /// Click on the `+` quick-insert button beside the drag handle.
    AddBlockBelow(String),
    /// Begin a Page-margin marquee selection (`PageDraggingArea`) at window coordinates `(x, y)`.
    MarqueeStart {
        x: f32,
        y: f32,
    },
    /// Toggle the `Turn into` submenu inside the open drag-handle block action menu.
    BlockMenuToggleTurnInto,
    /// Dismiss the drag-handle block action menu.
    CloseBlockMenu,
    /// Execute a command from the drag-handle block action menu.
    BlockMenuAction {
        block_id: String,
        action: BlockMenuAction,
    },
    /// Open the `@` linked-document picker with an initial query.
    OpenLinkedDocMenu {
        block_id: String,
        query: String,
    },
    /// Update the open `@` linked-document picker query.
    SetLinkedDocQuery(String),
    /// Hover a row in the open `@` linked-document picker (`0..items.len()` or `items.len()` for Create).
    LinkedDocHover(usize),
    /// Select a row in the open `@` linked-document picker (`0..items.len()` inserts existing doc chip;
    /// `items.len()` creates a new linked doc and inserts its chip).
    LinkedDocSelect(usize),
    /// Scroll the `@` linked-document picker list vertically by `delta` px.
    LinkedDocScroll(f32),
    /// Expand the `@` linked-document picker to load/show all remaining documents.
    LinkedDocExpandMore,
    /// Dismiss the `@` linked-document picker.
    CloseLinkedDocMenu,
    /// Dismiss the lightweight link / `@reference` capsule.
    CloseLinkPopup,
    /// Execute an action from the lightweight link / `@reference` capsule.
    LinkPopupAction(LinkPopupAction),
    /// Create a linked document (or convert a line to a linked doc) through the host directory
    /// and insert its `LinkedPage` inline reference chip into `block_id` as one undo step.
    CreateLinkedDoc {
        block_id: String,
        title: String,
        mode: crate::directory::EditorDocMode,
        intent_id: Option<String>,
    },
    /// Open the equation editor for a block or inline latex target.
    OpenEquationEditor {
        target: EquationTarget,
        initial: String,
    },
    /// Commit the equation editor's current LaTeX string.
    EquationApply,
    /// Click inside the multiline equation editor at window coordinates `(x, y)`.
    EquationClick {
        x: f32,
        y: f32,
        shift: bool,
    },
    /// Dismiss the equation editor without committing.
    CloseEquationEditor,
    /// Open the bookmark URL prompt anchored to `block_id`.
    OpenBookmarkPrompt {
        block_id: String,
    },
    /// Open the caption editor anchored to `block_id`.
    OpenCaptionPrompt {
        block_id: String,
    },
    /// Commit the bookmark URL or caption prompt (no-op if empty/invalid or unchanged).
    BookmarkApply,
    /// Dismiss the bookmark URL or caption prompt without mutating the document.
    CloseBookmarkPrompt,
    /// Select an `affine:image` block in Page mode.
    SelectImageBlock(String),
    /// Begin dragging an `affine:image` corner resize handle at window x `start_x`.
    ImageResizeStart {
        block_id: String,
        side: ImageResizeSide,
        start_x: f32,
    },
    /// Execute a command from the floating `overlay.image_toolbar`.
    ImageToolbarAction {
        block_id: String,
        action: ImageToolbarAction,
    },
    /// Insert a decoded image blob chosen from the host file picker as an `affine:image` block.
    InsertImageBytes {
        bytes: Vec<u8>,
        caption: String,
    },
    /// Insert an arbitrary attachment file blob under its content-addressed `sourceId`.
    InsertAttachmentBytes {
        name: String,
        mime_type: String,
        bytes: Vec<u8>,
    },
    /// Scroll the horizontal mobile keyboard toolbar strip by `delta_x` px.
    KeyboardToolbarScroll(f32),
    /// Scroll the active mobile keyboard tool panel (`+`, `Turn into`, or `Highlight`) by `delta_y` px.
    KeyboardToolbarPanelScroll(f32),
    /// Trigger one action button on the mobile bottom keyboard toolbar.
    KeyboardToolbar(KeyboardToolbarAction),
    /// Focus an `affine:table` cell in place for live `Y.Text` CRDT editing.
    FocusTableCell {
        block_id: String,
        row_id: String,
        column_id: String,
        screen_pos: Option<(f32, f32)>,
    },
    /// Pointer press on an `affine:table` cell (supports click, double/triple click, Shift+click, drag).
    TableCellMouseDown {
        block_id: String,
        row_id: String,
        column_id: String,
        screen_pos: (f32, f32),
        click_count: usize,
        shift: bool,
    },
    AttachmentPdfPage {
        block_id: String,
        delta: i32,
    },
    SelectAttachmentBlock(String),
    AttachmentToolbarAction {
        block_id: String,
        action: AttachmentToolbarAction,
    },
    PdfViewer(PdfViewerEvent),
    /// Open the target document of an `affine:embed-linked-doc` or `affine:embed-synced-doc` card.
    OpenEmbedDoc {
        page_id: String,
    },
    /// Switch to Edgeless mode and fit the camera to the `Frame` / `Group` referenced by an
    /// `affine:surface-ref` card.
    JumpToSurfaceRef {
        reference: String,
    },
    /// Touch long-press at window coordinates `(x, y)` to select the ICU word under the finger.
    LongPressWord {
        x: f32,
        y: f32,
    },
    /// Open the desktop right-click context menu at window coordinates `(x, y)`.
    OpenContextMenu {
        x: f32,
        y: f32,
    },
    /// Dismiss the desktop right-click context menu.
    CloseContextMenu,
    /// Execute a command from the desktop right-click context menu.
    ContextMenuAction(ContextMenuAction),
}

/// What the view has to do after an [`OverlayEvent`] or a key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayEffects {
    /// Edits to carry out, in order.
    pub edits: Vec<DocEdit>,
    /// Text to put on the clipboard.
    pub clipboard: Option<String>,
    /// Start a [`COPIED_MS`] timer on the scheduler clock and report its end with
    /// [`Overlays::copied_expired`] and this generation.
    pub copied_timer: Option<u64>,
    /// Read the clipboard into the link field.
    pub paste: bool,
    /// Desktop context-menu command triggered via keyboard (`Enter`).
    pub context_menu_action: Option<ContextMenuAction>,
    /// Drag-handle block menu command triggered via keyboard (`Enter`) or click.
    pub block_menu_action: Option<(String, BlockMenuAction)>,
    /// Block id to select into `block_selection` when the drag-handle block menu opens.
    pub select_block: Option<String>,
    /// Replace `block_selection` live during Page-margin marquee selection (`PageDraggingArea`).
    pub set_block_selection: Option<Vec<String>>,
    /// Local-only collapse toggle for non-heading `Paragraph`/`Quote` blocks (zero CRDT write).
    pub toggle_local_collapse: Option<String>,
    /// External embed insertion requested by the single-line URL prompt:
    /// `(block_id, kind, url, remove_empty_block)`.
    pub embed_insert: Option<(String, SlashEmbedKind, String, bool)>,
    /// Schedule a one-shot 800 ms wakeup so the Slash preview card opens without extra pointer moves.
    pub slash_preview_timer: bool,
    pub redraw: bool,
    /// Whether a key was consumed.
    pub handled: bool,
}

/// Everything the overlays read about the page for one event or frame.
#[derive(Clone, Copy)]
pub struct OverlayScene<'a> {
    pub snapshot: &'a PageSnapshot,
    pub layout: &'a FlowLayout,
    pub geometry: PageGeometry,
    /// Window size in logical pixels.
    pub window: (f32, f32),
    /// Bottom window inset (effective soft-keyboard / safe-area occlusion in logical px).
    pub bottom_inset: f32,
    /// Additional bottom height reserved by the docked mobile toolbar / context bar.
    pub bottom_toolbar_inset: f32,
    pub scroll_y: f32,
    /// Explicit layout direction supplied by the host shell.
    pub direction: ui::Direction,
    /// Explicit device form factor supplied by the host shell.
    pub form_factor: crate::block_flow::FormFactor,
    /// Code block currently holding the caret or included in whole-block selection.
    pub focused_code_block: Option<&'a str>,
    pub selected_image_block: Option<&'a str>,
    /// Single `affine:attachment` block currently selected in whole-block selection, if any.
    pub selected_attachment_block: Option<&'a str>,
    /// Single `affine:bookmark` block currently selected in whole-block selection, if any.
    pub selected_bookmark_block: Option<&'a str>,
    /// Single `affine:callout` block currently selected in whole-block selection, if any.
    pub selected_callout_block: Option<&'a str>,
    /// Single `affine:latex` block currently selected in whole-block selection, if any.
    pub selected_latex_block: Option<&'a str>,
    /// The editor's finished, formattable text selection, for frames.
    pub selection: Option<&'a SelectionFormat>,
    /// Optional camera-mapped transform when editing inside an Edgeless Note / EdgelessText.
    pub screen_transform: Option<OverlayScreenTransform>,
    /// Suppress the desktop floating format button row when native mobile selection UI owns the menu.
    pub suppress_floating_format_buttons: bool,
    /// Suppress block drag handles and mutations when the page is in read-only mode.
    pub page_readonly: bool,
    /// Non-heading `Paragraph`/`Quote` block ids currently collapsed in local view state only.
    pub local_collapsed: &'a BTreeSet<String>,
}

impl OverlayScene<'_> {
    /// The page viewport below the top bar.
    pub fn page_viewport(&self) -> PageViewport {
        PageViewport {
            column_x: self.geometry.column_x,
            height: (self.window.1 - TOPBAR_HEIGHT).max(0.0),
            scroll_y: self.scroll_y,
        }
    }

    /// Screen-space area popovers may cover: the window below the top bar and above any bottom inset.
    pub fn popover_viewport(&self) -> FlowRect {
        let bottom = self.bottom_inset.max(0.0) + self.bottom_toolbar_inset.max(0.0);
        FlowRect::new(
            0.0,
            TOPBAR_HEIGHT,
            self.window.0,
            (self.window.1 - TOPBAR_HEIGHT - bottom).max(0.0),
        )
    }

    pub(super) fn anchor_visible(&self, world: &FlowRect) -> bool {
        if self.screen_transform.is_some() {
            let s = self.world_to_screen(world);
            let v = self.popover_viewport();
            s.bottom() > v.y && s.y < v.bottom() && s.right() > v.x && s.x < v.right()
        } else {
            self.page_viewport().intersects(world)
        }
    }

    pub(super) fn world_to_screen(&self, rect: &FlowRect) -> FlowRect {
        if let Some(t) = self.screen_transform {
            t.rect_to_screen(rect)
        } else {
            rect.translated(self.geometry.column_x, TOPBAR_HEIGHT - self.scroll_y)
        }
    }

    pub(super) fn screen_to_world(&self, x: f32, y: f32) -> (f32, f32) {
        if let Some(t) = self.screen_transform {
            t.screen_to_local(x, y)
        } else {
            (
                x - self.geometry.column_x,
                y - TOPBAR_HEIGHT + self.scroll_y,
            )
        }
    }
}

/// Marks and alignment of one editor selection at one document revision.
pub(super) type FormatCache = (
    u64,
    DocumentSelection,
    Option<(MarkState, Option<BlockAlign>)>,
);

/// Overlay and block-control state of the Page view.
#[derive(Default)]
pub struct Overlays {
    pub(super) hovered: Option<String>,
    /// Whether the pointer is on the hovered block's drag handle itself.
    pub(super) handle_hot: bool,
    /// Smooth 250 ms grabber hover-stretch progress (`0.0` rest -> `1.0` stretched).
    pub(super) handle_stretch: Option<EaseOut>,
    pub(super) slash: Option<SlashMenu>,
    toolbar: Option<FormatToolbar>,
    drag: Option<BlockDrag>,
    /// Smooth 100 ms transition for the drop indicator line geometry.
    drop_indicator_motion: Option<DropIndicatorMotion>,
    /// Active Page-margin marquee selection (`PageDraggingArea`).
    marquee: Option<PageMarquee>,
    /// Last observed `scroll_y` to auto-hide the gutter drag handle on scroll.
    pub(super) last_scroll_y: Option<f32>,
    /// Chevrons in flight by block id: `0.0` collapsed to `1.0` expanded.
    pub(super) chevrons: HashMap<String, EaseOut>,
    /// Active to-do checkbox 2-phase radial burst animations by block id (linear `0.0 -> 1.0`).
    pub(super) todo_pulses: HashMap<String, Motion>,
    /// Sideways scroll of unwrapped code blocks by block id.
    pub(super) code_scroll: HashMap<String, f32>,
    /// Code block whose copy button reads `Copied`, with the generation of its timer.
    pub(super) copied: Option<(String, u64)>,
    pub(super) copied_generation: u64,
    pub(super) linked_doc: Option<LinkedDocMenuState>,
    pub(super) link_popup: Option<LinkPopupState>,
    pub(super) equation: Option<EquationEditor>,
    pub(super) bookmark: Option<BookmarkPrompt>,
    pub(super) code_lang_picker: Option<CodeLangPicker>,
    pub(super) image_lightbox: Option<ImageLightboxState>,
    pub(super) image_toolbar_rect: Option<FlowRect>,
    pub(super) attachment_toolbar_rect: Option<FlowRect>,
    pub(super) bookmark_toolbar_rect: Option<FlowRect>,
    pub(super) callout_toolbar_rect: Option<FlowRect>,
    pub(super) callout_icon_picker_block: Option<String>,
    pub(super) callout_icon_picker_rect: Option<FlowRect>,
    pub(super) keyboard_toolbar: KeyboardToolbarState,
    pub(super) context_menu: Option<ContextMenuState>,
    pub(super) block_menu: Option<BlockMenuState>,
    pub(super) context_toast: Option<ContextToast>,
    pub(super) context_toast_generation: u64,
    pub(super) database_readonly: bool,
    pub format_cache: Option<FormatCache>,
}

impl Overlays {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconcile popover state (formatting toolbar, slash/linked-doc fade-out) when editing
    /// inside an Edgeless Note or EdgelessText where `page_layer` is not invoked.
    pub fn reconcile_edgeless(
        &mut self,
        scene: &OverlayScene<'_>,
        now_ms: f64,
        window: &mut Window,
    ) {
        self.reconcile(scene, now_ms);
        if self.in_flight(now_ms) {
            window.request_animation_frame();
        }
    }
    /// Active `@` linked-document menu state, if open (not closing).
    pub fn linked_doc_menu(&self) -> Option<&LinkedDocMenuState> {
        self.linked_doc
            .as_ref()
            .filter(|menu| !menu.presence.closing)
    }

    /// Mutable access to the open `@` linked-document menu state.
    pub fn linked_doc_menu_mut(&mut self) -> Option<&mut LinkedDocMenuState> {
        self.linked_doc
            .as_mut()
            .filter(|menu| !menu.presence.closing)
    }

    /// Updates or clears the `@` linked-document menu state.
    pub fn set_linked_doc_menu(&mut self, state: Option<LinkedDocMenuState>) {
        self.linked_doc = state;
    }

    /// Dismiss the `@` linked-document menu with a fade-out transition.
    pub fn close_linked_doc(&mut self, now_ms: f64) -> bool {
        match self.linked_doc_menu_mut() {
            Some(menu) => {
                menu.presence.close(now_ms);
                true
            }
            None => false,
        }
    }
}
