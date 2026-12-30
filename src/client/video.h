// A video of a demo (demo_capture): AVI with a JPEG per frame and plain sound, which every editor and player opens and needs no library.
#pragma once
#include <cstdint>
#include <deque>
#include <fstream>
#include <future>
#include <string>
#include <vector>

namespace qw {

// One AVI file: frames as JPEG, stereo sound of 16 bits.
class AviFile {
public:
    bool open(const std::string& path, uint32_t w, uint32_t h, uint32_t fps, uint32_t rate);
    void frame(const std::vector<uint8_t>& jpeg) { chunk("00dc", jpeg.data(), jpeg.size()); ++frames_; }
    void sound(const std::vector<int16_t>& stereo) { chunk("01wb", stereo.data(), stereo.size() * 2); samples_ += static_cast<uint32_t>(stereo.size() / 2); }
    bool close();  // writes the index and the totals; false if anything did not reach the disk
    uint64_t size() const { return size_; }
private:
    void chunk(const char* id, const void* data, size_t bytes);
    std::vector<uint8_t> header() const;
    struct Entry { char id[4]; uint32_t at, bytes; };
    std::ofstream f_;
    std::vector<Entry> index_;
    uint64_t size_ = 0, movi_ = 0;
    uint32_t w_ = 0, h_ = 0, fps_ = 0, rate_ = 0, frames_ = 0, samples_ = 0, largest_ = 0;
};

// The whole recording. Pictures become JPEG on other threads and go to the file in order; past 1.9 GB it goes on in NAME_2.avi.
class VideoFile {
public:
    VideoFile(std::string path, uint32_t w, uint32_t h, uint32_t fps, uint32_t rate, int quality);
    ~VideoFile() { finish(); }
    bool add(std::vector<uint8_t> rgba, std::vector<int16_t> stereo);  // false: the file cannot be written
    bool finish();
    uint32_t frames() const { return frames_; }
    int files() const { return files_; }
    const uint32_t w, h, fps, rate;
private:
    bool writeOne();
    struct Item { std::future<std::vector<uint8_t>> jpeg; std::vector<int16_t> sound; };
    std::string path_;
    int quality_, files_ = 0;
    size_t most_;
    uint32_t frames_ = 0;
    bool good_ = true, open_ = false;
    std::deque<Item> waiting_;
    AviFile file_;
};

}  // namespace qw
