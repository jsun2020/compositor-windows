//! BrushStroke.swift v1.4.5: hard dabs accumulate by lighten, soft dabs
//! by screen, then the whole stroke is blended once at the chosen opacity.
use crate::*;
use serde::{Serialize, Deserialize};
use uuid::Uuid;

/// The Brush's tips (Mac 1.9 `BrushKind`). Each works as it is, with nothing to set: the Airbrush is the
/// soft round brush, with Hardness to firm it up; the Pen lays smooth ink that tapers at its ends and
/// with a pen's pressure; the Pencil lays graphite that catches on the paper's grain and builds up as
/// it goes over itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BrushKind { #[default] Airbrush, Pen, Pencil }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushSpec {
    pub diameter: f64, pub hardness: f64, pub opacity: f64,
    #[serde(default)] pub pressures: Vec<f64>,
    #[serde(default)] pub pressure_size: bool,
    #[serde(default)] pub pressure_opacity: bool,
    pub points: Vec<Point>, pub color: [f64; 4], pub erasing: bool,
    #[serde(default)] pub operation: BrushOperation,
    /// The tip. Only a Paint operation takes one; the retouching tools are always the Airbrush's round tip.
    #[serde(default)] pub kind: BrushKind,
    /// The stroke is drawn with a pen, whose pressure the Pen and Pencil follow; a mouse's they shape themselves.
    #[serde(default)] pub from_pen: bool,
}

fn smoothstep(x: f64) -> f64 { let t = x.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag="kind")]
pub enum BrushOperation {
    #[default] Paint,
    Blur { radius: f64 },
    Clone { offset: Point, #[serde(rename="allLayers")] all_layers: bool },
    Heal { mode: HealingMode, seed: u32 },
}
impl BrushSpec {
    fn check(&self) -> Result<(), CommandError> {
        if (!self.pressures.is_empty() && self.pressures.len()!=self.points.len()) || self.pressures.iter().any(|v|!v.is_finite()||!(0.0..=1.0).contains(v)) {return Err(CommandError::Argument("invalid pen pressure samples".into()));}
        if !self.diameter.is_finite() || !(1.0..=2100.0).contains(&self.diameter) || !self.hardness.is_finite() || !(0.0..=1.0).contains(&self.hardness)
            || !self.opacity.is_finite() || !(0.01..=1.0).contains(&self.opacity) || self.color.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            || self.points.is_empty() || self.points.len() > 100_000 || self.points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite() || p.x.abs() > SELECTION_COORDINATE_LIMIT || p.y.abs() > SELECTION_COORDINATE_LIMIT) {
            return Err(CommandError::Argument("brush settings out of range".into()));
        }
        match &self.operation {
            BrushOperation::Blur { radius } if !radius.is_finite() || !(0.5..=50.0).contains(radius) => return Err(CommandError::Argument("blur radius out of range".into())),
            BrushOperation::Clone { offset, .. } if !offset.x.is_finite() || !offset.y.is_finite() || offset.x.abs()>SELECTION_COORDINATE_LIMIT || offset.y.abs()>SELECTION_COORDINATE_LIMIT => return Err(CommandError::Argument("clone offset out of range".into())),
            _ => {},
        }
        if self.points.windows(2).map(|p|(p[1].x-p[0].x).hypot(p[1].y-p[0].y)).sum::<f64>()>2_000_000.0 {
            return Err(CommandError::Argument("the stroke is too long".into()));
        }
        Ok(())
    }
    /// The tip as drawn: the retouching tools are always the Airbrush's, and the Pen and Pencil are what
    /// they are, so their hardness and pressure toggles are their own (EditorSession+Brush.swift).
    fn effective(&self) -> BrushSpec {
        let mut s = self.clone();
        if !matches!(s.operation, BrushOperation::Paint) { s.kind = BrushKind::Airbrush; }
        if s.kind != BrushKind::Airbrush { s.hardness = 1.0; s.pressure_size = false; s.pressure_opacity = false; }
        s
    }
    /// A soft Airbrush stroke's feather (Mac 1.7.2 `usesAirbrushFalloff`): only the Paint operation's
    /// Airbrush, and none at full hardness.
    fn feather(&self) -> f64 {
        if matches!(self.operation, BrushOperation::Paint) && self.kind == BrushKind::Airbrush { (1.0 - self.hardness) * (1.0 - self.hardness) } else { 0.0 }
    }
    /// The diameter laid, with the faint fringe of a softer stroke past the nominal one so it keeps its visible width.
    fn tip_diameter(&self) -> f64 { self.diameter * (1.0 + 0.35 * self.feather()) }
    /// Distance between dabs (`BrushSettings.dabSpacing`).
    fn dab_spacing(&self) -> f64 {
        let tip = self.tip_diameter();
        if self.kind == BrushKind::Pencil { (tip * 0.1).max(0.25) }
        else { (tip * if self.hardness >= 1.0 { 0.015 } else { 0.025 + 0.135 * self.feather() }).max(0.25) }
    }
    /// What a press of `pressure` (0-1) does to the tip: its size as a share of the full diameter, and its
    /// strength (`BrushSettings.dynamics`). For the Pen, `pressure` is the width the stroke has worked out.
    fn dynamics(&self, pressure: f64) -> (f64, f64) {
        let p = if pressure.is_finite() { pressure.clamp(0.0, 1.0) } else { 1.0 };
        match self.kind {
            BrushKind::Pen => (p.max((0.5 / self.diameter).min(1.0)), 1.0),
            BrushKind::Pencil if self.from_pen => (0.7 + 0.3 * p, 0.15 + 1.6 * p.powf(1.5)),
            BrushKind::Pencil => (1.0, 1.0),
            BrushKind::Airbrush => (if self.pressure_size { p.max((1.0 / self.diameter).min(1.0)) } else { 1.0 }, if self.pressure_opacity { p } else { 1.0 }),
        }
    }
    fn bounds(&self, doc: &Document) -> Option<Rect> {
        let r = self.effective().tip_diameter() / 2.0;
        let x = self.points.iter().map(|p| p.x).fold(f64::INFINITY, f64::min).floor() - r - 1.0;
        let y = self.points.iter().map(|p| p.y).fold(f64::INFINITY, f64::min).floor() - r - 1.0;
        let right = (self.points.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max).ceil() + r + 1.0).min(doc.width as f64);
        let bottom = (self.points.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max).ceil() + r + 1.0).min(doc.height as f64);
        let (x,y)=(x.max(0.0),y.max(0.0));
        (right > x && bottom > y).then_some(Rect { x,y,width:right-x,height:bottom-y })
    }
}

