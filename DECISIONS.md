# Decisions

- Upstream is pinned at b5d1950127473cde12f31cb4c0465921176c7a4b for this work.
- Test runs use `TMPDIR=$PWD/work/tmp` (set by `env.sh`). It must be a canonical path: a value containing `..` made `background-intro-test.sh` and `theme-background-memory-test.sh` fail. Both pass with the canonical path.
- The main integration point is theme staging in `omarchy-theme-set`, not `omarchy-theme-bg-set`. See TRACE.md.

## Tool

- The output is always PNG. Compression is set for speed, since the file is a local cache.
- The decoded size limit is 256 MiB because Qt 6.12 refuses larger images (measured). Unlike a JPEG, a PNG is decoded by Qt at full size, so a larger output would never load.
- `image-webp` is called directly, not through `image`. Fuzzing found that a 412-byte WebP could request gigabytes for a metadata chunk, and `image` offers no way to set the limit that prevents it. `tests/corpus/make.py` writes a regression file for this.
- A PNG palette whose length is not a multiple of 3 is refused up front. Fuzzing found that `png` 0.18.1 panics on one. The panic was already caught and reported as exit code 3.
- A JPEG that is cut short is refused. The decoder would fill the rest with gray. The check follows the segments to the real end marker, so data after the image does not matter, and an embedded thumbnail's end marker does not count.
- A WebP frame larger than the canvas is refused before decoding. `image-webp` allocates memory for the size a lossy frame claims, up to 16383x16383, before it compares it with the canvas. The check goes by the frame's start code, because the decoder ignores the name of the chunk that follows `ALPH`.
- The input is opened without blocking and checked once open, so a FIFO put in its place cannot hang the tool.
- Messages name the limit that was passed, and never the file, since a theme chooses its file names.
- An unreadable or unusable color profile is ignored, and the pixels are treated as sRGB.
- A PNG with gAMA 0.45455 is treated as sRGB, not as a plain 2.2 curve. Qt uses the plain curve, so dark tones differ by up to 9 of 255.
- EXIF orientation is applied to PNG and WebP too. QML shows all formats unrotated today, so such wallpapers will now appear upright.
- QML's Image also ignores color profiles by default, so wallpapers in Display P3 or Adobe RGB will look more saturated than before. That is their correct appearance.
- The part of a GIF canvas that the first frame does not cover is transparent, as in browsers. Qt renders it differently.
- HDR PNGs are refused, because converting them to sRGB needs tone mapping.
- A panic in a decoder is reported as exit code 3. The fuzz target calls the library directly, so it still sees panics.
- Exit code 1 was added for usage and file errors, which the plan did not cover.

## Integration

- `omarchy-theme-bg-clean` wraps the tool with a 2 GiB address space limit, a limit of 60 seconds of processor time, and a cache keyed by content hash. Each build of the tool has its own folder in the cache, so an update never reuses what an older one wrote.
- The time limit was first 30 seconds on the clock. On a busy Omarchy machine that dropped a good 8K wallpaper, which needs 2.7 seconds of processor time there.
- Refusals are cached with their reason, so a broken file is not decoded again on every theme switch. Timeouts and crashes are not, because the machine may be to blame.
- Cached copies are dropped once nothing has used them for 30 days and no staged theme links to them. Use is read from the change time, which linking a copy renews. The cleanup runs after the new copy is linked, and a copy that another run removes too early is decoded again.
- Staging never copies an original wallpaper. If the cleaning pass dies, wallpapers are missing and named, instead of left as they came.
- Each file left out is listed with its reason. Names are quoted, so control codes in them do not reach the terminal.
- The theme picker's index holds cleaned copies of the previews of installed themes. If a preview cannot be cleaned, the next one or the first usable wallpaper stands in.
- An image over the limits stays refused when the user picks it, and the message says which limit. To show it as it is instead, `omarchy-theme-bg-set` would have to treat status 4 like status 2.
- `omarchy-wallpaper-clean` is in upstream's list of default packages. A migration installs it, stages an installed theme in use again, and rebuilds the picker's index. It waits while the package is not in the repository, as upstream's other migrations do.
- The migration leaves alone an image that was picked before the update, because Qt has already opened it.
- The two upstream tests that need the tool fail with a clear message when it is missing. Upstream does the same for its other default commands.
- Staged wallpapers keep their file names, because intros, loops, and the remembered choice depend on them. A `.jpg` can therefore hold a PNG. QML, ImageMagick, ffmpeg, vips, and the command that picks the bar's text color all go by the content (checked).
- Exit code 2 follows the approved proposal: left out and named for installed themes, shown unchanged when the user picks the file.
- `omarchy-theme-bg-set` cleans only images from outside the theme's folders. Changing the path of images inside `~/.config/omarchy/backgrounds/<theme>/` would break cycling and the picker.
- If the tool is not installed, every wallpaper in an installed theme is left out. It fails closed, so the package has to be in Omarchy's default set.
- Two test fixtures used empty or fake `.png` files as wallpapers. They now use a real 1x1 PNG. No assertion was removed or loosened.

## Baseline, before any change

11 related upstream test files were run on Ubuntu, with no compositor.

- Pass: theme-install-guards, theme-background-memory, theme-set-budget, theme-set-retint-order, background-intro, video-background, lock-poster, menu-images, image-picker.
- Fail: theme-staging and theme-intro-switch. Both logs show `magick: command not found`.
- background-intro and lock-poster skip their Quickshell checks because Quickshell and a compositor are not available.

The same tests were then run in an Arch container (Qt 6.12.1) with ImageMagick and the Omarchy font. All of them passed there before any change. One check in background-intro still skipped, because it needs a compositor.

## Tests on Omarchy

The branch then ran on a machine with Omarchy 4.6.3 (Quickshell 0.3.2, Qt 6.12.1), next to its live desktop. README.md has the results.

- Upstream's `test/headless` starts its compositor through the live session, so it was not used. The tests ran in a `bwrap` sandbox with a headless sway and software drawing instead. Hyprland does not start in there.
- A small library preloaded into the shell logged a fingerprint of every file it opened, because a link or a copy hides the name of the original.
- Each test shell got a memory limit after two without one had used up the machine's memory. Both ran the scripts from before the change, and the cause is the upstream bug in NOTES.md.
- Three upstream test files outside this work fail in the sandbox, on the branch and on the base alike: computer (needs Hyprland), menu (needs a notification service), and update-stay-awake-security (refuses the sandbox's state folder).

## Fuzzing, final result

Each format ran for 50 minutes with AddressSanitizer on the final code: JPEG 341,835 runs, GIF 1,645,931, BMP 2,143,104, PNG 4,247,278, and WebP 4,934,541. There were no crashes, hangs, or memory failures. A single allocation of more than 100 MB counted as a failure.

- In the last 10 minutes, inputs could grow to 1 MiB. Before that, libFuzzer kept JPEG and WebP inputs below 14 KB.
- Fuzz builds use a 4 MiB decoded size limit for speed, so very large images were only tested through the corpus.
- An earlier, shorter run missed the oversized WebP frame, because no seed had a lossy frame inside a container. The seeds now have such files.
