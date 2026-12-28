use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Output};

use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use omarchy_wallpaper_clean::{CleanError, clean};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

fn run(input: &PathBuf, output: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_omarchy-wallpaper-clean"))
        .args([input, output])
        .output()
        .unwrap()
}

fn sample() -> DynamicImage {
    RgbImage::from_fn(6, 4, |x, y| Rgb([x as u8 * 40, y as u8 * 60, 90])).into()
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut data = Vec::new();
    image.write_to(&mut Cursor::new(&mut data), format).unwrap();
    data
}

fn with_exif(jpeg: &[u8], exif: &[u8]) -> Vec<u8> {
    let length = (exif.len() as u16 + 2).to_be_bytes();
    [&jpeg[..2], &[0xff, 0xe1], &length, exif, &jpeg[2..]].concat()
}

fn chunk(name: &[u8], body: &[u8]) -> Vec<u8> {
    [name, &(body.len() as u32).to_le_bytes(), body].concat()
}

/// A WebP with a canvas of one pixel.
fn webp(flags: u8, chunks: &[Vec<u8>]) -> Vec<u8> {
    let header = chunk(b"VP8X", &[flags, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    chunk(b"RIFF", &[b"WEBP".as_slice(), &header, &chunks.concat()].concat())
}

/// The start of a lossy frame that claims to be this many pixels a side.
fn lossy_frame(side: u16) -> Vec<u8> {
    let [low, high] = side.to_le_bytes();
    [&[0x10, 0, 0, 0x9d, 0x01, 0x2a, low, high, low, high], [0; 22].as_slice()].concat()
}

#[test]
fn lossless_formats_keep_every_pixel_whatever_the_extension() {
    let dir = Dir::new("lossless");
    for format in [ImageFormat::Png, ImageFormat::Bmp, ImageFormat::WebP, ImageFormat::Gif] {
        let input = dir.write("in.jpg", &encode(&sample(), format));
        let output = dir.0.join("out.png");
        assert_eq!(run(&input, &output).status.code(), Some(0), "{format:?}");
        let data = fs::read(&output).unwrap();
        assert_eq!(image::guess_format(&data).unwrap(), ImageFormat::Png);
        assert_eq!(image::load_from_memory(&data).unwrap().to_rgb8(), sample().to_rgb8());
    }
}

#[test]
fn exif_orientation_is_applied_and_metadata_removed() {
    let dir = Dir::new("orientation");
    let jpeg = encode(&sample(), ImageFormat::Jpeg);
    let mut exif =
        b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    exif.extend(b"SECRET");

    let output = dir.0.join("out.png");
    let input = dir.write("in.jpg", &with_exif(&jpeg, &exif));
    assert_eq!(run(&input, &output).status.code(), Some(0));
    let cleaned = fs::read(&output).unwrap();
    assert!(!cleaned.windows(6).any(|bytes| bytes == b"SECRET"));
    let upright = image::load_from_memory(&jpeg).unwrap().rotate90().to_rgb8();
    assert_eq!(image::load_from_memory(&cleaned).unwrap().to_rgb8(), upright);
}

#[test]
fn a_refused_file_leaves_the_output_untouched() {
    let dir = Dir::new("refused");
    let output = dir.write("out.png", b"previous");
    let png = encode(&sample(), ImageFormat::Png);
    let jpeg = encode(&sample(), ImageFormat::Jpeg);
    let mut huge = encode(&sample(), ImageFormat::Bmp);
    huge[18..22].copy_from_slice(&60_000_u32.to_le_bytes());
    for (code, data) in [
        (2, b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".as_slice()),
        (2, b""),
        (3, &png[..png.len() / 2]),
        (3, &jpeg[..jpeg.len() - 20]),
        (4, &huge),
    ] {
        let result = run(&dir.write("in.png", data), &output);
        assert_eq!(result.status.code(), Some(code));
        assert!(!result.stderr.is_empty());
        assert_eq!(fs::read(&output).unwrap(), b"previous");
        assert_eq!(dir.files(), ["in.png", "out.png"]);
    }
}

#[test]
fn a_jpeg_may_carry_trailing_data_but_not_be_cut_short() {
    let jpeg = encode(&sample(), ImageFormat::Jpeg);
    let expected = clean(&jpeg).unwrap();
    for trailer in [b"video \xff\xda more".as_slice(), b"\xff\xda\xff\xd9", &jpeg, b"\xff"] {
        assert_eq!(clean(&[&jpeg, trailer].concat()).unwrap(), expected, "{trailer:x?}");
    }

    // The thumbnail is a whole JPEG, so it brings an end marker of its own.
    let with_thumbnail = with_exif(&jpeg, &jpeg);
    assert_eq!(clean(&with_thumbnail).unwrap(), expected);
    for end in 3..with_thumbnail.len() {
        let result = clean(&with_thumbnail[..end]);
        assert!(matches!(result, Err(CleanError::Invalid(_))), "cut at {end}");
    }
}

#[test]
fn a_size_claimed_inside_a_webp_is_not_trusted() {
    let dir = Dir::new("webp-sizes");
    let output = dir.0.join("out.png");
    let mut metadata = chunk(b"EXIF", b"");
    metadata[4..].copy_from_slice(&0xffff_ff00_u32.to_le_bytes());
    let huge = lossy_frame(16383);
    // The decoder reads whatever follows the alpha as the frame, whatever its name.
    let frame = [[0; 16].to_vec(), chunk(b"ALPH", &[0, 255]), chunk(b"junk", &huge)].concat();
    for (what, data) in [
        ("metadata", webp(0x08, &[chunk(b"VP8 ", &lossy_frame(1)), metadata])),
        ("still", webp(0, &[chunk(b"VP8 ", &huge)])),
        ("animation", webp(0x02, &[chunk(b"ANIM", &[0; 6]), chunk(b"ANMF", &frame)])),
    ] {
        // Too little memory for what each file asks for.
        let result = Command::new("bash")
            .args(["-c", "ulimit -v 100000 && exec \"$@\"", "bash"])
            .arg(env!("CARGO_BIN_EXE_omarchy-wallpaper-clean"))
            .args([dir.write("in.webp", &data), output.clone()])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(3), "{what}: {result:?}");
    }
}

#[test]
fn a_png_palette_that_ends_inside_a_color_is_refused() {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, 48, 32);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Four);
    encoder.set_palette(vec![0x40; 46]);
    encoder.set_trns(vec![0xff; 4]);
    encoder.write_header().unwrap().write_image_data(&[0xff; 24 * 32]).unwrap();
    // Not through the program, which would report a panic as an invalid image too.
    assert!(matches!(clean(&data), Err(CleanError::Invalid(_))));
}

