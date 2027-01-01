#include "client/texcache.h"

#include <algorithm>
#include <array>
#include <cfloat>
#include <cmath>
#include <condition_variable>
#include <cstring>
#include <deque>
#include <fstream>
#include <mutex>
#include <set>
#include <string>
#include <thread>

#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#include <sched.h>
#endif

namespace qw {

namespace {
constexpr int kWeights[16] = {0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64};
constexpr uint32_t kMagic = 0x31585451;                    // "QTX1": a change of the format or of the packing takes another number
constexpr uintmax_t kLargest = uintmax_t{4} << 30;         // of the folder; the files unused for longest go first
constexpr uint32_t kThumb = 256, kWorth = 512;             // what stays as plain pixels; a smaller picture opens fast enough
struct Head { uint32_t magic, w, h, thumbW, thumbH; };

struct Ends { int c[2][4], p[2]; };  // 7 bits each, and the lowest bit that all four share

float tryEnds(const uint8_t* px, const Ends& e, uint8_t index[16]) {
    static const std::array<uint8_t, 65> nearest = [] {
        std::array<uint8_t, 65> n{};
        for (int w = 0; w <= 64; w++)
            for (int i = 1; i < 16; i++) if (std::abs(kWeights[i] - w) < std::abs(kWeights[n[static_cast<size_t>(w)]] - w)) n[static_cast<size_t>(w)] = static_cast<uint8_t>(i);
        return n;
    }();
    int from[4], way[4], square = 0;
    for (int k = 0; k < 4; k++) from[k] = (e.c[0][k] << 1) | e.p[0], way[k] = ((e.c[1][k] << 1) | e.p[1]) - from[k], square += way[k] * way[k];
    const float scale = square ? 64.0f / static_cast<float>(square) : 0;
    int sum = 0;
    for (int t = 0; t < 16; t++) {  // where the pixel falls on the line says which step is nearest
        const uint8_t* c = px + t * 4;
        const int dot = (c[0] - from[0]) * way[0] + (c[1] - from[1]) * way[1] + (c[2] - from[2]) * way[2] + (c[3] - from[3]) * way[3];
        index[t] = nearest[static_cast<size_t>(std::clamp(static_cast<int>(static_cast<float>(dot) * scale + 0.5f), 0, 64))];
        const int w = kWeights[index[t]];
        for (int k = 0; k < 4; k++) { const int d = c[k] - (from[k] + ((way[k] * w + 32) >> 6)); sum += d * d; }
    }
    return static_cast<float>(sum);
}

void packBlock(const uint8_t* px, uint8_t out[16]) {
    float mean[4] = {}, cov[4][4] = {};
    for (int t = 0; t < 16; t++) for (int k = 0; k < 4; k++) mean[k] += static_cast<float>(px[t * 4 + k]) / 16;
    for (int t = 0; t < 16; t++)
        for (int a = 0; a < 4; a++) for (int b = 0; b < 4; b++) cov[a][b] += (static_cast<float>(px[t * 4 + a]) - mean[a]) * (static_cast<float>(px[t * 4 + b]) - mean[b]);
    float axis[4] = {1, 1, 1, 0.5f};
    for (int n = 0; n < 6; n++) {
        float v[4] = {}, most = 0;
        for (int a = 0; a < 4; a++) { for (int b = 0; b < 4; b++) v[a] += cov[a][b] * axis[b]; most = std::max(most, std::abs(v[a])); }
        if (most < 1e-6f) break;
        for (int a = 0; a < 4; a++) axis[a] = v[a] / most;
    }
    float length = 0, low = 0, high = 0;
    for (const float a : axis) length += a * a;
    for (int t = 0; t < 16; t++) {
        float at = 0;
        for (int k = 0; k < 4; k++) at += (static_cast<float>(px[t * 4 + k]) - mean[k]) * axis[k];
        low = std::min(low, at / length), high = std::max(high, at / length);
    }
    float ends[2][4];
    for (int k = 0; k < 4; k++) ends[0][k] = mean[k] + low * axis[k], ends[1][k] = mean[k] + high * axis[k];
    Ends best{};
    uint8_t index[16] = {}, trial[16];
    float error = FLT_MAX;
    for (int round = 0; round < 2; round++) {
        for (int p = 0; p < 4; p++) {
            Ends e{};
            for (int s = 0; s < 2; s++) {
                e.p[s] = p >> s & 1;
                for (int k = 0; k < 4; k++) e.c[s][k] = std::clamp(static_cast<int>(std::lround((ends[s][k] - static_cast<float>(e.p[s])) / 2)), 0, 127);
            }
            if (const float d = tryEnds(px, e, trial); d < error) error = d, best = e, std::memcpy(index, trial, 16);
        }
        if (round || error == 0) break;
        float aa = 0, ab = 0, bb = 0, ax[4] = {}, bx[4] = {};  // the ends that suit those steps best
        for (int t = 0; t < 16; t++) {
            const float b = static_cast<float>(kWeights[index[t]]) / 64, a = 1 - b;
            aa += a * a, ab += a * b, bb += b * b;
            for (int k = 0; k < 4; k++) ax[k] += a * static_cast<float>(px[t * 4 + k]), bx[k] += b * static_cast<float>(px[t * 4 + k]);
        }
        const float det = aa * bb - ab * ab;
        if (std::abs(det) < 1e-4f) break;
        for (int k = 0; k < 4; k++) ends[0][k] = (ax[k] * bb - bx[k] * ab) / det, ends[1][k] = (bx[k] * aa - ax[k] * ab) / det;
    }
    if (index[0] > 7) {  // the first step has only three bits
        for (int k = 0; k < 4; k++) std::swap(best.c[0][k], best.c[1][k]);
        std::swap(best.p[0], best.p[1]);
        for (uint8_t& i : index) i = static_cast<uint8_t>(15 - i);
    }
    std::memset(out, 0, 16);
    int at = 0;
    auto put = [&](int value, int bits) { for (int b = 0; b < bits; b++, at++) out[at / 8] = static_cast<uint8_t>(out[at / 8] | (value >> b & 1) << (at % 8)); };
    put(64, 7);
    for (int k = 0; k < 4; k++) put(best.c[0][k], 7), put(best.c[1][k], 7);
    put(best.p[0], 1), put(best.p[1], 1);
    for (int t = 0; t < 16; t++) put(index[t], t ? 4 : 3);
}

// Half the size in each direction, never below one pixel: Vulkan's own rule for the next size.
Picture smaller(const Picture& from) {
    if (from.w > 1 && from.h > 1) return halved(from);
    Picture p{std::max(from.w / 2, 1u), std::max(from.h / 2, 1u), {}};
    for (size_t i = 0; i < size_t{p.w} * p.h; i++)
        for (size_t k = 0; k < 4; k++) p.rgba.push_back(static_cast<uint8_t>((from.rgba[i * 8 + k] + from.rgba[i * 8 + 4 + k] + 1) / 2));
    return p;
}
}  // namespace

size_t bc7Size(uint32_t w, uint32_t h) {
    for (size_t all = 0;; w = std::max(w / 2, 1u), h = std::max(h / 2, 1u)) {
        all += size_t{(w + 3) / 4} * ((h + 3) / 4) * 16;
        if (w == 1 && h == 1) return all;
    }
}

std::vector<uint8_t> packBc7(const Picture& p, const std::atomic<bool>* stop) {
    std::vector<uint8_t> out;
    if (!p.w || !p.h || p.rgba.size() != size_t{p.w} * p.h * 4) return out;
    out.reserve(bc7Size(p.w, p.h));
    Picture kept;
    for (const Picture* at = &p;;) {
        for (uint32_t y = 0; y < at->h; y += 4) {
            if (stop && *stop) return out;
            for (uint32_t x = 0; x < at->w; x += 4) {
                uint8_t px[64], block[16];
                for (uint32_t v = 0; v < 4; v++)
                    for (uint32_t u = 0; u < 4; u++) std::memcpy(px + (v * 4 + u) * 4, &at->rgba[(size_t{std::min(y + v, at->h - 1)} * at->w + std::min(x + u, at->w - 1)) * 4], 4);
                packBlock(px, block);
                out.insert(out.end(), block, block + 16);
            }
        }
        if (at->w == 1 && at->h == 1) return out;
        kept = smaller(*at);
        at = &kept;
    }
}

void unpackBc7Block(const uint8_t from[16], uint8_t rgba[64]) {
    int at = 7;
    auto take = [&](int bits) { int v = 0; for (int b = 0; b < bits; b++, at++) v |= (from[at / 8] >> (at % 8) & 1) << b; return v; };
    int c[2][4];
    for (int k = 0; k < 4; k++) c[0][k] = take(7) << 1, c[1][k] = take(7) << 1;
    for (auto& end : c) { const int p = take(1); for (int& v : end) v |= p; }
    for (int t = 0; t < 16; t++) {
        const int w = kWeights[take(t ? 4 : 3)];
        for (int k = 0; k < 4; k++) rgba[t * 4 + k] = static_cast<uint8_t>((c[0][k] * (64 - w) + c[1][k] * w + 32) >> 6);
    }
}

struct TextureCache::Impl {
    std::filesystem::path folder;
    mutable std::mutex mutex;
    std::condition_variable wake;
    std::deque<std::pair<uint64_t, Source>> queue;
    std::set<uint64_t> asked;
    std::atomic<bool> stop{false};
    size_t busy = 0;
    std::vector<std::thread> workers;

