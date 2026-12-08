#!/usr/bin/env python3
"""Accent colors taken from the wallpaper itself, for set-wallpaper.sh.

Usage: wallpaper-accents.py <out.json> <hex>...
  <hex>...: matugen's source colors of the image, most dominant first.
Prints the index of the source color to give matugen, and writes <out.json>,
which matugen imports (--import-json) so every template can use it:
  {{accents.fill.hex}}, {{accents.on_fill.hex_stripped}}, ...

Why: Material's dark schemes put every accent at tone 80 with low chroma, so
a vivid wallpaper (crimson, orange) turns into a washed-out pastel and its
second color (e.g. cyan next to red) is never used. These accents keep the
image's own hue and chroma, worked out in OKLCH (perceptual lightness, chroma
and hue), and only move the lightness as much as legibility needs:

  fill            the source color as in the image, lightness kept within
                  FILL_L (dark images get a visible fill, very light ones do
                  not glare), and nudged until on_fill reads on it (4.5:1).
  on_fill         text and icons on `fill`: near-black or near-white with a
                  touch of the hue, whichever contrasts more.
  text            the same hue at TEXT_L, as much chroma as the image has
                  (up to MAX_C): icons and text on the dark surfaces.
  secondary_fill  the image's next color with real chroma and a different
  secondary_text  hue (SECOND_*); without one, a nearby hue of the source,
                  softer. Fill and text variants as above.
"""
import json, math, sys

# Below this RGB chroma (max - min, 0-255) the dominant color counts as gray:
# a dark wallpaper's background usually is, and its hue is noise. Then the
# most colorful source color is used instead.
GRAY_CHROMA = 16
FILL_L = (0.62, 0.80)
TEXT_L = 0.80
MAX_C = 0.20
ON_FILL_CONTRAST = 4.5
# A second color must have at least this chroma and differ this much in hue.
SECOND_MIN_C = 0.08
SECOND_MIN_HUE = 45
# Fallback second color: this many degrees away, with this share of chroma.
FALLBACK_HUE_SHIFT = 25
FALLBACK_CHROMA = 0.6


def hex_to_rgb(value):
    return tuple(int(value[i:i + 2], 16) / 255 for i in (1, 3, 5))


def to_linear(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def to_gamma(c):
    return 12.92 * c if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055


def hex_to_oklch(value):
    r, g, b = (to_linear(c) for c in hex_to_rgb(value))
    l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b
    m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b
    s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b
    l, m, s = (math.copysign(abs(v) ** (1 / 3), v) for v in (l, m, s))
    L = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s
    A = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s
    B = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
    return L, math.hypot(A, B), math.degrees(math.atan2(B, A)) % 360


def oklch_to_linear(L, C, H):
    a, b = C * math.cos(math.radians(H)), C * math.sin(math.radians(H))
    l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3
    m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3
    s = (L - 0.0894841775 * a - 1.2914855480 * b) ** 3
    return (4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s)


def in_gamut(rgb):
    return all(-0.0001 <= c <= 1.0001 for c in rgb)


def oklch_to_hex(L, C, H):
    """Same lightness and hue; chroma lowered until the color fits in sRGB."""
    if not in_gamut(oklch_to_linear(L, C, H)):
        low, high = 0.0, C
        for _ in range(32):
            mid = (low + high) / 2
            if in_gamut(oklch_to_linear(L, mid, H)):
                low = mid
            else:
                high = mid
        C = low
    rgb = oklch_to_linear(L, C, H)
    return "#" + "".join("%02x" % round(min(max(to_gamma(min(max(c, 0), 1)), 0), 1) * 255) for c in rgb)


def luminance(value):
    r, g, b = (to_linear(c) for c in hex_to_rgb(value))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    high, low = sorted((luminance(a), luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def hue_distance(a, b):
    d = abs(a - b) % 360
    return min(d, 360 - d)


def rgb_chroma(value):
    channels = [int(value[i:i + 2], 16) for i in (1, 3, 5)]
    return max(channels) - min(channels)


def fill_pair(L, C, H):
    """(fill, on_fill): the color as in the image, readable text on it."""
    L = min(max(L, FILL_L[0]), FILL_L[1])
    C = min(C, MAX_C * 1.3)
    dark = oklch_to_hex(0.22, min(C, 0.06), H)
    light = oklch_to_hex(0.97, min(C, 0.02), H)
    fill = oklch_to_hex(L, C, H)
    # Lighter fills take dark text; step toward more contrast if needed.
    for _ in range(20):
        on = dark if contrast(fill, dark) >= contrast(fill, light) else light
        if contrast(fill, on) >= ON_FILL_CONTRAST:
            break
        L = L + 0.02 if on == dark else L - 0.02
        fill = oklch_to_hex(L, C, H)
    return fill, on


def text_color(C, H):
    return oklch_to_hex(TEXT_L, min(C, MAX_C), H)


def color(value):
    return {"hex": value, "hex_stripped": value[1:]}


def main():
    if len(sys.argv) < 3:
        sys.exit("usage: wallpaper-accents.py <out.json> <hex>...")
    out, sources = sys.argv[1], [s.lower() for s in sys.argv[2:]]

    index = 0
    if rgb_chroma(sources[0]) < GRAY_CHROMA:
        index = max(range(len(sources)), key=lambda i: rgb_chroma(sources[i]))
    L, C, H = hex_to_oklch(sources[index])

    second = None
    for i, other in enumerate(sources):
        if i == index:
            continue
        L2, C2, H2 = hex_to_oklch(other)
        if C2 >= SECOND_MIN_C and hue_distance(H, H2) >= SECOND_MIN_HUE:
            second = (L2, C2, H2)
            break
    if second is None:
        second = (L, C * FALLBACK_CHROMA, (H + FALLBACK_HUE_SHIFT) % 360)

    fill, on_fill = fill_pair(L, C, H)
    secondary_fill, on_secondary_fill = fill_pair(*second)
    accents = {
        "source": color(sources[index]),
        "fill": color(fill),
        "on_fill": color(on_fill),
        "text": color(text_color(C, H)),
        "secondary_fill": color(secondary_fill),
        "on_secondary_fill": color(on_secondary_fill),
        "secondary_text": color(text_color(second[1], second[2])),
    }
    with open(out, "w") as f:
        json.dump({"accents": accents}, f, indent=2)
    print(index)


if __name__ == "__main__":
    main()
