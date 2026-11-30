//! Shared parsed `EmbeddedPdfDocument` session cache, embedded `affine:attachment` PDF preview
//! refresh, and multi-scale byte-bounded `CenterPeek` page + thumbnail raster caches.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

use blocksuite_playground_doc::read::BlockContent;
use ui::Context;

use crate::{
    PlaygroundView,
    block_flow::{
        EmbeddedPdfDocument, PdfParseResult, PdfPreviewPage, can_render_pdf_pages,
        parse_pdf_document, render_pdf_page, rgba_pixels_to_render_image,
    },
    overlays::{PdfViewerStatus, compute_pdf_thumbnail_layout, visible_page_range},
};

const MAX_CACHED_PDF_DOCS: usize = 8;
const MAX_PDF_VIEWER_CACHED_PAGES: usize = 16;
const MAX_PDF_VIEWER_CACHE_BYTES: usize = 96 * 1024 * 1024;
const MAX_PDF_VIEWER_THUMBS: usize = 32;
const PDF_THUMB_RASTER_SCALE: f32 = 0.35;

pub(super) enum SharedPdfLookup {
    Ready(Rc<EmbeddedPdfDocument>),
    Pending,
    Invalid,
    MissingBlob,
}

/// Quantize `CenterPeek` zoom (`[0.5, 3.0]`) into a discrete raster tier (`tier / 4.0` in `[1.0, 3.5]`)
/// so zooming up to `300%` re-rasterizes crisp high-DPI pages without unbounded intermediate tiers.
pub(super) fn pdf_viewer_scale_tier(zoom: f32) -> (u16, f32) {
    let raw = (1.5 * zoom).clamp(1.0, 3.5);
    let tier = (raw * 4.0).round() as u16;
    (tier, f32::from(tier) / 4.0)
}

fn estimated_rgba_bytes(page: &PdfPreviewPage, scale: f32) -> usize {
    let px_size = page.image.size(0);
    let w = i32::from(px_size.width).max(0) as usize;
    let h = i32::from(px_size.height).max(0) as usize;
    if w > 0 && h > 0 {
        w.saturating_mul(h).saturating_mul(4)
    } else {
        let est_w = (page.width_pt.max(1.0) * scale).ceil() as usize;
        let est_h = (page.height_pt.max(1.0) * scale).ceil() as usize;
        est_w.saturating_mul(est_h).saturating_mul(4)
    }
}

fn invalid_pdf_sentinel() -> Option<PdfPreviewPage> {
    let image = rgba_pixels_to_render_image(1, 1, &[0, 0, 0, 0])?;
    Some(PdfPreviewPage {
        page_index: 0,
        page_count: 0,
        image,
        width_pt: 1.0,
        height_pt: 1.0,
    })
}

impl PlaygroundView {
    pub(super) fn lookup_viewer_page(&self, page_idx: usize, tier: u16) -> Option<PdfPreviewPage> {
        if let Some((page, _)) = self.pdf_viewer.pages.get(&(page_idx, tier)) {
            return Some(page.clone());
        }
        self.pdf_viewer
            .pages
            .iter()
            .filter(|((idx, _), _)| *idx == page_idx)
            .min_by_key(|((_, k_tier), _)| k_tier.abs_diff(tier))
            .map(|(_, (page, _))| page.clone())
    }

