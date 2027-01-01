#pragma once

#include <cmath>
#include <cstdlib>

namespace qw {

// The number a player's text says. "nan" and "inf" are 0: std::clamp lets them through, and a letter of that size ends the program.
inline double numberOf(const char* s) { const double v = std::strtod(s, nullptr); return std::isfinite(v) ? v : 0; }
inline float realOf(const char* s) { const float v = std::strtof(s, nullptr); return std::isfinite(v) ? v : 0; }

}  // namespace qw
