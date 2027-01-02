// QWD recorder: the same records ezQuake writes (dem_cmd, dem_read, dem_set).
#pragma once
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>
#include "proto/protocol.h"

namespace qw {

// Paths inside QWNext are UTF-8 (SDL hands UTF-8 argv and text input on Windows too).
// Every path the client gets as text (basedir, demos, cfg files) is UTF-8 and goes through this.
// The line of an old config may not be: its bytes are then Latin-1, which is what Windows wrote. Windows throws on them.
inline std::filesystem::path utf8Path(const std::string& s) {
    try { return std::filesystem::path(std::u8string(s.begin(), s.end())); }
    catch (const std::exception&) {
        std::u32string wide;
        for (const char c : s) wide += static_cast<char32_t>(static_cast<unsigned char>(c));
        return std::filesystem::path(wide);
    }
}

class QwdWriter {
public:
    explicit QwdWriter(const std::string& path);
    bool ok() const { return static_cast<bool>(f_); }

    void set(float time, int incomingSequence, int outgoingSequence);
    void cmd(float time, uint8_t msec, const Usercmd& c = {});  // default: the null movement a spectator sends
    // A whole in-band packet as received, netchan header included.
    void read(float time, const uint8_t* data, size_t len);
    // Writes the EndOfDemo disconnect and closes the file.
    void finish(float time);

private:
    void header(float time, uint8_t type);
    void i32(int32_t v);
    std::ofstream f_;
};

}  // namespace qw

namespace qw {

// QWD reader for playback: the records QwdWriter (and ezQuake) write.
struct QwdRecord {
    float time = 0;
    uint8_t type = 0;              // 0 dem_cmd, 1 dem_read, 2 dem_set
    std::vector<uint8_t> data;     // dem_read: the packet, netchan header included
    int32_t outgoing = 0, incoming = 0;  // dem_set
};

class QwdReader {
public:
    explicit QwdReader(const std::string& path) : f_(utf8Path(path), std::ios::binary) {}
    bool ok() const { return static_cast<bool>(f_); }
    // False at the end of the file or on a malformed record (then error() says which).
    bool next(QwdRecord& rec);
    const std::string& error() const { return err_; }

private:
    std::ifstream f_;
    std::string err_;
    size_t cmdSize_ = 0;  // of a dem_cmd in this file: 36, or 40 as unezQuake writes it; 0 until the first one
};

}  // namespace qw
