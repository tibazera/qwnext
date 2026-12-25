// The colours of a player's shirt and trousers. 0 to 13 are Quake's, rows of the palette; 14 to 16 ezQuake's; 17 to 34 the ones
// added to unezQuake (same numbers and values there), plain RGB. Two of them travel in one int: top << 8 | bottom.
#pragma once
#include <array>
#include <cstdint>
#include <string>

namespace qw {

inline constexpr int kLastColor = 34;
struct NamedColor { const char* name; uint32_t rgb; };
inline constexpr NamedColor kPlayerColors[kLastColor + 1] = {
    {"White", 0xababab}, {"Brown", 0x6b531f}, {"Lavender", 0x6b6b97}, {"Khaki", 0x4b4b0b}, {"Red", 0x5f0000}, {"Light Brown", 0x835713},
    {"Peach", 0xbf772f}, {"Light Peach", 0xa77b5f}, {"Purple", 0x7f5b6f}, {"Dark Purple", 0x8b4f6b}, {"Tan", 0xa3877b}, {"Green", 0x4f6357},
    {"Yellow", 0xbba70f}, {"Blue", 0x2323bf}, {"Orange", 0xe35b13}, {"Bright Red", 0xff0000}, {"Black", 0x141414},
    {"Lime", 0xbfff00}, {"Neon Green", 0x39ff14}, {"Spring Green", 0x00ff7f}, {"Cyan", 0x00ffff}, {"Sky Blue", 0x00bfff}, {"Azure", 0x007fff},
    {"Violet", 0x9400d3}, {"Magenta", 0xff00ff}, {"Hot Pink", 0xff1493}, {"Coral", 0xff6450}, {"Crimson", 0xdc143c}, {"Gold", 0xffd700},
    {"Teal", 0x008080}, {"Mint", 0x98ff98}, {"Light Violet", 0xc8a2ff}, {"Navy", 0x000080}, {"Pure White", 0xffffff}, {"Silver", 0xc0c0c0}};

inline constexpr int colorPair(int top, int bottom) { return top << 8 | bottom; }
inline constexpr int topOf(int pair) { return pair >> 8 & 255; }
inline constexpr int bottomOf(int pair) { return pair & 255; }

// One of a colour's 16 shades, 0 the darkest. Quake's come from its palette, whose rows 8 to 13 run from light to dark.
inline std::array<uint8_t, 3> colorShade(int color, int i, const uint8_t* palette) {
    std::array<uint8_t, 3> c;
    const uint8_t* row = palette + (color * 16 + (color < 8 ? i : 15 - i)) * 3;
    for (int k = 0; k < 3; k++) c[k] = color < 14 ? row[k] : static_cast<uint8_t>((kPlayerColors[color].rgb >> (16 - 8 * k) & 255) * (i + 1) / 16);
    return c;
}

}  // namespace qw
