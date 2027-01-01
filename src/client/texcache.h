// r_texturecache: the large pictures of the packs, kept as the card reads them (BC7 blocks with all their smaller sizes), so a map
// does not open hundreds of JPG files again. Made on a few threads of the lowest priority after the picture was first used.
#pragma once
#include <atomic>
#include <cstdint>
#include <filesystem>
#include <memory>
#include <optional>
#include <vector>

#include "world/picture.h"

namespace qw {

// A whole picture, every size down to 1x1, in BC7 (mode 6 alone: one line of colours and transparency for each 4x4 block).
// stop: give up; the result is then incomplete.
std::vector<uint8_t> packBc7(const Picture& p, const std::atomic<bool>* stop = nullptr);
void unpackBc7Block(const uint8_t from[16], uint8_t rgba[64]);  // mode 6 only; to check the packing
size_t bc7Size(uint32_t w, uint32_t h);                          // of all the sizes together

class TextureCache {
public:
    using Bytes = std::shared_ptr<const std::vector<uint8_t>>;
    struct Source { Bytes file, luma; uint32_t limit = 8192; };  // the files as read; luma may be null
    static TextureCache& get();
    ~TextureCache();
    void open(const std::filesystem::path& folder);  // once, before the first map
    std::atomic<bool> on{false};                     // r_texturecache, on a card that reads BC7
    std::optional<Picture> find(uint64_t key) const;
    void want(uint64_t key, Source from);            // in its own time
    size_t waiting() const;
    static uint64_t keyOf(const Source& from);

private:
    TextureCache();
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

Picture halved(const Picture& from);
// What loadPicture does with the bytes of a picture and of its luma. Nothing when they are not a picture.
std::optional<Picture> openPicture(const std::vector<uint8_t>& file, const std::vector<uint8_t>* luma, uint32_t limit);

}  // namespace qw
