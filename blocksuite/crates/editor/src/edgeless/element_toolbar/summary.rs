use blocksuite_playground_doc::read::{
    BlockContent, ConnectorMode, EndpointStyle, NoteDisplayMode, PageSnapshot, ShapeStyle,
    ShapeType, StrokeStyle, SurfaceElementKind, TextAlign,
};

use crate::theme::{Palette, PlaygroundTheme};

use super::{
    EdgelessAuthoringState, ElementToolbarSummary, MindmapToolbarSummary, ShapePreset,
    SpatialItemInfo, SpatialItemKind, WorldRect, note_scale, note_shadow_type, parse_xywh,
    prop_bool, prop_f32, resolve_edgeless_color,
};

fn resolve_endpoint_world_point(
    ep: &blocksuite_playground_doc::read::ConnectorEndpoint,
    elements: &[blocksuite_playground_doc::read::SurfaceElement],
    snapshot: &PageSnapshot,
) -> Option<(f32, f32)> {
    if let Some(target_id) = ep.id.as_deref() {
        let [rx, ry] = ep.position.unwrap_or([0.5, 0.5]);
        if let Some(el) = elements.iter().find(|e| e.id == target_id) {
            let xywh = match &el.kind {
                SurfaceElementKind::Shape(s) => Some(s.xywh),
                SurfaceElementKind::Brush(b) => Some(b.xywh),
                SurfaceElementKind::Highlighter(h) => Some(h.xywh),
                SurfaceElementKind::Text(t) => Some(t.xywh),
                _ => None,
            };
            if let Some([x, y, w, h]) = xywh {
                return Some(((x + rx * w) as f32, (y + ry * h) as f32));
            }
        }
        if let Some(node) = snapshot.block(target_id) {
            let xywh_str = match &node.content {
                BlockContent::Note { xywh, .. }
                | BlockContent::Frame { xywh, .. }
                | BlockContent::EdgelessText { xywh, .. } => Some(xywh.as_str()),
                _ => node.props.get("prop:xywh").and_then(|v| v.as_str()),
            };
            if let Some(r) = xywh_str.and_then(parse_xywh) {
                return Some((r.x + (rx as f32) * r.w, r.y + (ry as f32) * r.h));
            }
        }
    }
    ep.position.map(|[x, y]| (x as f32, y as f32))
}

fn connector_world_bounds(
    conn: &blocksuite_playground_doc::read::SurfaceConnector,
    elements: &[blocksuite_playground_doc::read::SurfaceElement],
    snapshot: &PageSnapshot,
) -> [f64; 4] {
    let p0 = resolve_endpoint_world_point(&conn.source, elements, snapshot).unwrap_or((0.0, 0.0));
    let p1 = resolve_endpoint_world_point(&conn.target, elements, snapshot)
        .unwrap_or((p0.0 + 120.0, p0.1 + 60.0));
    let min_x = p0.0.min(p1.0) as f64;
    let min_y = p0.1.min(p1.1) as f64;
    let max_x = p0.0.max(p1.0) as f64;
    let max_y = p0.1.max(p1.1) as f64;
    [
        min_x,
        min_y,
        (max_x - min_x).max(16.0),
        (max_y - min_y).max(16.0),
    ]
}

