use std::io::Cursor;

use image::metadata::Orientation;
use image::{ImageFormat, ImageReader};
use unifs_types::MediaMetadata;

use crate::error::Error;

pub const MAX_SOURCE_PIXELS: u64 = 100_000_000;
pub const MAX_SOURCE_EDGE: u32 = 65_535;
pub const MAX_DECODE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaProbe {
    kind: MediaKind,
    mime_type: &'static str,
    metadata: MediaMetadata,
}

impl MediaProbe {
    pub(crate) fn new(kind: MediaKind, mime_type: &'static str, metadata: MediaMetadata) -> Self {
        Self { kind, mime_type, metadata }
    }

    #[must_use]
    pub fn kind(&self) -> MediaKind {
        self.kind
    }

    #[must_use]
    pub fn mime_type(&self) -> &'static str {
        self.mime_type
    }

    #[must_use]
    pub fn metadata(&self) -> &MediaMetadata {
        &self.metadata
    }
}

#[must_use]
pub fn detect_mime(bytes: &[u8]) -> Option<&'static str> {
    if let Ok(format) = image::guess_format(bytes) {
        if is_supported_image(format) {
            return Some(format.to_mime_type());
        }
    }
    infer::get(bytes)
        .map(|kind| kind.mime_type())
        .filter(|mime| mime.starts_with("image/") || mime.starts_with("video/"))
}

pub fn probe_media(bytes: &[u8]) -> Result<MediaProbe, Error> {
    if let Ok(format) = image::guess_format(bytes) {
        if is_supported_image(format) {
            return probe_image(bytes, format);
        }
        return Err(Error::unsupported_format());
    }
    if let Some(kind) = infer::get(bytes) {
        let mime_type = kind.mime_type();
        if mime_type == "video/mp4" || mime_type == "video/quicktime" {
            return crate::video::probe_video(bytes);
        }
        if mime_type.starts_with("video/") {
            return Err(Error::unsupported_video());
        }
    }
    Err(Error::unsupported_format())
}

pub(crate) fn is_supported_image(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
            | ImageFormat::Tiff
    )
}

pub(crate) fn check_source_dimensions(width: u32, height: u32) -> Result<(u32, u32), Error> {
    if width == 0 || height == 0 {
        return Err(Error::corrupt_image());
    }
    if width > MAX_SOURCE_EDGE || height > MAX_SOURCE_EDGE {
        return Err(Error::source_too_large());
    }
    let pixels =
        u64::from(width).checked_mul(u64::from(height)).ok_or_else(Error::source_too_large)?;
    if pixels > MAX_SOURCE_PIXELS {
        return Err(Error::source_too_large());
    }
    Ok((width, height))
}

pub(crate) fn read_image_dimensions(bytes: &[u8]) -> Result<(u32, u32), Error> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Error::corrupt_image())?;
    let (width, height) = reader.into_dimensions().map_err(|_| Error::corrupt_image())?;
    check_source_dimensions(width, height)
}

pub(crate) fn exif_orientation(bytes: &[u8]) -> Orientation {
    use exif::{In, Reader, Tag};

    let mut cursor = Cursor::new(bytes);
    Reader::new()
        .read_from_container(&mut cursor)
        .ok()
        .and_then(|exif| {
            exif.get_field(Tag::Orientation, In::PRIMARY).and_then(|field| field.value.get_uint(0))
        })
        .and_then(|value| u8::try_from(value).ok())
        .and_then(Orientation::from_exif)
        .unwrap_or(Orientation::NoTransforms)
}

pub(crate) fn oriented_dimensions(width: u32, height: u32, orientation: Orientation) -> (u32, u32) {
    match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        Orientation::NoTransforms
        | Orientation::Rotate180
        | Orientation::FlipHorizontal
        | Orientation::FlipVertical => (width, height),
    }
}

fn probe_image(bytes: &[u8], format: ImageFormat) -> Result<MediaProbe, Error> {
    let (width, height) = read_image_dimensions(bytes)?;
    let (width, height) = oriented_dimensions(width, height, exif_orientation(bytes));
    Ok(MediaProbe::new(
        MediaKind::Image,
        format.to_mime_type(),
        MediaMetadata { width_pixels: Some(width), height_pixels: Some(height), duration_ms: None },
    ))
}
