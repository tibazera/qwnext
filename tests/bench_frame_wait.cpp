#include "app/frame_wait.h"
#include "client/pacing.h"
#include <cstdio>

int main() {
    for (bool hybrid : {false, true}) {
        constexpr int frames = 3000;
        const Uint64 slice = 1000000000ull / 2156;
        const Uint64 start = SDL_GetTicksNS();
        Uint64 due = start;
        for (int i = 0; i < frames; i++) {
            const Uint64 now = SDL_GetTicksNS();
            if (due > now && due - now <= slice) {
                if (hybrid) qw::waitFrameUntil(due);
                else SDL_DelayPrecise(due-now);
            }
            due = qw::nextDue(due, now, slice);
            const Uint64 end = SDL_GetTicksNS() + 250000;
            while (SDL_GetTicksNS() < end) SDL_CPUPauseInstruction();
        }
        std::printf("%s: %.1f fps (target 2156, simulated render 250 us)\n",hybrid?"absolute wait":"SDL precise",frames*1e9/(SDL_GetTicksNS()-start));
    }
}