/// Synchronize any newly selected element IDs from `snapshot` into `authoring.painted_items`
/// so `build_edgeless_element_toolbar` and `single_selected` see programmatically created items
/// (quick-connect clones, sliced notes, mindmap branches) on Frame 1 before `EdgelessCanvas::paint`.
pub fn sync_selection_from_snapshot(
    authoring: &mut EdgelessAuthoringState,
    snapshot: &PageSnapshot,
) {
    if authoring.selection.is_empty() {
        return;
    }
    let missing: Vec<String> = authoring
        .selection
        .iter()
        .filter(|id| !authoring.painted_items.iter().any(|p| p.id == **id))
        .cloned()
        .collect();
    if missing.is_empty() {
        return;
    }
    let Some(root) = snapshot.root.as_ref() else {
        return;
    };
    let mut mindmap_members = std::collections::BTreeSet::new();
    for node in root.walk() {
        if let BlockContent::Surface { elements, .. } = &node.content {
            for el in elements {
                if let SurfaceElementKind::Mindmap(mm) = &el.kind {
                    mindmap_members.extend(mm.nodes.keys().cloned());
                }
            }
        }
    }
    let mut items = authoring.painted_items.to_vec();
    for id in &missing {
        if let Some(node) = snapshot.block(id) {
            let (kind, xywh_str) = match &node.content {
                BlockContent::Note { xywh, .. } => (SpatialItemKind::Note, Some(xywh.as_str())),
                BlockContent::Frame { xywh, .. } => (SpatialItemKind::Frame, Some(xywh.as_str())),
                BlockContent::EdgelessText { xywh, .. } => {
                    (SpatialItemKind::EdgelessText, Some(xywh.as_str()))
                }
                _ => (
                    SpatialItemKind::SurfaceBlock,
                    node.props.get("prop:xywh").and_then(|v| v.as_str()),
                ),
            };
            let rect = xywh_str
                .and_then(parse_xywh)
                .unwrap_or_else(|| WorldRect::new(0.0, 0.0, 200.0, 120.0));
            items.push(SpatialItemInfo {
                id: id.clone(),
                kind,
                shape_type: None,
                surface_id: None,
                rect,
                rotate_deg: prop_f32(node, "prop:rotate", 0.0),
                index: node
                    .props
                    .get("prop:index")
                    .and_then(|v| v.as_str())
                    .unwrap_or("a0")
                    .to_string(),
                scale: if kind == SpatialItemKind::Note {
                    note_scale(node)
                } else {
                    1.0
                },
                stroke_width: 0.0,
                polyline: Vec::new(),
                frame_children: Vec::new(),
                group_children: Vec::new(),
                parent_group_id: None,
                title_pill_rect: None,
                locked: prop_bool(node, "prop:lockedBySelf", false),
                in_mindmap: false,
            });
            continue;
        }
        'surface_search: for node in root.walk() {
            let BlockContent::Surface { elements, .. } = &node.content else {
                continue;
            };
            for el in elements {
                if el.id != *id {
                    continue;
                }
                let (kind, shape_type, xywh) = match &el.kind {
                    SurfaceElementKind::Shape(s) => {
                        (SpatialItemKind::Shape, Some(s.shape_type), Some(s.xywh))
                    }
                    SurfaceElementKind::Connector(conn) => (
                        SpatialItemKind::Connector,
                        None,
                        Some(connector_world_bounds(conn, elements, snapshot)),
                    ),
                    SurfaceElementKind::Brush(b) => (SpatialItemKind::Brush, None, Some(b.xywh)),
                    SurfaceElementKind::Highlighter(h) => {
                        (SpatialItemKind::Highlighter, None, Some(h.xywh))
                    }
                    SurfaceElementKind::Text(t) => {
                        (SpatialItemKind::SurfaceText, None, Some(t.xywh))
                    }
                    SurfaceElementKind::Group { .. } => (SpatialItemKind::Group, None, None),
                    _ => break 'surface_search,
                };
                let rect = xywh
                    .map(|[x, y, w, h]| WorldRect::new(x as f32, y as f32, w as f32, h as f32))
                    .unwrap_or_else(|| WorldRect::new(0.0, 0.0, 120.0, 60.0));
                items.push(SpatialItemInfo {
                    id: el.id.clone(),
                    kind,
                    shape_type,
                    surface_id: Some(node.id.clone()),
                    rect,
                    rotate_deg: el.rotate as f32,
                    index: el.index.clone(),
                    scale: 1.0,
                    stroke_width: 2.0,
                    polyline: Vec::new(),
                    frame_children: Vec::new(),
                    group_children: Vec::new(),
                    parent_group_id: None,
                    title_pill_rect: None,
                    locked: el.locked_by_self,
                    in_mindmap: mindmap_members.contains(&el.id),
                });
                break 'surface_search;
            }
        }
    }
    authoring.painted_items = items.into();
}

fn shape_preset_from_read(shape_type: ShapeType, radius: f64) -> ShapePreset {
    match shape_type {
        ShapeType::Ellipse => ShapePreset::Ellipse,
        ShapeType::Diamond => ShapePreset::Diamond,
        ShapeType::Triangle => ShapePreset::Triangle,
        ShapeType::Rect if radius > 0.01 => ShapePreset::RoundedRect,
        ShapeType::Rect => ShapePreset::Rect,
    }
}

fn find_mindmap_for_node(snapshot: &PageSnapshot, node_id: &str) -> Option<MindmapToolbarSummary> {
    let root = snapshot.root.as_ref()?;
    for node in root.walk() {
        let BlockContent::Surface { elements, .. } = &node.content else {
            continue;
        };
        for el in elements {
            let SurfaceElementKind::Mindmap(mm) = &el.kind else {
                continue;
            };
            if let Some(detail) = mm.nodes.get(node_id) {
                let is_root = detail
                    .parent
                    .as_deref()
                    .is_none_or(|p| !mm.nodes.contains_key(p));
                let has_children = mm
                    .nodes
                    .values()
                    .any(|d| d.parent.as_deref() == Some(node_id));
                return Some(MindmapToolbarSummary {
                    mindmap_id: el.id.clone(),
                    node_id: node_id.to_string(),
                    layout_type: mm.layout_type,
                    style: mm.style,
                    is_root,
                    has_children,
                    collapsed: detail.collapsed,
                });
            }
        }
    }
    None
}

