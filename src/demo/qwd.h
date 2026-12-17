// QWD recorder: the same records ezQuake writes (dem_cmd, dem_read, dem_set).
#pragma once
#include <cstdint>
#include <fstream>
#include <string>

namespace qw {

class QwdWriter {
public:
    explicit QwdWriter(const std::string& path);
    bool ok() const { return static_cast<bool>(f_); }

    void set(float time, int incomingSequence, int outgoingSequence);
    // A null-movement usercmd: what a spectator sends.
    void cmd(float time, uint8_t msec);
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
