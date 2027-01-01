// Reads JSON that came from outside: limited depth, and nothing at all when any of it is not as it should be.
#pragma once
#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace qw {

struct Json {
    enum Kind { Null, Bool, Number, Text, List, Object } kind = Null;
    double number = 0;
    std::string text;  // UTF-8
    std::vector<Json> items;
    std::vector<std::string> keys;  // of an object, one for each item

    const Json& operator[](const char* key) const {
        static const Json none;
        for (size_t i = 0; i < keys.size(); ++i) if (keys[i] == key) return items[i];
        return none;
    }
    std::string str() const { return kind == Text ? text : ""; }
    int num() const { return kind == Number && std::abs(number) < 1e9 ? static_cast<int>(std::lround(number)) : 0; }
    bool yes() const { return kind == Bool && number != 0; }
};

class JsonReader {
public:
    explicit JsonReader(const std::string& s) : s_(s) {}
    std::optional<Json> whole() {
        Json j;
        if (!value(j, 0)) return std::nullopt;
        space();
        return at_ == s_.size() ? std::optional<Json>(std::move(j)) : std::nullopt;
    }
private:
    void space() { while (at_ < s_.size() && (s_[at_] == ' ' || s_[at_] == '\n' || s_[at_] == '\r' || s_[at_] == '\t')) ++at_; }
    bool take(char c) { space(); return at_ < s_.size() && s_[at_] == c ? ++at_, true : false; }
    bool word(const char* w) { const std::string_view v(w); return s_.compare(at_, v.size(), v) == 0 ? at_ += v.size(), true : false; }
    bool unit(unsigned& out) {  // the four digits of a \u
        if (at_ + 4 > s_.size()) return false;
        out = 0;
        for (int i = 0; i < 4; ++i) {
            const char c = s_[at_++];
            const int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
            if (d < 0) return false;
            out = out * 16 + static_cast<unsigned>(d);
        }
        return true;
    }
    static void put(std::string& o, unsigned c) {
        if (c < 0x80) o += static_cast<char>(c);
        else if (c < 0x800) o += static_cast<char>(0xC0 | c >> 6), o += static_cast<char>(0x80 | (c & 63));
        else if (c < 0x10000) o += static_cast<char>(0xE0 | c >> 12), o += static_cast<char>(0x80 | (c >> 6 & 63)), o += static_cast<char>(0x80 | (c & 63));
        else o += static_cast<char>(0xF0 | c >> 18), o += static_cast<char>(0x80 | (c >> 12 & 63)), o += static_cast<char>(0x80 | (c >> 6 & 63)), o += static_cast<char>(0x80 | (c & 63));
    }
    bool string(std::string& out) {
        if (!take('"')) return false;
        while (at_ < s_.size()) {
            const char c = s_[at_++];
            if (c == '"') return true;
            if (c != '\\') { out += c; continue; }
            if (at_ >= s_.size()) return false;
            const char e = s_[at_++];
            if (e == 'u') {
                unsigned a = 0, b = 0;
                if (!unit(a)) return false;
                if (a >= 0xD800 && a < 0xDC00 && word("\\u")) {
                    if (!unit(b)) return false;
                    a = b >= 0xDC00 && b < 0xE000 ? 0x10000 + ((a - 0xD800) << 10) + (b - 0xDC00) : '?';
                }
                put(out, a >= 0xD800 && a < 0xE000 ? '?' : a);
            } else out += e == 'n' || e == 't' || e == 'r' || e == 'b' || e == 'f' ? ' ' : e;
        }
        return false;
    }
    bool value(Json& j, int depth) {
        if (depth > 24) return false;
        space();
        if (at_ >= s_.size()) return false;
        const char c = s_[at_];
        if (c == '"') return j.kind = Json::Text, string(j.text);
        if (c == '{' || c == '[') {
            const bool object = c == '{';
            const char end = object ? '}' : ']';
            j.kind = object ? Json::Object : Json::List;
            ++at_;
            if (take(end)) return true;
            do {
                if (object) {
                    j.keys.emplace_back();
                    if (!string(j.keys.back()) || !take(':')) return false;
                }
                j.items.emplace_back();
                if (!value(j.items.back(), depth + 1)) return false;
            } while (take(','));
            return take(end);
        }
        if (word("null")) return true;
        if (word("true")) return j.kind = Json::Bool, j.number = 1, true;
        if (word("false")) return j.kind = Json::Bool, true;
        const size_t end = std::min(s_.find_first_not_of("+-.0123456789eE", at_), s_.size());
        if (end == at_ || end - at_ > 40) return false;
        const std::string digits = s_.substr(at_, end - at_);
        char* stop = nullptr;
        j.number = std::strtod(digits.c_str(), &stop);
        at_ = end;
        return j.kind = Json::Number, *stop == '\0' && std::isfinite(j.number);
    }
    const std::string& s_;
    size_t at_ = 0;
};

inline std::optional<Json> readJson(const std::string& s) { return JsonReader(s).whole(); }

// A text between quotes, to send.
inline std::string jsonText(const std::string& s) {
    std::string o = "\"";
    for (const char c : s) {
        if (c == '"' || c == '\\') o += '\\', o += c;
        else if (static_cast<unsigned char>(c) < 0x20) o += ' ';
        else o += c;
    }
    return o + '"';
}

}  // namespace qw
