#![forbid(unsafe_code)]
//! Decode an untrusted still image and re-encode it as an sRGB PNG.

mod color;
mod decode;

use std::fmt;
use std::io::Cursor;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ImageError};

pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_SIDE: u32 = 16_384;
/// Qt refuses to load an image that needs more than this. Unlike a JPEG, a PNG
/// is always decoded at full size, so a larger output could never be shown.
pub const MAX_PIXEL_BYTES: u64 = if cfg!(fuzzing) { 4 } else { 256 } * 1024 * 1024;
/// Caps what compressed metadata, such as a PNG color profile, may expand to.
pub(crate) const MAX_METADATA_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub enum CleanError {
    Unsupported,
    Invalid(String),
    TooLarge(String),
}

impl fmt::Display for CleanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => write!(f, "unsupported format"),
            Self::Invalid(why) => write!(f, "invalid image: {why}"),
            Self::TooLarge(why) => write!(f, "over limits: {why}"),
        }
    }
}

impl std::error::Error for CleanError {}

impl From<ImageError> for CleanError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(why) => Self::TooLarge(why.to_string()),
            other => Self::Invalid(other.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Gif,
    Bmp,
    WebP,
}

impl Format {
    pub fn detect(data: &[u8]) -> Option<Self> {
        match data {
            [0xff, 0xd8, 0xff, ..] => Some(Self::Jpeg),
            [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some(Self::Png),
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(Self::Gif),
            [b'B', b'M', ..] => Some(Self::Bmp),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(Self::WebP),
            _ => None,
        }
    }
}

pub(crate) struct Decoded {
    pub image: DynamicImage,
    pub profile: Option<moxcms::ColorProfile>,
    pub orientation: Orientation,
}

/// Checks a size from a file header, before anything is allocated for it.
pub(crate) fn check_size(width: u32, height: u32, sixteen_bit: bool) -> Result<(), CleanError> {
    if width == 0 || height == 0 {
        return Err(CleanError::Invalid("image has no pixels".into()));
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        let why = format!("{width}x{height} is more than {MAX_SIDE} pixels a side");
        return Err(CleanError::TooLarge(why));
    }
    let bytes = u64::from(width) * u64::from(height) * if sixteen_bit { 8 } else { 4 };
    if bytes > MAX_PIXEL_BYTES {
        let (needed, limit) = (bytes >> 20, MAX_PIXEL_BYTES >> 20);
        let why = format!("{width}x{height} takes {needed} MB decoded, more than {limit} MB");
        return Err(CleanError::TooLarge(why));
    }
    Ok(())
}

pub fn clean(data: &[u8]) -> Result<Vec<u8>, CleanError> {
    if data.len() as u64 > MAX_FILE_BYTES {
        let limit = MAX_FILE_BYTES >> 20;
        return Err(CleanError::TooLarge(format!("the file is larger than {limit} MB")));
    }
    let format = Format::detect(data).ok_or(CleanError::Unsupported)?;
    let Decoded { mut image, profile, orientation } = decode::decode(format, data)?;
    if let Some(profile) = profile {
        image = color::to_srgb(image, &profile)?;
    }
    image.apply_orientation(orientation);

    let mut png = Vec::new();
    image.write_with_encoder(PngEncoder::new_with_quality(
        Cursor::new(&mut png),
        CompressionType::Fast,
        FilterType::Adaptive,
    ))?;
    Ok(png)
}
