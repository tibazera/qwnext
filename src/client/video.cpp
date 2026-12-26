#include "client/video.h"

#include <algorithm>
#include <cstring>
#include <thread>

#include "demo/qwd.h"
#include "stb_image_write.h"

namespace qw {
namespace {
constexpr uint64_t kLargest = 1900000000;  // an AVI of this kind ends at 2 GB

void u32(std::vector<uint8_t>& o, uint32_t v) { for (int k = 0; k < 4; k++) o.push_back(static_cast<uint8_t>(v >> (8 * k))); }
void u16(std::vector<uint8_t>& o, uint32_t v) { o.push_back(static_cast<uint8_t>(v)), o.push_back(static_cast<uint8_t>(v >> 8)); }
void id(std::vector<uint8_t>& o, const char* s) { o.insert(o.end(), s, s + 4); }
}  // namespace

std::vector<uint8_t> AviFile::header() const {
    std::vector<uint8_t> o;
    id(o, "RIFF"), u32(o, static_cast<uint32_t>(size_ - 8)), id(o, "AVI ");
    id(o, "LIST"), u32(o, 4 + 64 + (12 + 64 + 48) + (12 + 64 + 24)), id(o, "hdrl");
    id(o, "avih"), u32(o, 56);
    for (const uint32_t v : {1000000 / fps_, 0u, 0u, 0x10u | 0x100u, frames_, 0u, 2u, largest_, w_, h_, 0u, 0u, 0u, 0u}) u32(o, v);  // has an index, interleaved
    const auto stream = [&](const char* type, const char* codec, uint32_t scale, uint32_t rate, uint32_t length, uint32_t sample) {
        id(o, type), id(o, codec), u32(o, 0), u32(o, 0), u32(o, 0), u32(o, scale), u32(o, rate), u32(o, 0), u32(o, length), u32(o, largest_), u32(o, 0xffffffff), u32(o, sample);
    };
    id(o, "LIST"), u32(o, 4 + 64 + 48), id(o, "strl"), id(o, "strh"), u32(o, 56);
    stream("vids", "MJPG", 1, fps_, frames_, 0);
    u16(o, 0), u16(o, 0), u16(o, w_), u16(o, h_);
    id(o, "strf"), u32(o, 40), u32(o, 40), u32(o, w_), u32(o, h_), u16(o, 1), u16(o, 24), id(o, "MJPG"), u32(o, w_ * h_ * 3);
    for (int k = 0; k < 4; k++) u32(o, 0);
    id(o, "LIST"), u32(o, 4 + 64 + 24), id(o, "strl"), id(o, "strh"), u32(o, 56);
    stream("auds", "\0\0\0\0", 4, rate_ * 4, samples_, 4);
    for (int k = 0; k < 4; k++) u16(o, 0);
    id(o, "strf"), u32(o, 16), u16(o, 1), u16(o, 2), u32(o, rate_), u32(o, rate_ * 4), u16(o, 4), u16(o, 16);
    id(o, "LIST"), u32(o, static_cast<uint32_t>(movi_)), id(o, "movi");
    return o;
}

bool AviFile::open(const std::string& path, uint32_t w, uint32_t h, uint32_t fps, uint32_t rate) {
    *this = AviFile();
    w_ = w, h_ = h, fps_ = std::max(fps, 1u), rate_ = rate;
    f_.open(utf8Path(path), std::ios::binary | std::ios::trunc);
    const auto head = header();
    f_.write(reinterpret_cast<const char*>(head.data()), static_cast<std::streamsize>(head.size()));
    size_ = head.size();
    movi_ = 4;
    return f_.good();
}

void AviFile::chunk(const char* name, const void* data, size_t bytes) {
    Entry e{{}, static_cast<uint32_t>(movi_), static_cast<uint32_t>(bytes)};
    std::memcpy(e.id, name, 4);
    index_.push_back(e);
    std::vector<uint8_t> head;
    id(head, name), u32(head, e.bytes);
    f_.write(reinterpret_cast<const char*>(head.data()), 8);
    f_.write(static_cast<const char*>(data), static_cast<std::streamsize>(bytes));
    if (bytes % 2) f_.put(0);
    movi_ += 8 + bytes + bytes % 2;
    size_ += 8 + bytes + bytes % 2;
    largest_ = std::max(largest_, e.bytes);
}

bool AviFile::close() {
    std::vector<uint8_t> tail;
    id(tail, "idx1"), u32(tail, static_cast<uint32_t>(index_.size() * 16));
    for (const Entry& e : index_) id(tail, e.id), u32(tail, 0x10), u32(tail, e.at), u32(tail, e.bytes);  // every one a key frame
    f_.write(reinterpret_cast<const char*>(tail.data()), static_cast<std::streamsize>(tail.size()));
    size_ += tail.size();
    const auto head = header();
    f_.seekp(0);
    f_.write(reinterpret_cast<const char*>(head.data()), static_cast<std::streamsize>(head.size()));
    f_.close();
    return !f_.fail();
}

VideoFile::VideoFile(std::string path, uint32_t w_, uint32_t h_, uint32_t fps_, uint32_t rate_, int quality)
    : w(w_), h(h_), fps(fps_), rate(rate_), path_(std::move(path)), quality_(quality), most_(std::clamp(std::thread::hardware_concurrency() / 2, 2u, 12u)) {}

bool VideoFile::writeOne() {
    Item item = std::move(waiting_.front());
    waiting_.pop_front();
    const auto jpeg = item.jpeg.get();
    if (!good_) return false;
    if (jpeg.empty()) return good_ = false;
    if (open_ && file_.size() > kLargest) good_ = file_.close(), open_ = false;
    if (!open_ && good_) {
        const std::string name = ++files_ == 1 ? path_ : path_.substr(0, path_.size() - 4) + "_" + std::to_string(files_) + ".avi";
        good_ = open_ = file_.open(name, w, h, fps, rate);
    }
    if (good_) file_.frame(jpeg), file_.sound(item.sound);
    return good_;
}

bool VideoFile::add(std::vector<uint8_t> rgba, std::vector<int16_t> stereo) {
    while (waiting_.size() >= most_) writeOne();
    if (!good_) return false;
    ++frames_;
    waiting_.push_back({std::async(std::launch::async, [rgba = std::move(rgba), w = static_cast<int>(w), h = static_cast<int>(h), q = quality_] {
        std::vector<uint8_t> out;
        const auto put = [](void* to, void* data, int n) { auto& o = *static_cast<std::vector<uint8_t>*>(to); o.insert(o.end(), static_cast<uint8_t*>(data), static_cast<uint8_t*>(data) + n); };
        if (!stbi_write_jpg_to_func(put, &out, w, h, 4, rgba.data(), q)) out.clear();
        return out;
    }), std::move(stereo)});
    return true;
}

bool VideoFile::finish() {
    while (!waiting_.empty()) writeOne();
    if (open_) good_ = file_.close() && good_, open_ = false;
    return good_;
}

}  // namespace qw