pub fn grid_for(doc: &Document, layer: &Layer, area: Rect) -> Result<ops::raster_edit::EditGrid, CommandError> {
    let (ow,oh)=ops::raster_edit::layer_grid(layer);
    let inverse=layer.transform.pixel_to_document(ow,oh).invert().ok_or(ProjectError::Invalid)?;
    let corners=[Point{x:area.x,y:area.y},Point{x:area.max_x(),y:area.y},Point{x:area.max_x(),y:area.max_y()},Point{x:area.x,y:area.max_y()}].map(|p|inverse.apply(p));
    let base = layer.pixels.is_some();
    let snap=ops::raster_edit::snap_near_int;
    let x0=snap(corners.iter().map(|p|p.x).fold(if base {0.0}else{f64::INFINITY},f64::min)).floor();
    let y0=snap(corners.iter().map(|p|p.y).fold(if base {0.0}else{f64::INFINITY},f64::min)).floor();
    let x1=snap(corners.iter().map(|p|p.x).fold(if base {ow as f64}else{f64::NEG_INFINITY},f64::max)).ceil();
    let y1=snap(corners.iter().map(|p|p.y).fold(if base {oh as f64}else{f64::NEG_INFINITY},f64::max)).ceil();
    let (w,h)=(x1-x0,y1-y0);
    if w>MAX_SIDE as f64 || h>MAX_SIDE as f64 || w*h>MAX_PIXELS.saturating_sub(doc.used_pixels().saturating_sub(layer.pixels.as_ref().map_or(0,|r|r.width as u64*r.height as u64))) as f64 {return Err(ProjectError::TooLarge.into());}
    let transform=ops::adjust::placed_like(&layer.transform,ow,oh,w as u32,h as u32,-x0,-y0);
    Ok(ops::raster_edit::EditGrid{width:w as u32,height:h as u32,x:if base{(-x0) as u32}else{0},y:if base{(-y0) as u32}else{0},transform})
}

