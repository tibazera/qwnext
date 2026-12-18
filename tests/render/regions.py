"""Compare two 8-bit binary PPMs over named JSON regions, optionally checking absolute RGB means."""

import argparse
import json
from pathlib import Path
import re


def read_ppm(path):
    data = path.read_bytes()
    gap = rb"(?:\s|#[^\r\n]*[\r\n])+"
    header = re.match(rb"P6" + gap + rb"(\d+)" + gap + rb"(\d+)" + gap + rb"255\s", data)
    if not header:
        raise ValueError(f"{path}: expected P6 with maxval 255")
    width, height = map(int, header.groups())
    start = header.end()
    size = 3 * width * height
    if data[start - 1:start + 1] == b"\r\n" and len(data) - start == size + 1:
        start += 1
    if not width or not height or len(data) - start != size:
        raise ValueError(f"{path}: invalid dimensions or RGB payload length")
    return width, height, memoryview(data)[start:]


def check_mean_rgb(label, image, rect, expected):
    width, height, pixels = image
    x, y, w, h = rect
    if x < 0 or y < 0 or w <= 0 or h <= 0 or x + w > width or y + h > height:
        raise ValueError(f"{label}: region must be nonempty and inside the image")
    totals = [0, 0, 0]
    for row in range(y, y + h):
        start = 3 * (row * width + x)
        for channel in range(3):
            totals[channel] += sum(pixels[start + channel:start + 3 * w:3])
    mean = tuple(total / (w * h) for total in totals)
    passed = all(abs(actual - target) <= 3 for actual, target in zip(mean, expected, strict=True))
    values = ", ".join(f"{value:.2f}" for value in mean)
    print(f"{label}: {'PASS' if passed else 'FAIL'} (mean RGB [{values}]; expected {expected} +/-3 per channel)")
    return passed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("actual", type=Path)
    parser.add_argument("regions", type=Path, help="path to the JSON region definitions")
    parser.add_argument("--scene", help="scene key in expected_stats.json for absolute RGB checks")
    args = parser.parse_args()

    try:
        width, height, ref = read_ppm(args.reference)
        actual_width, actual_height, actual = read_ppm(args.actual)
        if (width, height) != (actual_width, actual_height):
            raise ValueError("image dimensions differ")
        regions = json.loads(args.regions.read_text(encoding="utf-8"))
        if args.scene:
            regions = regions[args.scene]
        if not isinstance(regions, dict) or not regions:
            raise ValueError("expected a nonempty JSON object of named regions")

        failed = False
        for name, region in regions.items():
            rect = region["rect"] if args.scene else region
            if not isinstance(rect, list) or len(rect) != 4 or any(type(v) is not int for v in rect):
                raise ValueError(f"{name}: expected [x, y, width, height] as integers")
            x, y, w, h = rect
            if x < 0 or y < 0 or w <= 0 or h <= 0 or x + w > width or y + h > height:
                raise ValueError(f"{name}: region must be nonempty and inside the image")
            good = 0
            for row in range(y, y + h):
                start = 3 * (row * width + x)
                for i in range(start, start + 3 * w, 3):
                    good += all(abs(ref[i + channel] - actual[i + channel]) <= 2 for channel in range(3))
            total = w * h
            passed = good * 200 >= total * 199
            failed |= not passed
            print(f"{name}: {'PASS' if passed else 'FAIL'} ({good}/{total} pixels within RGB tolerance)")
            if args.scene:
                failed |= not check_mean_rgb(f"{args.reference.stem} {name}", (width, height, ref),
                                             rect, region["mean_rgb"])
                failed |= not check_mean_rgb(f"{args.actual.stem} {name}", (width, height, actual),
                                             rect, region["mean_rgb"])
    except (KeyError, OSError, ValueError) as error:
        parser.exit(2, f"regions: {error}\n")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
