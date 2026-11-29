#![allow(dead_code)]

use std::io::Cursor;
use std::path::PathBuf;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

pub fn fixture(name: &str) -> Vec<u8> {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    std::fs::read(path).expect("fixture is readable")
}

pub fn landscape_png() -> Vec<u8> {
    fixture("landscape.png")
}

pub fn patterned_image(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        let red = ((x * 7 + y * 3) % 256) as u8;
        let green = ((x * 11 + y * 5) % 256) as u8;
        let blue = ((x * 13 + y * 17) % 256) as u8;
        Rgb([red, green, blue])
    })
}

pub fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = DynamicImage::ImageRgb8(patterned_image(width, height));
    let mut bytes = Vec::new();
    image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).expect("png encoding succeeds");
    bytes
}

pub fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = patterned_image(width, height);
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode_image(&DynamicImage::ImageRgb8(image))
        .expect("jpeg encoding succeeds");
    bytes
}

pub fn jpeg_with_orientation(width: u32, height: u32, orientation: u16) -> Vec<u8> {
    let jpeg = jpeg_bytes(width, height);
    with_exif_orientation(&jpeg, orientation)
}

pub fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II*\0");
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&u32::from(orientation).to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes());

    let mut payload = Vec::new();
    payload.extend_from_slice(b"Exif\0\0");
    payload.extend_from_slice(&tiff);

    let segment_length = u16::try_from(payload.len() + 2).expect("exif payload fits a segment");
    let mut output = Vec::with_capacity(jpeg.len() + payload.len() + 4);
    output.extend_from_slice(&jpeg[..2]);
    output.extend_from_slice(&[0xFF, 0xE1]);
    output.extend_from_slice(&segment_length.to_be_bytes());
    output.extend_from_slice(&payload);
    output.extend_from_slice(&jpeg[2..]);
    output
}

pub fn rgba_png_bytes(width: u32, height: u32, pixel: image::Rgba<u8>) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, pixel);
    let mut bytes = Vec::new();
    DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("png encoding succeeds");
    bytes
}

pub fn decoded_dimensions(bytes: &[u8]) -> (u32, u32) {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .expect("thumbnail carries a format");
    reader.into_dimensions().expect("thumbnail dimensions are readable")
}

pub fn decoded_rgb(bytes: &[u8]) -> image::RgbImage {
    image::load_from_memory(bytes).expect("thumbnail decodes").to_rgb8()
}

pub fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(payload.len() + 8);
    bytes.extend_from_slice(&((payload.len() as u32 + 8).to_be_bytes()));
    bytes.extend_from_slice(kind);
    bytes.extend_from_slice(payload);
    bytes
}

pub fn mp4_ftyp(brand: &[u8; 4]) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(brand);
    payload.extend_from_slice(&0u32.to_be_bytes());
    payload.extend_from_slice(brand);
    mp4_box(b"ftyp", &payload)
}

pub fn mp4_mvhd(version: u8, timescale: u32, duration: u64) -> Vec<u8> {
    let length = if version == 1 { 112 } else { 100 };
    let mut payload = vec![0u8; length];
    payload[0] = version;
    if version == 1 {
        payload[20..24].copy_from_slice(&timescale.to_be_bytes());
        payload[24..32].copy_from_slice(&duration.to_be_bytes());
    } else {
        payload[12..16].copy_from_slice(&timescale.to_be_bytes());
        payload[16..20].copy_from_slice(&(duration as u32).to_be_bytes());
    }
    mp4_box(b"mvhd", &payload)
}

pub fn mp4_tkhd(version: u8, width: u32, height: u32) -> Vec<u8> {
    let length = if version == 1 { 96 } else { 84 };
    let width_offset = if version == 1 { 88 } else { 76 };
    let mut payload = vec![0u8; length];
    payload[0] = version;
    payload[width_offset..width_offset + 4]
        .copy_from_slice(&(width.saturating_mul(65536)).to_be_bytes());
    payload[width_offset + 4..width_offset + 8]
        .copy_from_slice(&(height.saturating_mul(65536)).to_be_bytes());
    mp4_box(b"tkhd", &payload)
}

pub fn mp4_hdlr_video() -> Vec<u8> {
    let mut payload = vec![0u8; 24];
    payload[8..12].copy_from_slice(b"vide");
    mp4_box(b"hdlr", &payload)
}

pub fn mp4_video(
    brand: &[u8; 4],
    version: u8,
    timescale: u32,
    duration: u64,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut trak_payload = Vec::new();
    trak_payload.extend_from_slice(&mp4_tkhd(version, width, height));
    trak_payload.extend_from_slice(&mp4_box(b"mdia", &mp4_hdlr_video()));
    let trak = mp4_box(b"trak", &trak_payload);

    let mut moov_payload = Vec::new();
    moov_payload.extend_from_slice(&mp4_mvhd(version, timescale, duration));
    moov_payload.extend_from_slice(&trak);
    let moov = mp4_box(b"moov", &moov_payload);

    let mut bytes = mp4_ftyp(brand);
    bytes.extend_from_slice(&moov);
    bytes
}

pub fn image_bytes(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let image = DynamicImage::ImageRgb8(patterned_image(width, height));
    let mut bytes = Vec::new();
    image.write_to(&mut Cursor::new(&mut bytes), format).expect("image encoding succeeds");
    bytes
}