/// BrushStroke.swift's settled centripetal Catmull-Rom path, including its final tail.
/// Two-pixel subdivisions feed the same arc-length dab spacing as a straight stroke.
/// Each sample carries two per-sample values along the curve (the pressure, or the Pen's width, and the
/// Pen's place along the stroke), interpolated linearly across each piece.
fn curved_path(points: &[Point], pressures: &[f64], arcs: &[f64]) -> Vec<(Point,f64,f64)> {
    let pressure=|i:usize|pressures.get(i).copied().unwrap_or(1.);
    let arc=|i:usize|arcs.get(i).copied().unwrap_or(0.);
    let mut out=vec![(points[0],pressure(0),arc(0))];
    let mix=|a:Point,b:Point,ta:f64,tb:f64,t:f64|Point{x:a.x*(tb-t)/(tb-ta)+b.x*(t-ta)/(tb-ta),y:a.y*(tb-t)/(tb-ta)+b.y*(t-ta)/(tb-ta)};
    for i in 0..points.len().saturating_sub(1) {
        let (p0,p1,p2,p3)=(points[i.saturating_sub(1)],points[i],points[i+1],points[(i+2).min(points.len()-1)]);
        let knot=|a:Point,b:Point|(b.x-a.x).hypot(b.y-a.y).sqrt().max(0.0001);
        let t0=0.0;let t1=knot(p0,p1);let t2=t1+knot(p1,p2);let t3=t2+knot(p2,p3);
        let pieces=((p2.x-p1.x).hypot(p2.y-p1.y)/2.0).ceil().max(1.0) as usize;
        for j in 1..=pieces {
            let t=t1+(t2-t1)*j as f64/pieces as f64;
            let a1=mix(p0,p1,t0,t1,t);let a2=mix(p1,p2,t1,t2,t);let a3=mix(p2,p3,t2,t3,t);
            let b1=mix(a1,a2,t0,t2,t);let b2=mix(a2,a3,t1,t3,t);
            let u=j as f64/pieces as f64;
            out.push((if j==pieces {p2}else{mix(b1,b2,t1,t2,t)},pressure(i)+(pressure(i+1)-pressure(i))*u,arc(i)+(arc(i+1)-arc(i))*u));
        }
    }
    out
}

/// The Pen's width at each sample, as a share of its size (`BrushStroke.penWidth`), and how far along the
/// stroke each sample is (the straight-line travel to it): a pen's pressure, or with a mouse, thinner as
/// it moves faster, the way ink thins on a quick stroke, eased so the width never jumps.
fn pen_widths(spec: &BrushSpec) -> (Vec<f64>, Vec<f64>) {
    let (mut widths, mut arcs) = (Vec::with_capacity(spec.points.len()), Vec::with_capacity(spec.points.len()));
    let (mut travel, mut ease) = (0.0f64, 1.0f64);
    for (i, p) in spec.points.iter().enumerate() {
        let step = if i == 0 { 0.0 } else { (p.x - spec.points[i - 1].x).hypot(p.y - spec.points[i - 1].y) };
        travel += step;
        arcs.push(travel);
        if spec.from_pen {
            let pressure = spec.pressures.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            widths.push(0.12 + 0.88 * pressure.powf(1.3));
        } else {
            let target = 1.0 - 0.45 * smoothstep((step / spec.diameter.max(2.0) - 0.6) / (5.0 - 0.6));
            ease += (target - ease) * if i == 0 { 1.0 } else { 0.3 };
            widths.push(ease);
        }
    }
    (widths, arcs)
}

/// How much of its width the Pen has at `arc` along a stroke `total` long: narrowing into its start and into
/// its end, the start's taper shorter as a pen touches down more firmly than it lifts away. A short stroke
/// has short tapers, and a click none. A mouse's only: a pen's own pressure does all that by hand.
fn pen_taper(diameter: f64, arc: f64, total: f64) -> f64 {
    let end_taper = (diameter * 6.0).clamp(14.0, 160.0);
    let start = (end_taper * 0.4).min(total * 0.3);
    let mut scale = 1.0;
    if start > 0.0 { scale *= 0.25 + 0.75 * smoothstep(arc / start); }
    let end = end_taper.min(total * 0.45);
    if end > 0.0 { scale *= 0.06 + 0.94 * smoothstep((total - arc) / end).powf(0.8); }
    scale
}

