use std::io::Cursor;

use image::codecs::{bmp::BmpDecoder, gif::GifDecoder, png::PngDecoder};
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageDecoder, Limits, RgbImage, RgbaImage};
use moxcms::ColorProfile;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::{
    CleanError, Decoded, Format, MAX_METADATA_BYTES, MAX_PIXEL_BYTES, MAX_SIDE, check_size, color,
};

pub fn decode(format: Format, data: &[u8]) -> Result<Decoded, CleanError> {
    match format {
        Format::Jpeg => jpeg(data),
        Format::Png => {
            let profile = color::png_profile(data)?;
            let mut metadata = Limits::no_limits();
            metadata.max_alloc = Some(MAX_METADATA_BYTES as u64);
            let mut decoded = generic(PngDecoder::with_limits(Cursor::new(data), metadata)?)?;
            decoded.profile = profile;
            Ok(decoded)
        }
        Format::Gif => generic(GifDecoder::new(Cursor::new(data))?),
        Format::Bmp => generic(BmpDecoder::new(Cursor::new(data))?),
        Format::WebP => webp(data),
    }
}

fn limits() -> Limits {
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    // Covers a decoder's own buffers, such as a GIF frame larger than its canvas.
    limits.max_alloc = Some(MAX_PIXEL_BYTES);
    limits
}

fn generic<D: ImageDecoder>(mut decoder: D) -> Result<Decoded, CleanError> {
    let (width, height) = decoder.dimensions();
    let color = decoder.color_type();
    let sixteen_bit = color.bytes_per_pixel() / color.channel_count() > 1;
    check_size(width, height, sixteen_bit)?;
    decoder.set_limits(limits())?;
    let profile = decoder.icc_profile()?.and_then(|icc| color::parse_icc(&icc));
    let orientation = orientation(decoder.exif_metadata()?.as_deref());
    let image = DynamicImage::from_decoder(decoder)?;
    Ok(Decoded { image, profile, orientation })
}

// `image` cannot pass a memory limit to this decoder, which would otherwise
// allocate whatever size a metadata chunk claims, up to 4 GB.
fn webp(data: &[u8]) -> Result<Decoded, CleanError> {
    let invalid = |error: image_webp::DecodingError| CleanError::Invalid(error.to_string());
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(invalid)?;
    let (width, height) = decoder.dimensions();
    check_size(width, height, false)?;
    if !webp_frames_fit(data, width, height) {
        return Err(CleanError::Invalid("a frame is larger than the image".into()));
    }

    decoder.set_memory_limit(data.len());
    let profile = decoder.icc_profile().map_err(invalid)?.and_then(|icc| color::parse_icc(&icc));
    let orientation = orientation(decoder.exif_metadata().map_err(invalid)?.as_deref());

    decoder.set_memory_limit(MAX_PIXEL_BYTES as usize);
    let mismatch = || CleanError::Invalid("pixel data does not match the image size".into());
    let mut pixels = vec![0; decoder.output_buffer_size().ok_or_else(mismatch)?];
    decoder.read_image(&mut pixels).map_err(invalid)?;
    let image = if decoder.has_alpha() {
        RgbaImage::from_raw(width, height, pixels).map(DynamicImage::from)
    } else {
        RgbImage::from_raw(width, height, pixels).map(DynamicImage::from)
    };
    Ok(Decoded { image: image.ok_or_else(mismatch)?, profile, orientation })
}

/// The decoder allocates for the size a lossy frame claims before it compares that
/// with the image, so an image of one pixel could cost 400 MB.
fn webp_frames_fit(data: &[u8], width: u32, height: u32) -> bool {
    let mut lists = vec![data.get(12..).unwrap_or_default()];
    while let Some(mut chunks) = lists.pop() {
        while let Some((header, rest)) = chunks.split_first_chunk::<8>() {
            let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
            let body = &rest[..size.min(rest.len())];
            if header.starts_with(b"ANMF") {
                // An animation frame is a list of chunks after 16 bytes of its own.
                lists.push(body.get(16..).unwrap_or_default());
            } else if let Some([0x9d, 0x01, 0x2a, size @ ..]) = body.get(3..10) {
                // Going by the start code, since the decoder does not check every name.
                let side = |at| u32::from(u16::from_le_bytes([size[at], size[at + 1]]) & 0x3fff);
                if side(0) > width || side(2) > height {
                    return false;
                }
            }
            chunks = rest.get(size.saturating_add(size & 1)..).unwrap_or_default();
        }
    }
    true
}

