# Wallpaper path, from git URL to Qt

Upstream commit: b5d1950127473cde12f31cb4c0465921176c7a4b (branch `quattro`).

The plan assumed `omarchy-theme-install` reaches Qt through `omarchy-theme-bg-set`. It does not. There are two separate entry points, and an installed theme uses the first.

## A. Installing or switching a theme

1. `bin/omarchy-theme-install` checks the URL, clones the repo into `~/.config/omarchy/themes/<name>`, and runs `omarchy-theme-set <name>`.
2. `bin/omarchy-theme-set` sees the `.git` directory (`theme_came_from_a_repo`) and calls `stage_installed_theme`. That copies `backgrounds/` through `stage_installed_dir` into `~/.local/state/omarchy/current/next-theme`. Symlinks are skipped. File contents are not checked.
3. `choose_staged_theme_background` picks a file by extension only.
4. `snapshot_background_path` hard links or copies it into `~/.cache/omarchy/background-transitions/next-<pid>.<ext>`, and `background prepare` sends that path to the shell. Qt can decode the file here, before the theme swap.
5. `next-theme` is renamed to `current/theme`, then `background themeTransition` sends the snapshot and the final path.
6. `shell/plugins/background/Background.qml` decodes them in `incomingFrame`, `oldFrame`, and `base` (a `BackgroundMedia`, which wraps a QML `Image`).

No step validates the image. `omarchy-theme-bg-set` is never called.

## B. Choosing one background

`omarchy-theme-bg-next`, the background picker, or a user runs `bin/omarchy-theme-bg-set <path>`.

1. It checks the MIME type with `file`, then decodes with `magick identify` or `ffmpeg`. SVG gets an XML root check. This proves that ImageMagick or ffmpeg accepts the file. Qt still opens the original.
2. `omarchy-shell shell switchBackground` hands the path to `shell/services/BackgroundSwitch.qml`, which repoints `~/.local/state/omarchy/current/background` and calls `Background.setBackground`.
3. If the shell does not answer, the script moves the link itself and calls `background set`.

## C. Startup and recovery

`Background.qml` resolves the `current/background` link at startup. If a file fails to load, `recoverProc` picks the first jpg, jpeg, png, or webp in `current/theme/backgrounds`.

## Other places that open the same files

- `Background.qml` `sizeProbe` runs `magick identify -ping` on the original. This is a separate process.
- `shell/plugins/lock/Service.qml` follows the same link, so the lock screen decodes the same file in the shell process.
- `bin/omarchy-menu-images` makes JPEG thumbnails with `vipsthumbnail`, a separate process. With `--lazy-thumbnails`, a row whose thumbnail is missing names the original file, and `ImagePicker.qml` decodes that original in the shell process.
- `bin/omarchy-theme-switcher` links previews straight from `~/.config/omarchy/themes/<name>` (`preview.*`, or the first background) and uses `--lazy-thumbnails`. These files never pass through staging.

## What this means for integration

- Cleaning only in `omarchy-theme-bg-set` would miss the installed-theme path completely.
- Cleaning `backgrounds/` while `omarchy-theme-set` stages an installed theme covers the theme's own files in A and C, on the lock screen, and in the background picker, because all of them read `current/theme/backgrounds`.
- `omarchy-theme-bg-set` needs its own call for paths outside the staged theme.
- The theme picker reads originals from the clone, so `omarchy-theme-switcher` has to put cleaned copies in its index.