/// The Airbrush's and the Pen's coverage: dabs laid along the curve at an even spacing, a hard tip's taken by
/// the lighten of the strongest, a soft one's by screen.
fn dab_coverage(spec: &BrushSpec, to_doc: &Affine, inverse: &Affine, rect: PixelRect) -> Vec<f32> {
    let mut out=vec![0.0f32;rect.width as usize*rect.height as usize];
    let (x,y,right,bottom)=(rect.x,rect.y,rect.x+rect.width,rect.y+rect.height);
    let spacing=spec.dab_spacing();
    let tip=spec.tip_diameter();
    let pen=spec.kind==BrushKind::Pen;
    let (pressures,arcs)=if pen {pen_widths(spec)} else {(spec.pressures.clone(),vec![])};
    let total=arcs.last().copied().unwrap_or(0.0);
    let tapers=pen&&!spec.from_pen;
    let path=curved_path(&spec.points,&pressures,&arcs);
    let mut dabs=vec![path[0]]; let mut next=spacing;
    for pair in path.windows(2) {
        let ((a,pa,aa),(b,pb,ab))=(pair[0],pair[1]); let (dx,dy)=(b.x-a.x,b.y-a.y);let len=dx.hypot(dy);
        if len==0.0 {continue;}
        while next<=len {dabs.push((Point{x:a.x+dx*next/len,y:a.y+dy*next/len},pa+(pb-pa)*next/len,aa+(ab-aa)*next/len));next+=spacing;}
        next-=len;
    }
    for (dab,pressure,arc) in dabs {
        // The Pen's pressure is the width it has worked out, then tapered to its ends.
        let pressure=if tapers {pressure*pen_taper(spec.diameter,arc,total)} else {pressure};
        let (scale,strength)=spec.dynamics(pressure);
        let strength=strength as f32;if strength<=0. {continue;}
        let radius=tip/2.*scale;
        let corners=[Point{x:dab.x-radius-1.0,y:dab.y-radius-1.0},Point{x:dab.x+radius+1.0,y:dab.y-radius-1.0},Point{x:dab.x+radius+1.0,y:dab.y+radius+1.0},Point{x:dab.x-radius-1.0,y:dab.y+radius+1.0}].map(|p|inverse.apply(p));
        let x0=corners.iter().map(|p|p.x).fold(f64::INFINITY,f64::min).floor().max(x as f64) as u32;
        let y0=corners.iter().map(|p|p.y).fold(f64::INFINITY,f64::min).floor().max(y as f64) as u32;
        let x1=corners.iter().map(|p|p.x).fold(f64::NEG_INFINITY,f64::max).ceil().min(right as f64).max(0.0) as u32;
        let y1=corners.iter().map(|p|p.y).fold(f64::NEG_INFINITY,f64::max).ceil().min(bottom as f64).max(0.0) as u32;
        for yy in y0..y1 {for xx in x0..x1 {
            let value=if spec.hardness>=1.0 {
                let mut hit=0u32;
                for sy in 0..4 {for sx in 0..4 {let p=to_doc.apply(Point{x:xx as f64+(sx as f64+0.5)/4.0,y:yy as f64+(sy as f64+0.5)/4.0});if (p.x-dab.x).hypot(p.y-dab.y)<=radius {hit+=1;}}}
                hit as f32/16.0
            }else{
                let p=to_doc.apply(Point{x:xx as f64+0.5,y:yy as f64+0.5});let d=(p.x-dab.x).hypot(p.y-dab.y)/radius;
                let u=((d-spec.hardness)/(1.0-spec.hardness)).clamp(0.0,1.0);
                ((-2.5*u*u).exp()-(-2.5f64).exp()).max(0.0) as f32/(1.0-(-2.5f64).exp()) as f32
            };
            let at=((yy-y)*rect.width+xx-x) as usize;
            let value=value*strength;
            out[at]=if spec.hardness>=1.0 {out[at].max(value)}else{out[at]+value-out[at]*value};
        }}
    }
    out
}

// MARK: The Pencil (BrushPixels.c, MetalBrushCoverage.swift)

fn pencil_hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    h
}
fn pencil_random(x: i32, y: i32) -> f32 { (pencil_hash(x, y) & 0xffffff) as f32 / 16777216.0 }
fn pencil_ease(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }
fn pencil_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (pencil_ease(x - ix as f32), pencil_ease(y - iy as f32));
    let (a, b, c, d) = (pencil_random(ix, iy), pencil_random(ix + 1, iy), pencil_random(ix, iy + 1), pencil_random(ix + 1, iy + 1));
    let (top, bottom) = (a + (b - a) * fx, c + (d - c) * fx);
    top + (bottom - top) * fy
}
/// Paper's tooth at layer pixel (x, y): a pixel's own speck, the grain a couple of pixels across, slightly longer
/// one way as a paper's fibers lie, and a gentle unevenness over several, stretched so peaks and valleys are
/// distinct. 0 in its valleys, 255 on its peaks (`pencil_tooth`).
pub fn pencil_tooth(x: i32, y: i32) -> u8 {
    let fine = pencil_random(x.wrapping_mul(7).wrapping_add(3), y.wrapping_mul(13).wrapping_add(5));
    let grain = pencil_noise(x as f32 / 1.9 + 17.3, y as f32 / 1.3 + 4.1);
    let broad = pencil_noise(x as f32 / 7.0 + 91.7, y as f32 / 9.0 + 33.3);
    let value = ((0.22 * fine + 0.53 * grain + 0.25 * broad - 0.5) * 2.4 + 0.5).clamp(0.0, 1.0);
    (value * 255.0).round() as u8
}
/// Graphite laid (`laid`, 0-255, as 1 - e^-density) shown through the grain: the alpha the Pencil paints with
/// (`pencil_through_tooth`). A peak takes graphite at the lightest touch; a valley only once enough has built
/// up to reach it, with some always showing between. Graphite never quite covers the paper.
pub fn pencil_through_tooth(laid: u8, tooth: u8) -> u8 {
    let c = laid as f32 / 255.0;
    let threshold = 1.0 - tooth as f32 / 255.0;
    let t = ((c - threshold + 0.2) / 0.5).clamp(0.0, 1.0);
    let alpha = c * (0.42 + 0.58 * pencil_ease(t)) * 0.86;
    (alpha * 255.0).round() as u8
}

