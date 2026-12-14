//! Mac 1.9: 16-bit Photoshop files open as 16-bit layers, and Photoshop's ZIP and ZIP-with-prediction channels read.
use compositor_engine::*;
use std::io::Write;

fn u16(v: &mut Vec<u8>, n: u16) { v.extend(n.to_be_bytes()); }
fn u32(v: &mut Vec<u8>, n: u32) { v.extend(n.to_be_bytes()); }

const R: [u16; 4] = [0x1000, 0x2000, 0x3000, 0x4000];
const G: [u16; 4] = [0x5000, 0x6000, 0x7000, 0x8000];
const B: [u16; 4] = [0x9000, 0xA000, 0xB000, 0xC000];
const A: [u16; 4] = [0xFFFF; 4];

/// The 2 x 2 samples at `depth`: raw, or the rows' differences when predicted.
fn rows(values: &[u16], depth: u16, prediction: bool) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in values.chunks(2) {
        let mut r = row.to_vec();
        if prediction { r[1] = r[1].wrapping_sub(r[0]); }
        for v in r { if depth == 16 { raw.extend(v.to_be_bytes()); } else { raw.push(v as u8); } }
    }
    raw
}
fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(bytes).unwrap();
    e.finish().unwrap()
}
fn channel(values: &[u16], depth: u16, compression: u16) -> Vec<u8> {
    let mut out = Vec::new();
    u16(&mut out, compression);
    let raw = rows(values, depth, compression == 3);
    out.extend(if compression >= 2 { zlib(&raw) } else { raw });
    out
}
/// One 2 x 2 RGB layer's records and channel data, as a layer info section holds them.
fn layer_info(depth: u16, compression: u16, planes: [&[u16]; 4]) -> Vec<u8> {
    let mut records = Vec::new();
    u16(&mut records, 1);
    for n in [0u32, 0, 2, 2] { u32(&mut records, n); }
    u16(&mut records, 4);
    let data: Vec<Vec<u8>> = planes.iter().map(|p| channel(p, depth, compression)).collect();
    for (id, bytes) in [-1i16, 0, 1, 2].iter().zip(&data) { u16(&mut records, *id as u16); u32(&mut records, bytes.len() as u32); }
    records.extend(b"8BIMnorm");
    records.extend([255, 0, 0, 0]);
    let mut extra = Vec::new();
    u32(&mut extra, 0);
    u32(&mut extra, 0);
    extra.extend([5, b'L', b'a', b'y', b'e', b'r', 0, 0]);
    u32(&mut records, extra.len() as u32);
    records.extend(extra);
    for bytes in data { records.extend(bytes); }
    if records.len() % 2 != 0 { records.push(0); }
    records
}
fn header(depth: u16) -> Vec<u8> {
    let mut out = b"8BPS".to_vec();
    u16(&mut out, 1);
    out.extend([0; 6]);
    u16(&mut out, 4);
    u32(&mut out, 2);
    u32(&mut out, 2);
    u16(&mut out, depth);
    u16(&mut out, 3);
    u32(&mut out, 0);
    u32(&mut out, 0);
    out
}
/// A layered file. At 16 bits Photoshop keeps the layers in an Lr16 block unless `in_lr16` is false.
fn layered(depth: u16, compression: u16, in_lr16: bool) -> Vec<u8> {
    let info = layer_info(depth, compression, [&A, &R, &G, &B]);
    let mut section = Vec::new();
    if in_lr16 {
        u32(&mut section, 0);
        u32(&mut section, 0);
        section.extend(b"8BIMLr16");
        u32(&mut section, info.len() as u32);
        section.extend(&info);
        while section.len() % 4 != 0 { section.push(0); }
        // A block after it, to be skipped or ignored.
        section.extend(b"8BIMfoob");
        u32(&mut section, 2);
        section.extend([1, 2]);
    } else {
        u32(&mut section, info.len() as u32);
        section.extend(info);
        u32(&mut section, 0);
    }
    let mut out = header(depth);
    u32(&mut out, section.len() as u32);
    out.extend(section);
    u16(&mut out, 0);
    out.extend([70; 24]);
    out
}
/// A file with no layers: only the flattened image, four channels, rows predicted when asked.
fn flat(depth: u16, compression: u16) -> Vec<u8> {
    let mut out = header(depth);
    u32(&mut out, 0);
    u16(&mut out, compression);
    let mut raw = Vec::new();
    for plane in [&R, &G, &B, &A] { raw.extend(rows(plane, depth, compression == 3)); }
    out.extend(if compression >= 2 { zlib(&raw) } else { raw });
    out
}
fn interleaved(values: [&[u16]; 4]) -> Vec<u16> {
    (0..4).flat_map(|i| [values[0][i], values[1][i], values[2][i], values[3][i]]).collect()
}
fn imported(bytes: &[u8]) -> Document { psd::read(bytes, MAX_PIXELS, MAX_PIXELS).unwrap().document }

