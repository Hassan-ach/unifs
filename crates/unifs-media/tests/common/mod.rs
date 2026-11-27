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
