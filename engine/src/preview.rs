use crate::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What the open panel is showing. The engine computes it from the layer's stored pixels every
/// time, so dragging a slider never accumulates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "preview")]
pub enum PreviewRequest {
    /// A prepared worker result installed with `Engine::keep_job_preview`.
    ContentFill { #[serde(with="ids::upper")] layer: Uuid },
    Movie { #[serde(with="ids::upper")] layer: Uuid },
    Text { #[serde(with="ids::upper")] layer: Uuid },
    Shape { #[serde(with="ids::upper")] layer:Uuid,draft:LayerTransform },
    Adjustment { #[serde(with = "ids::upper")] layer: Uuid, adjustment: LayerAdjustment },
    /// The same adjustment while a slider is still moving: previewed from a smaller copy
    /// (`COLOUR_DRAG_LIMIT`) and followed by an `Adjustment` request once input settles.
    DragAdjustment { #[serde(with = "ids::upper")] layer: Uuid, adjustment: LayerAdjustment },
    Filter { #[serde(with = "ids::upper")] layer: Uuid, params: FilterParams },
    /// Camera Raw diagnostic views are preview-only. Their request never matches an
    /// ApplyFilter request, so clipping colours and masks cannot be committed.
    CameraRawView { #[serde(with="ids::upper")] layer:Uuid,settings:Box<adjust::camera_raw::CameraRawSettings>,clipping:i32,visualize:i32,sharpen_mask:bool,shadow_overlay:bool,highlight_overlay:bool },
    /// A gradient not yet applied (Phase 4b-1), on the layer's pixels or its mask: while `dragging`
    /// from a copy at most `GRADIENT_DRAG_LIMIT` across, then at most `GRADIENT_SETTLED_LIMIT`; inside a
    /// selection on pixels that already cover the canvas, at full size as a patch (`PATCH_LIMIT`).
    Gradient { #[serde(with = "ids::upper")] layer: Uuid, #[serde(default)] mask: bool, gradient: GradientSpec, #[serde(default)] dragging: bool },
}

impl PreviewRequest {
    pub fn layer(&self) -> Uuid {
        match self { PreviewRequest::CameraRawView{layer,..}|PreviewRequest::Shape{layer,..}|PreviewRequest::Movie{layer}|PreviewRequest::Text {layer}|PreviewRequest::ContentFill { layer } | PreviewRequest::Adjustment { layer, .. } | PreviewRequest::DragAdjustment { layer, .. } | PreviewRequest::Filter { layer, .. } | PreviewRequest::Gradient { layer, .. } => *layer }
    }
    /// Whether two requests compute the same pixels: the same layer and settings at the same
    /// effective limit (a Grain drag and a settled Grain are both full size).
    fn same_output(&self, other: &PreviewRequest) -> bool {
        use PreviewRequest::*;
        let content = match (self, other) {
            (ContentFill { .. }, ContentFill { .. }) => true,
            (Text {..},Text{..})=>true,
            (Shape{draft:a,..},Shape{draft:b,..})=>a==b,
            (Adjustment { adjustment: a, .. } | DragAdjustment { adjustment: a, .. }, Adjustment { adjustment: b, .. } | DragAdjustment { adjustment: b, .. }) => a == b,
            (Filter { params: a, .. }, Filter { params: b, .. }) => a == b,
            (CameraRawView{settings:a,clipping:ac,visualize:av,sharpen_mask:am,shadow_overlay:as_,highlight_overlay:ah,..},CameraRawView{settings:b,clipping:bc,visualize:bv,sharpen_mask:bm,shadow_overlay:bs,highlight_overlay:bh,..})=>a==b&&ac==bc&&av==bv&&am==bm&&as_==bs&&ah==bh,
            (Gradient { mask: a, gradient: g, .. }, Gradient { mask: b, gradient: h, .. }) => a == b && g == h,
            _ => false,
        };
        content && self.layer() == other.layer() && preview_limit(self) == preview_limit(other)
    }
}

/// What a preview was computed from besides its request: the stored layer's pixels revision and
/// placement, and the selection's revision (0 for a missing layer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewSource { pub pixels_revision: u64, pub transform: Option<LayerTransform>, pub selection_revision: u64 }

impl PreviewSource {
    pub fn of(doc: &Document, layer: Uuid) -> PreviewSource {
        let l = doc.layer(layer);
        PreviewSource { pixels_revision: l.map_or(0, |l| l.pixels_revision), transform: l.map(|l| l.transform), selection_revision: doc.selection_revision }
    }
}

/// What a preview stands in for: the layer's pixels (`raster`, placed by `transform`; a pixel gradient
/// on a growing layer carries its covering mask stretched onto the grown box in `followed`, as the
/// commit leaves it, fix round 1 / T9-6), a patch of them (`raster` is that rectangle of the stored
/// pixels' grid, drawn over them), or the layer's mask: its `pixels` as the gradient leaves them
/// (reduced) and where they sit (`placement`, None while it covers its layer; a mask gradient grows
/// the mask past its layer, Task 14a).
#[derive(Clone, Debug)]
pub enum PreviewTarget { Pixels { followed: Option<GrayRaster> }, Patch(PixelRect), Mask { pixels: GrayRaster, placement: Option<LayerTransform> } }

/// Inputs to carrying a covering mask, independent of the gradient's colours and line.
/// Holding the source Arc prevents a freed buffer address from becoming a false cache hit.
#[derive(Clone, Debug)]
struct CarriedMaskSource {
    stamp: LayerStamp,
    pixel_grid: (u32, u32),
    mask_enabled: bool,
    mask_placement: Option<LayerTransform>,
    mask_linked: Option<bool>,
    mask_source_id: Option<Uuid>,
    pixels: GrayRaster,
    limit: u32,
    old: (u32, u32),
    grid: ops::raster_edit::EditGrid,
}

impl CarriedMaskSource {
    fn matches(&self, other: &Self) -> bool {
        self.stamp == other.stamp && self.pixel_grid == other.pixel_grid
            && self.mask_enabled == other.mask_enabled && self.mask_placement == other.mask_placement
            && self.mask_linked == other.mask_linked && self.mask_source_id == other.mask_source_id
            && self.limit == other.limit && self.old == other.old && self.grid == other.grid
            && (self.pixels.width, self.pixels.height) == (other.pixels.width, other.pixels.height)
            && self.pixels.same_pixels(&other.pixels)
    }
}

/// The substituted pixels for one layer while a panel is open, the request that made them and
/// what they were made from.
#[derive(Clone, Debug)]
pub struct PixelPreview {
    pub layer: Uuid, pub raster: Raster, pub transform: LayerTransform, pub revision: u64, pub request: PreviewRequest, pub source: PreviewSource,
    pub target: PreviewTarget,
    pub mask_placement: Option<Option<LayerTransform>>,
    /// A carried mask can stay byte-identical while the gradient pixels change.
    /// Keep its own upload revision so every drag tick need not upload it again.
    pub followed_revision: u64,
    carried_mask_source: Option<CarriedMaskSource>,
    /// A patch drawn over the stored pixels, made once and only when something reads the pixels whole
    /// (the CPU compositor, a whole texture upload): the GPU's partial path reads the patch alone.
    patched: std::sync::OnceLock<Raster>,
}

impl PixelPreview {
    /// Whether `request`, on a document that is now `source`, would compute exactly these pixels
    /// again, so they can be kept.
    pub fn answers(&self, request: &PreviewRequest, source: &PreviewSource) -> bool { self.request.same_output(request) && self.source == *source }
    pub(crate) fn new(layer: Uuid, raster: Raster, transform: LayerTransform, revision: u64, request: &PreviewRequest, source: PreviewSource, target: PreviewTarget) -> PixelPreview {
        PixelPreview { layer, raster, transform, revision, request: request.clone(), source, target, mask_placement:None,followed_revision:revision,carried_mask_source:None,patched: std::sync::OnceLock::new() }
    }
    /// The stored pixels with this preview's patch drawn over them, made on first use.
    pub fn patched(&self, stored: &Raster) -> Raster {
        let PreviewTarget::Patch(rect) = self.target else { return self.raster.clone() };
        self.patched.get_or_init(|| {
            let mut data = stored.bytes().to_vec();
            let row = rect.width as usize * 4;
            for y in 0..rect.height as usize {
                let at = ((rect.y as usize + y) * stored.width as usize + rect.x as usize) * 4;
                data[at..at + row].copy_from_slice(&self.raster.bytes()[y * row..(y + 1) * row]);
            }
            Raster::from_premultiplied(stored.width, stored.height, data)
        }).clone()
    }
}

// Preview sizes. A colour adjustment's preview costs about 0.1 us per preview pixel in release
// wasm and runs on the main thread on every slider tick; the kernels are memory-bound, so only
// fewer pixels make a tick cheaper. `reduced` halves until the longest side fits the limit, so a
// preview's longest side always lands between limit/2 and limit: a limit of 1024 leaves an
// 800x600 layer at full size (about 52 ms a tick for Levels, 67 ms for Hue/Saturation), while 512
// halves it (about 13 and 18 ms). 512 is visibly soft once shown larger than itself (4x at 100%
// zoom on a 1600-pixel layer), so it is used only while a slider moves: the store sends a
// `DragAdjustment` on each tick and an ordinary `Adjustment` about 150 ms after the last one,
// which previews at `COLOUR_PREVIEW_LIMIT`, the quality that shipped before the drag cap existed.
// Filters keep the Mac's 2048 and are not debounced.

/// The longest side a colour adjustment previews from while a slider is being dragged.
pub const COLOUR_DRAG_LIMIT: u32 = 512;
/// The longest side a colour adjustment previews from once input has settled.
pub const COLOUR_PREVIEW_LIMIT: u32 = 4096;
/// The longest side a filter previews from, as the Mac's `FilterEdit.previewLimit`.
pub const FILTER_PREVIEW_LIMIT: u32 = 2048;
/// The longest side a gradient previews from while its line is being dragged (ruling OQ8).
pub const GRADIENT_DRAG_LIMIT: u32 = 1024;
/// The longest side a gradient previews from once its line rests (ruling OQ8): the filters' 2048,
/// so the settled preview stays near 100 ms at 24 and 100 MP; the applied gradient is full size.
pub const GRADIENT_SETTLED_LIMIT: u32 = 2048;
/// The most pixels a gradient's patch preview may hold (about 724 x 724; ruling OQ8): painting it
/// takes about 25 ms in the release wasm, inside a drag tick's 50. Larger selections preview from a
/// reduced copy as a whole-layer gradient does.
pub const PATCH_LIMIT: u64 = 1 << 19;

/// Previews render from a copy no larger than this on its longest side. Grain and Add Noise are
/// made at full size, dragged or not: their pattern is per pixel, and a small copy enlarged
/// looks coarse.
pub fn preview_limit(request: &PreviewRequest) -> u32 {
    match request {
        PreviewRequest::Movie{..}|PreviewRequest::Text{..}|PreviewRequest::ContentFill { .. } => u32::MAX,
        PreviewRequest::Shape{..}=>1536,
        PreviewRequest::Adjustment { adjustment, .. } => if matches!(adjustment.kind, AdjustmentKind::Grain | AdjustmentKind::AddNoise) { u32::MAX } else { COLOUR_PREVIEW_LIMIT },
        PreviewRequest::DragAdjustment { adjustment, .. } => if matches!(adjustment.kind, AdjustmentKind::Grain | AdjustmentKind::AddNoise) { u32::MAX } else { COLOUR_DRAG_LIMIT },
        PreviewRequest::Filter { params, .. } => if matches!(params, FilterParams::AddNoise { .. } | FilterParams::Scanlines { .. }) { u32::MAX } else { FILTER_PREVIEW_LIMIT },
        PreviewRequest::CameraRawView{..}=>FILTER_PREVIEW_LIMIT,
        PreviewRequest::Gradient { dragging, .. } => if *dragging { GRADIENT_DRAG_LIMIT } else { GRADIENT_SETTLED_LIMIT },
    }
}

/// Sharp halvings until the longest side fits `limit`, and the factor that reached it.
fn reduced(raster: &Raster, limit: u32) -> (Raster, f64) {
    let (mut w, mut h, mut level) = (raster.width, raster.height, 0);
    let mut factor = 1.0;
    while w.max(h) > limit && w > 1 && h > 1 {
        w = (w / 2).max(1); h = (h / 2).max(1); level += 1;
        factor *= 0.5;
    }
    (raster.reduced_pixels(level), factor)
}

/// The preview raster for a request, or None when there is nothing to show (an empty selection
/// included: every edit refuses it). The selection's coverage is taken on the grid the preview is
/// computed on, reduced or grown, as the Mac's `previewMapping` does.
pub fn compute_preview(doc: &Document, request: &PreviewRequest, revision: u64) -> Option<PixelPreview> {
    compute_preview_with(doc, &SelectionClips::default(), request, revision)
}

/// `compute_preview` with the selection's clip from `clips`: the engine's, so every tick of a drag
/// under one selection reuses one clip (final review F1).
pub fn compute_preview_with(doc: &Document, clips: &SelectionClips, request: &PreviewRequest, revision: u64) -> Option<PixelPreview> {
    compute_preview_with_previous(doc, clips, request, revision, None)
}

pub(crate) fn compute_preview_with_previous(doc: &Document, clips: &SelectionClips, request: &PreviewRequest, revision: u64, previous: Option<&PixelPreview>) -> Option<PixelPreview> {
    if let PreviewRequest::Shape{layer,draft}=request {
        if !draft.is_valid(){return None;}
        let original=doc.layer(*layer)?;let record=original.extra.shape.as_ref()?;
        let scale=(1536.0/draft.size.width.max(draft.size.height)).min(1.0);
        let size=Size{width:(draft.size.width*scale).round().max(1.0),height:(draft.size.height*scale).round().max(1.0)};
        let drawn=ops::shape::redraw_image(record,size,scale)?;
        let mut preview=PixelPreview::new(*layer,drawn,*draft,revision,request,PreviewSource::of(doc,*layer),PreviewTarget::Pixels{followed:None});
        preview.mask_placement=Some(original.mask.as_ref().and_then(|m|m.follow(&original.transform,draft)));
        return Some(preview);
    }
    if let PreviewRequest::Gradient { layer, mask, gradient, .. } = request {
        return gradient_preview(doc, clips, request, *layer, *mask, gradient, revision, previous);
    }
    let layer = doc.layer(request.layer())?;
    if layer.pixels.is_none() && !layer.is_group && !layer.is_adjustment() {
        if let PreviewRequest::Filter { params: FilterParams::Vignette { settings }, .. } = request {
            let settings = settings.normalized();
            if settings.amount == 0. { return None; }
            let (result, placed) = ops::adjust::blank_vignette(doc, clips, &settings, preview_limit(request)).ok()?;
            return Some(PixelPreview::new(layer.id, result, placed, revision, request,
                PreviewSource::of(doc, layer.id), PreviewTarget::Pixels { followed: None }));
        }
    }
    let raster = layer.pixels.as_ref()?;
    let limit = preview_limit(request);
    let (source, factor) = reduced(raster, limit);
    let made_from = PreviewSource::of(doc, layer.id);
    match request {
        PreviewRequest::Shape{..}|PreviewRequest::Movie{..}|PreviewRequest::Text{..}|PreviewRequest::ContentFill { .. } => None,
        PreviewRequest::Adjustment { adjustment, .. } | PreviewRequest::DragAdjustment { adjustment, .. } => {
            if !adjustment.is_valid() { return None; }
            let coverage = ops::adjust::edit_coverage(doc, clips, &layer.transform, source.width, source.height).ok()?;
            // Grain and the tonal kernels read document space, which the reduced grid still covers.
            let units = layer.transform.size.width / source.width.max(1) as f64;
            let result = adjust::apply::apply_adjustment(&source, adjustment, layer.transform.origin, units, coverage.as_ref());
            Some(PixelPreview::new(layer.id, result, layer.transform, revision, request, made_from, PreviewTarget::Pixels { followed: None }))
        }
        PreviewRequest::Filter { params, .. } => {
            let params = params.normalized();
            if params.is_identity() { return None; }
            // Grown but never trimmed: trimming mid-drag would make the layer jump about.
            let scaled = params.scaled(factor);
            let original=layer.pixels.as_ref()?;
            let sides=ops::adjust::filter_canvas_sides(doc,&layer.transform,original.width,original.height,&params);
            let (grid, placed) = match params.spreads() {
                true => ops::adjust::grown_filter(&source, &layer.transform, scaled.pixel_margin(),sides)?,
                false => (source, layer.transform),
            };
            let coverage = ops::adjust::edit_coverage(doc, clips, &placed, grid.width, grid.height).ok()?;
            let filtered = adjust::filters::apply_filter_edges_pixels(&grid, &scaled.mapped(&placed,grid.width,grid.height),sides).ok()?;
            let result = match coverage { Some(c) => adjust::apply::blend_by_coverage(&filtered, &grid, &c), None => filtered };
            Some(PixelPreview::new(layer.id, result, placed, revision, request, made_from, PreviewTarget::Pixels { followed: None }))
        }
        PreviewRequest::CameraRawView{settings,clipping,visualize,sharpen_mask,shadow_overlay,highlight_overlay,..}=>{
            let mut scaled=settings.normalized();scaled.pixel_scale*=factor;
            let filtered=scaled.apply_preview(&source,*clipping,*visualize,*sharpen_mask,*shadow_overlay,*highlight_overlay).ok()?;
            let coverage=ops::adjust::edit_coverage(doc,clips,&layer.transform,source.width,source.height).ok()?;
            let result=match coverage{Some(c)=>adjust::apply::blend_by_coverage(&filtered,&source,&c),None=>filtered};
            Some(PixelPreview::new(layer.id,result,layer.transform,revision,request,made_from,PreviewTarget::Pixels{followed:None}))
        }
        PreviewRequest::Gradient { .. } => None,
    }
}

/// The fewest halvings that bring `width` x `height` to at most `limit` on its longer side.
fn level_for(width: u32, height: u32, limit: u32) -> u32 {
    let mut level = 0;
    while (width >> level).max(height >> level) > limit && (width >> level) > 1 && (height >> level) > 1 { level += 1; }
    level
}

/// A gradient's preview (Phase 4b-1). On a mask: the grid the commit paints and leaves (`mask_grid`:
/// the mask's own grid grown to the canvas, Task 14a), reduced to the request's limit, painted, and
/// shown where the commit places it. On pixels inside a selection whose rectangle is small
/// (`PATCH_LIMIT`), when the layer already covers the canvas and draws no effects: that rectangle at
/// full size, as a patch. Otherwise the layer's grid grown to the canvas (`raster_edit::image_grid`),
/// reduced to the limit with its origin on the reduced pixels, the layer's own halvings placed in it,
/// painted; never trimmed.
fn gradient_preview(doc: &Document, clips: &SelectionClips, request: &PreviewRequest, id: Uuid, mask: bool, gradient: &GradientSpec, revision: u64, previous: Option<&PixelPreview>) -> Option<PixelPreview> {
    use ops::raster_edit::{followed, image_grid, layer_grid, mask_grid, paint_grid, EditGrid, Paint};
    let layer = doc.layer(id)?;
    let paint = Paint::Gradient(gradient.clone());
    // What the commit would refuse, the preview does not show.
    if ops::raster_edit::paint_layer_check(doc, id, mask, &paint).is_err() { return None; }
    let made_from = PreviewSource::of(doc, id);
    let limit = preview_limit(request);
    if mask {
        // The grid the commit paints and leaves: a placed mask's own, else the layer's pixels (a
        // covering mask of another size is stretched onto it), grown to the canvas (1.3.7), reduced;
        // the mask sampled onto it nearest, its background where it grew.
        let m = layer.mask.as_ref()?;
        let grid = mask_grid(doc, id, true).ok()?;
        let level = level_for(grid.width, grid.height, limit);
        let (rw, rh) = ((grid.width >> level).max(1), (grid.height >> level).max(1));
        let (mw, mh) = (m.pixels.width as u64, m.pixels.height as u64);
        let grew = (grid.x, grid.y, grid.width, grid.height) != (0, 0, grid.w, grid.h);
        // A freshly added mask is 1 x 1 by its size alone (`Mask::is_uniform`, no scan of its
        // content) and needs no resample at all. Any other size is sampled nearest without a single
        // per-pixel division: each output column's source column is looked up once into `xs`, and
        // each row is then copied through it with one division for its own source row. Every tick of
        // a drag would otherwise redo a full per-pixel gather from scratch, unlike the pixel path's
        // memoized halving; scanning the mask's own content to find a uniform one (`GrayRaster::is_uniform`)
        // would cost just as much as the gather it was meant to save (fix round 1: measured 12.8 ms at
        // 24 MP and 53 ms at 100 MP for that scan alone, on a full-size uniform mask after a mask Fill).
        let mut data = vec![m.background(); rw as usize * rh as usize];
        if m.is_uniform() && !grew {
            data.fill(m.pixels.bytes()[0]);
        } else {
            // A reduced column x lands on the grown grid's column x * width / rw; inside the old grid
            // (less `grid.x`) that is the stored mask's column times mw / w, and past it `usize::MAX`,
            // where the background stays. Rows alike.
            let source = |r: u64, reduced: u32, full: u32, at: u32, own: u32, stored: u64| -> usize {
                let g = (r * full as u64 / reduced as u64) as i64 - at as i64;
                if g < 0 || g >= own as i64 { usize::MAX } else { (g as u64 * stored / own as u64) as usize }
            };
            let xs: Vec<usize> = (0..rw as u64).map(|x| source(x, rw, grid.width, grid.x, grid.w, mw)).collect();
            let src = m.pixels.bytes();
            for y in 0..rh as u64 {
                let sy = source(y, rh, grid.height, grid.y, grid.h, mh);
                if sy == usize::MAX { continue; }
                let row_src = &src[sy * mw as usize..(sy + 1) * mw as usize];
                let row_dst = &mut data[y as usize * rw as usize..(y as usize + 1) * rw as usize];
                for (dst, &sx) in row_dst.iter_mut().zip(xs.iter()) { if sx != usize::MAX { *dst = row_src[sx]; } }
            }
        }
        let coverage = ops::adjust::edit_coverage(doc, clips, &grid.transform, rw, rh).ok()?;
        paint_grid(doc, &mut data, rw, rh, &grid.transform, coverage.as_ref(), &paint, true);
        let shown = GrayRaster::from_bytes(rw, rh, data);
        let pixels = layer.pixels.clone().unwrap_or_else(|| Raster::new_transparent(1, 1));
        return Some(PixelPreview::new(id, pixels, layer.transform, revision, request, made_from, PreviewTarget::Mask { pixels: shown, placement: grid.placement }));
    }
    let grid = image_grid(doc, layer).ok()?;
    let stored = layer.pixels.as_ref();
    // A patch: the layer covers the canvas already, the selection bounds a small rectangle of it.
    if let (Some(pixels), Some(clip)) = (stored, clips.clip(doc)) {
        let covers = (grid.width, grid.height) == (pixels.width, pixels.height);
        let rect = clip.rect_on_grid(&layer.transform.pixel_to_document(pixels.width, pixels.height), pixels.width, pixels.height)?;
        if covers && layer.extra.effects.is_none() && (rect.width as u64) * (rect.height as u64) <= PATCH_LIMIT && !rect.is_empty() {
            let placed = ops::adjust::placed_like(&layer.transform, pixels.width, pixels.height, rect.width, rect.height, -(rect.x as f64), -(rect.y as f64));
            let mut data = pixels.cropped(rect.x, rect.y, rect.width, rect.height).into_bytes();
            let coverage = ops::adjust::edit_coverage(doc, clips, &placed, rect.width, rect.height).ok()?;
            paint_grid(doc, &mut data, rect.width, rect.height, &placed, coverage.as_ref(), &paint, false);
            let patch = Raster::from_premultiplied(rect.width, rect.height, data);
            return Some(PixelPreview::new(id, patch, layer.transform, revision, request, made_from, PreviewTarget::Patch(rect)));
        }
    }
    // Reduced: the grown grid at `level` halvings, its origin rounded out so the layer's own halved
    // pixels land on whole reduced pixels.
    let level = level_for(grid.width, grid.height, limit);
    let f = 1u32 << level;
    let (left, top) = (grid.x.div_ceil(f), grid.y.div_ceil(f));
    let (w, h) = stored.map_or((grid.width - grid.x, grid.height - grid.y), |p| (p.width, p.height));
    let (rw, rh) = (left + (grid.width - grid.x).div_ceil(f), top + (grid.height - grid.y).div_ceil(f));
    let placed = ops::adjust::placed_like(&layer.transform, w, h, rw * f, rh * f, (left * f) as f64, (top * f) as f64);
    let mut data;
    let mut halved_dims: Option<(u32, u32)> = None;
    if let Some(p) = stored {
        let mut halved = p.clone();
        for _ in 0..level { halved = halved.halved(); }
        if left == 0 && top == 0 && (halved.width, halved.height) == (rw, rh) {
            // Every byte comes from the stored halving. Copy once without
            // clearing the same full grid first. Odd and grown grids retain
            // transparent margins and the original row placement below.
            data = halved.bytes().to_vec();
        } else {
            data = vec![0u8; rw as usize * rh as usize * 4];
            let row = halved.width.min(rw - left) as usize * 4;
            for y in 0..halved.height.min(rh - top) as usize {
                let at = ((y + top as usize) * rw as usize + left as usize) * 4;
                data[at..at + row].copy_from_slice(&halved.bytes()[y * halved.width as usize * 4..y * halved.width as usize * 4 + row]);
            }
        }
        halved_dims = Some((halved.width, halved.height));
    } else {
        data = vec![0u8; rw as usize * rh as usize * 4];
    }
    let coverage = ops::adjust::edit_coverage(doc, clips, &placed, rw, rh).ok()?;
    paint_grid(doc, &mut data, rw, rh, &placed, coverage.as_ref(), &paint, false);
    // T9-6 (fix round 1): a covering (un-placed), non-uniform-white mask on a layer whose grid grew
    // to reach this preview must be carried onto the grown, reduced grid too, exactly as the commit's
    // own `followed` leaves it -- otherwise the coverage math later stretches the mask's small,
    // un-grown pixels over the whole grown box (`plan.rs`'s `own_coverage` combines the layer's new,
    // grown transform with the mask's old, small pixel count).
    let grew = (grid.x, grid.y, grid.width, grid.height) != (0, 0, w, h);
    let carried_mask_source = layer.mask.as_ref().filter(|m| m.placement.is_none() && grew).map(|m| {
        // The same halving the layer's own pixels went through above (`halved`), or, with no pixels,
        // the box-rounded grid halved the same number of times (`Raster::half_size`'s `(n / 2).max(1)`).
        let (hw, hh) = halved_dims.unwrap_or_else(|| {
            let mut d = layer_grid(layer);
            for _ in 0..level { d = ((d.0 / 2).max(1), (d.1 / 2).max(1)); }
            d
        });
        CarriedMaskSource {
            stamp: LayerStamp::of(doc, layer), pixel_grid: (w, h),
            mask_enabled: m.enabled, mask_placement: m.placement, mask_linked: m.linked,
            mask_source_id: layer.mask_source_id, pixels: m.pixels.clone(), limit, old: (hw, hh),
            grid: EditGrid { width: rw, height: rh, x: left, y: top, transform: placed },
        }
    });
    let cached = previous.filter(|old| old.layer == id && matches!(old.request, PreviewRequest::Gradient { mask: false, .. }))
        .filter(|old| old.carried_mask_source.as_ref().zip(carried_mask_source.as_ref()).is_some_and(|(a, b)| a.matches(b)))
        .and_then(|old| match &old.target { PreviewTarget::Pixels { followed } => Some((followed.clone(), old.followed_revision)), _ => None });
    let carried_mask = match &cached {
        Some((mask, _)) => mask.clone(),
        None => carried_mask_source.as_ref().filter(|s| s.pixels.is_uniform() != Some(255))
            .map(|s| followed(&s.pixels, s.old, &s.grid, (0, 0, rw, rh))),
    };
    let mut preview = PixelPreview::new(id, Raster::from_premultiplied(rw, rh, data), placed, revision, request, made_from, PreviewTarget::Pixels { followed: carried_mask });
    preview.carried_mask_source = carried_mask_source;
    if let Some((_, revision)) = cached { preview.followed_revision = revision; }
    Some(preview)
}

#[cfg(test)]
mod carried_mask_tests {
    use super::*;

    fn fixture() -> (Document, Uuid, PreviewRequest) {
        let mut doc = Document::new(1300, 96);
        let mut layer = Layer::with_pixels("Masked", Raster::from_premultiplied(64, 32, [80, 40, 20, 255].repeat(64 * 32)), Point { x: 300.0, y: 40.0 });
        let id = layer.id;
        layer.mask = Some(Mask { pixels: GrayRaster::from_bytes(23, 17, (0..23 * 17).map(|i| (i * 13 % 256) as u8).collect()), enabled: true, placement: None, linked: None });
        doc.layers = vec![layer];
        doc.active_layer_id = Some(id);
        let request = PreviewRequest::Gradient { layer: id, mask: false, dragging: true,
            gradient: ops::raster_edit::GradientSpec { shape: ops::raster_edit::GradientShape::Linear,
                start: Point { x: 10.0, y: 40.0 }, end: Point { x: 600.0, y: 80.0 },
                from: [0.2, 0.4, 0.8, 1.0], to: [0.8, 0.1, 0.3, 0.2], opacity: 0.7 } };
        (doc, id, request)
    }

    fn carried(preview: &PixelPreview) -> Option<&GrayRaster> {
        match &preview.target { PreviewTarget::Pixels { followed } => followed.as_ref(), _ => panic!("expected pixel preview") }
    }

    #[test]
    fn changed_gradient_line_reuses_mask_and_matches_uncached_pixels() {
        let (doc, _, mut request) = fixture();
        let clips = SelectionClips::default();
        let previous = compute_preview_with(&doc, &clips, &request, 1).unwrap();
        if let PreviewRequest::Gradient { gradient, .. } = &mut request {
            gradient.end.x = 1100.0; gradient.opacity = 0.3; gradient.to = [0.1, 0.7, 0.4, 0.5];
        }
        let next = compute_preview_with_previous(&doc, &clips, &request, 2, Some(&previous)).unwrap();
        let fresh = compute_preview_with(&doc, &clips, &request, 2).unwrap();
        assert_eq!(next.raster, fresh.raster);
        assert_eq!(carried(&next), carried(&fresh));
        assert!(carried(&next).unwrap().same_pixels(carried(&previous).unwrap()));
        assert_eq!(next.followed_revision, previous.followed_revision);
        assert_ne!(next.raster, previous.raster, "changing the line still recomputes gradient pixels");
    }

    #[test]
    fn changed_mask_or_geometry_matches_fresh_computation_without_stale_reuse() {
        let (doc, id, request) = fixture();
        let clips = SelectionClips::default();
        let previous = compute_preview_with(&doc, &clips, &request, 1).unwrap();
        for case in 0..12 {
            let mut changed = doc.clone();
            let mut changed_request = request.clone();
            match case {
                // The backing pixels change even without a revision bump.
                0 => changed.layer_mut(id).unwrap().mask.as_mut().unwrap().pixels = GrayRaster::from_bytes(23, 17, (0..23 * 17).map(|i| (255 - i * 13 % 256) as u8).collect()),
                1 => changed.layer_mut(id).unwrap().mask_revision += 1,
                2 => changed.layer_mut(id).unwrap().pixels_revision += 1,
                3 => { changed.width = 1400; changed.height = 128; },
                4 => changed.layer_mut(id).unwrap().transform.origin.x += 21.0,
                5 => changed.layer_mut(id).unwrap().pixels = Some(Raster::from_premultiplied(48, 24, [30, 60, 90, 255].repeat(48 * 24))),
                6 => { let t = changed.layer(id).unwrap().transform; changed.layer_mut(id).unwrap().mask.as_mut().unwrap().placement = Some(t); },
                7 => changed.layer_mut(id).unwrap().mask.as_mut().unwrap().enabled = false,
                8 => changed.layer_mut(id).unwrap().mask.as_mut().unwrap().linked = Some(false),
                9 => changed.selection_revision += 1,
                10 => changed.layer_mut(id).unwrap().mask.as_mut().unwrap().pixels = GrayRaster::from_bytes(19, 11, (0..19 * 11).map(|i| (i * 17 % 256) as u8).collect()),
                11 => if let PreviewRequest::Gradient { dragging, .. } = &mut changed_request { *dragging = false; },
                _ => unreachable!(),
            }
            let next = compute_preview_with_previous(&changed, &clips, &changed_request, 2, Some(&previous)).unwrap();
            let fresh = compute_preview_with(&changed, &clips, &changed_request, 2).unwrap();
            assert_eq!(next.raster, fresh.raster, "case {case}: all gradient bytes");
            assert_eq!(next.transform, fresh.transform, "case {case}: placement");
            assert_eq!(carried(&next), carried(&fresh), "case {case}: all mask bytes and dimensions");
            if let Some(mask) = carried(&next) {
                assert!(!mask.same_pixels(carried(&previous).unwrap()), "case {case}: changed inputs cannot reuse the old carried buffer");
            }
        }
    }
}