#[test]
fn a_16_bit_layer_comes_in_as_a_16_bit_layer_through_every_compression_and_both_places_layers_live() {
    for in_lr16 in [false, true] {
        for compression in [0u16, 2, 3] {
            let document = imported(&layered(16, compression, in_lr16));
            assert_eq!(document.layers.len(), 1, "lr16 {in_lr16} compression {compression}");
            let pixels = document.layers[0].pixels.as_ref().unwrap();
            assert_eq!(pixels.depth(), PixelDepth::Sixteen);
            assert_eq!(pixels.deep_pixels().unwrap().samples, interleaved([&R, &G, &B, &A]), "lr16 {in_lr16} compression {compression}");
        }
    }
}

#[test]
fn eight_bit_layers_read_zip_and_zip_with_prediction() {
    let (r, g, b) = ([10u16, 20, 30, 40], [50u16, 60, 70, 80], [90u16, 100, 110, 120]);
    for compression in [0u16, 2, 3] {
        let info = layer_info(8, compression, [&A, &r, &g, &b]);
        let mut section = Vec::new();
        u32(&mut section, info.len() as u32);
        section.extend(info);
        u32(&mut section, 0);
        let mut bytes = header(8);
        u32(&mut bytes, section.len() as u32);
        bytes.extend(section);
        u16(&mut bytes, 0);
        bytes.extend([70; 24]);
        let document = imported(&bytes);
        let pixels = document.layers[0].pixels.as_ref().unwrap();
        assert_eq!(pixels.depth(), PixelDepth::Eight);
        assert_eq!(pixels.pixel(1, 1), [40, 80, 120, 255], "compression {compression}");
        assert_eq!(pixels.pixel(0, 0), [10, 50, 90, 255]);
    }
}

#[test]
fn a_file_with_only_a_flattened_image_reads_at_16_bits_and_in_zip() {
    for compression in [0u16, 2, 3] {
        let document = imported(&flat(16, compression));
        assert_eq!(document.layers.len(), 1);
        let pixels = document.layers[0].pixels.as_ref().unwrap();
        assert_eq!(pixels.depth(), PixelDepth::Sixteen, "compression {compression}");
        assert_eq!(pixels.deep_pixels().unwrap().samples, interleaved([&R, &G, &B, &A]), "compression {compression}");
    }
    let document = imported(&flat(8, 3));
    assert_eq!(document.layers[0].pixels.as_ref().unwrap().depth(), PixelDepth::Eight);
}

#[test]
fn a_damaged_zip_channel_is_refused_not_guessed_at() {
    let mut bytes = layered(16, 2, false);
    let at = bytes.windows(2).position(|w| w == [0x78, 0x9C]).expect("a zlib header");
    for b in &mut bytes[at + 2..at + 6] { *b ^= 0xFF; }
    assert!(psd::read(&bytes, MAX_PIXELS, MAX_PIXELS).is_err());
    let truncated = layered(16, 3, false);
    assert!(psd::read(&truncated[..truncated.len() - 60], MAX_PIXELS, MAX_PIXELS).is_err());
}

#[test]
fn a_32_bit_file_is_still_refused() {
    let mut bytes = layered(16, 0, false);
    bytes[22..24].copy_from_slice(&32u16.to_be_bytes());
    assert!(psd::read(&bytes, MAX_PIXELS, MAX_PIXELS).is_err());
}
