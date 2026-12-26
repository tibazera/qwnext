// Sound mixer (Quake snd_dma.c / snd_mix.c): WAV effects from the pak, one voice per entity channel, distance
// attenuation and left/right panning around a listener, looping ambient sounds. SDL-free: the client owns the
// audio device and calls mix() from its callback; every other call is made from the main thread (one mutex).
#pragma once

#include <cstdint>
#include <mutex>
#include <optional>
#include <vector>

namespace qw {

struct Wav {
    int rate = 11025;
    std::vector<float> samples;  // mono, -1..1
    int loopStart = -1;          // sample where a looping sound restarts (the "cue" chunk), -1 = plays once
};

// RIFF/WAVE, PCM 8 or 16 bits, mono or stereo (mixed down); nullopt for anything else or a truncated file.
std::optional<Wav> loadWav(const std::vector<uint8_t>& data);

// The sound the client itself plays for a QW temp entity (CL_ParseTEnt): explosions, nails against walls, monster
// spikes. The server sends no svc_sound for these. dice: any random number (4 nails in 5 clink, the rest ricochet).
// nullptr = that event is silent (blood, shotgun pellets, teleport).
const char* tempEventSound(int type, unsigned dice);

class Mixer {
public:
    // Listener position and its right vector; sounds of entity `self` (the followed player) play at full volume.
    void setListener(const float origin[3], const float right[3], int self);
    // A new sound; a voice on the same entity and channel (channel != 0) is cut (Quake S_StartSound).
    // attenuation 0 = everywhere at full volume. wav must stay alive until clear() (the client caches them).
    void start(int entity, int channel, const Wav* wav, float volume, float attenuation, const float pos[3]);
    void stop(int entity, int channel);
    // The map's looping sounds (svc_spawnstaticsound); replaces the previous set.
    struct Static { const Wav* wav; float volume, attenuation, pos[3]; };
    void setStatics(std::vector<Static> statics);
    // Wind and water of the place the listener is in, the same in both ears; it gets there little by little (setAmbient on every frame).
    static constexpr size_t kAmbients = 2;
    void setAmbient(size_t which, const Wav* wav, float volume, float step);
    void clear();  // every voice and static sound (map change, source closed)
    void setVolume(float v);  // master, 0..1

    // Adds frames of interleaved stereo float at `rate` Hz into out (which the caller zeroed).
    void mix(float* out, int frames, int rate);
    int voices() const;  // playing one-shot voices (tests, HUD debug)

private:
    struct Voice {
        const Wav* wav = nullptr;
        int entity = 0, channel = 0;
        float volume = 1, attenuation = 1, pos[3] = {0, 0, 0};
        double at = 0;  // position in source samples
        bool loop = false;
    };
    void gains(const Voice& v, float& left, float& right) const;  // SND_Spatialize
    mutable std::mutex m_;
    std::vector<Voice> voices_, statics_;
    Voice ambients_[kAmbients];
    float origin_[3] = {0, 0, 0}, right_[3] = {0, 1, 0};
    int self_ = -1;
    float volume_ = 0.7f;
};

}  // namespace qw
