//! Floating property toolbar (`Element Toolbar`) above selected Edgeless elements
//! (`Shape`, `Note`, `Connector`, `Brush`/`Highlighter`, `Text`, `Frame`, `Group`, `Mindmap`, multi-select).

mod popovers;
mod render;
mod summary;
mod widgets;

pub use render::build_edgeless_element_toolbar;
pub use summary::{summarize_element_toolbar, sync_selection_from_snapshot};

use blocksuite_playground_doc::read::{
    ConnectorMode, EndpointStyle, MindmapLayoutType, MindmapStyle, StrokeStyle, TextAlign,
};
use ui::{Context, Hsla, Window};

use super::{
    EDGELESS_VIEWPORT_ID, EdgelessAuthoringState, EdgelessCamera, ShapePreset, SpatialItemInfo,
    SpatialItemKind, WorldRect, note_scale, note_shadow_type, parse_xywh, prop_bool, prop_f32,
    resolve_edgeless_color,
};

/// BlockSuite standard shape/note/frame fill palette tokens.
pub const FILL_PALETTE: [(&str, &str); 6] = [
    ("yellow", "--affine-palette-shape-yellow"),
    ("blue", "--affine-palette-shape-blue"),
    ("green", "--affine-palette-shape-green"),
    ("red", "--affine-palette-shape-red"),
    ("purple", "--affine-palette-shape-purple"),
    ("white", "--affine-palette-shape-white"),
];

/// BlockSuite standard line/stroke/text palette tokens.
pub const STROKE_PALETTE: [(&str, &str); 6] = [
    ("black", "--affine-v2-edgeless-palette-black"),
    ("blue", "--affine-palette-line-blue"),
    ("green", "--affine-palette-line-green"),
    ("red", "--affine-palette-line-red"),
    ("purple", "--affine-palette-line-purple"),
    ("orange", "--affine-palette-line-orange"),
];

/// Note shadow style presets matching BlockSuite `blocks/note/src/configs/toolbar.ts`.
pub const NOTE_SHADOW_PRESETS: [(&str, &str, &str); 5] = [
    ("box", "Box", "--affine-note-shadow-box"),
    ("film", "Film", "--affine-note-shadow-film"),
    ("sticker", "Sticker", "--affine-note-shadow-sticker"),
    ("paper", "Paper", "--affine-note-shadow-paper"),
    ("none", "None", ""),
];

/// Supported stroke width tiers in world pixels.
pub const STROKE_WIDTH_TIERS: [f64; 4] = [2.0, 4.0, 6.0, 8.0];
/// Supported font size tiers in world pixels.
pub const FONT_SIZE_TIERS: [f64; 4] = [16.0, 20.0, 24.0, 32.0];

/// Which color swatch picker sub-pill is currently open on the element toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementColorSlot {
    Fill,
    Stroke,
    Text,
}

/// Which secondary dropdown/sub-pill is currently open on the element toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementSubMenu {
    Align,
    ConnectorCaps,
    NoteShadow,
    MindmapStyle,
    MindmapLayout,
}

/// Multi-select alignment & distribution operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignOp {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
    DistributeH,
    DistributeV,
}

/// Property mutation, sub-picker toggle, or common element action dispatched from
/// `chrome.edgeless_element_toolbar`.
#[derive(Clone, Debug, PartialEq)]
pub enum EdgelessElementAction {
    ToggleColorPicker(ElementColorSlot),
    ToggleSubMenu(ElementSubMenu),
    SetFillColor(String),
    SetStrokeColor(String),
    SetTextColor(String),
    SetTextAlign(TextAlign),
    SetStrokeStyle(StrokeStyle),
    SetStrokeWidth(f64),
    ToggleRoughStyle,
    SetFontSize(f64),
    SetShapeType(ShapePreset),
    SetConnectorMode(ConnectorMode),
    SetConnectorFrontEndpoint(EndpointStyle),
    SetConnectorRearEndpoint(EndpointStyle),
    FlipConnectorDirection,
    AddConnectorLabel,
    SetNoteShadow(String),
    ToggleNoteDisplayMode,
    SliceNoteAt(usize),
    InsertFrameIntoPage,
    Rename,
    Group,
    Ungroup,
    Align(AlignOp),
    ToggleLock,
    SetMindmapLayout(MindmapLayoutType),
    SetMindmapStyle(MindmapStyle),
    ToggleMindmapCollapse,
    AddMindmapChild,
    AddMindmapSibling,
    BringToFront,
    SendToBack,
    Copy,
    Duplicate,
    Delete,
}

/// Host callback for executing Edgeless element toolbar actions.
pub trait EdgelessElementToolbarHost: 'static + Sized {
    fn edgeless_element_action(
        &mut self,
        action: EdgelessElementAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}

/// Summary of a selected Mindmap node (or root) for Mindmap toolbar controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MindmapToolbarSummary {
    pub mindmap_id: String,
    pub node_id: String,
    pub layout_type: MindmapLayoutType,
    pub style: MindmapStyle,
    pub is_root: bool,
    pub has_children: bool,
    pub collapsed: bool,
}

/// Summarized capabilities and representative active values of the current Edgeless selection.
#[derive(Clone, Debug)]
pub struct ElementToolbarSummary {
    pub is_locked: bool,
    pub can_group: bool,
    pub can_align: bool,
    pub can_distribute: bool,
    pub has_fill: bool,
    pub has_stroke: bool,
    pub has_text_color: bool,
    pub has_text_align: bool,
    pub has_stroke_style: bool,
    pub has_stroke_width: bool,
    pub has_rough_style: bool,
    pub has_font_size: bool,
    pub has_shape_type: bool,
    pub has_connector_props: bool,
    pub has_note_display: bool,
    pub has_note_shadow: bool,
    pub has_frame_actions: bool,
    pub has_group_actions: bool,
    pub mindmap: Option<MindmapToolbarSummary>,
    pub fill_color: Hsla,
    pub stroke_color: Hsla,
    pub text_color: Hsla,
    pub text_align: TextAlign,
    pub stroke_style: StrokeStyle,
    pub stroke_width: f64,
    pub scribbled: bool,
    pub font_size: f64,
    pub shape_preset: ShapePreset,
    pub connector_mode: ConnectorMode,
    pub front_endpoint: EndpointStyle,
    pub rear_endpoint: EndpointStyle,
    pub note_in_page: bool,
    pub note_shadow: String,
}
