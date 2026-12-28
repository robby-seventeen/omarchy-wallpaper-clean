#!/usr/bin/env python3
"""Write the edge-case corpus: make.py OUT_DIR [WIDTH HEIGHT] (valid/ and invalid/)."""
import os
import struct
import sys
import zlib

import numpy as np
from PIL import Image

out = sys.argv[1]
valid, invalid = os.path.join(out, "valid"), os.path.join(out, "invalid")
os.makedirs(valid, exist_ok=True)
os.makedirs(invalid, exist_ok=True)
W, H = map(int, sys.argv[2:4] or (320, 200))


def v(name):
    return os.path.join(valid, name)


def write(path, data):
    with open(path, "wb") as f:
        f.write(data)


# Smooth color, a corner marker that exposes rotation, and a hard-edged block.
x, y = np.meshgrid(np.linspace(0, 1, W), np.linspace(0, 1, H))
rgb = np.stack([x * 255, y * 255, (1 - x) * 200 + 30], -1).astype(np.uint8)
rgb[8:40, 8:56] = (255, 0, 0)
rgb[120:180, 200:300] = (20, 200, 60)
photo = Image.fromarray(rgb)
alpha = Image.fromarray((x * 255).astype(np.uint8))
rgba = photo.copy()
rgba.putalpha(alpha)


# --- ICC profiles, built by hand so that no system profile is needed ---
def s15(*values):
    return b"".join(struct.pack(">i", round(value * 65536)) for value in values)


def icc(space, pcs, tags, cls=b"mntr"):
    table, body, offset = b"", b"", 132 + 12 * len(tags)
    for sig, data in tags:
        data += b"\0" * (-len(data) % 4)
        table += sig + struct.pack(">II", offset + len(body), len(data))
        body += data
    header = struct.pack(">I4sI4s4s4s", 0, b"\0" * 4, 0x02400000, cls, space, pcs)
    header += struct.pack(">6H", 2026, 1, 1, 0, 0, 0) + b"acsp" + b"\0" * 28 + s15(0.9642, 1, 0.8249) + b"\0" * 48
    profile = header + struct.pack(">I", len(tags)) + table + body
    return struct.pack(">I", len(profile)) + profile[4:]


def xyz(*values):
    return b"XYZ \0\0\0\0" + s15(*values)


def curve(gamma):
    return b"curv\0\0\0\0" + struct.pack(">IH", 1, round(gamma * 256))


text = b"text\0\0\0\0test\0"
desc = b"desc\0\0\0\0" + struct.pack(">I", 5) + b"test\0" + b"\0" * 78
common = [(b"desc", desc), (b"cprt", text), (b"wtpt", xyz(0.9642, 1, 0.8249))]
wide = icc(b"RGB ", b"XYZ ", common + [
    (b"rXYZ", xyz(0.6097, 0.3111, 0.0195)), (b"gXYZ", xyz(0.2053, 0.6257, 0.0609)), (b"bXYZ", xyz(0.1492, 0.0632, 0.7446)),
    (b"rTRC", curve(2.2)), (b"gTRC", curve(2.2)), (b"bTRC", curve(2.2))])
swapped = icc(b"RGB ", b"XYZ ", common + [
    (b"rXYZ", xyz(0.1431, 0.0606, 0.7141)), (b"gXYZ", xyz(0.3851, 0.7169, 0.0971)), (b"bXYZ", xyz(0.4360, 0.2225, 0.0139)),
    (b"rTRC", curve(2.2)), (b"gTRC", curve(2.2)), (b"bTRC", curve(2.2))])
gray18 = icc(b"GRAY", b"XYZ ", common + [(b"kTRC", curve(1.4))])

# A CMYK lookup table with paper and inks that differ clearly from a naive conversion.
lab = []
for c in (0, 1):
    for m in (0, 1):
        for ye in (0, 1):
            for k in (0, 1):
                L = 95 - 35 * c - 40 * m - 6 * ye
                L = max(L, 12) * (0.12 if k else 1)
                fade = 0.1 if k else 1
                lab += [L * 2.55, 128 + (-35 * c + 70 * m) * fade, 128 + (-45 * c + 80 * ye) * fade]
clut = bytes(int(np.clip(round(value), 0, 255)) for value in lab)
identity = bytes(range(256))
lut8 = b"mft1\0\0\0\0" + bytes([4, 3, 2, 0]) + s15(1, 0, 0, 0, 1, 0, 0, 0, 1) + identity * 4 + clut + identity * 3
cmyk_icc = icc(b"CMYK", b"Lab ", common + [(b"A2B0", lut8), (b"A2B1", lut8)], b"prtr")
write(os.path.join(out, "cmyk.icc"), cmyk_icc)

