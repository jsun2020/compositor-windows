//! The Brush's tips as Mac 1.9 draws them: the Airbrush's softer fringe (1.7.2), the Pen that tapers at its
//! ends and follows a pen's pressure, and the Pencil that lays graphite through the paper's grain.
use compositor_engine::*;
use uuid::Uuid;

fn p(x: f64, y: f64) -> Point { Point { x, y } }
fn setup() -> (Engine, Uuid, Uuid) {
    let mut e = Engine::new();
    let doc = e.new_document(120, 64, true).unwrap();
    let id = e.document(doc).unwrap().active_layer_id.unwrap();
    (e, doc, id)
}
fn spec(kind: BrushKind, points: Vec<Point>) -> BrushSpec {
    BrushSpec { pressures: vec![], pressure_size: false, pressure_opacity: false, diameter: 12.0, hardness: 1.0, opacity: 1.0, points,
        color: [0.0, 0.0, 0.0, 1.0], erasing: false, operation: BrushOperation::Paint, kind, from_pen: false }
}
fn paint(e: &mut Engine, doc: Uuid, id: Uuid, s: BrushSpec) {
    e.execute(doc, Command::BrushStroke { id, mask: false, brush: s }).unwrap();
}
fn image(e: &Engine, doc: Uuid) -> Raster { e.composite(doc, Rect { x: 0.0, y: 0.0, width: 120.0, height: 64.0 }, 120, 64).unwrap() }
/// How many pixels of column `x` carry any paint, and their summed alpha.
fn column(r: &Raster, x: u32) -> (u32, u32) {
    (0..64).map(|y| r.pixel(x, y)[3] as u32).fold((0, 0), |(n, sum), a| (n + (a > 0) as u32, sum + a))
}
fn line(from: f64, to: f64, y: f64, steps: usize) -> Vec<Point> {
    (0..=steps).map(|i| p(from + (to - from) * i as f64 / steps as f64, y)).collect()
}

