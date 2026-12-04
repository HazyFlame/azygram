"""Generate the app icon set from logo.png.

logo.png is a glowing icon on a near-black halo, so neither the alpha channel
nor a plain square crop gives a usable app icon: the halo is opaque dark, and
the corners of the body's bounding box are filled with it. So the body's
silhouette is traced per row and per column (it is a rounded square, so every
line crosses it in one contiguous run), and that becomes the icon's alpha.
"""

from PIL import Image, ImageFilter

SRC = "logo.png"
OUT = "native/icons/"

# Anything brighter than this is the icon body; the halo around it is dark.
BRIGHT = 150
# Breathing room around the body, as a fraction of its side.
PADDING = 0.015
# Softens the traced edge into antialiasing.
FEATHER = 0.8

img = Image.open(SRC).convert("RGBA")
w, h = img.size
print(f"source: {w}x{h}")
px = img.load()

bright = [
    [px[x, y][3] > 128 and max(px[x, y][0], px[x, y][1], px[x, y][2]) > BRIGHT for x in range(w)]
    for y in range(h)
]

minx = min(x for y in range(h) for x in range(w) if bright[y][x])
maxx = max(x for y in range(h) for x in range(w) if bright[y][x])
miny = min(y for y in range(h) for x in range(w) if bright[y][x])
maxy = max(y for y in range(h) for x in range(w) if bright[y][x])
print(f"body bbox: ({minx},{miny},{maxx},{maxy})  {maxx-minx+1}x{maxy-miny+1}")

bw, bh = maxx - minx + 1, maxy - miny + 1
body = img.crop((minx, miny, maxx + 1, maxy + 1))

# Trace the silhouette: fill the span between the first and last bright pixel
# of every row, then every column. That closes any hole inside the artwork
# (shadows under the plane, gaps in the lettering) without needing a flood fill.
mask = Image.new("L", (bw, bh), 0)
m = mask.load()
for y in range(bh):
    xs = [x for x in range(bw) if bright[miny + y][minx + x]]
    if xs:
        for x in range(xs[0], xs[-1] + 1):
            m[x, y] = 255
for x in range(bw):
    ys = [y for y in range(bh) if bright[miny + y][minx + x]]
    if ys:
        for y in range(ys[0], ys[-1] + 1):
            m[x, y] = 255
mask = mask.filter(ImageFilter.GaussianBlur(FEATHER))

# Square it up on a transparent canvas, so the rounded corners are not clipped.
side = int(round(max(bw, bh) * (1 + 2 * PADDING)))
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.paste(body, ((side - bw) // 2, (side - bh) // 2), mask)


def resized(p):
    return square.resize((p, p), Image.LANCZOS)


for name, p in [
    ("32x32.png", 32),
    ("64x64.png", 64),
    ("128x128.png", 128),
    ("128x128@2x.png", 256),
    ("icon.png", 512),
]:
    resized(p).save(OUT + name, "PNG", optimize=True)
    print(f"wrote {name} ({p}x{p})")

resized(256).save(
    OUT + "icon.ico",
    "ICO",
    sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
)
print("wrote icon.ico")

try:
    resized(1024).save(OUT + "icon.icns", "ICNS")
    print("wrote icon.icns")
except Exception as err:
    print(f"icon.icns skipped: {err}")