/// Inspect the current Edgeless selection and summarize which toolbar controls apply.
pub fn summarize_element_toolbar(
    snapshot: &PageSnapshot,
    authoring: &EdgelessAuthoringState,
    theme: PlaygroundTheme,
    palette: &Palette,
) -> Option<ElementToolbarSummary> {
    if authoring.selection.is_empty() {
        return None;
    }
    let selected_items: Vec<_> = authoring
        .painted_items
        .iter()
        .filter(|i| authoring.selection.contains(&i.id))
        .collect();
    if selected_items.is_empty() {
        return None;
    }

    let selected_count = selected_items.len();
    let mut is_locked = false;
    let non_frame_count = selected_items
        .iter()
        .filter(|i| i.kind != SpatialItemKind::Frame)
        .count();
    let can_group = non_frame_count >= 2;
    let can_align = selected_count >= 2;
    let can_distribute = selected_count >= 3;
    let single = (selected_count == 1).then_some(selected_items[0]);
    let has_frame_actions = single.is_some_and(|i| i.kind == SpatialItemKind::Frame);
    let has_group_actions = single.is_some_and(|i| i.kind == SpatialItemKind::Group);
    let mindmap = single.and_then(|i| find_mindmap_for_node(snapshot, &i.id));

    let mut has_fill = false;
    let mut has_stroke = false;
    let mut has_text_color = false;
    let mut has_text_align = false;
    let mut has_stroke_style = false;
    let mut has_stroke_width = false;
    let mut has_rough_style = false;
    let mut has_font_size = false;
    let mut has_shape_type = false;
    let mut has_connector_props = false;
    let mut has_note_display = false;
    let mut has_note_shadow = false;

    let mut fill_color = theme
        .css_color("--affine-palette-shape-yellow")
        .unwrap_or(palette.brand);
    let mut stroke_color = theme
        .css_color("--affine-v2-edgeless-palette-black")
        .unwrap_or(palette.text_primary);
    let mut text_color = palette.text_primary;
    let mut text_align = TextAlign::Center;
    let mut stroke_style = StrokeStyle::Solid;
    let mut stroke_width = 2.0;
    let mut scribbled = false;
    let mut font_size = 20.0;
    let mut shape_preset = ShapePreset::Rect;
    let mut connector_mode = ConnectorMode::Curve;
    let mut front_endpoint = EndpointStyle::None;
    let mut rear_endpoint = EndpointStyle::Arrow;
    let mut note_in_page = true;
    let mut note_shadow = "--affine-note-shadow-box".to_string();

    let mut got_fill = false;
    let mut got_stroke = false;
    let mut got_text_color = false;
    let mut got_text_align = false;
    let mut got_style = false;
    let mut got_rough = false;
    let mut got_font = false;
    let mut got_shape = false;
    let mut got_connector = false;
    let mut got_note_mode = false;
    let mut got_note_shadow = false;

    for item in &selected_items {
        match item.kind {
            SpatialItemKind::Shape => {
                if mindmap.is_none() {
                    has_fill = true;
                    has_stroke = true;
                    has_stroke_style = true;
                    has_stroke_width = true;
                    has_rough_style = true;
                    has_shape_type = true;
                }
                has_text_color = true;
                has_text_align = true;
                has_font_size = true;
            }
            SpatialItemKind::Connector => {
                has_stroke = true;
                has_stroke_style = true;
                has_stroke_width = true;
                has_rough_style = true;
                has_font_size = true;
                has_connector_props = true;
            }
            SpatialItemKind::Brush | SpatialItemKind::Highlighter => {
                has_stroke = true;
                has_stroke_width = true;
            }
            SpatialItemKind::SurfaceText => {
                has_stroke = true;
                has_font_size = true;
                has_text_align = true;
            }
            SpatialItemKind::EdgelessText => {
                has_stroke = true;
                has_text_align = true;
            }
            SpatialItemKind::Note => {
                has_fill = true;
                has_note_display = true;
                has_note_shadow = true;
            }
            SpatialItemKind::Frame => {
                has_fill = true;
            }
            SpatialItemKind::Group | SpatialItemKind::SurfaceBlock => {}
        }

        let Some(root) = snapshot.root.as_ref() else {
            continue;
        };
        if item.kind.is_block() {
            if let Some(node) = snapshot.block(&item.id) {
                if super::prop_bool(node, "prop:lockedBySelf", false) {
                    is_locked = true;
                }
                if matches!(item.kind, SpatialItemKind::Note | SpatialItemKind::Frame)
                    && !got_fill
                    && let Some(bg) = node.props.get("prop:background")
                    && let Some(c) = resolve_edgeless_color(bg, theme)
                {
                    fill_color = c;
                    got_fill = true;
                }
                if item.kind == SpatialItemKind::Note {
                    if !got_note_mode && let BlockContent::Note { display_mode, .. } = &node.content
                    {
                        note_in_page = *display_mode != NoteDisplayMode::EdgelessOnly;
                        got_note_mode = true;
                    }
                    if !got_note_shadow {
                        note_shadow = note_shadow_type(node).to_string();
                        got_note_shadow = true;
                    }
                }
                if item.kind == SpatialItemKind::EdgelessText {
                    if !got_stroke
                        && let Some(col) = node.props.get("prop:color")
                        && let Some(c) = resolve_edgeless_color(col, theme)
                    {
                        stroke_color = c;
                        got_stroke = true;
                    }
                    if !got_text_align
                        && let Some(a) = node
                            .props
                            .get("prop:textAlign")
                            .and_then(|v| v.as_str())
                            .and_then(TextAlign::parse)
                    {
                        text_align = a;
                        got_text_align = true;
                    }
                }
            }
            continue;
        }
        for node in root.walk() {
            let BlockContent::Surface { elements, .. } = &node.content else {
                continue;
            };
            let Some(el) = elements.iter().find(|e| e.id == item.id) else {
                continue;
            };
            if el.locked_by_self {
                is_locked = true;
            }
            match &el.kind {
                SurfaceElementKind::Shape(s) => {
                    if !got_fill {
                        if let Some(c) = theme.resolve_color_value(&s.fill_color) {
                            fill_color = c;
                        }
                        got_fill = true;
                    }
                    if !got_stroke {
                        if let Some(c) = theme.resolve_color_value(&s.stroke_color) {
                            stroke_color = c;
                        }
                        got_stroke = true;
                    }
                    if !got_text_color {
                        if let Some(c) = theme.resolve_color_value(&s.color) {
                            text_color = c;
                        }
                        got_text_color = true;
                    }
                    if !got_text_align {
                        text_align = s.text_align;
                        got_text_align = true;
                    }
                    if !got_style {
                        stroke_style = s.stroke_style;
                        stroke_width = s.stroke_width;
                        got_style = true;
                    }
                    if !got_rough {
                        scribbled = s.shape_style == ShapeStyle::Scribbled;
                        got_rough = true;
                    }
                    if !got_font {
                        font_size = s.font_size;
                        got_font = true;
                    }
                    if !got_shape {
                        shape_preset = shape_preset_from_read(s.shape_type, s.radius);
                        got_shape = true;
                    }
                }
                SurfaceElementKind::Connector(c) => {
                    if !got_stroke {
                        if let Some(col) = theme.resolve_color_value(&c.stroke) {
                            stroke_color = col;
                        }
                        got_stroke = true;
                    }
                    if !got_style {
                        stroke_style = c.stroke_style;
                        stroke_width = c.stroke_width;
                        got_style = true;
                    }
                    if !got_rough {
                        scribbled = c.rough;
                        got_rough = true;
                    }
                    if !got_font {
                        font_size = c.label_style.font_size;
                        got_font = true;
                    }
                    if !got_connector {
                        connector_mode = c.mode;
                        front_endpoint = c.front_endpoint_style;
                        rear_endpoint = c.rear_endpoint_style;
                        got_connector = true;
                    }
                }
                SurfaceElementKind::Brush(s) | SurfaceElementKind::Highlighter(s) => {
                    if !got_stroke {
                        if let Some(col) = theme.resolve_color_value(&s.color) {
                            stroke_color = col;
                        }
                        got_stroke = true;
                    }
                    if !got_style {
                        stroke_width = s.line_width;
                        got_style = true;
                    }
                }
                SurfaceElementKind::Text(t) => {
                    if !got_stroke {
                        if let Some(col) = theme.resolve_color_value(&t.color) {
                            stroke_color = col;
                        }
                        got_stroke = true;
                    }
                    if !got_font {
                        font_size = t.font_size;
                        got_font = true;
                    }
                    if !got_text_align {
                        text_align = t.text_align;
                        got_text_align = true;
                    }
                }
                _ => {}
            }
        }
    }

    Some(ElementToolbarSummary {
        is_locked,
        can_group,
        can_align,
        can_distribute,
        has_fill,
        has_stroke,
        has_text_color,
        has_text_align,
        has_stroke_style,
        has_stroke_width,
        has_rough_style,
        has_font_size,
        has_shape_type,
        has_connector_props,
        has_note_display,
        has_note_shadow,
        has_frame_actions,
        has_group_actions,
        mindmap,
        fill_color,
        stroke_color,
        text_color,
        text_align,
        stroke_style,
        stroke_width,
        scribbled,
        font_size,
        shape_preset,
        connector_mode,
        front_endpoint,
        rear_endpoint,
        note_in_page,
        note_shadow,
    })
}
