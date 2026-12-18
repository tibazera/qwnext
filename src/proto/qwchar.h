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

}  // namespace qw
