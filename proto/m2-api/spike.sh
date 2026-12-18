#!/bin/sh
set -eu

src=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
out="$HOME/m2-api"
mkdir -p "$out"
cd "$out"

glslangValidator --target-env vulkan1.3 -V "$src/spike.vert" -o spike.vert.spv >/dev/null
glslangValidator --target-env vulkan1.3 -V "$src/spike.frag" -o spike.frag.spv >/dev/null
c++ -std=c++20 -O1 -Wall -Wextra -Wno-missing-field-initializers "$src/spike.cpp" -o spike -lvulkan

export VK_LOADER_LAYERS_ENABLE='*validation*'
export VK_KHRONOS_VALIDATION_VALIDATE_SYNC=1

# Require the exact diagnostics for the two paths so validation or other
# unexpected output fails even if it came from outside our messenger.
status=0
./spike >spike.log 2>&1 || status=$?
cat spike.log
if [ "$status" -ne 0 ] || [ "$(cat spike.log)" != 'Rendered 3 frames to spike.ppm (validation clean)' ]; then
    echo "SPIKE: FAIL (render log in $out/spike.log)" >&2
    exit 1
fi

python3 - <<'PY'
from pathlib import Path

data = Path("spike.ppm").read_bytes()
header = b"P6\n256 256\n255\n"
if not data.startswith(header) or len(data) != len(header) + 256 * 256 * 3:
    raise SystemExit("SPIKE: FAIL (invalid PPM header or size)")

def check(label, x, y, expected):
    offset = len(header) + (y * 256 + x) * 3
    actual = tuple(data[offset:offset + 3])
    if any(abs(a - e) > 1 for a, e in zip(actual, expected)):
        raise SystemExit(f"SPIKE: FAIL ({label} at {x},{y}: got {actual}, expected {expected})")

check("clear", 0, 0, (0, 0, 0))
check("depth winner", 104, 76, (108, 54, 27))
check("checker variation", 92, 76, (48, 24, 12))
check("lightmap gradient", 128, 76, (133, 66, 33))
check("last pose arrived", 156, 76, (157, 78, 39))
check("earlier pose moved away", 64, 76, (24, 48, 96))
print("Pixels: PASS (depth, checker, lightmap, final pose)")
PY

status=0
./spike --fail-init >spike-fail-init.log 2>&1 || status=$?
cat spike-fail-init.log
if [ "$status" -ne 2 ] || [ "$(cat spike-fail-init.log)" != 'Provoked initialization failure (validation clean)' ]; then
    echo "SPIKE: FAIL (initialization failure log in $out/spike-fail-init.log)" >&2
    exit 1
fi

echo 'SPIKE: PASS'
