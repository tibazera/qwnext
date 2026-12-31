#pragma once
#include <SDL3/SDL_timer.h>
#include <SDL3/SDL_atomic.h>

namespace qw {
inline void waitFrameUntil(Uint64 deadline) {
    Uint64 now = SDL_GetTicksNS();
    // SDL_DelayPrecise always sleeps at least once; sub-millisecond frames need a short spin.
    if (deadline > now + 1000000) SDL_DelayPrecise(deadline - now - 500000);
    while (SDL_GetTicksNS() < deadline) SDL_CPUPauseInstruction();
}
}