/// Some writers keep JPEG's `Exif\0\0` prefix in formats that do not use it.
fn orientation(exif: Option<&[u8]>) -> Orientation {
    exif.map(|exif| exif.strip_prefix(b"Exif\0\0").unwrap_or(exif))
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms)
}

fn jpeg(data: &[u8]) -> Result<Decoded, CleanError> {
    let invalid = |error: zune_jpeg::errors::DecodeErrors| CleanError::Invalid(error.to_string());
    if !jpeg_is_complete(data) {
        return Err(CleanError::Invalid("JPEG data is cut short".into()));
    }
    // The size limit is checked below, where it can be told apart from bad data.
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().map_err(invalid)?;

    let too_large = |_| CleanError::TooLarge("image size".into());
    let (width, height) =
        decoder.dimensions().ok_or_else(|| CleanError::Invalid("no image size".into()))?;
    let (width, height) =
        (u32::try_from(width).map_err(too_large)?, u32::try_from(height).map_err(too_large)?);
    check_size(width, height, false)?;

    let icc = decoder.icc_profile().and_then(|icc| color::parse_icc(&icc));
    let orientation = orientation(decoder.exif().map(Vec::as_slice));
    let cmyk = matches!(decoder.input_colorspace(), Some(ColorSpace::CMYK | ColorSpace::YCCK));
    let output = match decoder.input_colorspace() {
        Some(ColorSpace::Luma) => ColorSpace::Luma,
        // An ink profile applies to the inks, so it needs them unconverted.
        _ if cmyk && icc.as_ref().is_some_and(color::is_cmyk) => ColorSpace::CMYK,
        _ => ColorSpace::RGB,
    };
    decoder.set_options(options.jpeg_set_out_colorspace(output));
    let pixels = decoder.decode().map_err(invalid)?;

    let mismatch = || CleanError::Invalid("pixel data does not match the image size".into());
    let (image, profile) = match output {
        ColorSpace::Luma => {
            (GrayImage::from_raw(width, height, pixels).ok_or_else(mismatch)?.into(), icc)
        }
        ColorSpace::CMYK => {
            let profile: ColorProfile = icc.ok_or_else(mismatch)?;
            let rgb = color::cmyk_to_srgb(pixels, &profile)?;
            (RgbImage::from_raw(width, height, rgb).ok_or_else(mismatch)?.into(), None)
        }
        _ => (RgbImage::from_raw(width, height, pixels).ok_or_else(mismatch)?.into(), icc),
    };
    Ok(Decoded { image, profile, orientation })
}

/// The decoder fills in missing data with gray instead of failing, so the end
/// marker has to be there. Segments are skipped by their length, because an
/// embedded thumbnail has an end marker too. What follows the image does not
/// count: phones, for example, append a video.
fn jpeg_is_complete(data: &[u8]) -> bool {
    // These codes carry no segment. In a scan, FF 00 is a plain FF byte.
    let is_marker =
        |pair: &[u8]| pair[0] == 0xff && !matches!(pair[1], 0x00 | 0x01 | 0xd0..=0xd8 | 0xff);
    let mut rest = data;
    while let Some(at) = rest.windows(2).position(is_marker) {
        let segment = &rest[at + 2..];
        if rest[at + 1] == 0xd9 {
            return true;
        }
        let length = segment.first_chunk().map_or(0, |&length| u16::from_be_bytes(length));
        rest = segment.get(usize::from(length)..).unwrap_or_default();
    }
    false
}
