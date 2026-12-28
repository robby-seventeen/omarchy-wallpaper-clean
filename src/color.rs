use std::io::Cursor;

use image::{DynamicImage, ImageBuffer, RgbImage, RgbaImage};
use moxcms::{
    Chromaticity, CicpColorPrimaries, CicpProfile, ColorPrimaries, ColorProfile, DataColorSpace,
    Layout, MatrixCoefficients, ToneReprCurve, TransferCharacteristics, TransformExecutor,
    TransformOptions,
};

use crate::{CleanError, MAX_METADATA_BYTES};

/// An unreadable profile counts as no profile, as it does in Qt and browsers.
pub fn parse_icc(icc: &[u8]) -> Option<ColorProfile> {
    ColorProfile::new_from_slice(icc).ok()
}

pub fn is_cmyk(profile: &ColorProfile) -> bool {
    profile.color_space == DataColorSpace::Cmyk
}

/// Reads PNG color chunks in the order of precedence the PNG specification sets.
pub fn png_profile(data: &[u8]) -> Result<Option<ColorProfile>, CleanError> {
    let limits = png::Limits { bytes: MAX_METADATA_BYTES };
    let reader =
        png::Decoder::new_with_limits(Cursor::new(data), limits).read_info().map_err(|error| {
            match error {
                png::DecodingError::LimitsExceeded => CleanError::TooLarge("PNG metadata".into()),
                other => CleanError::Invalid(other.to_string()),
            }
        })?;
    let info = reader.info();
    // `png` 0.18.1 panics when it expands a palette that ends partway through a color.
    if info.palette.as_deref().is_some_and(|palette| palette.len() % 3 != 0) {
        return Err(CleanError::Invalid("bad palette".into()));
    }

    if let Some(cicp) = info.coding_independent_code_points {
        let transfer = TransferCharacteristics::try_from(cicp.transfer_function);
        if matches!(transfer, Ok(TransferCharacteristics::Smpte2084 | TransferCharacteristics::Hlg))
        {
            return Err(CleanError::Invalid("HDR images are not supported".into()));
        }
        if let (Ok(color_primaries), Ok(transfer_characteristics), true) = (
            CicpColorPrimaries::try_from(cicp.color_primaries),
            transfer,
            cicp.is_video_full_range_image,
        ) {
            let profile = ColorProfile::new_from_cicp(CicpProfile {
                color_primaries,
                transfer_characteristics,
                matrix_coefficients: MatrixCoefficients::Identity,
                full_range: true,
            });
            // Values such as "unspecified" leave the profile without curves.
            if profile.red_trc.is_some() {
                return Ok(Some(profile));
            }
        }
    }
    if let Some(profile) = info.icc_profile.as_deref().and_then(parse_icc) {
        return Ok(Some(profile));
    }
    if info.srgb.is_some() || (info.gama_chunk.is_none() && info.chrm_chunk.is_none()) {
        return Ok(None);
    }

    let mut profile = ColorProfile::new_srgb();
    profile.cicp = None;
    // 1/2.2 is the value sRGB files carry for decoders that only know gAMA.
    if let Some(gamma) = info.gama_chunk.map(|gamma| gamma.into_value())
        && (gamma - 1.0 / 2.2).abs() > 0.001
    {
        if !(0.1..=10.0).contains(&gamma) {
            return Ok(None);
        }
        let curve = ToneReprCurve::Parametric(vec![1.0 / gamma]);
        profile.red_trc = Some(curve.clone());
        profile.green_trc = Some(curve.clone());
        profile.blue_trc = Some(curve);
    }
    if let Some(chrm) = info.chrm_chunk {
        let point = |(x, y): (png::ScaledFloat, png::ScaledFloat)| {
            Chromaticity::new(x.into_value(), y.into_value())
        };
        let (white, red, green, blue) =
            (point(chrm.white), point(chrm.red), point(chrm.green), point(chrm.blue));
        // Points on a line, or without luminance, do not describe a color space.
        let area = (green.x - red.x) * (blue.y - red.y) - (blue.x - red.x) * (green.y - red.y);
        if area.abs() < 0.001 || [white, red, green, blue].iter().any(|p| p.y < 0.001) {
            return Ok(None);
        }
        profile.update_rgb_colorimetry(white.to_xyyb(), ColorPrimaries { red, green, blue });
    }
    Ok(Some(profile))
}

/// Converts CMYK as stored in a JPEG, where 255 means no ink.
pub fn cmyk_to_srgb(mut pixels: Vec<u8>, profile: &ColorProfile) -> Result<Vec<u8>, CleanError> {
    let transform = profile
        .create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgb,
            TransformOptions::default(),
        )
        .map_err(|error| CleanError::Invalid(format!("CMYK profile: {error}")))?;
    pixels.iter_mut().for_each(|ink| *ink = 255 - *ink);
    let mut rgb = vec![0; pixels.len() / 4 * 3];
    transform
        .transform(&pixels, &mut rgb)
        .map_err(|error| CleanError::Invalid(format!("CMYK profile: {error}")))?;
    Ok(rgb)
}