    std::filesystem::path fileOf(uint64_t key) const {
        char name[24];
        std::snprintf(name, sizeof name, "%016llx.qtx", static_cast<unsigned long long>(key));
        return folder / name;
    }
    void trim() const {
        std::error_code ec;
        std::vector<std::tuple<std::filesystem::file_time_type, uintmax_t, std::filesystem::path>> all;
        uintmax_t sum = 0;
        for (const auto& f : std::filesystem::directory_iterator(folder, ec)) {
            if (f.path().extension() == ".tmp") { std::filesystem::remove(f.path(), ec); continue; }  // cut short
            if (f.path().extension() != ".qtx") continue;
            const uintmax_t size = f.file_size(ec);
            if (ec) continue;
            all.emplace_back(f.last_write_time(ec), size, f.path());
            sum += size;
        }
        std::sort(all.begin(), all.end());
        for (const auto& [when, size, path] : all) {
            if (sum <= kLargest) break;
            if (std::filesystem::remove(path, ec)) sum -= size;
        }
    }
    void make(uint64_t key, const Source& s) const {
        const auto p = openPicture(*s.file, s.luma.get(), s.limit);
        if (!p) return;
        const std::vector<uint8_t> packed = packBc7(*p, &stop);
        if (stop) return;
        Picture thumb = *p;
        while (std::max(thumb.w, thumb.h) > kThumb) thumb = smaller(thumb);
        const Head head{kMagic, p->w, p->h, thumb.w, thumb.h};
        const std::filesystem::path to = fileOf(key), half = std::filesystem::path(to).replace_extension(".tmp");
        std::error_code ec;
        if (const auto space = std::filesystem::space(folder, ec); ec || space.available < uintmax_t{2} << 30) return;  // the player's disk comes first
        {
            std::ofstream f(half, std::ios::binary);
            f.write(reinterpret_cast<const char*>(&head), sizeof head);
            f.write(reinterpret_cast<const char*>(thumb.rgba.data()), static_cast<std::streamsize>(thumb.rgba.size()));
            f.write(reinterpret_cast<const char*>(packed.data()), static_cast<std::streamsize>(packed.size()));
            f.close();
            if (!f) { std::filesystem::remove(half, ec); return; }
        }
        std::filesystem::rename(half, to, ec);
        if (ec) std::filesystem::remove(half, ec);
    }
    void run() {
#ifdef _WIN32
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE);
#else
        sched_param none{};
        pthread_setschedparam(pthread_self(), SCHED_IDLE, &none);
#endif
        for (;;) {
            std::pair<uint64_t, Source> next;
            {
                std::unique_lock<std::mutex> lock(mutex);
                wake.wait(lock, [&] { return stop || !queue.empty(); });
                if (stop) return;
                next = std::move(queue.front());
                queue.pop_front(), busy++;
            }
            try { make(next.first, next.second); } catch (const std::exception&) {}
            const std::lock_guard<std::mutex> lock(mutex);
            busy--;
        }
    }
};

