// Byte-level reader and writer for QuakeWorld messages (little-endian).
#pragma once
#include <cstdint>
#include <cstring>
#include <stdexcept>
#include <string>
#include <vector>

namespace qw {

struct BadRead : std::runtime_error {
    using std::runtime_error::runtime_error;
};

class MsgReader {
public:
    MsgReader(const uint8_t* data, size_t size) : d_(data), n_(size) {}

    size_t pos() const { return p_; }
    size_t size() const { return n_; }
    bool eof() const { return p_ >= n_; }
    const uint8_t* data() const { return d_; }

    int coordSize = 2;  // 4 with FTE_PEXT_FLOATCOORDS
    int angleSize = 1;  // 2 with FTE_PEXT_FLOATCOORDS

    uint8_t u8() { need(1); return d_[p_++]; }
    int8_t s8() { return static_cast<int8_t>(u8()); }
    int16_t s16() { need(2); int16_t v = static_cast<int16_t>(d_[p_] | d_[p_ + 1] << 8); p_ += 2; return v; }
    uint16_t u16() { return static_cast<uint16_t>(s16()); }
    int32_t s32() {
        need(4);
        uint32_t v = d_[p_] | d_[p_ + 1] << 8 | d_[p_ + 2] << 16 | static_cast<uint32_t>(d_[p_ + 3]) << 24;
        p_ += 4;
        return static_cast<int32_t>(v);
    }
    float f32() { int32_t i = s32(); float f; std::memcpy(&f, &i, 4); return f; }

    // Stops at NUL or end of buffer; drops 0xFF like ezQuake.
    std::string str() {
        std::string s;
        while (p_ < n_) {
            uint8_t c = d_[p_++];
            if (c == 0) return s;
            if (c != 0xFF) s.push_back(static_cast<char>(c));
        }
        throw BadRead("string without terminator");
    }
    float coord() { return coordSize == 4 ? f32() : s16() * (1.0f / 8); }
    float floatCoord() { return f32(); }
    float angle() { return angleSize == 2 ? angle16() : s8() * (360.0f / 256); }
    float angle16() { return s16() * (360.0f / 65536); }
    void skip(size_t k) { need(k); p_ += k; }
    void seek(size_t p) { if (p > n_) throw BadRead("seek past end"); p_ = p; }

private:
    void need(size_t k) {
        if (n_ - p_ < k || p_ > n_) throw BadRead("read past end of message");
    }
    const uint8_t* d_;
    size_t n_;
    size_t p_ = 0;
};

class MsgWriter {
public:
    std::vector<uint8_t> buf;

    void u8(uint8_t v) { buf.push_back(v); }
    void s16(int16_t v) { u8(static_cast<uint8_t>(v)); u8(static_cast<uint8_t>(v >> 8)); }
    void s32(int32_t v) {
        for (int i = 0; i < 4; ++i) u8(static_cast<uint8_t>(static_cast<uint32_t>(v) >> (8 * i)));
    }
    void f32(float f) { int32_t i; std::memcpy(&i, &f, 4); s32(i); }
    void str(const std::string& s) { buf.insert(buf.end(), s.begin(), s.end()); u8(0); }
    void raw(const void* p, size_t k) { auto b = static_cast<const uint8_t*>(p); buf.insert(buf.end(), b, b + k); }
    size_t size() const { return buf.size(); }
    void clear() { buf.clear(); }
};

}  // namespace qw