#[test]
fn the_kind_defaults_to_the_airbrush_and_reads_from_the_commands_name() {
    let json = r#"{"diameter":4,"hardness":1,"opacity":1,"points":[[1,1]],"color":[0,0,0,1],"erasing":false,"kind":"Pencil","fromPen":true}"#;
    let s: BrushSpec = serde_json::from_str(json).unwrap();
    assert_eq!((s.kind, s.from_pen), (BrushKind::Pencil, true));
    let old: BrushSpec = serde_json::from_str(r#"{"diameter":4,"hardness":1,"opacity":1,"points":[[1,1]],"color":[0,0,0,1],"erasing":false}"#).unwrap();
    assert_eq!((old.kind, old.from_pen), (BrushKind::Airbrush, false));
}

#[test]
fn the_pen_with_a_mouse_tapers_into_both_ends_and_is_full_width_between() {
    let (mut e, doc, id) = setup();
    paint(&mut e, doc, id, spec(BrushKind::Pen, line(10.0, 110.0, 32.0, 50)));
    let r = image(&e, doc);
    let (start, middle, end) = (column(&r, 12).0, column(&r, 60).0, column(&r, 108).0);
    assert!(middle >= 11, "the middle is the pen's full 12 px, was {middle}");
    assert!(start < middle && end < middle, "tapered: {start} {middle} {end}");
    assert!(end <= start, "the end tapers longer and finer than the start: {start} vs {end}");
}

#[test]
fn a_pens_own_pressure_shapes_the_pen_and_nothing_tapers_it() {
    let (mut e, doc, id) = setup();
    let mut s = spec(BrushKind::Pen, line(10.0, 110.0, 32.0, 20));
    s.from_pen = true;
    s.pressures = (0..=20).map(|i| 1.0 - i as f64 / 20.0 * 0.9).collect();
    paint(&mut e, doc, id, s);
    let r = image(&e, doc);
    let (near, far) = (column(&r, 14).0, column(&r, 100).0);
    assert!(near >= 10, "firm at the start, was {near}: a pen's pressure has no start taper");
    assert!(far < near, "lighter pressure, thinner line: {near} then {far}");
    assert!(column(&r, 109).0 >= 1, "and no taper snaps on at the end");
}

#[test]
fn a_pen_click_is_a_dot_with_no_taper() {
    let (mut e, doc, id) = setup();
    paint(&mut e, doc, id, spec(BrushKind::Pen, vec![p(60.0, 32.0)]));
    let r = image(&e, doc);
    assert_eq!(r.pixel(60, 32)[3], 255);
    assert!(column(&r, 60).0 >= 11);
}

#[test]
fn a_soft_airbrush_keeps_its_visible_width_with_a_fringe_beyond_the_nominal_diameter() {
    let (mut e, doc, id) = setup();
    let mut s = spec(BrushKind::Airbrush, vec![p(60.0, 32.0)]);
    s.diameter = 20.0;
    s.hardness = 0.0;
    paint(&mut e, doc, id, s);
    let r = image(&e, doc);
    assert!(r.pixel(60, 32)[3] > 230);
    assert!(r.pixel(72, 32)[3] > 0, "2 px past the nominal 10 px radius still has the faint fringe");
    assert_eq!(r.pixel(60 + 14, 32)[3], 0, "the fringe ends at 1.35 x the diameter (13.5 px)");
}

#[test]
fn a_hard_airbrush_is_exactly_the_nominal_diameter() {
    let (mut e, doc, id) = setup();
    let mut s = spec(BrushKind::Airbrush, vec![p(60.0, 32.0)]);
    s.diameter = 20.0;
    paint(&mut e, doc, id, s);
    let r = image(&e, doc);
    assert_eq!(r.pixel(60 + 9, 32)[3], 255);
    assert_eq!(r.pixel(60 + 11, 32)[3], 0);
}

#[test]
fn the_pencil_lays_graphite_through_the_grain_never_fully_black_and_denser_where_gone_over() {
    let (mut e, doc, id) = setup();
    let mut s = spec(BrushKind::Pencil, line(10.0, 110.0, 32.0, 100));
    s.diameter = 8.0;
    paint(&mut e, doc, id, s.clone());
    let once = image(&e, doc);
    let alphas: Vec<u8> = (20..100).flat_map(|x| (30..35).map(move |y| (x, y))).map(|(x, y)| once.pixel(x, y)[3]).collect();
    let max = *alphas.iter().max().unwrap();
    assert!(max <= (0.86f32 * 255.0).round() as u8, "graphite never quite covers the paper, was {max}");
    assert!(alphas.iter().any(|&a| a == 0) || alphas.iter().min() != alphas.iter().max(), "the grain breaks the line up");
    let distinct: std::collections::BTreeSet<u8> = alphas.iter().copied().collect();
    assert!(distinct.len() > 8, "a grain, not a flat line: {} levels", distinct.len());
    paint(&mut e, doc, id, s);
    let twice = image(&e, doc);
    let sum = |r: &Raster| -> u32 { (20..100).flat_map(|x| (30..35).map(move |y| (x, y))).map(|(x, y)| r.pixel(x, y)[3] as u32).sum() };
    assert!(sum(&twice) > sum(&once), "a second pass fills the grain in");
}

#[test]
fn the_pencil_ignores_wiggles_smaller_than_a_few_percent_of_its_tip_so_a_stroke_end_leaves_no_blot() {
    let (mut e, doc, id) = setup();
    let mut s = spec(BrushKind::Pencil, line(10.0, 60.0, 32.0, 25));
    s.diameter = 10.0;
    let mut wiggly = s.clone();
    for i in 0..40 { wiggly.points.push(p(60.0 + if i % 2 == 0 { 0.3 } else { -0.3 }, 32.0)); }
    paint(&mut e, doc, id, s);
    let plain = image(&e, doc);
    let (mut e2, doc2, id2) = setup();
    paint(&mut e2, doc2, id2, wiggly);
    let with_wiggles = image(&e2, doc2);
    assert_eq!(column(&plain, 59), column(&with_wiggles, 59), "back and forth in one place lays nothing more");
}

#[test]
fn the_pencil_follows_a_pens_pressure_for_how_much_graphite_goes_down() {
    let make = |pressure: f64| {
        let (mut e, doc, id) = setup();
        let mut s = spec(BrushKind::Pencil, line(10.0, 110.0, 32.0, 100));
        s.diameter = 8.0;
        s.from_pen = true;
        s.pressures = vec![pressure; s.points.len()];
        paint(&mut e, doc, id, s);
        let r = image(&e, doc);
        (20..100).flat_map(|x| (28..37).map(move |y| (x, y))).map(|(x, y)| r.pixel(x, y)[3] as u32).sum::<u32>()
    };
    assert!(make(1.0) > make(0.5) && make(0.5) > make(0.15), "{} {} {}", make(1.0), make(0.5), make(0.15));
}

#[test]
fn the_pencil_is_the_same_stroke_every_time_the_grain_belongs_to_the_paper_not_the_stroke() {
    let run = || {
        let (mut e, doc, id) = setup();
        paint(&mut e, doc, id, spec(BrushKind::Pencil, line(10.0, 100.0, 32.0, 40)));
        image(&e, doc)
    };
    assert_eq!(run().bytes(), run().bytes());
}

#[test]
fn pencil_and_pen_ignore_hardness_and_pressure_toggles() {
    let (mut e, doc, id) = setup();
    let mut soft = spec(BrushKind::Pen, vec![p(30.0, 32.0)]);
    soft.hardness = 0.0;
    soft.pressure_size = true;
    soft.pressures = vec![0.1];
    paint(&mut e, doc, id, soft);
    let r = image(&e, doc);
    assert_eq!(r.pixel(30, 32)[3], 255, "a pen is a hard tip whatever Hardness says");
    let (mut e2, doc2, id2) = setup();
    paint(&mut e2, doc2, id2, spec(BrushKind::Airbrush, vec![p(30.0, 32.0)]));
    let plain = image(&e2, doc2);
    assert_eq!(column(&r, 30), column(&plain, 30), "a click is a full-width pen dot");
}
