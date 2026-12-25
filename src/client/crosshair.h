// The crosshair drawn from numbers (crosshairvec, as in unezQuake): lines, dot and rings, smooth at any size.
#pragma once
#include <functional>
#include <optional>
#include <string>

#include "world/picture.h"

namespace qw {

// The name of its picture: every number that shapes it is in there, so another shape is another name. `rim` is the
// outline alone. cvar reads crosshairvec_*.
std::string vectorCrossName(const std::function<std::string(const std::string&)>& cvar, int size, bool rim);
// "crossvec/..." drawn in white with the coverage as alpha; nothing for any other name.
std::optional<Picture> vectorCross(const std::string& name);

}  // namespace qw