    /// Look up or parse the shared `EmbeddedPdfDocument` for `source_id` at most once per
    /// `(source_id, blob_len)` across embedded attachment previews and `CenterPeek` viewer.
    pub(super) fn resolve_shared_pdf_doc(&mut self, source_id: &str) -> SharedPdfLookup {
        let Some(bytes) = self.state.blobs.get(source_id) else {
            return SharedPdfLookup::MissingBlob;
        };
        let blob_len = bytes.len();
        let fail_key = (source_id.to_string(), blob_len);
        if self.failed_pdf_blobs.contains(&fail_key) {
            return SharedPdfLookup::Invalid;
        }
        if let Some((cached_len, doc)) = self.pdf_viewer.doc_sessions.get(source_id)
            && *cached_len == blob_len
        {
            return SharedPdfLookup::Ready(Rc::clone(doc));
        }
        let bytes_ref = bytes.clone();
        match parse_pdf_document(source_id, &bytes_ref) {
            PdfParseResult::Ready(doc) => {
                if doc.page_count() == 0 {
                    self.failed_pdf_blobs.insert(fail_key);
                    return SharedPdfLookup::Invalid;
                }
                if self.pdf_viewer.doc_sessions.len() >= MAX_CACHED_PDF_DOCS
                    && !self.pdf_viewer.doc_sessions.contains_key(source_id)
                    && let Some(evict_key) = self.pdf_viewer.doc_sessions.keys().next().cloned()
                {
                    self.pdf_viewer.doc_sessions.remove(&evict_key);
                }
                let rc = Rc::new(doc);
                self.pdf_viewer
                    .doc_sessions
                    .insert(source_id.to_string(), (blob_len, Rc::clone(&rc)));
                SharedPdfLookup::Ready(rc)
            }
            PdfParseResult::Pending => SharedPdfLookup::Pending,
            PdfParseResult::Invalid => {
                self.failed_pdf_blobs.insert(fail_key);
                SharedPdfLookup::Invalid
            }
        }
    }

    pub(crate) fn step_attachment_pdf_page(
        &mut self,
        block_id: &str,
        delta: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(source_id) = self.snapshot.as_ref().and_then(|snap| {
            snap.block(block_id).and_then(|node| match &node.content {
                BlockContent::Attachment { source_id, .. } if !source_id.is_empty() => {
                    Some(source_id.clone())
                }
                _ => None,
            })
        }) else {
            return;
        };
        let SharedPdfLookup::Ready(renderer) = self.resolve_shared_pdf_doc(&source_id) else {
            return;
        };
        let total = renderer.page_count();
        if total == 0 {
            return;
        }
        let current = self.pdf_page_indices.get(block_id).copied().unwrap_or(0) as i64;
        let next = (current + i64::from(delta)).clamp(0, (total - 1) as i64) as usize;
        self.pdf_page_indices.insert(block_id.to_string(), next);
        if let Some(preview) = render_pdf_page(&renderer, next, 1.5) {
            self.pdf_page_indices
                .insert(block_id.to_string(), preview.page_index);
            self.pdf_preview_keys
                .insert(block_id.to_string(), (source_id, preview.page_index));
            self.pdf_previews.insert(block_id.to_string(), preview);
            crate::block_flow::bump_preview_revision();
        }
        cx.notify();
    }

    /// Collect all embedded PDF attachment `(block_id, source_id)` pairs in the active snapshot.
    pub(crate) fn active_pdf_attachments(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for node in self
            .snapshot
            .iter()
            .flat_map(|snapshot| snapshot.root.iter())
            .flat_map(|root| root.walk())
        {
            if let BlockContent::Attachment {
                name,
                mime_type,
                source_id,
                embed: true,
                ..
            } = &node.content
                && !source_id.is_empty()
                && (mime_type.eq_ignore_ascii_case("application/pdf")
                    || name.to_ascii_lowercase().ends_with(".pdf"))
            {
                out.push((node.id.clone(), source_id.clone()));
            }
        }
        out
    }

