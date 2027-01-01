// QuakeWorld text bytes to plain ASCII. The QW charset puts "red" copies of every glyph at 0x80-0xff and specials
// (brackets, gold digits, bar pieces) below 0x20; names and hostnames use them freely. Raw, they are not UTF-8 and
// the UI draws garbage (the "/ grue" bug), so every name or server string passes through here before the UI.
#pragma once
#include <string>
#include <string_view>

namespace qw {

inline std::string qwReadable(std::string_view s) {
    static const char low[33] = ".____._______>..[]0123456789.<=>";  // 0x00-0x1f, the usual "readable" table
    std::string o;
    o.reserve(s.size());
    for (unsigned char c : s) {
        if (c == 10 || c == 13) continue;  // raw line breaks only: 0x8a/0x8d are glyphs
        c &= 0x7f;
        if (c < 32) {
            o += low[c];
        } else if (c < 127) o += static_cast<char>(c);
    }
    return o;
}

// The same text for a charset, which has every glyph: those that are not ASCII go as U+E000 + byte (the charset font draws them).
inline std::string qwGlyphs(std::string_view s) {
    std::string o;
    for (unsigned char c : s) {
        if (c == 10 || c == 13) continue;
        if (c >= 32 && c < 127) o += static_cast<char>(c);
        else { o += '\xEE'; o += static_cast<char>(0x80 | c >> 6); o += static_cast<char>(0x80 | (c & 63)); }
    }
    return o;
}

// A player's name without the colour codes some write in it (&cRGB, &r), in the bytes it came in. Only codes: "unnamed".
inline std::string plainName(std::string_view s) {
    const auto at = [&](size_t i) { return i < s.size() ? static_cast<char>(s[i] & 0x7f) : '\0'; };
    const auto hex = [&](size_t i) { const char c = at(i); return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'); };
    std::string o;
    for (size_t i = 0; i < s.size(); ++i) {
        if (at(i) == '&' && at(i + 1) == 'c' && hex(i + 2) && hex(i + 3) && hex(i + 4)) i += 4;
        else if (at(i) == '&' && at(i + 1) == 'r') ++i;
        else o += s[i];
    }
    return o.empty() && !s.empty() ? "unnamed" : o;
}

}  // namespace qw