#[test]
fn a_file_can_be_replaced_in_place_and_a_link_is_not_followed() {
    let dir = Dir::new("in-place");
    let target = dir.write("target", b"keep");
    let link = dir.0.join("link.png");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let file = dir.write("same.bmp", &encode(&sample(), ImageFormat::Bmp));
    assert_eq!(run(&file, &file).status.code(), Some(0));
    assert_eq!(image::guess_format(&fs::read(&file).unwrap()).unwrap(), ImageFormat::Png);
    assert_eq!(run(&file, &link).status.code(), Some(0));
    assert_eq!(fs::read(&target).unwrap(), b"keep");
}

#[test]
fn missing_and_special_files_are_usage_errors() {
    let dir = Dir::new("special");
    let output = dir.0.join("out.png");
    for input in ["/dev/zero", "/nonexistent", "/"] {
        assert_eq!(run(&PathBuf::from(input), &output).status.code(), Some(1), "{input}");
    }
    assert!(dir.files().is_empty());

    let pipe = dir.0.join("pipe");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let result = Command::new("timeout")
        .args(["10", env!("CARGO_BIN_EXE_omarchy-wallpaper-clean")])
        .args([&pipe, &output])
        .status();
    assert_eq!(result.unwrap().code(), Some(1), "a pipe nobody writes to");
}
