use crate::{ids, AdjustmentKind, BlendMode, FilterParams, GradientSpec, LayerAdjustment, LayerTransform, Point, Sampling, SelectionMode, SelectionShape, ShapeSpec, WandSettings};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Command {
    SelectGifFrame { #[serde(with = "ids::upper")] id: Uuid, index: usize },
    EditGif { #[serde(with = "ids::upper")] id: Uuid, edit: crate::animation::GifEdit },
    AddBlankLayer,
    GrabMovieFrame { #[serde(with = "ids::upper")] id: Uuid },
    EditLayer { #[serde(with = "ids::upper")] id: Uuid, name: Option<String>, visible: Option<bool>, opacity: Option<f64>, mode: Option<BlendMode>, transform: Option<LayerTransform> },
    RenameLayer { #[serde(with = "ids::upper")] id: Uuid, name: String },
    SetLayersVisible { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, visible: bool },
    SetLayerVisible { #[serde(with = "ids::upper")] id: Uuid, visible: bool },
    DeleteLayer { #[serde(with = "ids::upper")] id: Uuid },
    SetActiveLayer { #[serde(with = "ids::upper_opt")] id: Option<Uuid> },
    CanvasSize { width: u32, height: u32, anchor: u8, fill: Option<[f64; 3]> },
    Crop { x: f64, y: f64, width: f64, height: f64 },
    ImageSize { width: u32, height: u32, resolution: f64, sampling: Sampling },
    FlipCanvas { horizontal: bool },
    RotateCanvas { clockwise: bool },
    SetLayerOpacity { #[serde(with = "ids::upper")] id: Uuid, opacity: f64 },
    SetLayersOpacity { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, opacity: f64 },
    SetLayerBlendMode { #[serde(with = "ids::upper")] id: Uuid, mode: BlendMode },
    AddGroup,
    GroupLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid> },
    /// Ungroup Layers: the folder's children take its place and the folder goes (LayerGroups.swift:214-239).
    UngroupLayers { #[serde(with = "ids::upper")] id: Uuid },
    PlaceLayer { #[serde(with = "ids::upper")] id: Uuid, #[serde(default, with = "ids::upper_opt")] parent: Option<Uuid>, #[serde(default, with = "ids::upper_opt")] above: Option<Uuid>, #[serde(default, rename = "atBottom")] at_bottom: bool },
    MoveLayerBy { #[serde(with = "ids::upper")] id: Uuid, offset: i32 },
    DuplicateLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, #[serde(default)] dx: f64, #[serde(default)] dy: f64 },
    DuplicateLayer { #[serde(with = "ids::upper")] id: Uuid },
    LayerViaCopy { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool },
    CutPixels { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool },
    BrushStroke { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool, brush: crate::BrushSpec },
    WarpStroke { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool, warp: crate::WarpSpec },
    ContentAwareFill { #[serde(with = "ids::upper")] id: Uuid },
    SetLayerEffects { #[serde(with = "ids::upper")] id: Uuid, effects: Option<crate::LayerEffects> },
    DuplicateLayersTo { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, #[serde(default, with = "ids::upper_opt")] parent: Option<Uuid>, #[serde(default, with = "ids::upper_opt")] above: Option<Uuid>, #[serde(default, rename = "atBottom")] at_bottom: bool },
    DuplicateLayerTo { #[serde(with = "ids::upper")] id: Uuid, #[serde(default, with = "ids::upper_opt")] parent: Option<Uuid>, #[serde(default, with = "ids::upper_opt")] above: Option<Uuid>, #[serde(default, rename = "atBottom")] at_bottom: bool },
    DuplicateLayerTransformed { #[serde(with = "ids::upper")] id: Uuid, transform: LayerTransform },
    DeleteLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, #[serde(default)] bake: bool },
    SetLayerTransform { #[serde(with = "ids::upper")] id: Uuid, transform: LayerTransform },
    AlignLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, alignment: crate::ops::align::LayerAlignment },
    DistributeLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, distribution: crate::ops::align::LayerDistribution },
    TransformLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, #[serde(rename = "box")] bounds: LayerTransform, draft: LayerTransform },
    FlipLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, horizontal: bool },
    NudgeLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, dx: f64, dy: f64 },
    DistortLayer { #[serde(with = "ids::upper")] id: Uuid, transform: LayerTransform, corners: [Point; 4] },
    DistortLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, #[serde(rename = "box")] bounds: LayerTransform, draft: LayerTransform, corners: [Point; 4] },
    SetMaskPlacement { #[serde(with = "ids::upper")] id: Uuid, placement: LayerTransform },
    AddMask { #[serde(with = "ids::upper")] id: Uuid, revealing: bool },
    DeleteMask { #[serde(with = "ids::upper")] id: Uuid },
    SetMaskEnabled { #[serde(with = "ids::upper")] id: Uuid, enabled: bool },
    SetMaskLinked { #[serde(with = "ids::upper")] id: Uuid, linked: bool },
    InvertMask { #[serde(with = "ids::upper")] id: Uuid },
    FillMask { #[serde(with = "ids::upper")] id: Uuid, white: bool },
    BlurMask { #[serde(with = "ids::upper")] id: Uuid, radius: f64 },
    CopyMask { #[serde(with = "ids::upper")] from: Uuid, #[serde(with = "ids::upper")] to: Uuid },
    ToggleLayersClipping { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid> },
    ToggleClipping { #[serde(with = "ids::upper")] id: Uuid },
    ReleaseClipping { #[serde(with = "ids::upper")] id: Uuid },
    LinkMask { #[serde(with = "ids::upper")] source: Uuid, #[serde(with = "ids::upper")] target: Uuid },
    MergeLayers { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid> },
    ApplyAdjustment { #[serde(with = "ids::upper")] id: Uuid, adjustment: LayerAdjustment },
    ConvertLayersDepth { #[serde(deserialize_with = "deserialize_ids", serialize_with = "serialize_ids")] ids: Vec<Uuid>, depth: crate::PixelDepth },
    ConvertPixelDepth { #[serde(with = "ids::upper")] id: Uuid, depth: crate::PixelDepth },
    InvertPixels { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool },
    ApplyFilter { #[serde(with = "ids::upper")] id: Uuid, params: FilterParams },
    AddAdjustmentLayer { kind: AdjustmentKind, #[serde(default)] seed: u32, #[serde(default)] shadows: Option<[f64; 3]>, #[serde(default)] highlights: Option<[f64; 3]> },
    SetAdjustment { #[serde(with = "ids::upper")] id: Uuid, adjustment: LayerAdjustment },
    // The selection (Phase 4a). Each is one undo step, as `setSelection` makes it.
    /// A Marquee's box (its four corners) or a Lasso's outline, closed and combined by `mode`.
    SelectShape { kind: SelectionShape, points: Vec<Point>, mode: SelectionMode, antialiased: bool },
    SelectAll,
    Deselect,
    InvertSelection,
    /// The outline moved by whole pixels (`dx` and `dy` rounded).
    MoveSelection { dx: f64, dy: f64 },
    ExpandSelection { amount: u32 },
    ContractSelection { amount: u32 },
    FeatherSelection { amount: u32 },
    MagicWand { at: Point, mode: SelectionMode, settings: WandSettings, antialiased: bool },
    LoadLayerSelection { #[serde(with = "ids::upper")] id: Uuid, mode: SelectionMode, antialiased: bool },
    LoadMaskSelection { #[serde(with = "ids::upper")] id: Uuid, mode: SelectionMode, antialiased: bool },
    /// Delete with a selection: the selected pixels cleared, or the mask filled white there (`mask`).
    ClearSelectedPixels { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool },
    /// Add Mask with a selection: `revealing` shows only the selection (Reveal Selection), otherwise
    /// it hides it (Hide Selection), as Compositor 1.4.5 does.
    AddMaskFromSelection { #[serde(with = "ids::upper")] id: Uuid, revealing: bool },
    // Colour and fills (Phase 4b-1).
    /// Fill the selection (or the whole layer) with `color`; on the mask, its first channel is grey.
    Fill { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool, color: [f64; 3] },
    /// Paint a gradient over the layer's pixels or its mask, inside the selection.
    Gradient { #[serde(with = "ids::upper")] id: Uuid, #[serde(default)] mask: bool, gradient: GradientSpec },
    /// A shape filled with `color` on a new layer above the active one (the Shape tool).
    AddShape { shape: ShapeSpec, color: [f64; 3], #[serde(default)] stroke: Option<crate::ops::shape::ShapeStroke> },
    SetShapeAppearance { #[serde(with = "ids::upper")] id: Uuid, #[serde(flatten)] edit: crate::ops::shape::ShapeAppearance },
}

impl Command {
    pub fn action_name(&self) -> &'static str {
        match self {
            Command::SelectGifFrame { .. } => "Select Animation Frame",
            Command::EditGif { edit, .. } => match edit {
                crate::animation::GifEdit::Duplicate { .. } => "Duplicate Animation Frame",
                crate::animation::GifEdit::Delete { .. } => "Delete Animation Frame",
                crate::animation::GifEdit::Move { .. } => "Move Animation Frame",
                crate::animation::GifEdit::Timing { .. } => "Animation Timing",
            },
            Command::ConvertPixelDepth { depth, .. } | Command::ConvertLayersDepth { depth, .. } => if *depth==crate::PixelDepth::Eight {"Convert to 8-Bit"}else{"Convert to 16-Bit"},
            Command::LayerViaCopy { .. } => "Layer via Copy",
            Command::WarpStroke { warp, .. } => match warp.mode {crate::warp::WarpMode::Liquify=>"Liquify",crate::warp::WarpMode::Smudge=>"Smudge"},
            Command::CutPixels { .. } => "Cut",
            Command::BrushStroke { brush, .. } => match brush.operation {crate::BrushOperation::Blur { .. }=>"Blur",crate::BrushOperation::Clone { .. }=>"Clone Stamp",crate::BrushOperation::Heal { .. }=>"Spot Healing",_=>if brush.erasing {"Erase"}else{"Brush Stroke"}},
            Command::ContentAwareFill { .. } => "Content-Aware Fill",
            Command::SetLayerEffects {..}=>"Layer Effects",
            Command::AddBlankLayer => "New Layer",
            Command::GrabMovieFrame { .. } => "Grab Movie Frame",
            Command::EditLayer { .. } => "Edit Layer",
            Command::RenameLayer { .. } => "Rename Layer",
            Command::SetLayerVisible { .. } | Command::SetLayersVisible { .. } => "Layer Visibility",
            Command::DeleteLayer { .. } => "Delete Layer",
            Command::SetActiveLayer { .. } => "Select Layer",
            Command::CanvasSize { .. } => "Canvas Size",
            Command::Crop { .. } => "Crop",
            Command::ImageSize { .. } => "Image Size",
            Command::FlipCanvas { horizontal: true } => "Flip Canvas Horizontal",
            Command::FlipCanvas { horizontal: false } => "Flip Canvas Vertical",
            Command::RotateCanvas { clockwise: true } => "Rotate Canvas 90° Clockwise",
            Command::RotateCanvas { clockwise: false } => "Rotate Canvas 90° Counterclockwise",
            Command::SetLayerOpacity { .. } => "Layer Opacity",
            Command::SetLayersOpacity { .. } => "Layer Opacity",
            Command::SetLayerBlendMode { .. } => "Layer Blend Mode",
            Command::AddGroup => "New Folder",
            Command::GroupLayers { .. } => "Group Layers",
            Command::UngroupLayers { .. } => "Ungroup Layers",
            Command::PlaceLayer { .. } => "Move Layer",
            Command::MoveLayerBy { .. } => "Reorder Layers",
            Command::DuplicateLayer { .. } | Command::DuplicateLayers { .. } => "Duplicate Layer",
            Command::DuplicateLayerTo { .. } | Command::DuplicateLayersTo { .. } => "Duplicate Layer",
            Command::DuplicateLayerTransformed { .. } => "Duplicate Layer",
            Command::DeleteLayers { .. } => "Delete Layers",
            Command::SetLayerTransform { .. } => "Transform Layer",
            Command::AlignLayers { .. } => "Align Layers",
            Command::DistributeLayers { .. } => "Distribute Layers",
            Command::TransformLayers { .. } => "Transform Layers",
            Command::FlipLayers { .. } => "Flip Layers",
            Command::NudgeLayers { .. } => "Nudge",
            Command::DistortLayer { .. } => "Distort",
            Command::DistortLayers { .. } => "Distort Layers",
            Command::SetMaskPlacement { .. } => "Transform Layer Mask",
            // LayerMask.swift:261 and :274 at v1.4.5.
            Command::AddMask { revealing: true, .. } => "Add Reveal-All Mask",
            Command::AddMask { revealing: false, .. } => "Add Hide-All Mask",
            Command::DeleteMask { .. } => "Delete Layer Mask",
            Command::SetMaskEnabled { .. } => "Enable Layer Mask",
            Command::SetMaskLinked { .. } => "Link Layer Mask",
            Command::InvertMask { .. } => "Invert Mask",
            Command::FillMask { .. } => "Fill Mask",
            Command::BlurMask { .. } => "Blur Mask",
            Command::CopyMask { .. } => "Copy Layer Mask",
            Command::ToggleClipping { .. } | Command::ToggleLayersClipping { .. } => "Clipping Mask",
            Command::ReleaseClipping { .. } => "Release Clipping Mask",
            Command::LinkMask { .. } => "Create Clipping Mask",
            Command::MergeLayers { .. } => "Merge Layers",
            Command::ApplyAdjustment { adjustment, .. } => adjustment.kind.name(),
            Command::InvertPixels { mask: false, .. } => "Invert",
            Command::InvertPixels { mask: true, .. } => "Invert Mask",
            Command::ApplyFilter { params, .. } => params.name(),
            Command::AddAdjustmentLayer { kind, .. } => kind.new_action_name(),
            Command::SetAdjustment { adjustment, .. } => adjustment.kind.edit_action_name(),
            // The Mac's undo names (Selection.swift:228-358, MagicWand.swift:119, MaskTracing.swift:82-93).
            Command::SelectShape { kind, .. } => kind.action_name(),
            Command::SelectAll => "Select All",
            Command::Deselect => "Deselect",
            Command::InvertSelection => "Inverse",
            Command::MoveSelection { .. } => "Move Selection",
            Command::ExpandSelection { .. } => "Expand Selection",
            Command::ContractSelection { .. } => "Contract Selection",
            Command::FeatherSelection { .. } => "Feather Selection",
            Command::MagicWand { .. } => "Magic Wand",
            Command::LoadLayerSelection { .. } => "Load Layer Selection",
            Command::LoadMaskSelection { .. } => "Load Mask Selection",
            // SelectionEdits.swift:46 and :55, LayerMask.swift:254.
            Command::ClearSelectedPixels { mask: false, .. } => "Clear",
            Command::ClearSelectedPixels { mask: true, .. } => "Fill Mask",
            Command::AddMaskFromSelection { revealing: true, .. } => "Reveal Selection",
            Command::AddMaskFromSelection { revealing: false, .. } => "Hide Selection",
            // SelectionEdits.swift:34, Gradient.swift:98.
            Command::Fill { mask: false, .. } => "Fill",
            Command::Fill { mask: true, .. } => "Fill Mask",
            Command::Gradient { mask: false, .. } => "Gradient",
            Command::Gradient { mask: true, .. } => "Gradient Mask",
            // ShapeTool.swift:146: the kind's own name.
            Command::SetShapeAppearance { .. } => "Edit Shape",
            Command::AddShape { shape, .. } => shape.kind().name(),
        }
    }
}

/// Which of a layer's buffers: its pixels or its mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Plane { Pixels, Mask }

/// Where a command changed one layer's buffer, in that buffer's own grid: nothing outside `rect`
/// differs. A command that knows this reports it, so the engine can record a changed rectangle
/// (`Engine::pixels_delta`) and halve only that part again (`Raster::seed_halvings`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region { pub layer: Uuid, pub plane: Plane, pub rect: crate::PixelRect }

/// What a command changed, so the renderer re-syncs only what it must.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dirty {
    /// Layer list, names, order, visibility or transforms changed.
    pub structure: bool,
    /// Canvas size or resolution changed.
    pub canvas: bool,
    /// Layers whose pixels were replaced.
    #[serde(serialize_with = "serialize_ids", deserialize_with = "deserialize_ids")]
    pub layers: Vec<Uuid>,
    /// The rectangles changed buffers were changed within, where the command knows them. Engine-side
    /// only: the app asks for changed rectangles by revision (`Engine::pixels_delta`).
    #[serde(skip)]
    pub regions: Vec<Region>,
}

fn serialize_ids<S: serde::Serializer>(ids: &[Uuid], s: S) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    ids.iter().map(ids::upper_string).collect::<Vec<_>>().serialize(s)
}
fn deserialize_ids<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Uuid>, D::Error> {
    use serde::Deserialize;
    let v: Vec<String> = Vec::deserialize(d)?;
    v.iter().map(|t| Uuid::parse_str(t).map_err(serde::de::Error::custom)).collect()
}

impl Dirty {
    pub fn everything() -> Dirty { Dirty { structure: true, canvas: true, ..Default::default() } }
    pub fn structure() -> Dirty { Dirty { structure: true, ..Default::default() } }
    /// The structure, and the pixels of `layers`.
    pub fn pixels(layers: Vec<Uuid>) -> Dirty { Dirty { structure: true, layers, ..Default::default() } }
    /// This, with `regions` reported.
    pub fn within(mut self, regions: Vec<Region>) -> Dirty { self.regions = regions; self }
}
