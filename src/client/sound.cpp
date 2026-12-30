#include "client/sound.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace qw {

namespace {
uint32_t le32(const uint8_t* p) { return p[0] | p[1] << 8 | p[2] << 16 | static_cast<uint32_t>(p[3]) << 24; }
uint16_t le16(const uint8_t* p) { return static_cast<uint16_t>(p[0] | p[1] << 8); }
constexpr size_t kMaxVoices = 64;  // ponytail: Quake's MAX_CHANNELS-ish; the oldest voice goes when full
}  // namespace

std::optional<Wav> loadWav(const std::vector<uint8_t>& d) {
    if (d.size() < 12 || std::memcmp(d.data(), "RIFF", 4) != 0 || std::memcmp(d.data() + 8, "WAVE", 4) != 0) return std::nullopt;
    int channels = 0, bits = 0, rate = 0, cue = -1;
    const uint8_t* pcm = nullptr;
    size_t pcmBytes = 0;
    for (size_t p = 12; p + 8 <= d.size();) {
        const uint32_t len = le32(d.data() + p + 4);
        const size_t body = p + 8;
        if (len > d.size() - body) break;  // truncated chunk: stop at what we have
        if (!std::memcmp(d.data() + p, "fmt ", 4) && len >= 16) {
            if (le16(d.data() + body) != 1) return std::nullopt;  // PCM only
            channels = le16(d.data() + body + 2);
            rate = static_cast<int>(le32(d.data() + body + 4));
            bits = le16(d.data() + body + 14);
        } else if (!std::memcmp(d.data() + p, "data", 4)) {
            pcm = d.data() + body;
            pcmBytes = len;
        } else if (!std::memcmp(d.data() + p, "cue ", 4) && len >= 4 + 24 && le32(d.data() + body) > 0) {
            cue = static_cast<int>(le32(d.data() + body + 4 + 20));  // first cue point: sample offset
        }
        p = body + len + (len & 1);
    }
    if (!pcm || (channels != 1 && channels != 2) || (bits != 8 && bits != 16) || rate < 1000 || rate > 96000) return std::nullopt;
    Wav w;
    w.rate = rate;
    const size_t frameBytes = static_cast<size_t>(channels * bits / 8), n = pcmBytes / frameBytes;
    w.samples.resize(n);
    for (size_t i = 0; i < n; i++) {
        float s = 0;
        for (int c = 0; c < channels; c++) {
            const uint8_t* q = pcm + i * frameBytes + c * (bits / 8);
            s += bits == 8 ? (q[0] - 128) / 128.0f : static_cast<int16_t>(le16(q)) / 32768.0f;
        }
        w.samples[i] = s / static_cast<float>(channels);
    }
    if (cue >= 0 && static_cast<size_t>(cue) < n) w.loopStart = cue;
    return w;
}

const char* tempEventSound(int type, unsigned dice) {
    switch (type) {
        case 0:  // TE_SPIKE
        case 1:  // TE_SUPERSPIKE
            if (dice % 5) return "weapons/tink1.wav";
            switch (dice / 5 % 4) {
                case 1: return "weapons/ric1.wav";
                case 2: return "weapons/ric2.wav";
                default: return "weapons/ric3.wav";
            }
        case 3:  // TE_EXPLOSION
        case 4: return "weapons/r_exp3.wav";  // TE_TAREXPLOSION
        case 7: return "wizard/hit.wav";      // TE_WIZSPIKE
        case 8: return "hknight/hit.wav";     // TE_KNIGHTSPIKE
        default: return nullptr;
    }
}

void Mixer::setListener(const float origin[3], const float right[3], int self) {
    std::lock_guard<std::mutex> l(m_);
    std::memcpy(origin_, origin, sizeof origin_);
    std::memcpy(right_, right, sizeof right_);
    self_ = self;
}

void Mixer::start(int entity, int channel, const Wav* wav, float volume, float attenuation, const float pos[3]) {
    if (!wav || wav->samples.empty()) return;
    std::lock_guard<std::mutex> l(m_);
    if (channel != 0)
        voices_.erase(std::remove_if(voices_.begin(), voices_.end(), [&](const Voice& v) { return v.entity == entity && v.channel == channel; }),
                      voices_.end());
    if (voices_.size() >= kMaxVoices) voices_.erase(voices_.begin());
    Voice v;
    v.wav = wav;
    v.entity = entity;
    v.channel = channel;
    v.volume = volume;
    v.attenuation = attenuation;
    std::memcpy(v.pos, pos, sizeof v.pos);
    voices_.push_back(v);
}

