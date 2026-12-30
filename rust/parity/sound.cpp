// The steps that rust/crates/qwcore/examples/sound_state.rs wrote, done by the C++ client: see parity/sound.sh.
#include "client/sound.h"

#include <cstdio>
#include <cstring>
#include <deque>
#include <fstream>
#include <iostream>
#include <sstream>

static float number(std::istream& in) {
    uint32_t bits = 0;
    in >> std::hex >> bits >> std::dec;
    float f;
    std::memcpy(&f, &bits, 4);
    return f;
}

static void show(float f) {
    uint32_t bits;
    std::memcpy(&bits, &f, 4);
    std::printf(" %08x", bits);
}

int main(int argc, char** argv) {
    if (argc != 2) return 2;
    std::ifstream file(argv[1]);
    std::deque<qw::Wav> wavs;
    std::vector<qw::Mixer::Static> statics;
    qw::Mixer mixer;
    for (std::string line, what; std::getline(file, line);) {
        std::istringstream in(line);
        in >> what;
        if (what == "wav") {
            std::string hex;
            in >> hex;
            std::vector<uint8_t> data;
            for (size_t i = 0; i + 1 < hex.size(); i += 2) data.push_back(static_cast<uint8_t>(std::stoi(hex.substr(i, 2), nullptr, 16)));
            const auto wav = qw::loadWav(data);
            if (!wav) { std::puts("refused"); continue; }
            std::printf("%d %d", wav->rate, wav->loopStart);
            for (const float s : wav->samples) show(s);
            std::puts("");
            wavs.push_back(*wav);
        } else if (what == "start") {
            int entity, channel, wav;
            in >> entity >> channel >> wav;
            const float volume = number(in), attenuation = number(in);
            const float at[3] = {number(in), number(in), number(in)};
            mixer.start(entity, channel, &wavs[static_cast<size_t>(wav)], volume, attenuation, at);
        } else if (what == "stop") {
            int entity, channel;
            in >> entity >> channel;
            mixer.stop(entity, channel);
        } else if (what == "listen") {
            int own;
            in >> own;
            const float at[3] = {number(in), number(in), number(in)}, right[3] = {number(in), number(in), number(in)};
            mixer.setListener(at, right, own);
        } else if (what == "static") {
            int wav;
            in >> wav;
            const float volume = number(in), attenuation = number(in);
            statics.push_back({&wavs[static_cast<size_t>(wav)], volume, attenuation, {number(in), number(in), number(in)}});
            mixer.setStatics(statics);
        } else if (what == "nostatics") {
            statics.clear();
            mixer.setStatics(statics);
        } else if (what == "ambient") {
            int which, wav;
            in >> which >> wav;
            const float volume = number(in), step = number(in);
            mixer.setAmbient(static_cast<size_t>(which), wav < 0 ? nullptr : &wavs[static_cast<size_t>(wav)], volume, step);
        } else if (what == "volume") {
            mixer.setVolume(number(in));
        } else if (what == "event") {
            int type;
            unsigned dice;
            in >> type >> dice;
            const char* name = qw::tempEventSound(type, dice);
            std::puts(name ? name : "silent");
        } else if (what == "mix") {
            int count, rate;
            in >> count >> rate;
            std::vector<float> out(static_cast<size_t>(count) * 2);
            mixer.mix(out.data(), count, rate);
            std::printf("%d", mixer.voices());
            for (const float s : out) show(s);
            std::puts("");
        }
    }
}
