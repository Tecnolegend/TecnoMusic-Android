#!/usr/bin/env python3
"""Vectorise the supplied TecnoMusic logo (raster) into the SVG sources that
`cargo xtask brand` builds everything from.

    python3 tools/trace-logo.py branding/source/tecnomusic-logo-original.png

Writes branding/src/glyph-tecno.svg, branding/src/lockup.svg (the symbol, white placeholder fill on the
512 grid) and branding/src/wordmark.svg ("Tecno" + "Music" as outlines with
#TECNO / #MUSIC placeholder fills). Needs Pillow and potrace.

Method: per part, take anti-aliased coverage (red channel for red parts,
luminance for white ones) against the black background, upscale 4x with
bicubic filtering, threshold at 50 % so edges land at sub-pixel accuracy, then
trace with potrace (smooth curves, curve optimisation on).
"""
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

UP = 4
ROOT = Path(__file__).resolve().parent.parent


def is_red(p):
    return p[0] > 110 and p[1] < 70 and p[2] < 90


def is_white(p):
    return p[0] > 170 and p[1] > 170 and p[2] > 170


def column_runs(img, test, x0, x1):
    px, h = img.load(), img.size[1]
    cols = [any(test(px[x, y]) for y in range(0, h, 2)) for x in range(x0, x1)]
    runs, start = [], None
    for i, on in enumerate(cols + [False]):
        if on and start is None:
            start = i
        if not on and start is not None:
            runs.append((x0 + start, x0 + i))
            start = None
    return runs


def bbox(img, test, x0, x1):
    px, h = img.load(), img.size[1]
    ys = [y for y in range(h) if any(test(px[x, y]) for x in range(x0, x1))]
    xs = [x for x in range(x0, x1) if any(test(px[x, y]) for y in range(min(ys), max(ys) + 1, 2))]
    return min(xs), min(ys), max(xs) + 1, max(ys) + 1


def trace(img, box, channel):
    """Returns potrace SVG path data in the coordinates of `box` (pixels)."""
    x0, y0, x1, y1 = box
    pad = 6
    crop = img.crop((x0 - pad, y0 - pad, x1 + pad, y1 + pad))
    if channel == "red":
        cov = crop.split()[0].point(lambda v: min(255, int(v * 255 / 242)))
    else:
        cov = crop.convert("L")
    big = cov.resize((cov.width * UP, cov.height * UP), Image.Resampling.BICUBIC)
    mask = big.point(lambda v: 0 if v >= 128 else 255, mode="1")  # potrace traces black
    with tempfile.TemporaryDirectory() as tmp:
        pbm, svg = Path(tmp) / "m.pbm", Path(tmp) / "m.svg"
        mask.save(pbm)
        subprocess.run(
            ["potrace", "-s", "--flat", "-a", "1.0", "-O", "0.2", "-t", "4", "-u", "10", "-o", str(svg), str(pbm)],
            check=True,
        )
        text = svg.read_text()
    # potrace: transform="translate(0,H) scale(0.1,-0.1)" in units of 1/10 px of the
    # upscaled image. Keep that transform and compose ours around it.
    tf = re.search(r'<g transform="([^"]+)"', text).group(1)
    paths = "".join(re.findall(r'<path d="([^"]+)"', text))
    inner = f'<g transform="translate({-pad} {-pad}) scale({1 / UP})"><g transform="{tf}"><path d="{paths}"/></g></g>'
    return inner


def main():
    src = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "branding/source/tecnomusic-logo-original.png")
    img = Image.open(src).convert("RGB")
    w = img.size[0]
    red_runs = [r for r in column_runs(img, is_red, 0, w) if r[1] - r[0] > 3]
    white_runs = column_runs(img, is_white, 0, w)
    sym_x = red_runs[0]
    tecno_x = (white_runs[0][0], white_runs[-1][1])
    music_x = (red_runs[1][0], red_runs[-1][1])

    # Symbol on the 512 grid, centred, longest side 448 (xtask rescales anyway).
    sb = bbox(img, is_red, *sym_x)
    sym_paths = trace(img, sb, "red")
    sw, sh = sb[2] - sb[0], sb[3] - sb[1]
    s = 448 / max(sw, sh)
    tx, ty = 256 - sw * s / 2, 256 - sh * s / 2
    glyph = f"""<!-- TecnoMusic symbol (production mark), vectorised from
     branding/source/tecnomusic-logo-original.png by tools/trace-logo.py.
     Do not hand-edit; re-run the script if the source logo changes.
     #FFFFFF is the placeholder fill that xtask swaps per variant. -->
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
  <g fill="#FFFFFF" transform="translate({tx:.3f} {ty:.3f}) scale({s:.6f})">{sym_paths}</g>
</svg>
"""
    (ROOT / "branding/src/glyph-tecno.svg").write_text(glyph)

    tb = bbox(img, is_white, *tecno_x)
    mb = bbox(img, is_red, *music_x)
    x0, y0 = min(tb[0], mb[0]), min(tb[1], mb[1])
    x1, y1 = max(tb[2], mb[2]), max(tb[3], mb[3])

    def placed(box, channel, fill):
        return f'<g fill="{fill}" transform="translate({box[0] - x0} {box[1] - y0})">{trace(img, box, channel)}</g>'

    word = f"""<!-- TecnoMusic wordmark, vectorised from
     branding/source/tecnomusic-logo-original.png by tools/trace-logo.py.
     #TECNO / #MUSIC are placeholder fills that xtask sets per variant. -->
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {x1 - x0} {y1 - y0}" width="{x1 - x0}" height="{y1 - y0}">
  {placed(tb, "white", "#TECNO")}
  {placed(mb, "red", "#MUSIC")}
</svg>
"""
    (ROOT / "branding/src/wordmark.svg").write_text(word)

    # Full logo exactly as supplied: symbol + wordmark in their original layout.
    lx0, ly0 = sb[0], min(sb[1], y0)
    lx1, ly1 = x1, max(sb[3], y1)
    lockup = f"""<!-- TecnoMusic full logo (symbol + wordmark, original layout), vectorised
     from branding/source/tecnomusic-logo-original.png by tools/trace-logo.py.
     #SYMBOL / #TECNO / #MUSIC are placeholder fills that xtask sets per variant. -->
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {lx1 - lx0} {ly1 - ly0}" width="{lx1 - lx0}" height="{ly1 - ly0}">
  <g fill="#SYMBOL" transform="translate({sb[0] - lx0} {sb[1] - ly0})">{sym_paths}</g>
  <g transform="translate({x0 - lx0} {y0 - ly0})">
    {placed(tb, "white", "#TECNO")}
    {placed(mb, "red", "#MUSIC")}
  </g>
</svg>
"""
    (ROOT / "branding/src/lockup.svg").write_text(lockup)
    print(f"symbol {sw}x{sh}px, wordmark {x1 - x0}x{y1 - y0}px -> branding/src/")


if __name__ == "__main__":
    main()