/// A piece of the Pencil's line: its ends, and the tip's radius and strength at each.
struct PencilPiece { a: Point, b: Point, radius: (f64, f64), strength: (f64, f64) }

/// The tip: solid, with a narrow soft rim, as a sharpened lead's is. A broad one keeps a firm edge, as the side
/// of a graphite stick does (`pencilProfile`).
fn pencil_profile(distance_squared: f64, radius: f64, pixel: f64) -> f64 {
    let edge = (0.8 * pixel).max((0.35 * radius).min(2.5 + 0.08 * radius));
    ((radius - distance_squared.sqrt()) / edge).clamp(0.0, 1.0)
}

/// The graphite one piece lays at `p`, by distance travelled as the Metal shader integrates it
/// (`pencilDensity`): 4-point Gauss-Legendre over the stretch of the piece the tip reaches `p` from. Divided by
/// the tip's width, one pass lays the same amount at the middle of a line however wide it is, less towards its
/// sides, as a round lead does.
fn pencil_density(p: Point, s: &PencilPiece, pixel: f64) -> f64 {
    let (vx, vy) = (s.b.x - s.a.x, s.b.y - s.a.y);
    let length = vx.hypot(vy);
    // A click: a pass's worth where the lead touched.
    if length < 1e-6 { return 1.25 * s.strength.0 * pencil_profile((p.x - s.a.x).powi(2) + (p.y - s.a.y).powi(2), s.radius.0, pixel); }
    let (dx, dy) = (vx / length, vy / length);
    let projection = (p.x - s.a.x) * dx + (p.y - s.a.y) * dy;
    let (qx, qy) = (p.x - s.a.x - projection * dx, p.y - s.a.y - projection * dy);
    let perpendicular_squared = qx * qx + qy * qy;
    let widest = s.radius.0.max(s.radius.1);
    if perpendicular_squared >= widest * widest { return 0.0; }
    let reach = (widest * widest - perpendicular_squared).sqrt();
    let (lo, hi) = ((projection - reach).max(0.0), (projection + reach).min(length));
    if hi <= lo { return 0.0; }
    let (midpoint, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
    const NODES: [f64; 4] = [0.1834346425, 0.5255324099, 0.7966664774, 0.9602898565];
    const WEIGHTS: [f64; 4] = [0.3626837834, 0.3137066459, 0.2223810345, 0.1012285363];
    let mut integral = 0.0;
    for i in 0..4 {
        for side in [-1.0f64, 1.0] {
            let a = midpoint + side * half * NODES[i] - projection;
            let along = ((projection + a) / length).clamp(0.0, 1.0);
            let radius = s.radius.0 + (s.radius.1 - s.radius.0) * along;
            integral += WEIGHTS[i] * (s.strength.0 + (s.strength.1 - s.strength.0) * along)
                * pencil_profile(perpendicular_squared + a * a, radius, pixel) / (2.0 * radius.max(0.5));
        }
    }
    1.25 * integral * half
}

/// A move too small for the Pencil to follow: graphite goes down for every bit of travel, so the little wiggles
/// of a hand pressing down or about to let go, back and forth in one place, would lay pass after pass there, a
/// dark blot at the stroke's ends. A fraction of the tip, and never less than a pixel.
fn pencil_samples(spec: &BrushSpec) -> (Vec<Point>, Vec<f64>) {
    let minimum = (spec.diameter * 0.06).max(1.0);
    let (mut points, mut pressures) = (Vec::<Point>::new(), Vec::<f64>::new());
    for (i, p) in spec.points.iter().enumerate() {
        if let Some(last) = points.last() { if (p.x - last.x).hypot(p.y - last.y) < minimum { continue; } }
        points.push(*p);
        pressures.push(spec.pressures.get(i).copied().unwrap_or(1.0));
    }
    (points, pressures)
}

/// The Pencil's coverage: graphite builds up as the stroke goes over itself, as soft paint does, then shows
/// through the paper's grain (`MetalBrushCoverage` and `BrushStroke.grained`).
fn pencil_coverage(spec: &BrushSpec, to_doc: &Affine, inverse: &Affine, rect: PixelRect) -> Vec<f32> {
    let (x,y,right,bottom)=(rect.x,rect.y,rect.x+rect.width,rect.y+rect.height);
    let (points,pressures)=pencil_samples(spec);
    let mut density=vec![0.0f32;rect.width as usize*rect.height as usize];
    let tip=spec.tip_diameter()/2.0;
    let piece=|a:Point,b:Point,pa:f64,pb:f64|{
        let (sa,sb)=(spec.dynamics(pa),spec.dynamics(pb));
        PencilPiece{a,b,radius:(tip*sa.0,tip*sb.0),strength:(sa.1,sb.1)}
    };
    // The anti-alias width: the size of a layer pixel in the document.
    let pixel=to_doc.a.hypot(to_doc.b).min(to_doc.c.hypot(to_doc.d)).max(0.001);
    // One sample is a click, laid where the lead touched; a stroke never lays that under its start.
    let path=curved_path(&points,&pressures,&[]);
    let pieces:Vec<PencilPiece>=if path.len()==1 {vec![piece(path[0].0,path[0].0,path[0].1,path[0].1)]}
        else {path.windows(2).map(|pair|piece(pair[0].0,pair[1].0,pair[0].1,pair[1].1)).collect()};
    for s in &pieces {
        let reach=s.radius.0.max(s.radius.1)+1.0;
        let (lo_x,hi_x)=(s.a.x.min(s.b.x)-reach,s.a.x.max(s.b.x)+reach);
        let (lo_y,hi_y)=(s.a.y.min(s.b.y)-reach,s.a.y.max(s.b.y)+reach);
        let corners=[Point{x:lo_x,y:lo_y},Point{x:hi_x,y:lo_y},Point{x:hi_x,y:hi_y},Point{x:lo_x,y:hi_y}].map(|p|inverse.apply(p));
        let x0=corners.iter().map(|p|p.x).fold(f64::INFINITY,f64::min).floor().max(x as f64) as u32;
        let y0=corners.iter().map(|p|p.y).fold(f64::INFINITY,f64::min).floor().max(y as f64) as u32;
        let x1=corners.iter().map(|p|p.x).fold(f64::NEG_INFINITY,f64::max).ceil().min(right as f64).max(0.0) as u32;
        let y1=corners.iter().map(|p|p.y).fold(f64::NEG_INFINITY,f64::max).ceil().min(bottom as f64).max(0.0) as u32;
        for yy in y0..y1 {for xx in x0..x1 {
            let p=to_doc.apply(Point{x:xx as f64+0.5,y:yy as f64+0.5});
            let at=((yy-y)*rect.width+xx-x) as usize;
            density[at]=(density[at] as f64+pencil_density(p,s,pixel)).min(20.0) as f32;
        }}
    }
    density.iter().enumerate().map(|(at,&value)|{
        let laid=(255.0*(1.0-(-(value.min(20.0)) as f64).exp())).round() as u8;
        if laid==0 {return 0.0;}
        let (column,row)=((at as u32%rect.width+x) as i32,(at as u32/rect.width+y) as i32);
        pencil_through_tooth(laid,pencil_tooth(column,row)) as f32/255.0
    }).collect()
}

/// Coverage is allocated only over the stroke footprint on the target grid.
/// Blank margins of a 100 MP canvas cost no brush-tip storage.
pub fn coverage(spec: &BrushSpec, doc: &Document, clips: &SelectionClips, transform: LayerTransform, w: u32,h: u32) -> (PixelRect, Vec<f32>) {
    let to_doc=transform.pixel_to_document(w,h); let inverse=to_doc.invert().unwrap();
    let area=spec.bounds(doc).unwrap();
    let c=[Point{x:area.x,y:area.y},Point{x:area.max_x(),y:area.y},Point{x:area.max_x(),y:area.max_y()},Point{x:area.x,y:area.max_y()}].map(|p|inverse.apply(p));
    let x=c.iter().map(|p|p.x).fold(f64::INFINITY,f64::min).floor().max(0.0).min(w as f64) as u32;
    let y=c.iter().map(|p|p.y).fold(f64::INFINITY,f64::min).floor().max(0.0).min(h as f64) as u32;
    let right=c.iter().map(|p|p.x).fold(f64::NEG_INFINITY,f64::max).ceil().max(0.0).min(w as f64) as u32;
    let bottom=c.iter().map(|p|p.y).fold(f64::NEG_INFINITY,f64::max).ceil().max(0.0).min(h as f64) as u32;
    let rect=PixelRect{x,y,width:right.saturating_sub(x),height:bottom.saturating_sub(y)};
    let spec=&spec.effective();
    let footprint=PixelRect{x,y,width:rect.width,height:rect.height};
    let mut out=if spec.kind==BrushKind::Pencil {pencil_coverage(spec,&to_doc,&inverse,footprint)} else {dab_coverage(spec,&to_doc,&inverse,footprint)};
    let clip=clips.clip(doc);
    for yy in 0..rect.height {for xx in 0..rect.width {
        let p=to_doc.apply(Point{x:(rect.x+xx) as f64+0.5,y:(rect.y+yy) as f64+0.5});
        let at=(yy*rect.width+xx) as usize;
        out[at]*=if p.x<0.0 || p.y<0.0 || p.x>=doc.width as f64 || p.y>=doc.height as f64 {0.0}else{clip.as_ref().map_or(1.0,|c|c.at(p))};
    }}
    (rect,out)
}

pub fn paint(doc: &mut Document, clips: &SelectionClips, id: Uuid, mask: bool, spec: &BrushSpec) -> Result<Dirty,CommandError> {
    spec.check()?; ops::raster_edit::check_target(doc,id,mask)?;
    let Some(area)=spec.bounds(doc) else {return Ok(Dirty::pixels(vec![]));};
    let original=doc.layer(id).ok_or(CommandError::NoLayer)?.clone();
    if matches!(spec.operation,BrushOperation::Heal { .. }|BrushOperation::Clone { .. }) && mask {return Err(CommandError::Refused("Select a pixel layer for this tool".into()));}
    if !matches!(spec.operation,BrushOperation::Paint|BrushOperation::Clone{all_layers:true,..}) && original.pixels.is_none() && !mask {return Err(CommandError::Refused("The layer has no pixels".into()));}
    if mask {
        let mut grid_doc=doc.clone();
        grid_doc.selection=Some(Selection::new(vec![selection::geometry::rectangle(area)],false,0.0));
        let grid=ops::raster_edit::mask_grid(&grid_doc,id,matches!(spec.operation,BrushOperation::Paint))?;
        let mut bytes=ops::raster_edit::mask_on_grid(original.mask.as_ref().unwrap(),&grid);
        let (rect,cov)=coverage(spec,doc,clips,grid.transform,grid.width,grid.height);
        let target=if spec.erasing {255.0}else{spec.color[0]*255.0};
        let blurred=if let BrushOperation::Blur { radius }=spec.operation {
            let mapping=grid.transform.pixel_to_document(grid.width,grid.height);
            let per=(mapping.a*mapping.d-mapping.b*mapping.c).abs().sqrt().max(1e-6);
            Some(ops::masks::blur_gray(&GrayRaster::from_bytes(grid.width,grid.height,bytes.clone()),(radius/per).min(grid.width.max(grid.height) as f64/2.0)))
        } else {None};
        if cov.iter().all(|&v|v==0.0){return Ok(Dirty::pixels(vec![]));}
        for y in 0..rect.height {for x in 0..rect.width {
            let a=cov[(y*rect.width+x) as usize] as f64*spec.opacity*spec.color[3];let at=((y+rect.y)*grid.width+x+rect.x) as usize;
            let target=blurred.as_ref().map_or(target,|m|m.bytes()[at] as f64);
            bytes[at]=(bytes[at] as f64*(1.0-a)+target*a).round().clamp(0.0,255.0) as u8;
        }}
        let m=doc.layer_mut(id).unwrap().mask_mut().unwrap();m.pixels=GrayRaster::from_bytes(grid.width,grid.height,bytes);m.placement=grid.placement;
        let dirty=Dirty::pixels(vec![id]);
        return Ok(if original.mask.as_ref().is_some_and(|m|m.pixels.width==grid.width&&m.pixels.height==grid.height){dirty.within(vec![Region{layer:id,plane:Plane::Mask,rect}])}else{dirty});
    }
    let grid=grid_for(doc,&original,area)?;let mut bytes=ops::raster_edit::pixels_on(&grid,original.pixels.as_ref());
    let (rect,cov)=coverage(spec,doc,clips,grid.transform,grid.width,grid.height);
    if cov.iter().all(|&v|v==0.0){return Ok(Dirty::pixels(vec![]));}
    if let BrushOperation::Heal { mode, seed }=spec.operation {
        let mut cover=vec![0;grid.width as usize*grid.height as usize];
        for y in 0..rect.height {for x in 0..rect.width {cover[((y+rect.y)*grid.width+x+rect.x) as usize]=(cov[(y*rect.width+x) as usize]*255.0).round() as u8;}}
        let healed=crate::retouch::heal(&Raster::from_premultiplied(grid.width,grid.height,bytes),&GrayRaster::from_bytes(grid.width,grid.height,cover),spec.opacity as f32,mode,seed)?;
        let target=doc.layer_mut(id).unwrap();target.set_pixels(Some(ops::raster_edit::painted_on(&grid,original.pixels.as_ref(),healed)));target.transform=grid.transform;
        if let Some(mask)=&original.mask {if mask.placement.is_none() {target.mask_mut().unwrap().pixels=ops::raster_edit::followed(&mask.pixels,ops::raster_edit::layer_grid(&original),&grid,(0,0,grid.width,grid.height));}}
        let dirty=Dirty::pixels(vec![id]);
        return Ok(if original.pixels.as_ref().is_some_and(|p|p.width==grid.width&&p.height==grid.height){dirty.within(vec![Region{layer:id,plane:Plane::Pixels,rect}])}else{dirty});
    }
    let sample=match &spec.operation {
        BrushOperation::Blur { radius }=>{
            let own=original.pixels.as_ref().unwrap();let map=original.transform.pixel_to_document(own.width,own.height);
            let sigma=(radius/(map.a*map.d-map.b*map.c).abs().sqrt().max(1e-6)).min(own.width.max(own.height) as f64/2.0);
            // Blur only the source piece reached by this stroke, with a full kernel halo.
            // This has the same transparent boundary as the complete padded layer.
            let inv=map.invert().unwrap();
            let c=[Point{x:area.x,y:area.y},Point{x:area.max_x(),y:area.y},Point{x:area.max_x(),y:area.max_y()},Point{x:area.x,y:area.max_y()}].map(|p|inv.apply(p));
            let pad=(3.0*sigma).ceil() as i64+2;
            let sx0=c.iter().map(|p|p.x).fold(f64::INFINITY,f64::min).floor() as i64-pad;
            let sy0=c.iter().map(|p|p.y).fold(f64::INFINITY,f64::min).floor() as i64-pad;
            let sx1=c.iter().map(|p|p.x).fold(f64::NEG_INFINITY,f64::max).ceil() as i64+pad;
            let sy1=c.iter().map(|p|p.y).fold(f64::NEG_INFINITY,f64::max).ceil() as i64+pad;
            let(w,h)=((sx1-sx0) as u32,(sy1-sy0) as u32);
            if w as i64>MAX_SIDE||h as i64>MAX_SIDE||w as u64*h as u64>MAX_PIXELS{return Err(ProjectError::TooLarge.into());}
            let mut patch=vec![0;w as usize*h as usize*4];
            let x0=sx0.max(0);let x1=sx1.min(own.width as i64);
            if x1>x0 {for y in sy0.max(0)..sy1.min(own.height as i64){let from=(y*own.width as i64+x0) as usize*4;let to=((y-sy0)*w as i64+x0-sx0) as usize*4;let n=(x1-x0) as usize*4;patch[to..to+n].copy_from_slice(&own.bytes()[from..from+n]);}}
            let placed=ops::adjust::placed_like(&original.transform,own.width,own.height,w,h,-(sx0 as f64),-(sy0 as f64));
            Some((adjust::filters::gaussian_blur(&Raster::from_premultiplied(w,h,patch),sigma),placed,Point{x:0.0,y:0.0}))
        },
        BrushOperation::Clone { offset, all_layers }=>{
            if *all_layers {Some((compositor::checked_composite(doc,Rect{x:0.0,y:0.0,width:doc.width as f64,height:doc.height as f64},doc.width,doc.height)?,LayerTransform::axis_aligned(Point{x:0.0,y:0.0},doc.size()),*offset))}
            else {Some((original.pixels.as_ref().unwrap().clone(),original.transform,*offset))}
        },
        _=>None,
    };
    let sample_map=sample.as_ref().map(|(p,t,_)|t.pixel_to_document(p.width,p.height).invert().unwrap());
    let to_doc=grid.transform.pixel_to_document(grid.width,grid.height);
    for y in 0..rect.height {for x in 0..rect.width {
        let a=cov[(y*rect.width+x) as usize] as f64*spec.opacity*spec.color[3];let at=(((y+rect.y)*grid.width+x+rect.x)*4) as usize;
        if let Some((sample,_,offset))=&sample {
            let p=to_doc.apply(Point{x:(x+rect.x) as f64+0.5,y:(y+rect.y) as f64+0.5});let p=sample_map.unwrap().apply(Point{x:p.x+offset.x,y:p.y+offset.y});
            if p.x<0.0||p.y<0.0||p.x>=sample.width as f64||p.y>=sample.height as f64 {continue;}
            let px=compositor::sample(sample,p.x,p.y,original.transform.sampling==Sampling::Nearest);
            for k in 0..4 {bytes[at+k]=(px[k] as f64*a*255.0+bytes[at+k] as f64*(1.0-px[3] as f64*a)).round().clamp(0.0,255.0) as u8;}
        }
        else if spec.erasing {for v in &mut bytes[at..at+4] {*v=(*v as f64*(1.0-a)).round() as u8;}}
        else {for k in 0..4 {let v=if k==3 {1.0}else{spec.color[k]};bytes[at+k]=(v*a*255.0+bytes[at+k] as f64*(1.0-a)).round().clamp(0.0,255.0) as u8;}}
    }}
    let target=doc.layer_mut(id).unwrap();target.set_pixels(Some(ops::raster_edit::painted_on(&grid,original.pixels.as_ref(),Raster::from_premultiplied(grid.width,grid.height,bytes))));target.transform=grid.transform;
    if let Some(mask)=&original.mask {if mask.placement.is_none() {let old=ops::raster_edit::layer_grid(&original);target.mask_mut().unwrap().pixels=ops::raster_edit::followed(&mask.pixels,old,&grid,(0,0,grid.width,grid.height));}}
    let dirty=Dirty::pixels(vec![id]);
    Ok(if original.pixels.as_ref().is_some_and(|p|p.width==grid.width&&p.height==grid.height){dirty.within(vec![Region{layer:id,plane:Plane::Pixels,rect}])}else{dirty})
}
