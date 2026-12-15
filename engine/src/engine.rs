use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

pub struct Session {
    pub document: Document,
    pub history: History,
    pub path: Option<String>,
    pub preview: Option<PixelPreview>,
    pub floating: Option<ops::floating::FloatingEdit>,
    /// The recent changed rectangles of its layers' buffers (`Engine::pixels_delta`).
    pub lineage: Lineage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerState {
    #[serde(default, skip_serializing_if = "Option::is_none")] pub movie: Option<MovieLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub gif: Option<animation::Timeline>,
    #[serde(with = "ids::upper")] pub id: Uuid,
    pub name: String,
    pub visible: bool,
    pub is_group: bool,
    #[serde(with = "ids::upper_opt")] pub parent_id: Option<Uuid>,
    pub opacity: f64,
    pub blend_mode: BlendMode,
    pub transform: LayerTransform,
    pub pixels_width: u32,
    pub pixels_height: u32,
    #[serde(default)] pub pixel_depth: PixelDepth,
    pub pixels_revision: u64,
    pub has_mask: bool,
    pub has_pixels: bool,
    pub mask_width: u32,
    pub mask_height: u32,
    pub mask_revision: u64,
    pub mask_enabled: bool,
    pub mask_linked: bool,
    #[serde(with = "ids::upper_opt")] pub mask_source_id: Option<Uuid>,
    pub mask_placement: Option<LayerTransform>,
    pub mask_background: u8,
    #[serde(skip_serializing_if = "Option::is_none")] pub adjustment: Option<LayerAdjustment>,
    #[serde(skip_serializing_if = "Option::is_none")] pub text: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")] pub shape: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")] pub effects: Option<LayerEffects>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentState {
    /// The engine session handle used to address this document; not the manifest's document id.
    #[serde(with = "ids::upper")] pub id: Uuid,
    /// The stable id from the project manifest, preserved across save/open round trips.
    #[serde(with = "ids::upper")] pub document_id: Uuid,
    pub width: u32,
    pub height: u32,
    pub resolution: f64,
    #[serde(with = "ids::upper_opt")] pub active_layer_id: Option<Uuid>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Entries on the undo stack (at most 100, fewer when their pixels pass 256 MiB).
    pub undo_depth: usize,
    /// The id of the entry an undo would take back (`History::undo_entry_id`), None with nothing to
    /// undo. A gesture that recorded one command reads it straight after and compares it later to
    /// tell whether its own entry is still on top: the depth cannot, once the cap trims the oldest.
    pub undo_entry_id: Option<u64>,
    pub is_modified: bool,
    pub path: Option<String>,
    pub layers: Vec<LayerState>,
    pub guides: Vec<Guide>,
    /// What this project contains that this build does not draw yet (`Document::undrawn`).
    pub undrawn: Vec<String>,
    /// The selection's summary (Phase 4a); None when nothing is selected. Its outline travels
    /// separately, when its revision changes (`Engine::selection_outline`).
    pub selection: Option<SelectionState>,
}

/// Preview revisions start here so they can never collide with a layer's own, which the engine
/// issues from 1 upward as documents are edited (`renew_revisions`).
const PREVIEW_REVISION_BASE: u64 = 1 << 40;

/// Gives every layer of `next` whose pixels or mask differ from `before` (new layer, other buffer,
/// buffer added or dropped, or another revision) a revision `counter` never issued before. A layer
/// opened or made fresh has revision 1, so the counter issues 2 onwards. Undo and redo restore a
/// snapshot with the revisions its content had; without this, a different edit after an undo
/// would count up to a revision the undone content already had, and a renderer keyed by revision
/// (the GPU's textures) would keep showing that content.
fn renew_revisions(before: &Document, next: &mut Document, counter: &mut u64) {
    let old: HashMap<Uuid, &Layer> = before.layers.iter().map(|l| (l.id, l)).collect();
    let mut issue = || { *counter = (*counter).max(1) + 1; debug_assert!(*counter < PREVIEW_REVISION_BASE); *counter };
    for layer in &mut next.layers {
        let was = old.get(&layer.id);
        let pixels_changed = was.map_or(true, |w| w.pixels_revision != layer.pixels_revision || match (&w.pixels, &layer.pixels) {
            (Some(a), Some(b)) => !a.same_pixels(b),
            (a, b) => a.is_some() != b.is_some(),
        });
        let mask_changed = was.map_or(true, |w| w.mask_revision != layer.mask_revision || match (&w.mask, &layer.mask) {
            (Some(a), Some(b)) => !a.pixels.same_pixels(&b.pixels),
            (a, b) => a.is_some() != b.is_some(),
        });
        if pixels_changed { layer.pixels_revision = issue(); }
        if mask_changed { layer.mask_revision = issue(); }
    }
    // The selection's outline is fetched by the app when its revision is new (Phase 4a).
    if next.selection != before.selection { next.selection_revision = issue(); }
}

#[derive(Default)]
pub struct Engine {
    pub(crate) layer_clipboard: Option<(String, Document)>,
    sessions: HashMap<Uuid, Session>, order: Vec<Uuid>, preview_revision: u64, revision: u64, effects: EffectsCache, clips: SelectionClips,
    /// Entries and bytes each document's history keeps; None for the Mac's 100 and 256 MiB.
    history_limits: Option<(usize, usize)>,
}

/// Where the document's selection reaches `layer`'s pixel or mask grid: the clip's rectangle on that
/// grid (`SelectionClip::rect_on_grid`). Nothing without a selection.
fn selection_regions(doc: &Document, clips: &SelectionClips, layer: Uuid, plane: Plane) -> Vec<Region> {
    let (Some(clip), Some(l)) = (clips.clip(doc), doc.layer(layer)) else { return vec![] };
    let (grid, w, h) = match (plane, &l.pixels, &l.mask) {
        (Plane::Pixels, Some(p), _) => (l.transform, p.width, p.height),
        (Plane::Mask, _, Some(m)) => (m.placement.unwrap_or(l.transform), m.pixels.width, m.pixels.height),
        _ => return vec![],
    };
    clip.rect_on_grid(&grid.pixel_to_document(w, h), w, h).map(|rect| vec![Region { layer, plane, rect }]).unwrap_or_default()
}

/// Records in the lineage how a patch preview changed what the canvas shows of a layer's pixels: from
/// the stored pixels to a patch, from one patch to the next (both rectangles), and back. The GPU then
/// uploads only those rectangles (`pixels_delta`, `layer_region`); any other preview goes whole.
fn record_preview(lineage: &mut Lineage, doc: &Document, old: Option<&PixelPreview>, new: Option<&PixelPreview>) {
    let patch = |p: Option<&PixelPreview>| p.and_then(|p| match p.target { PreviewTarget::Patch(r) => Some((p.layer, p.revision, r)), _ => None });
    let stored = |layer: Uuid| doc.layer(layer).map(|l| l.pixels_revision);
    match (patch(old), patch(new)) {
        (Some((a, from, r1)), Some((b, to, r2))) if a == b => lineage.record(a, Plane::Pixels, from, to, Some(r1.union(&r2))),
        (old_patch, new_patch) => {
            if let Some((layer, from, r)) = old_patch { if let Some(to) = stored(layer) { lineage.record(layer, Plane::Pixels, from, to, Some(r)); } }
            if let Some((layer, to, r)) = new_patch { if let Some(from) = stored(layer) { lineage.record(layer, Plane::Pixels, from, to, Some(r)); } }
        }
    }
}

/// Gives each layer's new pixels, changed only within a reported region, the halvings its old pixels
/// had, redone only there (`Raster::seed_halvings`): the GPU at a reduced zoom then uploads the region
/// without halving the whole layer again. Skips a layer whose transform moved between `before` and
/// `after` (bug 1): a spreading filter can grow a buffer and trim it back to the SAME size on a
/// SHIFTED grid, and `Raster::seed_halvings` only checks width and height -- it cannot see that the
/// grid itself moved, so the caller must refuse to seed from a different grid's halvings, which are
/// of different content at every index.
fn seed_halvings(before: &Document, after: &Document, regions: &[Region]) {
    let mut per_layer: HashMap<Uuid, PixelRect> = HashMap::new();
    for r in regions.iter().filter(|r| r.plane == Plane::Pixels) { per_layer.entry(r.layer).and_modify(|u| *u = u.union(&r.rect)).or_insert(r.rect); }
    for (layer, rect) in per_layer {
        let (Some(old_layer), Some(new_layer)) = (before.layer(layer), after.layer(layer)) else { continue };
        if old_layer.transform != new_layer.transform { continue; }
        if let (Some(old), Some(new)) = (&old_layer.pixels, &new_layer.pixels) { new.seed_halvings(old, rect); }
    }
}

fn check_dimensions(width: u32, height: u32) -> Result<(), CommandError> {
    if !(1..=MAX_SIDE as u32).contains(&width) || !(1..=MAX_SIDE as u32).contains(&height) {
        return Err(CommandError::Argument("width and height must be 1 to 30000".into()));
    }
    Ok(())
}

impl Engine {
    pub fn new() -> Engine { Engine::default() }
    /// An engine keeping its effects images in `effects` (tests give it small limits).
    pub fn with_effects_cache(effects: EffectsCache) -> Engine { Engine { effects, ..Engine::default() } }
    /// An engine whose documents keep at most `entries` history entries and `bytes` of pixels only
    /// history holds (tests give it small limits; `History::default` has the Mac's).
    pub fn with_history_limits(entries: usize, bytes: usize) -> Engine { Engine { history_limits: Some((entries, bytes)), ..Engine::default() } }
    /// The effects images this engine keeps (`EffectsCache`).
    pub fn effects_cache(&self) -> &EffectsCache { &self.effects }
    /// The selection clips this engine keeps (`SelectionClips`), one per document.
    pub fn selection_clips(&self) -> &SelectionClips { &self.clips }
    pub fn version() -> &'static str { env!("CARGO_PKG_VERSION") }

    /// Sessions are keyed by a fresh handle, independent of `Document.id` (the stable manifest
    /// id), so the same document can be open more than once and ids reassigned by rare
    /// collisions with a live session never happen.
    fn insert(&mut self, document: Document, path: Option<String>) -> Uuid {
        let handle = Uuid::new_v4();
        let history = self.history_limits.map_or_else(History::default, |(entries, bytes)| History::with_limits(entries, bytes));
        self.sessions.insert(handle, Session { document, history, path, preview: None, floating: None, lineage: Lineage::default() });
        self.order.push(handle);
        handle
    }
    /// A document of its own, with fresh history: a job's document (`jobs.rs`).
    pub fn insert_document(&mut self, document: Document) -> Uuid { self.insert(document, None) }
    pub(crate) fn insert_unsaved_document(&mut self,document:Document)->Uuid{let id=self.insert(document,None);self.sessions.get_mut(&id).unwrap().history.mark_never_saved();id}
    pub(crate) fn session(&self, id: Uuid) -> Result<&Session, CommandError> { self.sessions.get(&id).ok_or(CommandError::NoDocument) }
    fn session_mut(&mut self, id: Uuid) -> Result<&mut Session, CommandError> { self.sessions.get_mut(&id).ok_or(CommandError::NoDocument) }