/// Converts to sRGB. A profile that cannot apply to these pixels is ignored.
pub fn to_srgb(image: DynamicImage, profile: &ColorProfile) -> Result<DynamicImage, CleanError> {
    let gray_profile = match profile.color_space {
        DataColorSpace::Rgb => false,
        DataColorSpace::Gray => true,
        _ => return Ok(image),
    };
    if (gray_profile && image.color().has_color()) || is_srgb(profile, gray_profile) {
        return Ok(image);
    }
    let (width, height) = (image.width(), image.height());
    let alpha = image.color().has_alpha();
    let (from, to) = match (gray_profile, alpha) {
        (true, false) => (Layout::Gray, Layout::Rgb),
        (true, true) => (Layout::GrayAlpha, Layout::Rgba),
        (false, false) => (Layout::Rgb, Layout::Rgb),
        (false, true) => (Layout::Rgba, Layout::Rgba),
    };
    let srgb = ColorProfile::new_srgb();
    let options = TransformOptions::default();
    let sixteen_bit = matches!(
        image,
        DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
            | DynamicImage::ImageRgb16(_)
            | DynamicImage::ImageRgba16(_)
    );

    let converted = if sixteen_bit {
        let Ok(transform) = profile.create_transform_16bit(from, &srgb, to, options) else {
            return Ok(image);
        };
        let pixels = match from {
            Layout::Gray => image.into_luma16().into_raw(),
            Layout::GrayAlpha => image.into_luma_alpha16().into_raw(),
            Layout::Rgb => image.into_rgb16().into_raw(),
            _ => image.into_rgba16().into_raw(),
        };
        apply(pixels, from, to, transform.as_ref()).and_then(|pixels| {
            if alpha {
                ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageRgba16)
            } else {
                ImageBuffer::from_raw(width, height, pixels).map(DynamicImage::ImageRgb16)
            }
        })
    } else {
        let Ok(transform) = profile.create_transform_8bit(from, &srgb, to, options) else {
            return Ok(image);
        };
        let pixels = match from {
            Layout::Gray => image.into_luma8().into_raw(),
            Layout::GrayAlpha => image.into_luma_alpha8().into_raw(),
            Layout::Rgb => image.into_rgb8().into_raw(),
            _ => image.into_rgba8().into_raw(),
        };
        apply(pixels, from, to, transform.as_ref()).and_then(|pixels| {
            if alpha {
                RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8)
            } else {
                RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8)
            }
        })
    };
    converted.ok_or_else(|| CleanError::Invalid("color conversion failed".into()))
}

fn apply<T: Copy + Default>(
    mut pixels: Vec<T>,
    from: Layout,
    to: Layout,
    transform: &(dyn TransformExecutor<T> + Send + Sync),
) -> Option<Vec<T>> {
    if from != to {
        let mut converted = vec![T::default(); pixels.len() / from.channels() * to.channels()];
        transform.transform(&pixels, &mut converted).ok()?;
        return Some(converted);
    }
    // Reusing the buffer keeps peak memory near one decoded image.
    let mut source = vec![T::default(); 4096 * from.channels()];
    for chunk in pixels.chunks_mut(source.len()) {
        let source = &mut source[..chunk.len()];
        source.copy_from_slice(chunk);
        transform.transform(source, chunk).ok()?;
    }
    Some(pixels)
}

/// Whether a profile changes no sampled color by more than one 8-bit step.
/// Most profiles are a copy of sRGB, and skipping those keeps pixels exact.
fn is_srgb(profile: &ColorProfile, gray: bool) -> bool {
    let (layout, sample): (_, Vec<u8>) = if gray {
        (Layout::Gray, (0..=255).collect())
    } else {
        let steps = || (0..=255u8).step_by(15);
        let grid = steps().flat_map(|r| steps().flat_map(move |g| steps().map(move |b| [r, g, b])));
        (Layout::Rgb, grid.flatten().collect())
    };
    let expected: Vec<u8> =
        if gray { sample.iter().flat_map(|&value| [value; 3]).collect() } else { sample.clone() };
    let mut actual = vec![0; expected.len()];
    profile
        .create_transform_8bit(
            layout,
            &ColorProfile::new_srgb(),
            Layout::Rgb,
            TransformOptions::default(),
        )
        .is_ok_and(|transform| transform.transform(&sample, &mut actual).is_ok())
        && expected.iter().zip(&actual).all(|(a, b)| a.abs_diff(*b) <= 1)
}
