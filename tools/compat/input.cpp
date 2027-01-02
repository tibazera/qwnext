// Mouse, sound mixer and frame pacing over made-up input: compared with rust/crates/qwcore/examples/input.rs.
// exp() and pow() are not the same in every library, so the numbers are compared with a tolerance.
#include <algorithm>
#include <cstdio>
#include <iterator>
#include <map>
#include <string>
#include <vector>

#include "client/mouse.h"
#include "client/pacing.h"
#include "client/sound.h"

using namespace qw;

static uint32_t state = 7;
static uint32_t rnd() { state = state * 1664525u + 1013904223u; return state >> 8; }
static int range(int lo, int hi) { return lo + static_cast<int>(rnd() % static_cast<uint32_t>(hi - lo + 1)); }

static void mouse() {
    const char* names[] = {"m_filter", "m_accel", "m_accel_senscap", "m_accel_type", "m_accel_distance_mode", "m_accel_smooth_halflife",
                           "m_accel_smooth", "m_accel_offset", "m_accel_power", "m_accel_cap_type", "m_accel_legacy", "m_accel_classic_offset",
                           "m_accel_classic_accel", "m_accel_classic_exponent", "m_accel_classic_cap", "m_accel_linear_cap", "m_accel_linear_accel",
                           "m_accel_linear_offset", "m_accel_natural_offset", "m_accel_natural_limit", "m_accel_natural_accel", "m_accel_jump_input",
                           "m_accel_jump_output", "m_accel_jump_smooth", "m_accel_sync_speed", "m_accel_sync_motivity", "m_accel_sync_smooth",
                           "m_accel_sync_gamma", "m_accel_sync_min", "m_accel_sync_max", "m_accel_power_offset", "m_accel_power_exponent",
                           "m_accel_power_scale", "m_accel_power_cap"};
    const char* values[] = {"0", "0", "0", "1", "1", "2", "0.5", "1.5", "0.1", "0.05", "3", "10", "-1", "nan", "", "1e3", "0.25x"};
    const char* points[] = {"", "10,2;0,1", "0,1;5,1.5;5,2;20,3", "1,1", "x,1;2,2;3,3", "1,2z;4, 5;9 ,1", "1;2,2", " 3,1;-1,4;8,0.5"};
    for (int round = 0; round < 1200; round++) {
        std::map<std::string, std::string> v;
        for (const char* n : names) v[n] = values[rnd() % std::size(values)];
        v["m_accel_type"] = std::to_string(range(0, 8));
        v["m_accel_custom_points"] = points[rnd() % std::size(points)];
        const MouseVar var = [&](const char* n) -> const std::string& { return v[n]; };
        for (int k = 0; k < 6; k++) {
            const double speed = range(0, 4000) / 50.0;
            std::printf("accel %d %d %.9e\n", round, k, mouseAccel(speed, var));
        }
        Mouse m;
        for (int k = 0; k < 12; k++) {
            const float dx = static_cast<float>(range(0, 2) ? range(-40, 40) : 0), dy = static_cast<float>(range(0, 2) ? range(-40, 40) : 0);
            const double seconds = range(0, 200) / 10000.0;
            const float sens = static_cast<float>(range(1, 60)) / 10;
            const Mouse::Move to = m.step(dx, dy, seconds, sens, var);
            std::printf("step %d %d %.9e %.9e\n", round, k, to.x, to.y);
        }
    }
    for (int l = 0; l < 2; l++) for (int r = 0; r < 2; r++) for (int last = 0; last < 2; last++) for (int socd = -1; socd < 5; socd++)
        std::printf("side 0 0 %d\n", sideOf(l, r, last, socd));
    for (int round = 0; round < 40; round++) {
        MouseRate rate;
        uint64_t at = 1000;
        const uint64_t gap = 1000000000ull / static_cast<uint64_t>(range(100, 9000));
        for (int k = 0; k < 9000; k++) {
            at += range(0, 400) ? gap * static_cast<uint64_t>(range(1, range(0, 9) ? 1 : 3)) : static_cast<uint64_t>(range(0, 30000000));
            const int dx = range(-6, 6), dy = range(-3, 3);
            rate.add(at, static_cast<float>(dx), static_cast<float>(dy));
        }
        const MouseRate::Result got = rate.result();
        std::printf("rate %d %d %d %d %.9e\n", round, got.hz, got.reached, got.full, got.gap);
    }
}

static void pacing() {
    for (int k = 0; k < 6000; k++) {
        const double hz = k / 2.0;
        std::printf("fps %d %d", k, variableFps(hz));
        for (const int fps : smoothFps(hz)) std::printf(" %d", fps);
        std::printf("\n");
    }
    uint64_t due = 0, now = 0;
    for (int k = 0; k < 2000; k++) {
        now += static_cast<uint64_t>(range(0, range(0, 9) ? 600 : 9000));
        std::printf("due %d 0 %llu\n", k, static_cast<unsigned long long>(due = nextDue(range(0, 99) ? due : due + 5000, now, 250)));
    }
}

