#!/usr/bin/env python3
"""Write 4K and 8K timing files from a photo: large.py PHOTO OUT_DIR"""
import sys

from PIL import Image

photo = Image.open(sys.argv[1]).convert("RGB")
for name, size in (("4k", (3840, 2160)), ("8k", (7680, 4320))):
    image = photo.resize(size, Image.LANCZOS)
    path = f"{sys.argv[2]}/{name}"
    image.save(f"{path}.jpg", quality=92)
    image.save(f"{path}-progressive.jpg", quality=92, progressive=True)
    image.save(f"{path}.png", compress_level=3)
    image.save(f"{path}.bmp")
    image.quantize(256, method=Image.Quantize.FASTOCTREE).save(f"{path}.gif")
    image.save(f"{path}.webp", quality=90, method=1)
