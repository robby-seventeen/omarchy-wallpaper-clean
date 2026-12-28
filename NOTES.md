# Out of scope

- `vipsthumbnail`, `magick identify`, and `ffmpeg` also parse untrusted files. They run outside the shell process.
- Clean images in `~/.config/omarchy/backgrounds/<theme>/`. They would have to be staged like a theme's own.
- The branch can only ship together with a change to `omacom/omarchy-pkgs`: the package (`packaging/PKGBUILD`), and `omarchy-wallpaper-clean` in the `depends` of `omarchy` and `omarchy-dev`, so that an update brings the tool along with the scripts. The project needs a public repository and a license first.
- Icon sets can be installed from git too. The shell decodes their `preview.*` files and draws their SVG icons with Qt.
- Report the missing check on chunk sizes to `image-webp`, and the missing limit to `image`.
- `moxcms` 0.9 is available. This project stays on 0.8, the version `image` uses, to avoid shipping two copies.
- Report the palette panic in `decoder/transform/palette.rs` to `png`.
- Sandbox the decoder process, with Landlock or seccomp once the input is read and the output file is open, or with `bwrap` in `omarchy-theme-bg-clean`. It needs one file read and one file written, and its dependencies use unsafe Rust for SIMD.
- Upstream bug, not part of this work: an animated GIF or WebP wallpaper can use up the machine's memory. `probeNextSize` in `shell/plugins/background/Background.qml` runs `magick identify -format '%w %h'`, which prints once per frame with nothing in between. A 960x540 animation then reads as `960 540960 540`, and Qt scales the picture to a height of 540960. Asking for the first frame only (`"$1[0]"`) fixed it in a test copy. Cleaned copies have one frame, so installed themes and files the user picks are safe with this branch. A user's own animated files in `~/.config/omarchy/backgrounds/<theme>/` are not.