static void sound() {
    for (int kind = 0; kind < 16; kind++) for (unsigned dice = 0; dice < 20; dice++) {
        const char* s = tempEventSound(kind, dice);
        std::printf("temp %d %u %s\n", kind, dice, s ? s : "-");
    }
    std::vector<Wav> good;
    for (int n = 0; n < 600; n++) {  // files, whole and spoilt
        std::vector<uint8_t> f;
        const auto tag = [&](const char* t) { f.insert(f.end(), t, t + 4); };
        const auto u32 = [&](uint32_t v) { for (int k = 0; k < 4; k++) f.push_back(static_cast<uint8_t>(v >> (8 * k))); };
        const auto u16 = [&](uint32_t v) { f.push_back(static_cast<uint8_t>(v)), f.push_back(static_cast<uint8_t>(v >> 8)); };
        const uint32_t channels = static_cast<uint32_t>(range(1, 2)), bits = range(0, 1) ? 8 : 16, rate = static_cast<uint32_t>(range(0, 9) ? range(8000, 48000) : range(0, 200000));
        const int size = range(0, 300);
        tag("RIFF"), u32(0), tag("WAVE"), tag("fmt "), u32(16), u16(1), u16(channels), u32(rate), u32(0), u16(0), u16(bits);
        if (range(0, 2) == 0) tag("LIST"), u32(3), u32(0);
        tag("data"), u32(static_cast<uint32_t>(size));
        for (int k = 0; k < size + (size & 1); k++) f.push_back(static_cast<uint8_t>(rnd()));
        if (range(0, 1)) { tag("cue "), u32(28), u32(static_cast<uint32_t>(range(0, 1))); for (int k = 0; k < 5; k++) u32(0); u32(static_cast<uint32_t>(range(0, 200))); }
        if (range(0, 2) == 0) f[rnd() % f.size()] = static_cast<uint8_t>(rnd());
        if (range(0, 4) == 0) f.resize(rnd() % f.size());
        const auto w = loadWav(f);
        if (!w) { std::printf("wav %d 0 -1\n", n); continue; }
        float sum = 0;
        for (const float s : w->samples) sum = sum * 0.5f + s;
        std::printf("wav %d %zu %d %d %.9e\n", n, w->samples.size(), w->rate, w->loopStart, sum);
        if (!w->samples.empty() && good.size() < 40) good.push_back(*w);
    }
    Mixer m;
    const auto any = [&] { return &good[rnd() % good.size()]; };
    const auto place = [&](float* p) { for (int k = 0; k < 3; k++) p[k] = static_cast<float>(range(-900, 900)); };
    for (int k = 0; k < 4000; k++) {
        float p[3], right[3] = {0, 1, 0};
        place(p);
        switch (range(0, 9)) {
        case 0: if (range(0, 1)) right[0] = 1, right[1] = 0; m.setListener(p, right, range(0, 3)); break;
        case 1: { const int e = range(0, 5), c = range(0, 3); m.stop(e, c); break; }
        case 2: m.setVolume(static_cast<float>(range(-1, 12)) / 10); break;
        case 3: { const int which = range(0, 1); const Wav* w = range(0, 5) ? any() : nullptr; m.setAmbient(which, w, static_cast<float>(range(0, 10)) / 10, 0.05f); break; }
        case 4:
            if (range(0, 20) == 0) m.clear();
            else if (range(0, 20) == 0) {
                std::vector<Mixer::Static> s(static_cast<size_t>(range(0, 3)));
                for (Mixer::Static& one : s) { place(p); one.wav = any(); one.volume = static_cast<float>(range(0, 10)) / 10; one.attenuation = static_cast<float>(range(0, 6)) / 2; std::copy(p, p + 3, one.pos); }
                m.setStatics(s);
            }
            break;
        default: { const int e = range(0, 5), c = range(0, 3); const Wav* w = any(); const float v = static_cast<float>(range(0, 10)) / 10, a = static_cast<float>(range(0, 4)) / 2; m.start(e, c, w, v, a, p); }
        }
        float out[32] = {}, l = 0, r = 0;
        const int rates[] = {44100, 48000, 96000};
        m.mix(out, 16, rates[rnd() % 3]);
        for (int f = 0; f < 16; f++) l = l * 0.5f + out[2 * f], r = r * 0.5f + out[2 * f + 1];
        std::printf("mix %d %zu %.9e %.9e\n", k, m.voices(), l, r);
    }
}

int main() { mouse(); pacing(); sound(); }