TextureCache& TextureCache::get() {
    static TextureCache one;
    return one;
}
TextureCache::TextureCache() : impl_(std::make_unique<Impl>()) {}
TextureCache::~TextureCache() {
    {
        const std::lock_guard<std::mutex> lock(impl_->mutex);
        impl_->stop = true;
    }
    impl_->wake.notify_all();
    for (std::thread& t : impl_->workers) t.join();
}
void TextureCache::open(const std::filesystem::path& folder) { impl_->folder = folder; }

uint64_t TextureCache::keyOf(const Source& from) {
    uint64_t h = 0x9e3779b97f4a7c15ull ^ kMagic ^ uint64_t{from.limit} << 32;
    auto add = [&](const std::vector<uint8_t>& b) {
        h = (h ^ b.size()) * 0xff51afd7ed558ccdull;
        size_t i = 0;
        for (uint64_t v; i + 8 <= b.size(); i += 8) std::memcpy(&v, &b[i], 8), h = (h ^ v) * 0xff51afd7ed558ccdull, h ^= h >> 32;
        for (; i < b.size(); i++) h = (h ^ b[i]) * 0xff51afd7ed558ccdull, h ^= h >> 32;
    };
    add(*from.file);
    if (from.luma) add(*from.luma);
    return h;
}

