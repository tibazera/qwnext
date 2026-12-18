"""Check the binary PPM written by qwnext-view."""

import argparse
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ppm", type=Path)
    parser.add_argument("width", type=int)
    parser.add_argument("height", type=int)
    args = parser.parse_args()
    if args.width <= 0 or args.height <= 0:
        parser.error("width and height must be positive")

    width, height = args.width, args.height
    expected_header = f"P6\n{width} {height}\n255\n".encode("ascii")
    with args.ppm.open("rb") as ppm:
        if ppm.read(len(expected_header)) != expected_header:
            raise SystemExit(f"ppm: expected a {width}x{height} P6 image with maxval 255")
        pixels = ppm.read()
    if len(pixels) != 3 * width * height:
        raise SystemExit(f"ppm: expected {3 * width * height} RGB bytes, got {len(pixels)}")
    if not any(pixels):
        raise SystemExit("ppm: all pixels are black")
    colours = set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
    if len(colours) < 4:
        raise SystemExit(f"ppm: expected at least 4 distinct colours, got {len(colours)}")
    print(f"ppm: {width}x{height}, {len(colours)} distinct colours")


if __name__ == "__main__":
    main()