    pub fn document_ids(&self) -> Vec<Uuid> { self.order.clone() }
    pub fn document(&self, id: Uuid) -> Option<&Document> { self.sessions.get(&id).map(|s| &s.document) }

    pub fn new_document(&mut self, width: u32, height: u32, empty_layer: bool) -> Result<Uuid, CommandError> {
        check_dimensions(width, height)?;
        let mut doc = Document::new(width, height);
        if empty_layer {
            let layer = Layer::blank("Layer 1", doc.size());
            doc.active_layer_id = Some(layer.id);
            doc.layers.push(layer);
        }
        Ok(self.insert(doc, None))
    }

    pub fn new_canvas(&mut self, width: u32, height: u32, resolution: f64, background: Option<[f64;3]>) -> Result<Uuid, CommandError> {
        check_dimensions(width, height)?;
        if width as u64*height as u64>MAX_PIXELS { return Err(CommandError::Argument("canvas exceeds 100 megapixels".into())); }
        if !resolution.is_finite() || !(1.0..=9600.0).contains(&resolution) || background.is_some_and(|c| c.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))) {
            return Err(CommandError::Argument("invalid resolution or background".into()));
        }
        let mut doc = Document::new(width, height); doc.resolution = resolution;
        let mut layer = Layer::blank(if background.is_some() { "Background" } else { "Layer 1" }, doc.size());
        if let Some(color) = background {
            let pixel = [color[0],color[1],color[2]].map(|v| (v*255.0).round() as u8);
            layer.pixels = Some(Raster::from_premultiplied(width,height,[pixel[0],pixel[1],pixel[2],255].repeat(width as usize*height as usize)));
        }
        doc.active_layer_id=Some(layer.id); doc.layers.push(layer);
        Ok(self.insert(doc,None))
    }

    pub fn open_package(&mut self, pkg: &Package, path: Option<String>) -> Result<Uuid, CommandError> {
        // `Document.id` is kept exactly as read from the manifest (stable across save/open,
        // to match the macOS format); the session handle from `insert` is what keeps two
        // open sessions from colliding, so no collision guard is needed here.
        let doc = package::open_package(pkg)?;
        Ok(self.insert(doc, path))
    }

    pub fn save_package(&self, id: Uuid) -> Result<Package, CommandError> {
        if self.session(id)?.floating.is_some(){return Err(CommandError::Refused("Apply or cancel the floating selection first".into()));}
        Ok(package::save_package(&self.session(id)?.document)?)
    }
    pub fn mark_saved(&mut self, id: Uuid, path: Option<String>) {
        if let Some(s) = self.sessions.get_mut(&id) { s.history.mark_saved(); if path.is_some() { s.path = path; } }
    }
    pub fn close_document(&mut self, id: Uuid) {
        adjust::camera_raw_tables::clear_cache();
        if let Some(s) = self.sessions.remove(&id) { self.clips.forget(s.document.id); }
        self.order.retain(|d| *d != id);
        self.effects.forget_spatial(id);
        self.effects.prune();
    }

    pub fn state(&self, id: Uuid) -> Result<DocumentState, CommandError> {
        let s = self.session(id)?;
        let doc = self.render_document(id)?;
        let d = &*doc;
        Ok(DocumentState {
            id, document_id: d.id, width: d.width, height: d.height, resolution: d.resolution, active_layer_id: d.active_layer_id,
            can_undo: s.history.can_undo(), can_redo: s.history.can_redo(), undo_depth: s.history.depth(),
            undo_entry_id: s.history.undo_entry_id(), is_modified: s.history.is_modified(),
            path: s.path.clone(),
            layers: d.layers.iter().map(|l| LayerState {
                movie: l.extra.movie.clone(),
                gif: l.extra.gif.as_ref().map(animation::GifAnimation::timeline),
                id: l.id, name: l.name.clone(), visible: l.visible, is_group: l.is_group, parent_id: l.parent_id,
                opacity: l.opacity, blend_mode: l.blend_mode, transform: l.transform,
                pixels_width: l.pixels.as_ref().map_or(0, |p| p.width), pixels_height: l.pixels.as_ref().map_or(0, |p| p.height),
                pixel_depth: l.pixels.as_ref().map_or(PixelDepth::Eight,Raster::depth), pixels_revision: l.pixels_revision, has_mask: l.mask.is_some(), has_pixels: l.has_pixels(),
                mask_width: l.mask.as_ref().map_or(0, |m| m.pixels.width), mask_height: l.mask.as_ref().map_or(0, |m| m.pixels.height),
                mask_revision: l.mask_revision, mask_enabled: l.mask.as_ref().map_or(true, |m| m.enabled),
                mask_linked: l.mask.as_ref().map_or(true, |m| m.is_linked()), mask_source_id: l.mask_source_id,
                mask_placement: l.mask.as_ref().and_then(|m| m.placement), mask_background: l.mask.as_ref().map_or(255, |m| m.background()),
                adjustment: l.extra.adjustment.clone(),text:l.extra.text.clone(),shape:l.extra.shape.clone(),effects:l.extra.effects.clone(),
            }).collect(),
            guides: d.guides.clone(),
            undrawn: d.undrawn(),
            selection: d.selection.as_ref().map(|s| SelectionState {
                revision: d.selection_revision, empty: s.is_empty(), bounds: s.bounds(),
                antialiased: s.antialiased, feather: s.feather, points: s.point_count(),
            }),
        })
    }

    /// The selection's outline for the marching ants, in document pixels, flat: the number of
    /// contours, then for each its number of points and their x, y. At most `OUTLINE_DETAIL_LIMIT`
    /// points are sent as they are; past that, and when the view shows fewer than one screen pixel
    /// per document pixel (`step` < 1, a power of two), the outline traced at that resolution
    /// (`selection_lod`): never more edges than the screen has pixels for. Empty with no selection.
    pub fn selection_outline(&self, id: Uuid, step: f64) -> Result<Vec<f64>, CommandError> {
        let doc = &self.session(id)?.document;
        let Some(selection) = &doc.selection else { return Ok(Vec::new()) };
        let points = selection.point_count();
        if points > OUTLINE_DETAIL_LIMIT && step < 1.0 {
            let contours = selection_lod(selection, doc.width, doc.height, step);
            let mut out = Vec::with_capacity(1 + contours.len() + 2 * contours.iter().map(Vec::len).sum::<usize>());
            out.push(contours.len() as f64);
            for c in &contours {
                out.push(c.len() as f64);
                for p in c { out.push(p.x); out.push(p.y); }
            }
            return Ok(out);
        }
        // The outline itself, written straight into the one flat buffer (final review F3: a
        // 4-million-point outline went through a Vec<Vec<Point>> first).
        let mut out = Vec::with_capacity(1 + selection.contours.len() + 2 * points);
        out.push(selection.contours.len() as f64);
        for c in selection.contours.iter() {
            out.push(c.len() as f64);
            for p in c { out.push(p[0] as f64 / SUBPIXEL); out.push(p[1] as f64 / SUBPIXEL); }
        }
        Ok(out)
    }

    /// What changed in `layer`'s pixels since revision `from`, as the canvas shows them (a preview's
    /// pixels have revisions of their own): an empty rectangle for nothing, a rectangle of the pixel
    /// grid, or None when the whole raster must be uploaded again (`Lineage::delta`).
    pub fn pixels_delta(&self, id: Uuid, layer: Uuid, from: u64) -> Result<Option<PixelRect>, CommandError> {
        let doc = self.render_document(id)?;
        let l = doc.layer(layer).ok_or(CommandError::NoLayer)?;
        Ok(self.session(id)?.lineage.delta(layer, Plane::Pixels, from, l.pixels_revision))
    }
    /// `pixels_delta` for the layer's mask as the canvas shows it, in the mask's own grid.
    pub fn mask_delta(&self, id: Uuid, layer: Uuid, from: u64) -> Result<Option<PixelRect>, CommandError> {
        let doc = self.render_document(id)?;
        let l = doc.layer(layer).ok_or(CommandError::NoLayer)?;
        Ok(self.session(id)?.lineage.delta(layer, Plane::Mask, from, l.mask_revision))
    }
    /// The pixels a Fill or a Gradient on `layer` (its mask when `mask`) paints, from the stored
    /// document (ruling C1; `ops::raster_edit::painted_pixels`): what decides whether the edit goes to the
    /// job worker, never the size the layer stores (a blank layer on a 100 MP canvas paints 100 MP, and so
    /// does a small layer's mask, grown to that canvas: Task 14a). An error where the edit is refused for
    /// its size, which the worker, seeing one layer, could not tell.
    pub fn edit_pixels(&self, id: Uuid, layer: Uuid, mask: bool) -> Result<u64, CommandError> {
        ops::raster_edit::painted_pixels(&self.session(id)?.document, layer, mask)
    }
    /// The preview showing on the canvas, if any.
    pub fn preview(&self, id: Uuid) -> Option<&PixelPreview> { self.sessions.get(&id).and_then(|s| s.preview.as_ref()) }
    /// The pixels the layer stores (its width times its height; 0 without pixels), whatever a preview
    /// shows: `state()` reports a previewed layer at the preview's size, which may be a reduced copy.
    pub fn stored_pixels(&self, id: Uuid, layer: Uuid) -> Result<u64, CommandError> {
        let l = self.session(id)?.document.layer(layer).ok_or(CommandError::NoLayer)?;
        Ok(l.pixels.as_ref().map_or(0, |p| p.width as u64 * p.height as u64))
    }
    /// The layer's mask as the canvas shows it (a gradient's mask preview in its place).
    pub fn mask_pixels(&self, id: Uuid, layer: Uuid) -> Result<Option<GrayRaster>, CommandError> {
        let doc = self.render_document(id)?;
        Ok(doc.layer(layer).ok_or(CommandError::NoLayer)?.mask.as_ref().map(|m| m.pixels.clone()))
    }
    /// The bytes of `rect` (in the raster's grid after `level` halvings) of the layer's pixels as the
    /// canvas shows them: what the GPU's partial upload sends. Through a patch preview, the rectangle
    /// is made from the stored pixels and the patch at full size and halved on its own, which equals
    /// the same part of the whole patched raster halved (every block lies inside the rectangle).
    pub fn layer_region(&self, id: Uuid, layer: Uuid, level: u32, rect: PixelRect) -> Result<Vec<u8>, CommandError> {
        let s = self.session(id)?;
        let patch = s.preview.as_ref().filter(|p| p.layer == layer).and_then(|p| match p.target { PreviewTarget::Patch(r) => Some((r, &p.raster)), _ => None });
        let stored = s.document.layer(layer).ok_or(CommandError::NoLayer)?.pixels.clone().ok_or_else(|| CommandError::Argument("the layer has no pixels".into()))?;
        let f = 1u32 << level;
        // Every level of the halving keeps whole 2 x 2 blocks while both sides stay above 1.
        let whole_blocks = (stored.width >> level.saturating_sub(1)) > 1 && (stored.height >> level.saturating_sub(1)) > 1;
        let raster = match patch {
            Some((prect, praster)) if whole_blocks => {
                let (x0, y0, w, h) = (rect.x * f, rect.y * f, rect.width * f, rect.height * f);
                let mut data = stored.cropped(x0, y0, w, h).into_bytes();
                for y in prect.y.max(y0)..(prect.y + prect.height).min(y0 + h) {
                    let (from, to) = (prect.x.max(x0), (prect.x + prect.width).min(x0 + w));
                    if from >= to { continue; }
                    let src = (((y - prect.y) * prect.width + (from - prect.x)) * 4) as usize;
                    let dst = (((y - y0) * w + (from - x0)) * 4) as usize;
                    data[dst..dst + ((to - from) * 4) as usize].copy_from_slice(&praster.bytes()[src..src + ((to - from) * 4) as usize]);
                }
                let mut region = Raster::from_premultiplied(w, h, data);
                for _ in 0..level { region = region.halved(); }
                return Ok(region.into_bytes());
            }
            _ => self.layer_raster(id, layer, level)?.ok_or_else(|| CommandError::Argument("the layer has no pixels".into()))?,
        };
        Ok(raster.cropped(rect.x, rect.y, rect.width, rect.height).into_bytes())
    }

    /// Whether a press at `at` lands inside a selection with something in it, by the winding rule:
    /// where a drag in New mode moves the outline instead of drawing (`canMoveSelection(at:)`,
    /// Selection.swift:256-260).
    pub fn selection_contains(&self, id: Uuid, at: Point) -> Result<bool, CommandError> {
        let doc = &self.session(id)?.document;
        Ok(doc.selection.as_ref().map_or(false, |s| !s.is_empty() && s.contains(at)))
    }

    /// The document as the canvas should show it: the stored one, or a copy with the open
    /// panel's preview substituted for one layer. Every render path reads this; `export_*` and
    /// the ops do not, because a preview is not committed. A patch preview keeps the stored pixels
    /// here, under the preview's revision: what reads the bytes asks `render_bytes`.
    pub(crate) fn render_document(&self, id: Uuid) -> Result<std::borrow::Cow<'_, Document>, CommandError> { self.displayed(id, false) }
    /// `render_document` with a patch preview drawn into the layer's pixels (made once per preview).
    pub(crate) fn render_bytes(&self, id: Uuid) -> Result<std::borrow::Cow<'_, Document>, CommandError> { self.displayed(id, true) }
    fn displayed(&self, id: Uuid, bytes: bool) -> Result<std::borrow::Cow<'_, Document>, CommandError> {
        let s = self.session(id)?;
        let Some(preview) = &s.preview else { return Ok(std::borrow::Cow::Borrowed(&s.document)); };
        let mut doc = s.document.clone();
        let followed = match &preview.target {
            PreviewTarget::Mask { pixels, placement } => {
                if let Some(m) = doc.layer_mut(preview.layer).and_then(|l| { l.mask_revision = preview.revision; l.mask.as_mut() }) {
                    m.pixels = pixels.clone();
                    // Where the commit will leave it: a mask gradient grows the mask past its layer (Task 14a).
                    m.placement = *placement;
                }
                return Ok(std::borrow::Cow::Owned(doc));
            }
            PreviewTarget::Patch(_) => {
                if let Some(layer) = doc.layer_mut(preview.layer) {
                    layer.pixels_revision = preview.revision;
                    if bytes { layer.pixels = layer.pixels.as_ref().map(|stored| preview.patched(stored)); }
                }
                return Ok(std::borrow::Cow::Owned(doc));
            }
            PreviewTarget::Pixels { followed } => followed.clone(),
        };
        if let Some(layer) = doc.layer_mut(preview.layer) {
            // A preview may come from a reduced copy (preview.rs): effects, measured in the layer's
            // pixels, shrink with it, so they show at the size the committed layer will draw them.
            let density = |width: u32, t: &LayerTransform| width as f64 / t.size.width;
            let scaled = match (layer.pixels.as_ref(), layer.extra.effects.as_ref()) {
                (Some(stored), Some(effects)) => {
                    let factor = density(preview.raster.width, &preview.transform) / density(stored.width, &layer.transform);
                    (factor != 1.0).then(|| effects.scaled(factor))
                }
                _ => None,
            };
            if let Some(effects) = scaled { layer.extra.effects = Some(effects); }
            layer.pixels = Some(preview.raster.clone());
            layer.pixels_revision = preview.revision;
            layer.transform = preview.transform;
            // A pixel gradient's covering mask, carried onto the grown grid this preview shows
            // (T9-6, fix round 1): the same substitution the Mask target does above, so a covering
            // mask is never sampled against the wrong (un-grown) pixel count.
            if let Some(m) = followed {
                if let Some(mask) = layer.mask.as_mut() { mask.pixels = m; }
                layer.mask_revision = preview.followed_revision;
            }
            if let Some(placement)=preview.mask_placement {if let Some(mask)=layer.mask.as_mut(){mask.placement=placement;layer.mask_revision=preview.revision;}}
        }
        Ok(std::borrow::Cow::Owned(doc))
    }
    pub fn set_preview(&mut self, id: Uuid, request: Option<PreviewRequest>) -> Result<Dirty, CommandError> {
        // A request that would compute the pixels already showing keeps them: the settled request
        // after a Grain drag (full size either way) would otherwise recompute the whole layer.
        // The key includes what the pixels were computed FROM (the stored layer's revision and
        // placement, and the selection's revision), so an edit that forgets to clear the preview
        // can never be answered with stale pixels (phase 3 open item N3).
        let s = self.session(id)?;
        if let (Some(r), Some(current)) = (&request, &s.preview) {
            if current.answers(r, &PreviewSource::of(&s.document, r.layer())) { return Ok(Dirty::default()); }
        }
        let revision = { self.preview_revision += 1; PREVIEW_REVISION_BASE + self.preview_revision };
        let s = self.sessions.get_mut(&id).ok_or(CommandError::NoDocument)?;
        let layers: Vec<Uuid> = s.preview.iter().map(|p| p.layer).chain(request.iter().map(|r| r.layer())).collect();
        let clips = &self.clips;
        let mut next = request.as_ref().and_then(|r| preview::compute_preview_with_previous(&s.document, clips, r, revision, s.preview.as_ref()));
        if let (Some(old), Some(new)) = (s.preview.as_ref(), next.as_mut()) {
            // Compare the newly computed mask, rather than assuming the source or
            // geometry stayed unchanged. Equality includes dimensions and every
            // byte; different pixels, masks or preview limits keep a fresh revision.
            if old.layer == new.layer {
                if let (PreviewTarget::Pixels { followed: Some(before) }, PreviewTarget::Pixels { followed: Some(after) }) = (&old.target, &mut new.target) {
                    if ((before.width, before.height) == (after.width, after.height) && before.same_pixels(after)) || before == after {
                        *after = before.clone();
                        new.followed_revision = old.followed_revision;
                    }
                }
            }
        }
        record_preview(&mut s.lineage, &s.document, s.preview.as_ref(), next.as_ref());
        s.preview = next;
        Ok(Dirty::pixels(layers))
    }
    pub(crate) fn clear_preview(&mut self, id: Uuid) {
        if let Ok(s) = self.session_mut(id) {
            record_preview(&mut s.lineage, &s.document, s.preview.as_ref(), None);
            s.preview = None;
        }
    }
    pub fn keep_job_preview(&mut self, id: Uuid, layer: Uuid, stamp: LayerStamp, output: JobOutput, pixels: Raster, followed: Option<GrayRaster>, display: Option<Raster>) -> Result<Dirty, CommandError> {
        let doc=&self.session(id)?.document;
        let own=doc.layer(layer).ok_or(CommandError::NoLayer)?;
        if LayerStamp::of(doc,own)!=stamp {return Err(CommandError::Refused(jobs::LAYER_CHANGED.into()));}
        if output.pixels!=Some((pixels.width,pixels.height)) || followed.as_ref().map(|m|(m.width,m.height))!=output.mask || !output.transform.is_valid()
            || pixels.width as i64>MAX_SIDE || pixels.height as i64>MAX_SIDE
            || doc.used_pixels().saturating_sub(own.pixels.as_ref().map_or(0,|p|p.width as u64*p.height as u64))+pixels.width as u64*pixels.height as u64>MAX_PIXELS {
            return Err(CommandError::Argument("invalid preview result".into()));
        }
        if display.as_ref().map(|d|(d.width,d.height))!=output.display.map(|d|(d.width,d.height)){return Err(CommandError::Argument("invalid preview halving".into()));}
        if let (Some(d),Some(spec))=(display,output.display) {if !pixels.adopt(spec.level,d){return Err(CommandError::Argument("invalid preview halving".into()));}}
        else if output.transform==own.transform {
            if let Some(parent)=&own.pixels {if let Some(rect)=output.regions.iter().filter(|(p,_)|*p==Plane::Pixels).map(|(_,r)|*r).reduce(|a,b|a.union(&b)){pixels.seed_halvings(parent,rect);}}
        }
        let source=PreviewSource::of(doc,layer);
        self.preview_revision+=1;let revision=PREVIEW_REVISION_BASE+self.preview_revision;
        let next=PixelPreview::new(layer,pixels,output.transform,revision,&PreviewRequest::ContentFill{layer},source,PreviewTarget::Pixels{followed});
        let s=self.sessions.get_mut(&id).unwrap();record_preview(&mut s.lineage,&s.document,s.preview.as_ref(),Some(&next));s.preview=Some(next);
        Ok(Dirty::pixels(vec![layer]))
    }

    pub fn keep_text_preview(&mut self,id:Uuid,layer:Uuid,stamp:LayerStamp,style:serde_json::Value,image:Raster)->Result<Dirty,CommandError>{
        let doc=self.document(id).ok_or(CommandError::NoDocument)?;
        let original=doc.layer(layer).ok_or(CommandError::NoLayer)?;
        if LayerStamp::of(doc,original)!=stamp{return Err(CommandError::Refused(jobs::LAYER_CHANGED.into()));}
        let source=PreviewSource::of(doc,layer);let mut next=doc.clone();
        ops::text::install(&mut next,Some(layer),style,image,Point{x:0.0,y:0.0})?;
        let shown=next.layer(layer).unwrap();
        self.preview_revision+=1;let revision=PREVIEW_REVISION_BASE+self.preview_revision;
        let mut preview=PixelPreview::new(layer,shown.pixels.clone().unwrap(),shown.transform,revision,&PreviewRequest::Text{layer},source,PreviewTarget::Pixels{followed:None});
        preview.mask_placement=Some(shown.mask.as_ref().and_then(|m|m.placement));
        let s=self.sessions.get_mut(&id).unwrap();record_preview(&mut s.lineage,&s.document,s.preview.as_ref(),Some(&preview));s.preview=Some(preview);
        Ok(Dirty::pixels(vec![layer]))
    }

    /// Runs `f` on a copy of the document; on success the copy replaces it and the original goes to history.
    /// `f` reads the selection's clip through the engine's cache (`SelectionClips`).
    pub(crate) fn edit<F>(&mut self, id: Uuid, f: F) -> Result<Dirty, CommandError>
    where F: FnOnce(&mut Document, &SelectionClips) -> Result<Dirty, CommandError> {
        self.edit_with_change(id,false,f)
    }
    pub(crate) fn edit_with_change<F>(&mut self,id:Uuid,confirmed:bool,f:F)->Result<Dirty,CommandError>
    where F:FnOnce(&mut Document,&SelectionClips)->Result<Dirty,CommandError>{
        let s = self.sessions.get_mut(&id).ok_or(CommandError::NoDocument)?;
        let mut next = s.document.clone();
        let mut dirty = f(&mut next, &self.clips)?;
        animation::capture_edits(&s.document, &mut next)?;
        if next.layers.iter().any(|l| l.extra.gif.is_some() && s.document.layer(l.id).is_some_and(|old| old.pixels_revision != l.pixels_revision)) {
            dirty = Dirty::everything();
        }
        // The active layer is selection, not content: a command that only moves it (SetActiveLayer)
        // still applies, but records no history entry and so leaves redo intact, as macOS does.
        let content_changed = confirmed || !next.same_content(&s.document);
        renew_revisions(&s.document, &mut next, &mut self.revision);
        s.lineage.record_edit(&s.document, &next, &dirty.regions);
        seed_halvings(&s.document, &next, &dirty.regions);
        let before = std::mem::replace(&mut s.document, next);
        if content_changed { s.history.push(before); s.history.trim(&s.document); }
        self.clips.retain_current(&s.document);
        Ok(dirty)
    }

    pub fn execute(&mut self, handle: Uuid, command: Command) -> Result<Dirty, CommandError> {
        if self.session(handle)?.floating.is_some() { return Err(CommandError::Refused("Apply or cancel the floating selection first".into())); }
        self.clear_preview(handle);
        if let Command::SelectGifFrame { id, index } = command { return self.select_gif_frame(handle, id, index); }
        self.edit(handle, |doc, clips| match command {
            Command::SelectGifFrame { .. } => unreachable!(),
            Command::EditGif { id, edit } => { animation::edit(doc, id, edit)?; Ok(Dirty::everything()) },
            Command::AddBlankLayer => { ops::layers::add_blank_layer(doc)?; Ok(Dirty::structure()) }
            Command::GrabMovieFrame { id } => {
                let index=doc.index_of(id).ok_or(CommandError::NoLayer)?;
                let src=&doc.layers[index];
                let link=src.extra.movie.as_ref().ok_or(CommandError::NoLayer)?;
                let pixels=src.pixels.as_ref().ok_or(CommandError::NoLayer)?;
                if doc.layers.len()>=crate::MAX_LAYERS || u64::from(pixels.width)*u64::from(pixels.height)>MAX_PIXELS.saturating_sub(doc.used_pixels()){
                    return Err(CommandError::Refused("Frame exceeds the project budget".into()));
                }
                let mut still=Layer::with_pixels(&format!("{} · {:.2}s",src.name,link.seconds),pixels.clone(),src.transform.origin);
                still.transform=src.transform;still.parent_id=src.parent_id;
                doc.active_layer_id=Some(still.id);doc.layers.insert(index+1,still);Ok(Dirty::structure())
            }
            Command::EditLayer { id,name,visible,opacity,mode,transform } => {
                if let Some(v)=name { ops::layers::rename_layer(doc,id,&v)?; }
                if let Some(v)=visible { ops::layers::set_layer_visible(doc,id,v)?; }
                if let Some(v)=opacity { ops::appearance::set_opacity(doc,id,v)?; }
                if let Some(v)=mode { ops::appearance::set_blend_mode(doc,id,v)?; }
                if let Some(v)=transform { ops::transform::set_transform(doc,id,v)?; }
                Ok(Dirty::structure())
            }
            Command::RenameLayer { id, name } => { ops::layers::rename_layer(doc, id, &name)?; Ok(Dirty::structure()) }
            Command::SetLayersVisible { ids, visible } => {
                for id in ids { ops::layers::set_layer_visible(doc, id, visible)?; }
                Ok(Dirty::structure())
            }
            Command::SetLayerVisible { id, visible } => { ops::layers::set_layer_visible(doc, id, visible)?; Ok(Dirty::structure()) }
            Command::DeleteLayer { id } => { ops::layers::delete_layer(doc, id)?; Ok(Dirty::structure()) }
            Command::SetActiveLayer { id } => { ops::layers::set_active_layer(doc, id)?; Ok(Dirty::structure()) }
            Command::CanvasSize { width, height, anchor, fill } => {
                *doc = ops::canvas_size::canvas_size(doc, ops::canvas_size::CanvasSizeOptions { width, height, anchor, fill, content_offset: None })?;
                // Canvas Size, Crop and Image Size make a new document on the Mac, which drops the
                // selection in the same undo step (ImageResizer.swift:109-116).
                doc.selection = None;
                Ok(Dirty::everything())
            }
            Command::Crop { x, y, width, height } => {
                if ![x, y, width, height].iter().all(|v| v.is_finite()) || width < 1.0 || height < 1.0 || width > MAX_SIDE as f64 || height > MAX_SIDE as f64 {
                    return Err(CommandError::Argument("crop rectangle out of range".into()));
                }
                // Round both edges of the rect and derive width/height from their difference,
                // instead of rounding x and width independently, so the right and bottom edges
                // land exactly where they were dragged instead of drifting by a pixel.
                let x0 = x.round(); let x1 = (x + width).round();
                let y0 = y.round(); let y1 = (y + height).round();
                *doc = ops::canvas_size::canvas_size(doc, ops::canvas_size::CanvasSizeOptions {
                    width: (x1 - x0) as u32, height: (y1 - y0) as u32, anchor: 4, fill: None,
                    content_offset: Some(Point { x: -x0, y: -y0 }) })?;
                doc.selection = None;
                Ok(Dirty::everything())
            }
            Command::FlipCanvas { horizontal } => {
                ops::flip::flip_canvas(doc, horizontal);
                ops::selection::flip_selection(doc, horizontal);
                Ok(Dirty::structure())
            }
            Command::RotateCanvas { clockwise } => {
                ops::rotate::rotate_canvas(doc, clockwise);
                Ok(Dirty::everything())
            }
            Command::ImageSize { width, height, resolution, sampling } => {
                *doc = ops::image_size::image_size(doc, ops::image_size::ImageSizeOptions { width, height, resolution, sampling })?;
                doc.selection = None;
                Ok(Dirty::everything())
            }
            Command::SetLayerOpacity { id, opacity } => { ops::appearance::set_opacity(doc, id, opacity)?; Ok(Dirty::structure()) }
            Command::SetLayersOpacity { ids, opacity } => { ops::appearance::set_opacity_many(doc, &ids, opacity)?; Ok(Dirty::structure()) }
            Command::SetLayerBlendMode { id, mode } => { ops::appearance::set_blend_mode(doc, id, mode)?; Ok(Dirty::structure()) }
            Command::AddGroup => { ops::hierarchy::add_group(doc)?; Ok(Dirty::structure()) }
            Command::GroupLayers { ids } => { ops::hierarchy::group_layers(doc, &ids)?; Ok(Dirty::structure()) }
            Command::UngroupLayers { id } => { ops::hierarchy::ungroup_layers(doc, id)?; Ok(Dirty::structure()) }
            Command::PlaceLayer { id, parent, above, at_bottom } => { ops::hierarchy::place_layer(doc, id, parent, above, at_bottom)?; Ok(Dirty::structure()) }
            Command::MoveLayerBy { id, offset } => { ops::hierarchy::move_layer_by(doc, id, offset)?; Ok(Dirty::structure()) }
            Command::DuplicateLayers { ids, dx, dy } => {
                ops::hierarchy::duplicate_selected(doc, &ids, dx, dy)?;
                Ok(Dirty::structure())
            }
            Command::DuplicateLayer { id } => { ops::hierarchy::duplicate_layer(doc, id)?; Ok(Dirty::structure()) }
            Command::LayerViaCopy { id, mask } => { ops::clipboard::layer_via_copy(doc, id, mask)?; Ok(Dirty::everything()) }
            Command::BrushStroke { id, mask, brush } => ops::brush::paint(doc, clips, id, mask, &brush),
            Command::WarpStroke { id, mask, warp } => ops::warp::apply_reference(doc, clips, id, mask, &warp),
            Command::ContentAwareFill { id } => ops::content_fill::apply(doc,clips,id),
            Command::SetLayerEffects {id,effects}=>{
                if effects.as_ref().is_some_and(|e|!e.is_valid()){return Err(CommandError::Argument("invalid layer effects".into()));}
                let layer=doc.layer_mut(id).ok_or(CommandError::NoLayer)?;
                if layer.is_group||layer.is_adjustment()||layer.pixels.is_none(){return Err(CommandError::Refused("Select a pixel layer for layer effects".into()));}
                layer.extra.effects=effects;Ok(Dirty::structure())
            }
            Command::CutPixels { id, mask } => {
                let selection = doc.selection.clone();
                if selection.is_none() { ops::selection::select_all(doc); }
                ops::selection::clear_selected(doc, clips, id, mask)?;
                doc.selection = selection;
                Ok(Dirty::pixels(vec![id]))
            }
            Command::DuplicateLayersTo {ids,parent,above,at_bottom} => {ops::hierarchy::duplicate_selected_to(doc,&ids,parent,above,at_bottom)?;Ok(Dirty::structure())}
            Command::DuplicateLayerTo { id, parent, above, at_bottom } => { ops::hierarchy::duplicate_layer_to(doc, id, parent, above, at_bottom)?; Ok(Dirty::structure()) }
            Command::DuplicateLayerTransformed { id, transform } => { let copy = ops::hierarchy::duplicate_layer(doc, id)?; ops::transform::set_transform(doc, copy, transform)?; Ok(Dirty::structure()) }
            Command::DeleteLayers { ids, bake } => {
                let baked: Vec<Uuid> = if bake {
                    ops::hierarchy::clip_dependents(doc, &ids).into_iter().filter(|d| doc.layer(*d).map_or(false, |l| l.has_pixels())).collect()
                } else { Vec::new() };
                ops::hierarchy::delete_layers(doc, &ids, bake)?;
                Ok(Dirty::pixels(baked))
            }
            Command::SetLayerTransform { id, transform } => { ops::transform::set_transform(doc, id, transform)?; Ok(Dirty::structure()) }
            Command::AlignLayers { ids, alignment } => { ops::align::align(doc, &ids, alignment)?; Ok(Dirty::structure()) }
            Command::DistributeLayers { ids, distribution } => { ops::align::distribute(doc, &ids, distribution)?; Ok(Dirty::structure()) }
            Command::TransformLayers { ids, bounds, draft } => { ops::transform::transform_group(doc, &ids, &bounds, &draft)?; Ok(Dirty::structure()) }
            Command::FlipLayers { ids, horizontal } => { ops::transform::flip_layers(doc, &ids, horizontal)?; Ok(Dirty::structure()) }
            Command::NudgeLayers { ids, dx, dy } => { ops::transform::nudge(doc, &ids, dx, dy)?; Ok(Dirty::structure()) }
            Command::DistortLayer { id, transform, corners } => { ops::distort::distort_layer(doc, id, &transform, &corners)?; Ok(Dirty::pixels(vec![id])) }
            Command::DistortLayers { ids, bounds, draft, corners } => {
                let touched = ops::transform::members(doc, &ids);
                ops::distort::distort_group(doc, &ids, &bounds, &draft, &corners)?;
                Ok(Dirty::pixels(touched))
            }
            Command::SetMaskPlacement { id, placement } => { ops::transform::set_mask_placement(doc, id, placement)?; Ok(Dirty::structure()) }
            Command::AddMask { id, revealing } => { ops::masks::add_mask(doc, id, revealing)?; Ok(Dirty::structure()) }
            Command::DeleteMask { id } => { ops::masks::delete_mask(doc, id)?; Ok(Dirty::structure()) }
            Command::SetMaskEnabled { id, enabled } => { ops::masks::set_mask_enabled(doc, id, enabled)?; Ok(Dirty::structure()) }
            Command::SetMaskLinked { id, linked } => { ops::masks::set_mask_linked(doc, id, linked)?; Ok(Dirty::structure()) }
            Command::InvertMask { id } => { ops::adjust::invert_layer_with(doc, clips, id, true)?; Ok(Dirty::structure().within(selection_regions(doc, clips, id, Plane::Mask))) }
            Command::FillMask { id, white } => { ops::masks::fill_mask(doc, id, white)?; Ok(Dirty::structure()) }
            Command::BlurMask { id, radius } => { ops::masks::blur_mask(doc, id, radius)?; Ok(Dirty::structure()) }
            Command::CopyMask { from, to } => { ops::masks::copy_mask(doc, from, to)?; Ok(Dirty::structure()) }
            Command::ToggleLayersClipping { ids } => {
                ops::hierarchy::toggle_selected_clipping(doc, &ids)?;
                Ok(Dirty::structure())
            }
            Command::ToggleClipping { id } => { ops::hierarchy::toggle_clipping(doc, id)?; Ok(Dirty::structure()) }
            Command::ReleaseClipping { id } => { ops::hierarchy::release_clipping(doc, id)?; Ok(Dirty::structure()) }
            Command::LinkMask { source, target } => { ops::hierarchy::link_mask(doc, source, target)?; Ok(Dirty::structure()) }
            Command::MergeLayers { ids } => { let m = ops::merge::merge(doc, &ids)?; Ok(Dirty::pixels(vec![m])) }
            // Inside a selection these change only what the selection reaches on the layer's grid.
            Command::ApplyAdjustment { id, adjustment } => {
                ops::adjust::apply_adjustment_to_layer_with(doc, clips, id, &adjustment)?;
                Ok(Dirty::pixels(vec![id]).within(selection_regions(doc, clips, id, Plane::Pixels)))
            }
            Command::ConvertLayersDepth { ids, depth } => {
                let changed = ops::layers::convert_selected_depth(doc, &ids, depth)?;
                Ok(Dirty::pixels(changed))
            }
            Command::ConvertPixelDepth { id, depth } => {
                if depth==PixelDepth::Hdr {return Err(CommandError::Argument("Choose 8-bit or 16-bit conversion".into()));}
                let layer=doc.layer_mut(id).ok_or(CommandError::NoLayer)?;
                if layer.extra.gif.is_some() && depth!=PixelDepth::Eight {return Err(CommandError::Refused("GIF animation frames use 8-bit pixels".into()));}
                if layer.is_group || layer.extra.adjustment.is_some() {return Err(CommandError::Refused("Select a pixel layer".into()));}
                let pixels=layer.pixels.as_ref().ok_or(CommandError::Refused("The layer has no pixels".into()))?;
                layer.set_pixels(Some(pixels.to_depth(depth)));
                Ok(Dirty::pixels(vec![id]))
            }
            Command::InvertPixels { id, mask } => {
                ops::adjust::invert_layer_with(doc, clips, id, mask)?;
                let plane = if mask { Plane::Mask } else { Plane::Pixels };
                Ok(Dirty::pixels(if mask { vec![] } else { vec![id] }).within(selection_regions(doc, clips, id, plane)))
            }
            Command::ApplyFilter { id, params } => {
                ops::adjust::apply_filter_with(doc, clips, id, &params)?;
                Ok(Dirty::pixels(vec![id]).within(selection_regions(doc, clips, id, Plane::Pixels)))
            }
            Command::AddAdjustmentLayer { kind, seed, shadows, highlights } => {
                let gradient = match (shadows, highlights) { (Some(s), Some(h)) => Some((s, h)), _ => None };
                ops::adjust::add_adjustment_layer(doc, kind, seed, gradient)?; Ok(Dirty::structure())
            }
            Command::SetAdjustment { id, adjustment } => { ops::adjust::set_adjustment(doc, id, &adjustment)?; Ok(Dirty::structure()) }
            Command::SelectShape { kind, points, mode, antialiased } => { ops::selection::select_shape(doc, kind, &points, mode, antialiased)?; Ok(Dirty::structure()) }
            Command::SelectAll => { ops::selection::select_all(doc); Ok(Dirty::structure()) }
            Command::Deselect => { ops::selection::deselect(doc); Ok(Dirty::structure()) }
            Command::InvertSelection => { ops::selection::invert_selection(doc); Ok(Dirty::structure()) }
            Command::MoveSelection { dx, dy } => { ops::selection::move_selection(doc, dx, dy)?; Ok(Dirty::structure()) }
            Command::ExpandSelection { amount } => { ops::selection::resize_selection(doc, amount as i64)?; Ok(Dirty::structure()) }
            Command::ContractSelection { amount } => { ops::selection::resize_selection(doc, -(amount as i64))?; Ok(Dirty::structure()) }
            Command::FeatherSelection { amount } => { ops::selection::feather_selection(doc, amount)?; Ok(Dirty::structure()) }
            Command::MagicWand { at, mode, settings, antialiased } => { ops::selection::magic_wand_select(doc, at, mode, &settings, antialiased)?; Ok(Dirty::structure()) }
            Command::LoadLayerSelection { id, mode, antialiased } => { ops::selection::load_layer_selection(doc, id, mode, antialiased)?; Ok(Dirty::structure()) }
            Command::LoadMaskSelection { id, mode, antialiased } => { ops::selection::load_mask_selection(doc, id, mode, antialiased)?; Ok(Dirty::structure()) }
            Command::ClearSelectedPixels { id, mask } => {
                ops::selection::clear_selected(doc, clips, id, mask)?;
                let plane = if mask { Plane::Mask } else { Plane::Pixels };
                Ok(Dirty::pixels(if mask { vec![] } else { vec![id] }).within(selection_regions(doc, clips, id, plane)))
            }
            Command::AddMaskFromSelection { id, revealing } => { ops::selection::add_mask_from_selection(doc, clips, id, revealing)?; Ok(Dirty::structure()) }
            Command::Fill { id, mask, color } => {
                ops::raster_edit::paint_layer(doc, clips, id, mask, &ops::raster_edit::Paint::Fill(color))?;
                let plane = if mask { Plane::Mask } else { Plane::Pixels };
                Ok(Dirty::pixels(if mask { vec![] } else { vec![id] }).within(selection_regions(doc, clips, id, plane)))
            }
            Command::Gradient { id, mask, gradient } => {
                ops::raster_edit::paint_layer(doc, clips, id, mask, &ops::raster_edit::Paint::Gradient(gradient))?;
                let plane = if mask { Plane::Mask } else { Plane::Pixels };
                Ok(Dirty::pixels(if mask { vec![] } else { vec![id] }).within(selection_regions(doc, clips, id, plane)))
            }
            Command::SetShapeAppearance {id,edit} => {ops::shape::edit_appearance(doc,id,&edit)?; Ok(Dirty::structure())}
            Command::AddShape { shape, color, stroke } => { ops::shape::add_styled(doc, &shape, color, stroke.as_ref())?; Ok(Dirty::structure()) }
        })
    }

    /// A preview is a live, uncommitted gesture: when one is showing, undo and redo spend
    /// themselves cancelling it rather than reaching past it into real history, or the keystroke
    /// that dismisses an open panel would also silently rewind an unrelated earlier edit.
    fn drop_preview(&mut self, id: Uuid) -> bool {
        let had = self.session(id).map_or(false, |s| s.preview.is_some());
        self.clear_preview(id);
        had
    }
    pub fn undo(&mut self, id: Uuid) -> Result<Dirty, CommandError> {
        if self.session(id)?.floating.is_some(){self.cancel_floating(id)?;return Ok(Dirty::everything());}
        if self.drop_preview(id) { return Ok(Dirty::everything()); }
        let s = self.sessions.get_mut(&id).ok_or(CommandError::NoDocument)?;
        if let Some(before) = s.history.undo(&s.document) {
            let after = std::mem::replace(&mut s.document, before);
            s.lineage.record_return(&after, &s.document);
            s.history.trim(&s.document);
        }
        self.clips.retain_current(&s.document);
        Ok(Dirty::everything())
    }
    pub fn redo(&mut self, id: Uuid) -> Result<Dirty, CommandError> {
        if self.session(id)?.floating.is_some(){return Err(CommandError::Refused("Apply or cancel the floating selection first".into()));}
        if self.drop_preview(id) { return Ok(Dirty::everything()); }
        let s = self.sessions.get_mut(&id).ok_or(CommandError::NoDocument)?;
        if let Some(after) = s.history.redo(&s.document) {
            let before = std::mem::replace(&mut s.document, after);
            s.lineage.record_return(&before, &s.document);
            s.history.trim(&s.document);
        }
        self.clips.retain_current(&s.document);
        Ok(Dirty::everything())
    }
    /// Drops the last history entry and returns to the state before it, leaving no redo: for a
    /// gesture the user cancelled, such as Escape during an Alt-drag duplicate. Unlike undo/redo,
    /// an explicit revert always runs even while a preview is showing: it is an unambiguous
    /// request to discard changes, and a no-op here would be a silent failure of that request.
    pub fn revert(&mut self, id: Uuid) -> Result<Dirty, CommandError> {
        self.clear_preview(id);
        let s = self.sessions.get_mut(&id).ok_or(CommandError::NoDocument)?;
        if let Some(before) = s.history.revert() {
            let after = std::mem::replace(&mut s.document, before);
            s.lineage.record_return(&after, &s.document);
        }
        self.clips.retain_current(&s.document);
        Ok(Dirty::everything())
    }

    pub fn import_image(&mut self, id: Option<Uuid>, bytes: &[u8], name: &str, at: Option<Point>) -> Result<Uuid, CommandError> {
        if psd::matches(bytes) { return self.import_psd(id, bytes, at).map(|(id, _)| id); }
        if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") { return self.import_gif(id, bytes, name, at); }
        let raster = decode_image(bytes)?.raster;
        match id {
            Some(id) => {
                self.edit(id, |doc, _| { ops::layers::import_raster(doc, raster, name, at)?; Ok(Dirty::structure()) })?;
                Ok(id)
            }
            None => {
                let mut doc = Document::new(raster.width, raster.height);
                ops::layers::import_raster(&mut doc, raster, name, None)?;
                let id = self.insert(doc, None);
                // A fresh import has content that is not on disk: mark as modified.
                let s = self.session_mut(id)?;
                s.history.mark_never_saved();
                Ok(id)
            }
        }
    }

    pub fn import_movie(&mut self, id: Option<Uuid>, image: Raster, name: &str, movie: MovieLink, at: Option<Point>) -> Result<Uuid, CommandError> {
        if !movie.valid() { return Err(ProjectError::Invalid.into()); }
        let (width,height)=(image.width,image.height);
        let add=|doc:&mut Document| {
            let layer=ops::layers::import_raster(doc,image,name,at)?;
            doc.layer_mut(layer).unwrap().extra.movie=Some(movie);
            Ok(Dirty::structure())
        };
        if let Some(id)=id { self.edit(id,|doc,_|add(doc))?; return Ok(id); }
        let mut doc=Document::new(width,height); add(&mut doc)?;
        let id=self.insert(doc,None); self.session_mut(id)?.history.mark_never_saved(); Ok(id)
    }

    pub fn movie_frame(&mut self, id:Uuid, layer:Uuid, image:Raster, movie:MovieLink, commit:bool) -> Result<(),CommandError> {
        if !movie.valid() { return Err(ProjectError::Invalid.into()); }
        let doc=self.document(id).ok_or(CommandError::NoDocument)?;
        let original=doc.layer(layer).filter(|l|l.extra.movie.is_some()).ok_or(CommandError::NoLayer)?;
        if commit {
            self.clear_preview(id);
            self.edit(id, |doc,_| {
                let old=doc.layer(layer).and_then(|l|l.pixels.as_ref()).ok_or(CommandError::NoLayer)?;
                let used_without_poster=doc.used_pixels().saturating_sub(u64::from(old.width)*u64::from(old.height));
                if u64::from(image.width)*u64::from(image.height)>MAX_PIXELS.saturating_sub(used_without_poster) {
                    return Err(CommandError::Refused("The replacement movie exceeds the project pixel budget".into()));
                }
                let l=doc.layer_mut(layer).unwrap(); l.set_pixels(Some(image)); l.extra.movie=Some(movie);
                Ok(Dirty::pixels(vec![layer]))
            })?;
        } else {
            let source=PreviewSource::of(doc,layer); let transform=original.transform;
            self.preview_revision+=1;
            let preview=PixelPreview::new(layer,image,transform,PREVIEW_REVISION_BASE+self.preview_revision,&PreviewRequest::Movie{layer},source,PreviewTarget::Pixels{followed:None});
            let s=self.sessions.get_mut(&id).unwrap();
            record_preview(&mut s.lineage,&s.document,s.preview.as_ref(),Some(&preview)); s.preview=Some(preview);
        }
        Ok(())
    }

    pub fn import_gif(&mut self, id: Option<Uuid>, bytes: &[u8], name: &str, at: Option<Point>) -> Result<Uuid, CommandError> {
        if let Some(id) = id {
            let doc = &self.session(id)?.document;
            let used_sources: usize = doc.layers.iter().filter_map(|l| l.extra.gif.as_ref()).map(|g| g.source.data.len()).sum();
            if bytes.len() > animation::TOTAL_SOURCE_BYTE_LIMIT.saturating_sub(used_sources) { return Err(ImportError::OverBudget.into()); }
            if bytes.len() >= 10 {
                let width = u16::from_le_bytes([bytes[6], bytes[7]]) as u64;
                let height = u16::from_le_bytes([bytes[8], bytes[9]]) as u64;
                if width * height > MAX_PIXELS.saturating_sub(doc.used_pixels()) { return Err(ImportError::OverBudget.into()); }
            }
        }
        let animation = animation::GifAnimation::new(animation::GifSource::decode(bytes)?);
        let pixels = animation.frame(0)?;
        let (width, height) = (pixels.width, pixels.height);
        let import = |doc: &mut Document| -> Result<(), CommandError> {
            let layer = ops::layers::import_raster(doc, pixels, name, at)?;
            doc.layer_mut(layer).unwrap().extra.gif = Some(animation);
            animation::validate_document(doc)
        };
        if let Some(id) = id {
            self.edit(id, |doc, _| { import(doc)?; Ok(Dirty::structure()) })?;
            Ok(id)
        } else {
            let mut doc = Document::new(width, height);
            import(&mut doc)?;
            let id = self.insert(doc, None);
            self.session_mut(id)?.history.mark_never_saved();
            Ok(id)
        }
    }

    pub fn gif_thumbnail(&self, doc: Uuid, layer: Uuid, index: usize) -> Result<Vec<u8>, CommandError> {
        let animation = self.session(doc)?.document.layer(layer).and_then(|l| l.extra.gif.as_ref())
            .ok_or_else(|| CommandError::Argument("Layer has no animation".into()))?;
        let reference = animation.references().into_iter().find(|f| f.index == index).ok_or_else(|| CommandError::Argument("Unknown animation frame".into()))?;
        let thumbnail = if let Some(pixels) = animation.frame_pixels.get(&index) {
            let level = compositor::prefilter_level(pixels.width, pixels.height, pixels.width.max(pixels.height) as f64 / 96.0);
            pixels.reduced(level)
        } else { animation.source.frames[reference.source_index].thumbnail.clone() };
        Ok(encode_png(&thumbnail, 72.0)?)
    }

    /// Frame navigation changes displayed pixels without adding history or clearing redo.
    fn select_gif_frame(&mut self, handle: Uuid, id: Uuid, index: usize) -> Result<Dirty, CommandError> {
        let session = self.sessions.get_mut(&handle).ok_or(CommandError::NoDocument)?;
        let layer = session.document.layer_mut(id).ok_or(CommandError::NoLayer)?;
        let animation = layer.extra.gif.as_mut().ok_or_else(|| CommandError::Argument("Layer has no animation".into()))?;
        let pixels = animation.frame(index)?;
        animation.selected_frame_index = index;
        let from = layer.pixels_revision;
        layer.set_pixels(Some(pixels));
        self.revision = self.revision.max(1) + 1;
        layer.pixels_revision = self.revision;
        session.lineage.record(id, Plane::Pixels, from, self.revision, None);
        session.history.trim(&session.document);
        self.clips.retain_current(&session.document);
        Ok(Dirty::everything())
    }

    /// Parse and validate the entire file before mutating a session. A PSD import into an
    /// existing document records one history entry for all layers, never one per layer.
    pub fn import_psd(&mut self, id: Option<Uuid>, bytes: &[u8], at: Option<Point>) -> Result<(Uuid, Vec<psd::PsdConversion>), CommandError> {
        let (images, masks) = if let Some(id)=id { let doc=&self.session(id)?.document; (MAX_PIXELS.saturating_sub(doc.used_pixels()), MAX_PIXELS.saturating_sub(doc.used_mask_pixels())) } else { (MAX_PIXELS, MAX_PIXELS) };
        let imported=psd::read(bytes, images, masks)?;
        self.install_psd(id,imported,at)
    }
    fn install_psd(&mut self,id:Option<Uuid>,imported:psd::PsdImport,at:Option<Point>)->Result<(Uuid,Vec<psd::PsdConversion>),CommandError>{
        if at.is_some_and(|p|!p.x.is_finite()||!p.y.is_finite()){return Err(CommandError::Argument("Invalid import position".into()));}
        let psd::PsdImport{mut document,conversions,..}=imported;
        let id=if let Some(id)=id {
            let target=self.session(id)?;
            if target.preview.is_some()||target.floating.is_some(){return Err(CommandError::Refused("Apply or cancel the current edit before importing".into()));}
            self.edit(id, |doc,_| {
                if doc.layers.len()+document.layers.len()>MAX_LAYERS||doc.used_pixels()+document.used_pixels()>MAX_PIXELS||doc.used_mask_pixels()+document.used_mask_pixels()>MAX_PIXELS {return Err(CommandError::Refused("Imported layers exceed the document budget".into()));}
                let mapping:std::collections::HashMap<_,_>=document.layers.iter().map(|l|(l.id,Uuid::new_v4())).collect();
                document.active_layer_id=document.active_layer_id.map(|id|mapping[&id]);
                let offset=at.map(|p|Point{x:p.x-document.width as f64/2.,y:p.y-document.height as f64/2.}).unwrap_or(Point{x:(doc.width as f64-document.width as f64)/2.,y:(doc.height as f64-document.height as f64)/2.});
                for layer in &mut document.layers {
                    layer.id=mapping[&layer.id];layer.parent_id=layer.parent_id.and_then(|id|mapping.get(&id).copied());layer.mask_source_id=layer.mask_source_id.and_then(|id|mapping.get(&id).copied());
                    layer.transform.origin.x+=offset.x;layer.transform.origin.y+=offset.y;
                    if let Some(p)=layer.mask.as_mut().and_then(|m|m.placement.as_mut()){p.origin.x+=offset.x;p.origin.y+=offset.y;}
                }
                doc.active_layer_id=document.active_layer_id;doc.layers.extend(document.layers);Ok(Dirty::structure())
            })?;id
        } else {self.insert_unsaved_document(document)};
        Ok((id,conversions))
    }
    /// Parse all boards before installing any; ordinary imports reuse the decoded pixels.
    pub fn import_psd_projects(&mut self,id:Option<Uuid>,bytes:&[u8],at:Option<Point>)->Result<(Vec<(Uuid,String)>,Vec<psd::PsdConversion>,bool),CommandError>{
        let imported=psd::read(bytes,MAX_PIXELS,MAX_PIXELS)?;self.install_psd_projects(id,imported,at)
    }
    pub fn install_psd_projects(&mut self,id:Option<Uuid>,imported:psd::PsdImport,at:Option<Point>)->Result<(Vec<(Uuid,String)>,Vec<psd::PsdConversion>,bool),CommandError>{
        let boards=imported.artboards()?;
        if boards.is_empty(){let(id,conversions)=self.install_psd(id,imported,at)?;return Ok((vec![(id,String::new())],conversions,false));}
        let mut output=Vec::new();for(name,doc)in boards{output.push((self.insert_unsaved_document(doc),name));}
        Ok((output,imported.conversions,true))
    }
    pub fn camera_raw_scope(&self,id:Uuid,layer:Uuid,settings:&adjust::camera_raw::CameraRawSettings)->Result<adjust::camera_raw_scope::CameraRawScope,CommandError>{let raster=self.session(id)?.document.layer(layer).and_then(|l|l.pixels.as_ref()).ok_or(CommandError::NoLayer)?;adjust::camera_raw_scope::graded_scope(raster,settings)}
    pub fn camera_raw_auto_balance(&self, id: Uuid, layer: Uuid) -> Result<Option<(f64,f64)>, CommandError> {
        let layer=self.session(id)?.document.layer(layer).ok_or(CommandError::NoLayer)?;
        Ok(layer.pixels.as_ref().and_then(adjust::camera_raw::CameraRawSettings::auto_balance))
    }
    /// Camera Raw sampling is local to its layer. Point Color reads the prepared
    /// preview; white balance and defringe read the original, as on Mac 1.4.5.
    pub fn sample_camera_raw_color(&self,id:Uuid,layer:Uuid,at:Point,prepared:bool)->Result<Option<[f64;3]>,CommandError>{
        let session=self.session(id)?;
        if !(at.x>=0.&&at.y>=0.&&at.x<session.document.width as f64&&at.y<session.document.height as f64){return Ok(None);}
        if prepared {
            if let Some(preview)=session.preview.as_ref().filter(|p|p.layer==layer&&matches!(p.request,PreviewRequest::CameraRawView{..}|PreviewRequest::Filter{params:FilterParams::CameraRaw{..},..})) {
                let raster=&preview.raster;
                let Some(inverse)=preview.transform.pixel_to_document(raster.width,raster.height).invert()else{return Ok(None)};
                let point=inverse.apply(at);
                if !(point.x>=0.&&point.y>=0.&&point.x<raster.width as f64&&point.y<raster.height as f64){return Ok(None);}
                let pixel=raster.pixel(point.x as u32,point.y as u32);
                return Ok((pixel[3]>0).then(||[0,1,2].map(|c|(pixel[c] as f64/pixel[3] as f64).min(1.))));
            }
        }
        self.sample_layer_color(id,layer,at)
    }
    pub fn paste_raster(&mut self, id: Uuid, raster: Raster, origin: Option<Point>, keep_selection: bool) -> Result<Dirty, CommandError> {
        self.clear_preview(id);
        self.edit(id, |doc, _| {
            let selection = doc.selection.clone();
            ops::clipboard::paste(doc, raster, origin)?;
            if keep_selection { doc.selection = selection; }
            Ok(Dirty::everything())
        })
    }

    fn replace_transient(&mut self, id: Uuid, mut next: Document, renew: bool) -> Result<(), CommandError> {
        let s = self.sessions.get_mut(&id).ok_or(CommandError::NoDocument)?;
        if renew { renew_revisions(&s.document, &mut next, &mut self.revision); }
        s.lineage.record_edit(&s.document, &next, &[]);
        s.document = next;
        self.clips.retain_current(&s.document);
        Ok(())
    }
    pub fn begin_floating(&mut self, id: Uuid, source: Uuid, duplicate: bool) -> Result<Uuid, CommandError> {
        if self.session(id)?.floating.is_some() { return Err(CommandError::Refused("A floating selection is already being edited".into())); }
        let mut doc = self.session(id)?.document.clone();
        let edit = ops::floating::begin(&mut doc, source, duplicate, &self.clips)?;
        let layer = edit.layer;
        self.replace_transient(id, doc, true)?;
        self.session_mut(id)?.floating = Some(edit);
        Ok(layer)
    }
    pub fn cancel_floating(&mut self, id: Uuid) -> Result<(), CommandError> {
        if let Some(edit) = self.session_mut(id)?.floating.take() { self.replace_transient(id, edit.before, false)?; }
        Ok(())
    }
    pub fn commit_floating(&mut self, id: Uuid, draft: LayerTransform, corners: Option<[Point; 4]>) -> Result<Dirty, CommandError> {
        let s = self.session(id)?;
        let edit = s.floating.as_ref().ok_or_else(|| CommandError::Refused("No floating selection is being edited".into()))?;
        let next = ops::floating::finish(&s.document, edit, draft, corners)?;
        let before = self.session_mut(id)?.floating.take().unwrap().before;
        self.replace_transient(id, before, false)?;
        self.edit(id, |doc, _| { *doc = next; Ok(Dirty::everything()) })
    }

    // Exports and every render below find effects images in, and leave them in, the engine's cache.
    pub fn export_png(&self, id: Uuid) -> Result<Vec<u8>, CommandError> { Ok(compositor::export_png_with(&self.session(id)?.document, &self.effects)?) }
    pub fn apply_light_field(&mut self, doc:Uuid, source:Uuid, revision:u64, width:u32, height:u32, field:&[f32]) -> Result<(),CommandError> {
        self.edit(doc, |doc,clips| {
            let original = doc.layer(source).ok_or(CommandError::NoLayer)?;
            let pixels = original.pixels.as_ref().filter(|_| original.pixels_revision == revision)
                .ok_or_else(|| CommandError::Refused(jobs::LAYER_CHANGED.into()))?;
            let selection = ops::adjust::edit_coverage(doc, clips, &original.transform,pixels.width,pixels.height)?;
            let lit = crate::light_field::apply(pixels,selection.as_ref(),width,height,field)?;
            if &lit == pixels { return Ok(Dirty::pixels(vec![])); }
            doc.layer_mut(source).unwrap().set_pixels(Some(lit));
            Ok(Dirty::pixels(vec![source]))
        })?;
        Ok(())
    }
    /// Expand the guided depth map to the source pixel grid and keep its canvas placement.
    pub fn insert_depth_map(&mut self, doc:Uuid, source:Uuid, revision:u64, width:u32, height:u32, gray:&[u8]) -> Result<(),CommandError> {
        if width == 0 || height == 0 || width > 640 || height > 640 || gray.len() != width as usize * height as usize {
            return Err(CommandError::Argument("Invalid depth map dimensions".into()));
        }
        self.edit(doc, |doc,_| {
            let index = doc.index_of(source).ok_or(CommandError::NoLayer)?;
            let original = &doc.layers[index];
            let pixels = original.pixels.as_ref().filter(|_| original.pixels_revision == revision)
                .ok_or_else(|| CommandError::Refused(jobs::LAYER_CHANGED.into()))?;
            let count = u64::from(pixels.width) * u64::from(pixels.height);
            if doc.layers.len() >= MAX_LAYERS || doc.used_pixels() + count > MAX_PIXELS { return Err(ProjectError::OverBudget.into()); }
            let axis = |at: u32, source: u32, target: u32| {
                let coord = ((f64::from(at) + 0.5) * f64::from(source) / f64::from(target) - 0.5)
                    .clamp(0.0, f64::from(source - 1));
                let lo = coord.floor() as usize;
                (lo, (lo+1).min(source as usize - 1), coord.fract())
            };
            let columns: Vec<_> = (0..pixels.width).map(|x| axis(x, width, pixels.width)).collect();
            let mut rgba = Vec::new();
            rgba.try_reserve_exact(count as usize * 4).map_err(|_| ProjectError::OverBudget)?;
            for y in 0..pixels.height {
                let (y0, y1, fy) = axis(y, height, pixels.height);
                for &(x0,x1,fx) in &columns {
                    let row = |y: usize| f64::from(gray[y * width as usize + x0]) * (1.0-fx)
                        + f64::from(gray[y * width as usize + x1]) * fx;
                    let value = (row(y0)*(1.0-fy) + row(y1)*fy).round() as u8;
                    rgba.extend_from_slice(&[value,value,value,255]);
                }
            }
            let mut layer = Layer::with_pixels("Depth", Raster::from_premultiplied(pixels.width,pixels.height,rgba), original.transform.origin);
            layer.transform = original.transform;
            layer.parent_id = original.parent_id;
            doc.active_layer_id = Some(layer.id);
            doc.layers.insert(index+1,layer);
            Ok(Dirty::structure())
        })?;
        Ok(())
    }
    /// Render one layer or folder as displayed with its masks, clipping stack and ancestors.
    pub fn export_layer_png(&self, doc: Uuid, id: Uuid) -> Result<Option<Vec<u8>>, CommandError> {
        let mut isolated = self.session(doc)?.document.clone();
        let mut parent = isolated.layer(id).ok_or(CommandError::NoLayer)?.parent_id;
        let mut parents = std::collections::HashSet::new();
        while let Some(folder) = parent {
            if !parents.insert(folder) { break; }
            parent = isolated.layer(folder).and_then(|l| l.parent_id);
        }
        let mut kept: std::collections::HashSet<_> = isolated.descendants(id).into_iter().collect();
        kept.insert(id);
        for layer in &mut isolated.layers {
            if layer.id == id || parents.contains(&layer.id) { layer.visible = true; }
            else if !kept.contains(&layer.id) && !layer.mask_source_id.is_some_and(|base| kept.contains(&base)) { layer.visible = false; }
        }
        let raster = compositor::render_full_with(&isolated, &self.effects)?;
        let Some((x,y,right,bottom)) = compositor::alpha_bounds(&raster) else { return Ok(None); };
        let trimmed = raster.cropped(x,y,right-x,bottom-y);
        Ok(Some(encode_png(&trimmed, isolated.resolution)?))
    }
    pub fn export_as(&self,id:Uuid,options:&export_as::ExportOptions,preview:u32)->Result<Vec<u8>,CommandError>{
        let doc=&self.session(id)?.document;
        if options.format==export_as::ExportFormat::ChannelPack {return crate::channel_pack::export(doc,&self.effects,options,preview);}
        if options.format==export_as::ExportFormat::GIF {return animation::export::encode(doc,options,preview);}
        if options.format == export_as::ExportFormat::PSD {
            options.validate()?;
            if (options.width, options.height) != (doc.width, doc.height) || options.background.is_some() {
                return Err(CommandError::Argument("Layered PSD uses the document size and transparency".into()));
            }
            if preview == 0 {
                let merged = compositor::render_full_with(doc, &self.effects)?;
                return crate::psd_writer::encode(doc, &self.effects, &merged);
            }
        }
        let raster=export_as::render(doc,&self.effects,options,preview)?;
        export_as::encode(raster,doc.resolution,options,preview>0)
    }
    pub fn export_jpeg(&self, id: Uuid, quality: f64, matte: [f64; 3]) -> Result<Vec<u8>, CommandError> {
        Ok(compositor::export_jpeg_with(&self.session(id)?.document, quality, matte, &self.effects)?)
    }
    pub fn export_jpeg_preview(&self, id: Uuid, quality: f64, matte: [f64; 3], max_side: u32) -> Result<Vec<u8>, CommandError> {
        Ok(compositor::export_jpeg_preview_with(&self.session(id)?.document, quality, matte, max_side, &self.effects)?)
    }
    pub fn composite(&self, id: Uuid, region: Rect, width: u32, height: u32) -> Result<Raster, CommandError> {
        Ok(compositor::checked_composite_edit_with(&*self.render_bytes(id)?, None, region, width, height, &self.effects)?)
    }

    pub fn render_plan(&self, id: Uuid, edit: Option<&PreviewEdit>) -> Result<RenderPlan, CommandError> { Ok(plan::render_plan(&*self.render_document(id)?, edit)) }
    pub fn composite_edit(&self, id: Uuid, edit: Option<&PreviewEdit>, region: Rect, w: u32, h: u32) -> Result<Raster, CommandError> { Ok(compositor::checked_composite_edit_with(&*self.render_bytes(id)?, edit, region, w, h, &self.effects)?) }
    pub fn clip_dependents(&self, id: Uuid, ids: &[Uuid]) -> Result<Vec<Uuid>, CommandError> { Ok(ops::hierarchy::clip_dependents(&self.session(id)?.document, ids)) }
    pub fn merge_action(&self, id: Uuid, ids: &[Uuid]) -> Result<Option<&'static str>, CommandError> { Ok(ops::merge::merge_plan(&self.session(id)?.document, ids).map(|p| p.action)) }
    pub fn group_box(&self, id: Uuid, ids: &[Uuid]) -> Result<Option<LayerTransform>, CommandError> { Ok(ops::transform::group_box(&self.session(id)?.document, ids)) }
    pub fn can_toggle_selected_clipping(&self, id: Uuid, ids: &[Uuid]) -> Result<bool, CommandError> {
        let mut probe = self.session(id)?.document.clone();
        Ok(ops::hierarchy::toggle_selected_clipping(&mut probe, ids).is_ok())
    }
    pub fn can_toggle_clipping(&self, id: Uuid, layer: Uuid) -> Result<bool, CommandError> { Ok(ops::hierarchy::can_toggle_clipping(&self.session(id)?.document, layer)) }
    pub fn can_place(&self, id: Uuid, layer: Uuid, parent: Option<Uuid>) -> Result<bool, CommandError> { Ok(ops::hierarchy::can_place(&self.session(id)?.document, layer, parent)) }

    /// The layer's raster after `level` sharp halvings, through any open preview: from a halving the
    /// pixels adopted from the job worker when there is one (`Raster::reduced`, F1).
    pub fn layer_raster(&self, id: Uuid, layer: Uuid, level: u32) -> Result<Option<Raster>, CommandError> {
        let doc = self.render_bytes(id)?;
        Ok(doc.layer(layer).ok_or(CommandError::NoLayer)?.pixels.as_ref().map(|raster| raster.reduced(level)))
    }
    /// The raster the plan's draw of `layer` samples, through any open preview and pending edit,
    /// after `level` sharp halvings: the layer with its effects around it when the plan draws them
    /// (`effects_draw`), its pixels otherwise. The GPU uploads exactly this as the layer's texture,
    /// so both renderers sample the same bytes. The engine's cache may drop the image at any later
    /// call, so a caller that hands out a pointer into it keeps the raster itself (the wasm bridge's
    /// `prepare_draw_pixels`).
    pub fn draw_raster(&self, id: Uuid, layer: Uuid, level: u32, edit: Option<&PreviewEdit>) -> Result<Option<Raster>, CommandError> {
        let doc = self.render_bytes(id)?;
        let l = doc.layer(layer).ok_or(CommandError::NoLayer)?;
        let raster = match effects_draw(l, edit) { Some(fx) => self.effects.image(l, &fx), None => l.pixels.clone() };
        Ok(raster.map(|raster| raster.reduced(level)))
    }
    /// The stored document with the adjustment layer and everything above it hidden: what renders
    /// beneath it, as macOS renders the layers underneath for its histogram and eyedroppers.
    fn beneath(&self, id: Uuid, layer: Uuid) -> Result<Document, CommandError> {
        let doc = &self.session(id)?.document;
        let order = ops::hierarchy::hierarchy_order(doc);
        let position = order.iter().position(|o| *o == layer).ok_or(CommandError::NoLayer)?;
        let beneath: std::collections::HashSet<Uuid> = order[..position].iter().copied().collect();
        let mut below = doc.clone();
        for l in &mut below.layers { if !l.is_group && !beneath.contains(&l.id) { l.visible = false; } }
        Ok(below)
    }
    /// Everything that renders beneath an adjustment layer, composited at canvas size: what its
    /// histogram reads. A full composite, so a panel computes it once, when it opens.
    pub fn adjustment_source(&self, id: Uuid, layer: Uuid) -> Result<Raster, CommandError> {
        let below = self.beneath(id, layer)?;
        Ok(compositor::checked_composite_edit_with(&below, None, Rect { x: 0.0, y: 0.0, width: below.width as f64, height: below.height as f64 }, below.width, below.height, &self.effects)?)
    }
    /// A panel's histogram: an adjustment layer reads what lies beneath it, any other layer its
    /// own stored pixels (never the preview, or the graph would chase itself), weighted by the
    /// selection's coverage on those pixels (`LevelsFilter.histogram`, Levels.swift:95-110). An
    /// adjustment layer never takes the selection, so its histogram does not either.
    pub fn histogram(&self, id: Uuid, layer: Uuid) -> Result<Vec<Vec<f64>>, CommandError> {
        let doc = &self.session(id)?.document;
        let target = doc.layer(layer).ok_or(CommandError::NoLayer)?;
        if target.is_adjustment() { return Ok(adjust::levels::histogram(&self.adjustment_source(id, layer)?, None)); }
        let raster = target.pixels.as_ref().ok_or(CommandError::Argument("the layer has no pixels".into()))?;
        let coverage = selection_coverage_with(doc, &self.clips, &target.transform.pixel_to_document(raster.width, raster.height), raster.width, raster.height);
        Ok(adjust::levels::histogram(raster, coverage.as_ref()))
    }
    pub fn auto_levels(&self, id: Uuid, layer: Uuid, mode: LevelsAuto) -> Result<LevelsSettings, CommandError> {
        Ok(mode.settings(&self.histogram(id, layer)?))
    }
    /// The straight colour of one layer at a document point; None where it is transparent. For an
    /// adjustment layer, the colour of what lies beneath it there: one composited pixel, as
    /// `sample_color` does, rather than the whole canvas for every eyedropper click.
    pub fn sample_layer_color(&self, id: Uuid, layer: Uuid, at: Point) -> Result<Option<[f64; 3]>, CommandError> {
        let doc = &self.session(id)?.document;
        let target = doc.layer(layer).ok_or(CommandError::NoLayer)?;
        let raster = match (target.pixels.as_ref(), target.is_adjustment()) {
            (Some(r), _) => r,
            (None, true) => {
                if at.x < 0.0 || at.y < 0.0 || at.x >= doc.width as f64 || at.y >= doc.height as f64 { return Ok(None); }
                let below = self.beneath(id, layer)?;
                let pixel = compositor::checked_composite_edit_with(&below, None, Rect { x: at.x.floor(), y: at.y.floor(), width: 1.0, height: 1.0 }, 1, 1, &self.effects)?.pixel(0, 0);
                if pixel[3] == 0 { return Ok(None); }
                return Ok(Some([0, 1, 2].map(|c| (pixel[c] as f64 / pixel[3] as f64).min(1.0))));
            }
            _ => return Err(CommandError::Argument("the layer has no pixels".into())),
        };
        let source = target.transform;
        let Some(inverse) = source.pixel_to_document(raster.width, raster.height).invert() else { return Ok(None); };
        let p = inverse.apply(at);
        if p.x < 0.0 || p.y < 0.0 || p.x >= raster.width as f64 || p.y >= raster.height as f64 { return Ok(None); }
        let pixel = raster.pixel(p.x as u32, p.y as u32);
        if pixel[3] == 0 { return Ok(None); }
        Ok(Some([0, 1, 2].map(|c| (pixel[c] as f64 / pixel[3] as f64).min(1.0))))
    }
    /// The straight colour of the visible composite at a document point (the Hue/Saturation
    /// eyedroppers), read from the STORED document -- never an open preview, for the same reason
    /// `histogram` and `sample_layer_color` do not: a Hue/Saturation eyedropper reading its own
    /// panel's live edit would chase whatever the sliders just did instead of the colour that was
    /// actually there, and could never converge. Mirrors `sampleCompositeColor` in
    /// `ColorPalette.swift`, which draws from the session's `document` property (the committed
    /// model), not the separate live-preview image the canvas shows while an edit is open.
    ///
    /// A caller that deliberately wants "what is on screen right now, preview included" (a test
    /// proving a preview toggle changes the displayed pixels, say) should read the rendered
    /// canvas directly rather than ask a sampling API to special-case it: this crate had exactly
    /// that special case once, under this same name, and it was never used by anything but such a
    /// test -- a live production caller (the Hue/Saturation eyedropper) reused it on the strength
    /// of the name alone and sampled its own preview by mistake (a Critical, Task 15 code review).
    /// The visible composite's colour at the document pixel under `at`, straight and snapped to
    /// 8 bits as the Mac reads it: `(min(a, v) / a * 255).rounded() / 255` (`sampleCompositeColor`,
    /// ColorPalette.swift:182-203). None off the canvas or over a transparent pixel. It reads the
    /// stored document, never an open preview.
    pub fn sample_color(&self, id: Uuid, at: Point) -> Result<Option<[f64; 3]>, CommandError> {
        let doc = &self.session(id)?.document;
        if !(at.x >= 0.0 && at.y >= 0.0 && at.x < doc.width as f64 && at.y < doc.height as f64) { return Ok(None); }
        let region = Rect { x: at.x.floor(), y: at.y.floor(), width: 1.0, height: 1.0 };
        let pixel = compositor::checked_composite_edit_with(doc, None, region, 1, 1, &self.effects)?.pixel(0, 0);
        if pixel[3] == 0 { return Ok(None); }
        let alpha = pixel[3] as f64;
        Ok(Some([0, 1, 2].map(|c| ((pixel[c] as f64).min(alpha) / alpha * 255.0).round() / 255.0)))
    }
    pub fn levels_sampling(&self, id: Uuid, layer: Uuid, settings: &LevelsSettings, at: Point, mode: LevelsSample) -> Result<LevelsSettings, CommandError> {
        match self.sample_layer_color(id, layer, at)? { Some(rgb) => Ok(settings.sampling(rgb, mode)), None => Ok(settings.clone()) }
    }
}