    /// Refresh cached PDF attachment previews, immediately invalidating stale textures when
    /// a block is removed or its `sourceId` changes, and marking corrupt PDFs so `Embed view`
    /// falls back cleanly to `Card view` instead of hanging on `"Loading PDF..."`.
    pub(crate) fn refresh_pdf_previews(&mut self, pdf_attachments: &[(String, String)]) {
        let active_pdf_map: HashMap<&str, &str> = pdf_attachments
            .iter()
            .map(|(block_id, source_id)| (block_id.as_str(), source_id.as_str()))
            .collect();
        let stale_pdf_blocks: Vec<String> = self
            .pdf_preview_keys
            .iter()
            .filter_map(|(block_id, (cached_source, _))| {
                match active_pdf_map.get(block_id.as_str()) {
                    Some(&current_source) if current_source == cached_source.as_str() => None,
                    _ => Some(block_id.clone()),
                }
            })
            .collect();
        for block_id in stale_pdf_blocks {
            self.pdf_previews.remove(&block_id);
            self.pdf_preview_keys.remove(&block_id);
            self.pdf_page_indices.remove(&block_id);
            crate::block_flow::bump_preview_revision();
        }
        self.pdf_previews
            .retain(|block_id, _| active_pdf_map.contains_key(block_id.as_str()));
        self.pdf_page_indices
            .retain(|block_id, _| active_pdf_map.contains_key(block_id.as_str()));
        if !can_render_pdf_pages() {
            return;
        }
        for (block_id, source_id) in pdf_attachments {
            let page_idx = self.pdf_page_indices.get(block_id).copied().unwrap_or(0);
            let cache_key = (source_id.clone(), page_idx);
            let needs_render = !self.pdf_previews.contains_key(block_id)
                || self.pdf_preview_keys.get(block_id) != Some(&cache_key);
            if !needs_render {
                continue;
            }
            match self.resolve_shared_pdf_doc(source_id) {
                SharedPdfLookup::Ready(renderer) => {
                    if let Some(preview) = render_pdf_page(&renderer, page_idx, 1.5) {
                        let actual_idx = preview.page_index;
                        self.pdf_page_indices.insert(block_id.clone(), actual_idx);
                        self.pdf_preview_keys
                            .insert(block_id.clone(), (source_id.clone(), actual_idx));
                        self.pdf_previews.insert(block_id.clone(), preview);
                        crate::block_flow::bump_preview_revision();
                    }
                }
                SharedPdfLookup::Invalid => {
                    if let Some(sentinel) = invalid_pdf_sentinel() {
                        self.pdf_preview_keys
                            .insert(block_id.clone(), (source_id.clone(), page_idx));
                        self.pdf_previews.insert(block_id.clone(), sentinel);
                        crate::block_flow::bump_preview_revision();
                    }
                }
                SharedPdfLookup::Pending | SharedPdfLookup::MissingBlob => {}
            }
        }
    }