void Mixer::stop(int entity, int channel) {
    std::lock_guard<std::mutex> l(m_);
    voices_.erase(std::remove_if(voices_.begin(), voices_.end(), [&](const Voice& v) { return v.entity == entity && v.channel == channel; }),
                  voices_.end());
}

void Mixer::setStatics(std::vector<Static> statics) {
    std::lock_guard<std::mutex> l(m_);
    statics_.clear();
    for (const Static& s : statics) {
        if (!s.wav || s.wav->samples.empty()) continue;
        Voice v;
        v.wav = s.wav;
        v.volume = s.volume;
        v.attenuation = s.attenuation;
        std::memcpy(v.pos, s.pos, sizeof v.pos);
        v.loop = true;
        statics_.push_back(v);
    }
}

void Mixer::setAmbient(size_t which, const Wav* wav, float volume, float step) {
    std::lock_guard<std::mutex> l(m_);
    Voice& v = ambients_[which];
    if (!wav || wav->samples.empty()) { v = {}; return; }
    if (v.wav != wav) v = {}, v.wav = wav, v.volume = 0, v.attenuation = 0, v.loop = true;
    v.volume += std::clamp(volume - v.volume, -step, step);
}
void Mixer::clear() {
    std::lock_guard<std::mutex> l(m_);
    for (Voice& v : ambients_) v = {};
    voices_.clear();
    statics_.clear();
}

void Mixer::setVolume(float v) {
    std::lock_guard<std::mutex> l(m_);
    volume_ = std::clamp(v, 0.0f, 1.0f);
}

int Mixer::voices() const {
    std::lock_guard<std::mutex> l(m_);
    return static_cast<int>(voices_.size());
}

void Mixer::gains(const Voice& v, float& left, float& right) const {
    if (v.entity == self_ && self_ > 0 && !v.loop) { left = right = v.volume; return; }  // the followed player: no panning
    const float d[3] = {v.pos[0] - origin_[0], v.pos[1] - origin_[1], v.pos[2] - origin_[2]};
    const float len = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    const float dist = len * v.attenuation / 1000.0f;  // sound_nominal_clip_dist
    const float dot = len > 0 ? (d[0] * right_[0] + d[1] * right_[1] + d[2] * right_[2]) / len : 0;
    const float scale = std::max(0.0f, 1.0f - dist);
    // Quake: rscale = 1 + dot, lscale = 1 - dot, then halved here so a centred sound keeps its volume
    right = std::max(0.0f, v.volume * scale * (1.0f + dot) * 0.5f);
    left = std::max(0.0f, v.volume * scale * (1.0f - dot) * 0.5f);
    if (v.attenuation == 0) left = right = v.volume;  // ATTN_NONE: heard everywhere
}

void Mixer::mix(float* out, int frames, int rate) {
    std::lock_guard<std::mutex> l(m_);
    auto play = [&](Voice& v) {  // false when the voice ended
        float gl, gr;
        gains(v, gl, gr);
        gl *= volume_;
        gr *= volume_;
        const double step = static_cast<double>(v.wav->rate) / rate;
        const size_t n = v.wav->samples.size();
        for (int i = 0; i < frames; i++) {
            size_t k = static_cast<size_t>(v.at);
            if (k >= n) {
                if (!v.loop) return false;
                v.at = (v.wav->loopStart >= 0 ? v.wav->loopStart : 0) + (v.at - static_cast<double>(n));
                k = static_cast<size_t>(v.at);
                if (k >= n) { v.at = 0; k = 0; }
            }
            const float s = v.wav->samples[k];
            out[2 * i] += s * gl;
            out[2 * i + 1] += s * gr;
            v.at += step;
        }
        return v.at < static_cast<double>(n) || v.loop;
    };
    voices_.erase(std::remove_if(voices_.begin(), voices_.end(), [&](Voice& v) { return !play(v); }), voices_.end());
    for (Voice& v : statics_) play(v);
    for (Voice& v : ambients_)
        if (v.wav && v.volume > 0) play(v);
    for (int i = 0; i < 2 * frames; i++) out[i] = std::clamp(out[i], -1.0f, 1.0f);
}

}  // namespace qw
