// A picture that takes the place of a palette texture or skin (texture packs, our own new art).
#pragma once
#include <cstdint>
#include <vector>

namespace qw {

struct Picture {
    uint32_t w = 0, h = 0;
    std::vector<uint8_t> rgba;  // a = how much of the texel shines by itself (a lamp), 0 = only lit
};

}  // namespace qw
