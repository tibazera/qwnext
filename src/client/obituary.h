// The server's death messages (KTX, KTPro and the original game), for the frag list on screen and the arsenal's count.
#pragma once
#include <optional>
#include <string>
#include <vector>

namespace qw {

struct Obituary {
    std::string killer, victim;  // killer "" = nobody (a fall, lava) or a teammate the message does not name; victim "" likewise
    std::string weapon;          // axe, sg, ssg, ng, sng, gl, rl, lg, or tele, stomp, squish, rail, water, slime, lava, fall, trap, team, ""
    bool suicide = false, teamkill = false;
};

// Nothing when the line is not a death of one of `names` (the players, as printed).
std::optional<Obituary> readObituary(const std::string& line, const std::vector<std::string>& names);

// The r_tracker_color_* that a death wears: killerOurs and victimOurs say who is on our side, killerUs and victimUs who is the
// player shown. "" when nobody of ours took part.
const char* trackerColor(const Obituary& o, bool killerOurs, bool victimOurs, bool killerUs, bool victimUs);
// ezQuake's "090" (each digit 0 to 9) as "#RRGGBB"; "R G B" is fine too. "" when it is neither.
std::string trackerRgb(const std::string& text);

// ezQuake's names for frags in a row without dying ("on a killing spree" from 5), "" for fewer. exact: only when `frags` is the number that earns the name.
std::string streakName(int frags, bool exact);

}  // namespace qw