# --- JPEG ---
for name, options in {
    "444": dict(subsampling=0), "422": dict(subsampling=1), "420": dict(subsampling=2),
    "progressive": dict(progressive=True), "restart": dict(restart_marker_blocks=3),
    "icc-wide": dict(icc_profile=wide), "icc-swapped": dict(icc_profile=swapped), "icc-garbage": dict(icc_profile=b"junk" * 50),
}.items():
    photo.save(v(f"jpeg-{name}.jpg"), quality=95, **options)
photo.convert("L").save(v("jpeg-gray.jpg"), quality=95)
photo.convert("L").save(v("jpeg-gray-icc.jpg"), quality=95, icc_profile=gray18)
photo.convert("CMYK").save(v("jpeg-cmyk.jpg"), quality=95)
photo.convert("CMYK").save(v("jpeg-cmyk-icc.jpg"), quality=95, icc_profile=cmyk_icc)
photo.resize((1, 1)).save(v("jpeg-1x1.jpg"))
photo.resize((33, 17)).save(v("jpeg-odd.jpg"), quality=95)
for orientation in range(1, 9):
    exif = Image.Exif()
    exif[0x112] = orientation
    exif[0x10E] = "SECRET-METADATA"
    photo.save(v(f"jpeg-orient{orientation}.jpg"), quality=95, exif=exif)
    if orientation == 6:
        photo.save(v("webp-orient6.webp"), quality=95, exif=exif)
        photo.save(v("png-orient6.png"), exif=exif)


# --- PNG ---
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(width, height, depth, color, rows, extra=b""):
    raw = b"".join(b"\0" + row for row in rows)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, depth, color, 0, 0, 0))
            + extra + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


rgb_rows = [rgb[row].tobytes() for row in range(H)]
rgb16 = np.stack([x * 65535, y * 65535, (1 - x) * 51400 + 7000], -1).astype(">u2")
photo.save(v("png-rgb.png"))
rgba.save(v("png-rgba.png"))
photo.convert("L").save(v("png-gray.png"))
rgba.convert("LA").save(v("png-gray-alpha.png"))
photo.convert("1").save(v("png-1bit.png"))
for bits, colors in ((2, 4), (4, 16), (8, 256)):
    photo.quantize(colors).save(v(f"png-palette{bits}.png"), bits=bits)
photo.quantize(16).save(v("png-palette-trns.png"), transparency=3)
photo.save(v("png-icc-wide.png"), icc_profile=wide)
photo.convert("L").save(v("png-gray-icc.png"), icc_profile=gray18)
write(v("png-rgb16.png"), png(W, H, 16, 2, [rgb16[row].tobytes() for row in range(H)]))
write(v("png-gray16.png"), png(W, H, 16, 0, [rgb16[row, :, 0].tobytes() for row in range(H)]))
gama = lambda gamma: chunk(b"gAMA", struct.pack(">I", round(gamma * 100000)))
chrm = lambda *p: chunk(b"cHRM", b"".join(struct.pack(">I", round(value * 100000)) for value in p))
SRGB = (0.3127, 0.3290, 0.64, 0.33, 0.30, 0.60, 0.15, 0.06)
P3 = (0.3127, 0.3290, 0.68, 0.32, 0.265, 0.69, 0.15, 0.06)
for name, extra in {
    "gama-srgb": gama(0.45455) + chrm(*SRGB), "gama-linear": gama(1.0) + chrm(*SRGB), "gama-only": gama(0.55556),
    "chrm-p3": gama(0.45455) + chrm(*P3), "srgb-wins": gama(1.0) + chunk(b"sRGB", b"\0"),
    "cicp-p3": chunk(b"cICP", bytes([12, 13, 0, 1])), "cicp-unspecified": chunk(b"cICP", bytes([2, 2, 0, 1])),
}.items():
    write(v(f"png-{name}.png"), png(W, H, 8, 2, rgb_rows, extra))
photo.save(v("png-animated.png"), save_all=True, append_images=[Image.new("RGB", (W, H))])

