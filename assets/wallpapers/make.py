#!/usr/bin/python3
"""Draws the wallpapers of Winux: ridges in the mist, whose valleys hint at a W.

Usage: make.py [folder] [width] [height]. Needs numpy and Pillow. The same numbers always give the same picture.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image

THEMES = {
    # Sky from top to horizon, glow, far ridge, near ridge, how bright the stars are.
    "winux-dawn": ([(16, 28, 66), (52, 70, 130), (150, 116, 160), (250, 170, 140)], (255, 214, 170), (176, 130, 160), (10, 22, 48), 0.35),
    "winux-night": ([(5, 9, 24), (10, 22, 52), (18, 48, 88), (36, 92, 128)], (120, 200, 220), (30, 76, 110), (3, 8, 20), 0.9),
}
RIDGES = 7


def noise(x, seed, octaves):
    """Rolling hills: waves of ever shorter length and height."""
    random = np.random.default_rng(seed)
    total = np.zeros_like(x)
    for octave in range(octaves):
        phase, stretch = random.uniform(0, 2 * np.pi), random.uniform(0.85, 1.15)
        total += np.sin(x * 2 * np.pi * 1.3 * 2.0**octave * stretch + phase) / 2.1**octave
    return total


def draw(width, height, theme):
    sky, glow, far, near, stars = theme
    sky, glow, far, near = (np.array(it, float) for it in (sky, glow, far, near))
    x = np.linspace(0, 1, width)[None, :]
    y = np.linspace(0, 1, height)[:, None]
    ratio = width / height

    horizon = 0.62
    picture = np.stack([np.interp(y[:, 0] / horizon, np.linspace(0, 1, len(sky)), sky[:, c]) for c in range(3)], -1)
    picture = np.repeat(picture[:, None, :], width, 1)

    random = np.random.default_rng(11)
    for _ in range(260):
        sx, sy = random.uniform(0, 1), random.uniform(0, 0.42) ** 1.15
        size = random.uniform(0.5, 1.25) * height / 1600
        light = stars * random.uniform(0.25, 1) * (1 - sy / 0.45)
        px, py, reach = int(sx * width), int(sy * height), int(size * 4) + 2
        rows, columns = slice(max(py - reach, 0), py + reach), slice(max(px - reach, 0), px + reach)
        ys, xs = np.mgrid[rows.start:min(rows.stop, height), columns.start:min(columns.stop, width)]
        spot = np.exp(-((xs - sx * width) ** 2 + (ys - sy * height) ** 2) / (2 * size**2)) * light
        picture[rows, columns] += (255 - picture[rows, columns]) * spot[..., None]

    # The light behind the middle peak.
    distance = np.hypot((x - 0.5) * ratio, (y - 0.565) * 1.25)
    for reach, strength in ((0.44, 0.6), (0.18, 0.5)):
        shine = np.exp(-((distance / reach) ** 2)) * strength
        picture += (glow - picture) * shine[..., None]

    line = x[0]
    for index in range(RIDGES):
        depth = index / (RIDGES - 1)
        # Two valleys and a peak between them, clearer in the distance.
        w = np.cos((line - 0.5) * 2 * np.pi * 2.05) * np.exp(-(((line - 0.5) / 0.42) ** 2))
        edge = 0.60 + 0.36 * depth**1.15 - 0.085 * (1 - depth) ** 0.8 * w
        edge -= (0.016 + 0.022 * depth) * noise(line * ratio / 1.6, 40 + index, 6)
        below = (y - edge[None, :]) * height
        cover = np.clip(below + 0.5, 0, 1)
        color = far + (near - far) * depth**0.8
        # Mist gathers at the foot of each ridge, lit from the middle.
        mist = np.clip(below / height / 0.2, 0, 1) ** 1.3 * (1 - depth) * 0.6
        lit = np.exp(-(((x - 0.5) / 0.33) ** 2)) * (1 - depth) * 0.3
        shade = color + (glow - color) * (mist * 0.55 + lit * np.exp(-np.clip(below / height, 0, 1) / 0.05))[..., None]
        picture += (shade - picture) * cover[..., None]

    # A little darker at the corners, and grain so that the sky shows no steps.
    corner = np.hypot((x - 0.5) * 1.1, (y - 0.5) * 0.9)
    picture *= (1 - 0.38 * np.clip(corner - 0.35, 0, 1))[..., None]
    picture += np.random.default_rng(5).triangular(-1.1, 0, 1.1, (height, width, 1))
    return Image.fromarray(np.clip(picture + 0.5, 0, 255).astype(np.uint8))


if __name__ == "__main__":
    folder = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).parent)
    width, height = (int(it) for it in sys.argv[2:4]) if len(sys.argv) > 3 else (3840, 2400)
    for name, theme in THEMES.items():
        draw(width, height, theme).save(folder / f"{name}.jpg", quality=93, subsampling=0)
