use unifs_types::MediaMetadata;

use crate::error::Error;
use crate::probe::{MediaKind, MediaProbe, MAX_SOURCE_EDGE, MAX_SOURCE_PIXELS};

const MP4_BRANDS: [&[u8; 4]; 16] = [
    b"isom", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"mp41", b"mp42", b"avc1", b"M4V ",
    b"M4VH", b"M4VP", b"dash", b"cmfc", b"msdh", b"msix",
];

const HANDLER_VIDEO: &[u8; 4] = b"vide";

pub(crate) fn probe_video(bytes: &[u8]) -> Result<MediaProbe, Error> {
    let mut first_kind = None;
    let mut brand = None;
    let mut moov = None;
    walk_boxes(bytes, |kind, payload| {
        if first_kind.is_none() {
            first_kind = Some(*kind);
        }
        if kind == b"ftyp" && brand.is_none() {
            brand = Some(read_array::<4>(payload, 0)?);
        }
        if kind == b"moov" && moov.is_none() {
            moov = Some(payload);
        }
        Ok(())
    })?;
    if first_kind != Some(*b"ftyp") {
        return Err(Error::corrupt_video());
    }
    let brand = brand.ok_or_else(Error::corrupt_video)?;
    let mime_type = if &brand == b"qt  " {
        "video/quicktime"
    } else if MP4_BRANDS.iter().any(|known| **known == brand) {
        "video/mp4"
    } else {
        return Err(Error::unsupported_video());
    };
    let moov = moov.ok_or_else(Error::corrupt_video)?;
    let (width, height, duration_ms) = parse_moov(moov)?;
    check_video_dimensions(width, height)?;
    Ok(MediaProbe::new(
        MediaKind::Video,
        mime_type,
        MediaMetadata { width_pixels: Some(width), height_pixels: Some(height), duration_ms },
    ))
}

fn parse_moov(moov: &[u8]) -> Result<(u32, u32, Option<u64>), Error> {
    let mut movie_header = None;
    let mut video_dimensions = None;
    walk_boxes(moov, |kind, payload| {
        if kind == b"mvhd" && movie_header.is_none() {
            movie_header = Some(parse_mvhd(payload)?);
        }
        if kind == b"trak" && video_dimensions.is_none() {
            if let Some(dimensions) = parse_trak(payload)? {
                video_dimensions = Some(dimensions);
            }
        }
        Ok(())
    })?;
    let duration_ms = movie_header.ok_or_else(Error::corrupt_video)?;
    let (width, height) = video_dimensions.ok_or_else(Error::corrupt_video)?;
    Ok((width, height, duration_ms))
}

fn parse_mvhd(payload: &[u8]) -> Result<Option<u64>, Error> {
    let version = read_u8(payload, 0)?;
    let (timescale, duration) = match version {
        0 => (u64::from(read_u32(payload, 12)?), u64::from(read_u32(payload, 16)?)),
        1 => (u64::from(read_u32(payload, 20)?), read_u64(payload, 24)?),
        _ => return Err(Error::corrupt_video()),
    };
    if timescale == 0 {
        return Err(Error::corrupt_video());
    }
    let unknown = match version {
        0 => duration == u64::from(u32::MAX),
        _ => duration == u64::MAX,
    };
    if duration == 0 || unknown {
        return Ok(None);
    }
    let millis = (u128::from(duration) * 1000) / u128::from(timescale);
    Ok(Some(u64::try_from(millis).unwrap_or(u64::MAX)))
}

fn parse_trak(payload: &[u8]) -> Result<Option<(u32, u32)>, Error> {
    let mut is_video = false;
    let mut dimensions = None;
    walk_boxes(payload, |kind, child| {
        if kind == b"tkhd" {
            dimensions = Some(parse_tkhd(child)?);
        }
        if kind == b"mdia" && !is_video {
            is_video = mdia_is_video(child)?;
        }
        Ok(())
    })?;
    if is_video {
        dimensions.map(Some).ok_or_else(Error::corrupt_video)
    } else {
        Ok(None)
    }
}

fn mdia_is_video(payload: &[u8]) -> Result<bool, Error> {
    let mut video = false;
    walk_boxes(payload, |kind, child| {
        if kind == b"hdlr" {
            let handler = read_array::<4>(child, 8)?;
            video = &handler == HANDLER_VIDEO;
        }
        Ok(())
    })?;
    Ok(video)
}

fn parse_tkhd(payload: &[u8]) -> Result<(u32, u32), Error> {
    let version = read_u8(payload, 0)?;
    let width_offset = match version {
        0 => 76,
        1 => 88,
        _ => return Err(Error::corrupt_video()),
    };
    let width = read_u32(payload, width_offset)? >> 16;
    let height = read_u32(payload, width_offset + 4)? >> 16;
    Ok((width, height))
}

fn check_video_dimensions(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::corrupt_video());
    }
    if width > MAX_SOURCE_EDGE || height > MAX_SOURCE_EDGE {
        return Err(Error::source_too_large());
    }
    let pixels =
        u64::from(width).checked_mul(u64::from(height)).ok_or_else(Error::source_too_large)?;
    if pixels > MAX_SOURCE_PIXELS {
        return Err(Error::source_too_large());
    }
    Ok(())
}

fn walk_boxes<'a, F>(mut data: &'a [u8], mut visit: F) -> Result<(), Error>
where
    F: FnMut(&[u8; 4], &'a [u8]) -> Result<(), Error>,
{
    while !data.is_empty() {
        if data.len() < 8 {
            return Err(Error::corrupt_video());
        }
        let size32 = read_u32(data, 0)?;
        let kind = read_array::<4>(data, 4)?;
        let (declared, header_length) = if size32 == 1 {
            (read_u64(data, 8)?, 16usize)
        } else if size32 == 0 {
            (u64::try_from(data.len()).map_err(|_| Error::corrupt_video())?, 8usize)
        } else {
            (u64::from(size32), 8usize)
        };
        let size = usize::try_from(declared).map_err(|_| Error::corrupt_video())?;
        if size < header_length || size > data.len() {
            return Err(Error::corrupt_video());
        }
        let payload = data.get(header_length..size).ok_or_else(Error::corrupt_video)?;
        visit(&kind, payload)?;
        data = data.get(size..).ok_or_else(Error::corrupt_video)?;
    }
    Ok(())
}

fn read_u8(data: &[u8], offset: usize) -> Result<u8, Error> {
    data.get(offset).copied().ok_or_else(Error::corrupt_video)
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32, Error> {
    Ok(u32::from_be_bytes(read_array::<4>(data, offset)?))
}

fn read_u64(data: &[u8], offset: usize) -> Result<u64, Error> {
    Ok(u64::from_be_bytes(read_array::<8>(data, offset)?))
}

fn read_array<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N], Error> {
    let end = offset.checked_add(N).ok_or_else(Error::corrupt_video)?;
    data.get(offset..end)
        .ok_or_else(Error::corrupt_video)?
        .try_into()
        .map_err(|_| Error::corrupt_video())
}
