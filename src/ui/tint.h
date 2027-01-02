// The color of the menu (menu_color). The documents are written in the blue of our logo; as a file is
// loaded, that blue and its darker and lighter shades become those of the color chosen.
#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdlib>
#include <cstdio>
#include <string>
#include <string_view>

namespace qw {

inline constexpr int kMenuBlue = 0x0070f0;

namespace tint {
struct Hls { float h, l, s; };  // degrees, 0..1, 0..1
inline Hls hls(int rgb) {
    const float r = static_cast<float>(rgb >> 16 & 255) / 255, g = static_cast<float>(rgb >> 8 & 255) / 255, b = static_cast<float>(rgb & 255) / 255;
    const float hi = std::max({r, g, b}), lo = std::min({r, g, b}), d = hi - lo, l = (hi + lo) / 2;
    if (d <= 0) return {0, l, 0};
    const float h = hi == r ? (g - b) / d : hi == g ? 2 + (b - r) / d : 4 + (r - g) / d;
    return {std::fmod(h * 60 + 360, 360.0f), l, d / (1 - std::fabs(2 * l - 1))};
}
inline int rgb(Hls c) {
    const float a = c.s * std::min(c.l, 1 - c.l);
    int out = 0;
    for (const float n : {0.0f, 8.0f, 4.0f}) {
        const float k = std::fmod(n + c.h / 30, 12.0f);
        out = out << 8 | static_cast<int>(std::lround(std::clamp(c.l - a * std::max(-1.0f, std::min({k - 3, 9 - k, 1.0f})), 0.0f, 1.0f) * 255));
    }
    return out;
}
}  // namespace tint

// Dark words on the color, white ones do not stand out enough.
inline bool darkWordsOn(int color) {
    const auto part = [&](int shift) { const float v = static_cast<float>(color >> shift & 255) / 255; return v <= 0.04f ? v / 12.92f : std::pow((v + 0.055f) / 1.055f, 2.4f); };
    return 0.2126f * part(16) + 0.7152f * part(8) + 0.0722f * part(0) > 0.3f;
}

// A document or a style sheet, in the color. #fffffe there is the color of words written on the accent.
inline std::string tinted(std::string text, int color) {
    if (color == kMenuBlue) return text;
    const tint::Hls from = tint::hls(kMenuBlue), to = tint::hls(color);
    const bool dark = darkWordsOn(color);
    const auto hex = [](char c) { return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'); };
    for (size_t at = 0; (at = text.find('#', at)) != std::string::npos; at++) {
        size_t n = 0;
        while (at + 1 + n < text.size() && hex(text[at + 1 + n])) n++;
        if (n != 6 && n != 8) continue;
        const int was = static_cast<int>(std::strtol(text.substr(at + 1, 6).c_str(), nullptr, 16));
        int now = was;
        if (was == 0xfffffe) now = dark ? 0x0a0c10 : 0xffffff;
        else if (was != 0x4aa3ff && was != 0x4a9cff && was != 0x4a8cff && was != 0x6fc3ff) {  // those mean something: a team, an item
            tint::Hls c = tint::hls(was);
            if (c.h < 205 || c.h > 227 || c.s < 0.6f) continue;
            c.h = std::fmod(c.h - from.h + to.h + 360, 360.0f), c.s = std::min(1.0f, c.s * to.s / from.s);
            if (c.l > from.l) c.l = 1 - (1 - c.l) * (1 - to.l) / (1 - from.l);
            else if (dark && c.l > 0.2f) c.l = to.l - (from.l - c.l) * 0.35f;  // a surface with dark words on it stays light
            else c.l *= to.l / from.l;
            now = tint::rgb(c);
        }
        char b[8];
        std::snprintf(b, sizeof b, "%06x", now & 0xffffff);
        text.replace(at + 1, 6, b);
    }
    return text;
}

// A style sheet with its letters made larger or smaller (menu_textsize, a percentage). The small ones change in full and the
// titles, large already, hardly at all, so that everything keeps its place.
inline std::string sized(std::string text, int percent) {
    if (percent == 100) return text;
    static const std::string kWord = "font-size:";
    for (size_t at = 0; (at = text.find(kWord, at)) != std::string::npos;) {
        at += kWord.size();
        char* end = nullptr;
        const char* from = text.c_str() + at;
        const float was = std::strtof(from, &end);
        if (end == from || std::string_view(end).substr(0, 2) != "dp") continue;
        const float share = std::clamp((26 - was) / 10, 0.0f, 1.0f);
        char b[24];
        std::snprintf(b, sizeof b, " %.1f", static_cast<double>(was * (1 + (static_cast<float>(percent) / 100 - 1) * share)));
        text.replace(at, static_cast<size_t>(end - from), b);
    }
    return text;
}

}  // namespace qw
