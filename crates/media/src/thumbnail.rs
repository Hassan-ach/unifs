use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits, Rgb, RgbImage};

use crate::error::Error;
use crate::policy::ThumbnailPolicy;
use crate::probe::{
    exif_orientation, is_supported_image, read_image_dimensions, MAX_DECODE_ALLOC_BYTES,
    MAX_SOURCE_EDGE, MAX_SOURCE_PIXELS,
};

pub const JPEG_MIME_TYPE: &str = "image/jpeg";
const JPEG_QUALITIES: [u8; 6] = [85, 75, 65, 55, 45, 35];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

impl Thumbnail {
    fn new(bytes: Vec<u8>, width: u32, height: u32) -> Self {
        Self { bytes, width, height }
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub fn mime_type(&self) -> &'static str {
        JPEG_MIME_TYPE
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }
}

pub fn render_thumbnail(bytes: &[u8], policy: &ThumbnailPolicy) -> Result<Thumbnail, Error> {
    let format = image::guess_format(bytes).map_err(|_| Error::unsupported_format())?;
    if !is_supported_image(format) {
        return Err(Error::unsupported_format());
    }
    read_image_dimensions(bytes)?;
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Error::corrupt_image())?;
    reader.limits(decode_limits());
    let mut image = reader.decode().map_err(|_| Error::corrupt_image())?;
    image.apply_orientation(exif_orientation(bytes));
    encode_with_budget(flatten_alpha(image), policy)
}

#[allow(clippy::field_reassign_with_default)]
fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_EDGE);
    limits.max_image_height = Some(MAX_SOURCE_EDGE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    limits
}

fn flatten_alpha(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [red, green, blue, alpha] = rgba.get_pixel(x, y).0;
        let blend = |channel: u8| {
            let value = u32::from(channel) * u32::from(alpha) + 255 * (255 - u32::from(alpha));
            u8::try_from((value + 127) / 255).unwrap_or(u8::MAX)
        };
        Rgb([blend(red), blend(green), blend(blue)])
    })
}

fn encode_with_budget(image: RgbImage, policy: &ThumbnailPolicy) -> Result<Thumbnail, Error> {
    let (source_width, source_height) = (image.width(), image.height());
    let (mut target_width, mut target_height) =
        fit_long_edge(source_width, source_height, policy.max_edge());
    loop {
        let candidate =
            image::imageops::resize(&image, target_width, target_height, FilterType::Triangle);
        for quality in JPEG_QUALITIES {
            let mut bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut bytes, quality)
                .encode_image(&candidate)
                .map_err(|_| Error::thumbnail_encode())?;
            if bytes.len() <= policy.max_bytes() {
                return Ok(Thumbnail::new(bytes, target_width, target_height));
            }
        }
        if target_width == 1 && target_height == 1 {
            return Err(Error::thumbnail_budget());
        }
        target_width = (target_width * 3 / 4).max(1);
        target_height = (target_height * 3 / 4).max(1);
    }
}

fn fit_long_edge(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let long_edge = width.max(height);
    if long_edge <= max_edge {
        return (width, height);
    }
    let numerator = u64::from(max_edge);
    let denominator = u64::from(long_edge);
    let scaled = |side: u32| {
        u32::try_from((u64::from(side) * numerator + denominator / 2) / denominator)
            .unwrap_or(max_edge)
            .max(1)
    };
    (scaled(width), scaled(height))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbFrame<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
}

impl<'a> RgbFrame<'a> {
    pub fn new(width: u32, height: u32, pixels: &'a [u8]) -> Result<Self, Error> {
        if width == 0 || height == 0 {
            return Err(Error::frame_dimensions());
        }
        if width > MAX_SOURCE_EDGE || height > MAX_SOURCE_EDGE {
            return Err(Error::source_too_large());
        }
        let area =
            u64::from(width).checked_mul(u64::from(height)).ok_or_else(Error::frame_dimensions)?;
        if area > MAX_SOURCE_PIXELS {
            return Err(Error::source_too_large());
        }
        let expected = area
            .checked_mul(3)
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(Error::frame_dimensions)?;
        if pixels.len() != expected {
            return Err(Error::frame_length());
        }
        Ok(Self { width, height, pixels })
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &'a [u8] {
        self.pixels
    }
}

pub fn render_frame_thumbnail(
    frame: RgbFrame<'_>,
    policy: &ThumbnailPolicy,
) -> Result<Thumbnail, Error> {
    let image = RgbImage::from_raw(frame.width, frame.height, frame.pixels.to_vec())
        .ok_or_else(Error::frame_dimensions)?;
    encode_with_budget(image, policy)
}
