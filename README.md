# omarchy-wallpaper-clean

Validates an untrusted still image and re-encodes it losslessly as a PNG, so Qt never opens the original.

    omarchy-wallpaper-clean IN OUT

| Exit code | Meaning |
| --- | --- |
| 0 | OUT was written |
| 1 | Wrong usage, or a file could not be read or written |
| 2 | Unsupported format |
| 3 | Invalid image |
| 4 | Over the limits |

On any failure, OUT is left as it was.

## What it does

- Reads JPEG, PNG, GIF (first frame), BMP, and WebP (first frame). The format comes from the content, never the extension.
- Writes a PNG whatever OUT is called. 16-bit PNGs stay 16-bit.
- Applies EXIF orientation, converts embedded color profiles to sRGB, and drops all metadata.
- Writes to a temporary file in the same directory, then renames it. IN and OUT can be the same file.
- Refuses a JPEG that is cut short. Data after the end of the image, which phones add, is ignored.

"Losslessly" describes the re-encoding. Pixels are exact unless a color profile has to be converted. A profile that matches sRGB to within one 8-bit step is treated as sRGB, so the pixels stay exact.

## Limits

- File size: 128 MiB.
- Width and height: 16384 pixels each.
- Decoded size: 256 MiB, at 4 bytes per pixel, or 8 for 16-bit images. This is Qt's own limit, so a larger PNG could not be shown anyway.
- Compressed PNG metadata: 32 MiB. A larger color profile is ignored.

Sizes are checked from the file header, before pixels are decoded, and so is the size that each frame inside a WebP claims. Peak memory at the decoded size limit was 1.1 GB, for a progressive 8192x8192 CMYK JPEG with a color profile.

## Not covered

- **Video wallpapers.** The player decodes those live, from the original file. This tool does nothing for them.
- **SVG, AVIF, HEIC, and JPEG XL.** They exit with 2.
- **HDR PNGs** (PQ or HLG) are refused as invalid.

The Omarchy integration has its own gaps. Qt still opens these originals:

- Images in `~/.config/omarchy/backgrounds/<theme>/`, and in themes that did not come from a git repo.
- SVG, AVIF, HEIC, or JPEG XL files that the user picks with `omarchy-theme-bg-set`.

## Dependencies

The crate forbids unsafe code. All decoders are Rust, and no dependency links a C library. Some dependencies use unsafe Rust internally, for example for SIMD. The binary links only the system libc and libgcc_s, as Rust programs on Linux normally do.

Direct dependencies: `image` (GIF, BMP, PNG), `zune-jpeg` and `zune-core` (JPEG), `image-webp` (WebP), `png` (PNG color chunks), `moxcms` (color profiles).

## Timings and sizes

Release build, best of 3, on the development machine (8 cores), including the disk sync.

| File | 4K | 8K |
| --- | --- | --- |
| JPEG | 0.15 s | 0.65 s |
| JPEG, progressive | 0.21 s | 0.89 s |
| PNG | 0.20 s | 0.80 s |
| GIF | 0.20 s | 0.81 s |
| BMP | 0.18 s | 0.73 s |
| WebP | 0.27 s | 1.20 s |

The slowest file found within the limits, that same CMYK JPEG filled with noise, took 7.6 s.

Clean copies are about 8 times as large as the originals. Over 275 Omarchy wallpapers they take 7.1 MB on average, and the originals 0.9 MB.

Qt then loads the clean PNG more slowly than a JPEG, because it can shrink a JPEG while decoding. Loading for a 4K screen took:

| Source | Original | Clean copy |
| --- | --- | --- |
| 4K JPEG | 42 ms | 142 ms |
| 4K WebP | 83 ms | 129 ms |
| 8K JPEG | 94 ms | 636 ms |
| 8K WebP | 404 ms | 598 ms |

The bar also takes longer to pick its text color from the wallpaper, 0.5 s instead of 0.2 s on average, and up to 1.2 s at 8K. The color it picks is the same.

## Checks

    . ./env.sh
    cargo test && cargo clippy --all-targets -- -D warnings && cargo audit
    python3 -I tests/corpus/make.py work/corpus
    bash tests/corpus/run.sh target/release/omarchy-wallpaper-clean work/corpus work/out
    python3 -I tests/corpus/make.py work/seeds 48 32
    cargo +nightly fuzz build --release && fuzz/run.sh "$PWD/work/seeds" "$PWD/work/logs"

`tests/corpus/compare.cpp` compares the results with Qt's own rendering. `make.py` needs Pillow and NumPy.

`packaging/PKGBUILD` builds the Arch package that the Omarchy integration needs, for x86-64 and ARM. The ARM build was only tested under emulation.

## Tested on Omarchy

The Omarchy integration ran on Omarchy 4.6.3 with its real shell, in a sandbox with a software-drawn desktop of its own.

- A theme was installed from a git repository, every wallpaper was shown, both pickers and the lock screen preview were opened, and the shell was restarted. A logger inside the shell noted every file it opened: none of the theme's originals. With the scripts from before the change, it did open them.
- 169 pictures were shown as the original and as the clean copy: 67 test files and the 102 wallpapers that come with Omarchy.

| Pictures | On screen |
| --- | --- |
| 131 | Identical |
| 16 | The JPEGs among Omarchy's wallpapers. Fine detail differs slightly, because Qt shrinks a JPEG while decoding it. The six pairs that differ most look the same side by side |
| 1 | A 16-bit BMP, at most 1 of 255 apart |
| 21 | Different on purpose: 11 with color information that Qt ignores, 9 with an EXIF orientation, and a GIF whose first frame covers only part of the picture |

At full size, JPEG copies are exact: of 102 JPEG wallpapers from Omarchy's git history, 101 match libjpeg-turbo pixel for pixel. The other one has a Display P3 profile.

The 23 upstream test files around wallpapers, themes, and pickers pass on that machine, and so does the CLI suite.

Not tested: a live Hyprland session, real ARM hardware, and an installation from a package repository.
