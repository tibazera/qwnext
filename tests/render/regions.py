"""Compare named RGB regions using the D6 pixel tolerance."""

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


def crop_rgb(label, image, rect):
    width, height, pixels = image
    if not isinstance(rect, (list, tuple)) or len(rect) != 4 or any(type(v) is not int for v in rect):
        raise ValueError(f"{label}: expected [x, y, width, height] as integers")
    x, y, w, h = rect
    if x < 0 or y < 0 or w <= 0 or h <= 0 or x + w > width or y + h > height:
        raise ValueError(f"{label}: region must be nonempty and inside the image")
    start = 3 * (y * width + x)
    stride = 3 * width
    return b"".join(pixels[row:row + 3 * w] for row in range(start, start + h * stride, stride))


def check_tolerance(label, reference, actual):
    if len(reference) != len(actual):
        raise ValueError(f"{label}: reference has {len(reference)} RGB bytes, expected {len(actual)}")
    total = len(actual) // 3
    good = sum(all(abs(reference[i + channel] - actual[i + channel]) <= 2 for channel in range(3))
               for i in range(0, len(actual), 3))
    passed = good * 200 >= total * 199
    print(f"{label}: {'PASS' if passed else 'FAIL'} ({good}/{total} pixels within RGB tolerance)")
    return passed


def check_reference_crop(scene, name, image, rect, bless=False, *, capture=None):
    label = f"{capture or scene} {name}"
    actual = crop_rgb(label, image, rect)
    path = Path(__file__).with_name("refs") / f"{scene}-{name}.rgb"
    if bless:
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(actual)
        print(f"{label}: wrote {path.name} ({len(actual)} RGB bytes)")
        return True
    return check_tolerance(f"{label} vs {path.name}", path.read_bytes(), actual)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("actual", type=Path)
    parser.add_argument("regions", type=Path, help="path to the JSON region definitions")
    parser.add_argument("--scene", help="scene key for comparing both PPMs with shared reference crops")
    parser.add_argument("--bless", action="store_true", help="write reference crops from the first PPM")
    args = parser.parse_args()
    if args.bless and not args.scene:
        parser.error("--bless requires --scene")

    try:
        reference = read_ppm(args.reference)
        actual = read_ppm(args.actual)
        if reference[:2] != actual[:2]:
            raise ValueError("image dimensions differ")
        regions = json.loads(args.regions.read_text(encoding="utf-8"))
        if args.scene:
            regions = regions[args.scene]
        if not isinstance(regions, dict) or not regions:
            raise ValueError("expected a nonempty JSON object of named regions")

        failed = False
        for name, rect in regions.items():
            failed |= not check_tolerance(name, crop_rgb(name, reference, rect), crop_rgb(name, actual, rect))

        if args.scene and not (args.bless and failed):
            for name, rect in regions.items():
                failed |= not check_reference_crop(args.scene, name, reference, rect, args.bless,
                                                   capture=args.reference.stem)
                failed |= not check_reference_crop(args.scene, name, actual, rect, capture=args.actual.stem)
    except (KeyError, OSError, ValueError) as error:
        parser.exit(2, f"regions: {error}\n")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