    /// Event-driven rasterization of visible (+1 buffer) pages and separate low-res thumbnails
    /// inside the open `CenterPeek` viewer, enforcing both page-count (`<= 16`) and RGBA byte
    /// (`<= 96 MiB`) budgets without touching `render_pdf_viewer`.
    pub(crate) fn refresh_pdf_viewer_pages(&mut self) {
        let Some(mut state) = self.pdf_viewer.state.clone() else {
            return;
        };
        let renderer = match self.resolve_shared_pdf_doc(&state.source_id) {
            SharedPdfLookup::Ready(doc) => doc,
            SharedPdfLookup::Pending | SharedPdfLookup::MissingBlob => {
                if state.status != PdfViewerStatus::Loading {
                    state.status = PdfViewerStatus::Loading;
                    state.page_count = 0;
                    self.pdf_viewer.state = Some(state);
                }
                return;
            }
            SharedPdfLookup::Invalid => {
                if state.status != PdfViewerStatus::Invalid {
                    state.status = PdfViewerStatus::Invalid;
                    state.page_count = 0;
                    self.pdf_viewer.state = Some(state);
                }
                return;
            }
        };
        let total = renderer.page_count();
        if total == 0 {
            if state.status != PdfViewerStatus::Invalid {
                state.status = PdfViewerStatus::Invalid;
                self.pdf_viewer.state = Some(state);
            }
            return;
        }
        if state.page_count != total || state.status != PdfViewerStatus::Ready {
            state.page_count = total;
            state.status = PdfViewerStatus::Ready;
            state.current_page = state.current_page.min(total - 1);
            self.pdf_viewer.state = Some(state.clone());
        }

        let geom = self.pdf_viewer_geometry();
        let layout = self.pdf_viewer_layout(&geom, &state);
        let main_range: Range<usize> = visible_page_range(&layout, state.scroll_y, geom.body_h, 1);
        let (tier, raster_scale) = pdf_viewer_scale_tier(state.zoom);

        let mut pinned_keys: HashSet<(usize, u16)> = HashSet::with_capacity(main_range.len());
        for page_idx in main_range {
            pinned_keys.insert((page_idx, tier));
            if self.pdf_viewer.pages.contains_key(&(page_idx, tier)) {
                continue;
            }
            if let Some(rendered) = render_pdf_page(&renderer, page_idx, raster_scale) {
                let bytes = estimated_rgba_bytes(&rendered, raster_scale);
                self.pdf_viewer
                    .page_sizes
                    .insert(page_idx, (rendered.width_pt, rendered.height_pt));
                self.pdf_viewer.total_page_bytes =
                    self.pdf_viewer.total_page_bytes.saturating_add(bytes);
                self.pdf_viewer
                    .pages
                    .insert((page_idx, tier), (rendered, bytes));
            }
        }

        if self.pdf_viewer.pages.len() > MAX_PDF_VIEWER_CACHED_PAGES
            || self.pdf_viewer.total_page_bytes > MAX_PDF_VIEWER_CACHE_BYTES
        {
            let focus = state.current_page;
            let mut evictable: Vec<(usize, u16)> = self
                .pdf_viewer
                .pages
                .keys()
                .copied()
                .filter(|k| !pinned_keys.contains(k))
                .collect();
            // Evict off-tier pages first, then pages furthest from `current_page`.
            evictable.sort_by_key(|(idx, k_tier)| {
                (
                    *k_tier == tier,
                    std::cmp::Reverse(idx.abs_diff(focus)),
                    std::cmp::Reverse(k_tier.abs_diff(tier)),
                )
            });
            for key in evictable {
                if self.pdf_viewer.pages.len() <= MAX_PDF_VIEWER_CACHED_PAGES
                    && self.pdf_viewer.total_page_bytes <= MAX_PDF_VIEWER_CACHE_BYTES
                {
                    break;
                }
                if let Some((_, bytes)) = self.pdf_viewer.pages.remove(&key) {
                    self.pdf_viewer.total_page_bytes =
                        self.pdf_viewer.total_page_bytes.saturating_sub(bytes);
                }
            }
        }

        if state.thumbnails_open {
            let thumb_layout = compute_pdf_thumbnail_layout(
                geom.thumb_list_max_h,
                state.page_count,
                &self.pdf_viewer.page_sizes,
                self.pdf_viewer_default_size(),
            );
            let thumb_h = thumb_layout.total_height.min(geom.thumb_list_max_h);
            let thumb_range = visible_page_range(&thumb_layout, state.thumb_scroll_y, thumb_h, 2);
            let pinned_thumbs: HashSet<usize> = thumb_range.clone().collect();
            for idx in thumb_range {
                if self.pdf_viewer.thumbs.contains_key(&idx) {
                    continue;
                }
                if let Some(rendered) = render_pdf_page(&renderer, idx, PDF_THUMB_RASTER_SCALE) {
                    self.pdf_viewer
                        .page_sizes
                        .entry(idx)
                        .or_insert((rendered.width_pt, rendered.height_pt));
                    self.pdf_viewer.thumbs.insert(idx, rendered);
                }
            }
            if self.pdf_viewer.thumbs.len() > MAX_PDF_VIEWER_THUMBS {
                let focus = state.current_page;
                let mut evictable: Vec<usize> = self
                    .pdf_viewer
                    .thumbs
                    .keys()
                    .copied()
                    .filter(|idx| !pinned_thumbs.contains(idx))
                    .collect();
                evictable.sort_by_key(|idx| std::cmp::Reverse(idx.abs_diff(focus)));
                for idx in evictable {
                    if self.pdf_viewer.thumbs.len() <= MAX_PDF_VIEWER_THUMBS {
                        break;
                    }
                    self.pdf_viewer.thumbs.remove(&idx);
                }
            }
        }
    }
}