std::optional<Picture> TextureCache::find(uint64_t key) const {
    if (impl_->folder.empty()) return std::nullopt;
    const std::filesystem::path path = impl_->fileOf(key);
    std::ifstream f(path, std::ios::binary | std::ios::ate);
    if (!f) return std::nullopt;
    const auto size = static_cast<size_t>(f.tellg());
    Head h{};
    f.seekg(0);
    if (!f.read(reinterpret_cast<char*>(&h), sizeof h) || h.magic != kMagic || !h.w || !h.h || h.w > 8192 || h.h > 8192 || !h.thumbW || !h.thumbH || h.thumbW > kThumb || h.thumbH > kThumb) return std::nullopt;
    Picture p{h.thumbW, h.thumbH, {}};
    p.rgba.resize(size_t{h.thumbW} * h.thumbH * 4);
    p.packedW = h.w, p.packedH = h.h;
    if (size != sizeof h + p.rgba.size() + bc7Size(h.w, h.h)) return std::nullopt;
    p.packed.resize(bc7Size(h.w, h.h));
    if (!f.read(reinterpret_cast<char*>(p.rgba.data()), static_cast<std::streamsize>(p.rgba.size())) || !f.read(reinterpret_cast<char*>(p.packed.data()), static_cast<std::streamsize>(p.packed.size()))) return std::nullopt;
    f.close();
    std::error_code ec;  // in use: trim leaves it for later
    if (const auto now = std::filesystem::file_time_type::clock::now(); now - std::filesystem::last_write_time(path, ec) > std::chrono::hours(24)) std::filesystem::last_write_time(path, now, ec);
    return p;
}

void TextureCache::want(uint64_t key, Source from) {
    if (impl_->folder.empty()) return;
    const std::lock_guard<std::mutex> lock(impl_->mutex);
    if (impl_->stop || !impl_->asked.insert(key).second) return;
    if (impl_->workers.empty()) {
        std::error_code ec;
        std::filesystem::create_directories(impl_->folder, ec);
        for (unsigned n = std::clamp(std::thread::hardware_concurrency() / 4, 1u, 4u); n > 0; n--)
            impl_->workers.emplace_back([i = impl_.get(), first = n == 1] {
                if (first) i->trim();
                i->run();
            });
    }
    impl_->queue.emplace_back(key, std::move(from));
    impl_->wake.notify_one();
}
size_t TextureCache::waiting() const {
    const std::lock_guard<std::mutex> lock(impl_->mutex);
    return impl_->queue.size() + impl_->busy;
}

}  // namespace qw
