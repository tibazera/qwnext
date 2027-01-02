#include <bit>
#include <cstdio>
#include "render/fsr2/port.h"
#include "render/fsr2/ffx_fsr2.cpp"
#include "render/fsr2/ffx_assert.cpp"

int main() {
    for (int scale : {0, 25, 33, 50, 67, 75, 99, 100, 151, 200, 250}) {
        const auto size = [&](int n) { return std::max(1, n * std::clamp(scale, 25, 200) / 100); };
        for (int w : {1, 63, 1280, 1921}) {
            std::printf("%d %d\n", size(w), size(719));
            if (size(w) > w) continue;
            int phases = ffxFsr2GetJitterPhaseCount(size(w), w);
            for (int i = 0; i < 260; ++i) {
                float x, y;
                if (ffxFsr2GetJitterOffset(&x, &y, i, phases) != FFX_OK) return 1;
                std::printf("%08x %08x\n", std::bit_cast<unsigned>(x), std::bit_cast<unsigned>(y));
            }
        }
    }
}