# --- GIF, BMP, WebP ---
photo.quantize(256).save(v("gif-still.gif"))
photo.quantize(64).save(v("gif-animated.gif"), save_all=True, append_images=[Image.new("P", (W, H))])
photo.quantize(16).save(v("gif-transparent.gif"), transparency=2)
photo.save(v("bmp-24.bmp"))
rgba.save(v("bmp-32.bmp"))
photo.quantize(256).save(v("bmp-8.bmp"))
photo.convert("1").save(v("bmp-1.bmp"))
photo.convert("L").save(v("bmp-gray.bmp"))
photo.save(v("webp-lossy.webp"), quality=95)
photo.save(v("webp-lossless.webp"), lossless=True)
rgba.save(v("webp-alpha.webp"), lossless=True, exact=True)
photo.save(v("webp-icc.webp"), lossless=True, icc_profile=wide)
photo.save(v("webp-animated.webp"), save_all=True, append_images=[Image.new("RGB", (W, H))], lossless=True)
rgba.save(v("webp-alpha-lossy.webp"), quality=95)
photo.save(v("webp-animated-lossy.webp"), save_all=True, append_images=[Image.new("RGB", (W, H))], quality=95)

# --- Files that must fail, named <exit code>-<what> ---
bad = lambda name, data: write(os.path.join(invalid, name), data)
read = lambda name: open(v(name), "rb").read()
write(v("jpeg-trailer.jpg"), read("jpeg-420.jpg") + b"video \xff\xda more")
bad("2-svg.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>')
bad("2-svg-named.png", b'<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>')
bad("2-avif.avif", b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf")
bad("2-heic.heic", b"\0\0\0\x18ftypheic\0\0\0\0heicmif1")
bad("2-jxl.jxl", b"\xff\x0a" + b"\0" * 30)
bad("2-empty.png", b"")
bad("2-text.jpg", b"not an image\n")
for name in ("jpeg-420.jpg", "jpeg-progressive.jpg", "png-rgb.png", "gif-still.gif", "bmp-24.bmp", "webp-lossy.webp", "webp-lossless.webp"):
    data, kind = read(name), name.split(".")[0]
    bad(f"3-{kind}-half", data[:len(data) // 2])
    bad(f"3-{kind}-header", data[:24])
data = bytearray(read("png-rgb.png"))
data[len(data) // 2] ^= 0xFF
bad("3-png-corrupt", bytes(data))
bad("3-png-zero-size", png(0, 10, 8, 2, []))
bad("3-png-hdr", png(W, H, 8, 2, rgb_rows, chunk(b"cICP", bytes([9, 16, 0, 1]))))
bad("4-png-huge-side", png(2**31 - 1, 2**31 - 1, 8, 2, [b""]))
bad("4-png-wide", png(16385, 1, 8, 0, [b"\0" * 16385]))
bad("4-png-pixels", png(16000, 5000, 8, 0, [b""]))
bad("4-png-pixels16", png(8192, 8000, 16, 0, [b""]))
write(v("png-icc-oversized.png"), png(W, H, 8, 2, rgb_rows, chunk(b"iCCP", b"x\0\0" + zlib.compress(b"\0" * (300 << 20)))))
data = bytearray(read("jpeg-420.jpg"))
sof = data.index(b"\xff\xc0")
data[sof + 5:sof + 9] = b"\xff\xff\xff\xff"
bad("4-jpeg-huge", bytes(data))
data = bytearray(read("gif-still.gif"))
data[6:10] = b"\xff\xff\xff\xff"
bad("4-gif-huge-canvas", bytes(data))
data = bytearray(read("bmp-24.bmp"))
data[18:26] = struct.pack("<ii", 60000, 60000)
bad("4-bmp-huge", bytes(data))
data = b"GIF89a\1\0\1\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\xff\xff\xff\xff\0\2\2D\1\0;"
bad("4-gif-huge-frame", data)
data = read("webp-orient6.webp")
at = data.index(b"EXIF")
bad("3-webp-chunk-bomb", data[:at + 4] + struct.pack("<I", 0xFFFFFF00) + data[at + 8:])
data = read("webp-lossy.webp")
at = data.index(b"\x9d\x01\x2a") + 3
frame = data[12:at] + struct.pack("<HH", 16383, 16383) + data[at + 4:]
bad("3-webp-huge-frame", b"RIFF" + struct.pack("<I", 22 + len(frame)) + b"WEBPVP8X" + struct.pack("<I", 10) + bytes(10) + frame)
bad("3-png-bad-palette", png(48, 32, 4, 3, [b"\xff" * 24] * 32, chunk(b"PLTE", b"\x40" * 46) + chunk(b"tRNS", b"\xff" * 4)))
