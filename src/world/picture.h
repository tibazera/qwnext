// A picture that takes the place of a palette texture or skin (texture packs, our own new art).
#pragma once
#include <cstdint>
#include <vector>

namespace qw {

struct Picture {
    uint32_t w = 0, h = 0;
    std::vector<uint8_t> rgba;  // a = how much of the texel shines by itself (a lamp), 0 = only lit
    std::vector<uint8_t> packed;    // the same picture in full, as BC7 with every smaller size; w, h and rgba are then only a small copy
    uint32_t packedW = 0, packedH = 0;
};

}  // namespace qw
