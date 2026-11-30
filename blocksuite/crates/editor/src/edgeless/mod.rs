//! Edgeless spatial whiteboard subsystem: camera, paint ordering, canvas rendering,
//! interactive authoring toolbar, hit-testing, overlays, and inline label editor.

mod brush_panel;
mod camera;
mod canvas;
mod canvas_paint;
mod element_toolbar;
mod frame_membership;
mod geometry;
mod hit_test;
mod label_editor;
mod note_slicer;
mod order;
mod overlay;
mod overlay_label;
mod quick_connect;
mod remote_presence;
mod scene;
mod scene_headers;
mod snap_guides;
mod toolbar;

pub use brush_panel::{
    BRUSH_WIDTH_TIERS, DEFAULT_BRUSH_COLOR, DEFAULT_HIGHLIGHTER_COLOR, HIGHLIGHTER_WIDTH_TIERS,
};
pub use camera::{
    CAMERA_TRANSITION_MS, CameraTransition, EdgelessCamera, SHAPE_PICKER_MOTION_MS,
    ShapePickerPresence, WorldRect, bg_grid_gap, parse_xywh,
};
pub use canvas::{
    EDGELESS_VIEWPORT_ID, EdgelessCanvasState, EdgelessRenderInput, NOTE_CARD_PADDING,
    NOTE_MIN_WIDTH, note_border_radius, note_border_style, note_collapse, note_scale,
    note_shadow_type, prop_bool, prop_f32, resolve_edgeless_color, rotated_bounds, spatial_blocks,
    world_bounds, world_rect,
};
pub use canvas_paint::build_edgeless_layer;
pub use element_toolbar::{
    AlignOp, EdgelessElementAction, EdgelessElementToolbarHost, ElementColorSlot, ElementSubMenu,
    ElementToolbarSummary, FILL_PALETTE, FONT_SIZE_TIERS, MindmapToolbarSummary,
    NOTE_SHADOW_PRESETS, STROKE_PALETTE, STROKE_WIDTH_TIERS, build_edgeless_element_toolbar,
    summarize_element_toolbar, sync_selection_from_snapshot,
};
pub use frame_membership::{
    compute_frame_membership_updates, find_frame_containing_point, hovered_frame_for_drag,
};
pub use geometry::{
    ResizeMode, constrain_shift_drag, constrain_shift_square, distance_to_polyline,
    distance_to_segment, edgeless_handle_cursor, normalized_rect, point_in_rotated_rect,
    resized_rect, resized_rect_constrained, resized_rect_with_min, rotate_point_around,
    snap_connector_port_on_items,
};
pub use hit_test::{
    DragItemInitial, EdgelessAuthoringState, EdgelessGesture, HandleKind, SpatialItemInfo,
    SpatialItemKind,
};
pub use label_editor::{
    EdgelessInlineEdit, EdgelessLabelEditor, LabelSplice, LabelTarget, ShapeTextStyle,
    label_editor_screen_box, utf16_len, utf16_to_byte,
};
pub use note_slicer::{
    NoteSliceBoundary, build_note_slicer_overlay, compute_note_slice_boundary,
    hit_test_note_slice_gap,
};
pub use order::{Layers, PaintItem};
pub use overlay::build_edgeless_authoring_overlay;
pub use overlay_label::{label_editor_text_origin, layout_label_editor_paragraph};
pub use quick_connect::{
    AUTO_COMPLETE_OFFSET_PX, AUTO_COMPLETE_SIZE_PX, QUICK_CONNECT_GAP_WORLD, QuickConnectDirection,
    auto_complete_arrow_center, build_auto_complete_arrows, cloned_shape_world_rect,
    hit_test_auto_complete_arrow,
};
pub use remote_presence::{EdgelessRemotePeer, build_remote_presence_overlay};
pub use scene::{PreparedEdgelessScene, collect_frame_children, prepare_edgeless_scene};
pub use snap_guides::{
    EDGELESS_SNAP_THRESHOLD_PX, EdgelessSnapResult, SnapGuideLine,
    compute_drag_selection_snap_delta, compute_edgeless_drag_snap, format_rotation_hud,
    format_size_hud,
};
pub use toolbar::{
    EdgelessTool, EdgelessToolbarHost, ShapePickerVisualState, ShapePreset, build_edgeless_toolbar,
    build_zoom_controls,
};

use canvas::{
    CachedNoteFlow, CachedSurfaces, FRAME_RADIUS, FRAME_TITLE_GAP, FRAME_TITLE_HEIGHT,
    PaintEdgelessText, PaintFrame, PaintNote, PaintSurfaceBlock, ZOOM_BAR_MARGIN, ZOOM_BAR_PAD,
    ZOOM_BAR_RADIUS, ZOOM_BTN_HEIGHT, ZOOM_BTN_RADIUS, is_spatial_surface_block,
    prepare_surface_block,
};
use quick_connect::build_connector_preview;
