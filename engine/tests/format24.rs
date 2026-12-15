//! Project formats 23 and 24 (Mac 1.7.2 and 1.9): a layer's linked-movie record and the Fill layer
//! effect. Windows reads both, keeps the movie link, and writes the lowest version a
//! document needs, so a Mac refuses nothing the document does not contain.
use compositor_engine::*;
use serde_json::json;

fn document_with_effects(effects: serde_json::Value) -> Document {
    let mut d = Document::new(30, 20);
    let mut l = Layer::blank("Layer", d.size());
    l.extra.effects = Some(serde_json::from_value(effects).unwrap());
    d.layers.push(l);
    d
}

#[test]
fn the_newest_readable_version_is_24() {
    assert_eq!(compositor_engine::manifest::MAX_READ_VERSION, 24);
}

#[test]
fn a_fill_effect_saves_as_version_24_and_older_headers_refuse_it() {
    let d = document_with_effects(json!({ "fill": { "opacity": 0.25 } }));
    let mut m = d.manifest();
    assert_eq!(m.version, 24);
    assert!(m.validate().is_ok());
    m.version = 23;
    assert!(m.validate().is_err(), "a Mac before 1.9 would draw the pixels the Fill hides");
}

#[test]
fn a_document_without_fill_does_not_claim_version_24() {
    let d = document_with_effects(json!({ "stroke": { "size": 2, "red": 0, "green": 0, "blue": 0, "opacity": 1, "inside": false } }));
    assert!(d.manifest().version < 24);
}

#[test]
fn fill_roundtrips_through_a_saved_package_with_its_enabled_flag() {
    let d = document_with_effects(json!({ "fill": { "enabled": false, "opacity": 0.0 }, "colorOverlay": { "red": 1, "green": 0, "blue": 0, "opacity": 0.5 } }));
    let reopened = open_package(&save_package(&d).unwrap()).unwrap();
    assert_eq!(reopened.layers[0].extra.effects, d.layers[0].extra.effects);
    let fill = reopened.layers[0].extra.effects.as_ref().unwrap().fill.as_ref().unwrap();
    assert_eq!((fill.enabled, fill.opacity), (Some(false), 0.0));
}

#[test]
fn a_fill_outside_zero_to_one_is_not_drawn_and_a_missing_opacity_refuses_the_file() {
    let bad = document_with_effects(json!({ "fill": { "opacity": 1.5 } }));
    assert!(!bad.layers[0].extra.effects.as_ref().unwrap().is_valid());
    assert!(bad.layers[0].extra.effects.as_ref().unwrap().drawn().is_none(), "an invalid effect leaves the layer plain, as on the Mac");
    assert!(serde_json::from_value::<LayerEffects>(json!({ "fill": {} })).is_err(), "Swift decodes `opacity` as required");
}

#[test]
fn a_fill_with_a_hidden_effect_set_keeps_drawing_the_rest() {
    let d = document_with_effects(json!({ "fill": { "opacity": 0.5, "enabled": false } }));
    let effects = d.layers[0].extra.effects.as_ref().unwrap();
    assert!(effects.drawn().is_none(), "a hidden Fill is nothing to draw");
    assert_eq!(effects.fill_opacity(), 1.0);
}

fn movie_manifest(version: u32, movie: serde_json::Value) -> String {
    let mut d = Document::new(30, 20);
    let mut l = Layer::with_pixels("Frame", Raster::from_premultiplied(30, 20, vec![0; 30 * 20 * 4]), Point { x: 0.0, y: 0.0 });
    d.layers.push(l);
    let mut m = d.manifest();
    m.version = version;
    let mut value = serde_json::to_value(&m).unwrap();
    value["layers"][0]["movie"] = movie;
    value.to_string()
}

#[test]
fn a_linked_movie_layer_opens_and_keeps_its_link_untouched() {
    let link = json!({ "bookmark": "AAECAw==", "duration": 12.5, "seconds": 3.25 });
    let parsed = Manifest::parse(&movie_manifest(23, link.clone())).unwrap();
    assert_eq!(parsed.layers[0].movie.as_ref().map(|m| serde_json::to_value(m).unwrap()), Some(link.clone()));
    let mut d = Document::new(30, 20);
    let mut l = Layer::with_pixels("Frame", Raster::from_premultiplied(30, 20, vec![0; 30 * 20 * 4]), Point { x: 0.0, y: 0.0 });
    l.extra.movie = Some(serde_json::from_value(link.clone()).unwrap());
    d.layers.push(l);
    assert_eq!(d.manifest().version, 23, "the Mac refuses a movie link under version 23");
    let reopened = open_package(&save_package(&d).unwrap()).unwrap();
    assert_eq!(reopened.layers[0].extra.movie.as_ref().map(|m| serde_json::to_value(m).unwrap()), Some(link));
}

#[test]
fn a_movie_link_is_refused_below_23_or_when_its_playhead_is_outside_its_duration() {
    let good = json!({ "bookmark": "AAECAw==", "duration": 10.0, "seconds": 2.0 });
    assert!(Manifest::parse(&movie_manifest(22, good)).is_err());
    for bad in [json!({ "bookmark": "AA==", "duration": 10.0, "seconds": 11.0 }), json!({ "bookmark": "AA==", "duration": 0.0, "seconds": 0.0 }), json!({ "bookmark": "AA==" })] {
        assert!(Manifest::parse(&movie_manifest(24, bad.clone())).is_err(), "{bad}");
    }
}
