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
// lost: r_tracker_positive_enemy_suicide 0 (an enemy's suicide wears the bad colour, a mate's the good one).
const char* trackerColor(const Obituary& o, bool killerOurs, bool victimOurs, bool killerUs, bool victimUs, bool lost = false);

// Capture the flag: the player of `names` that the line begins with took ('t'), dropped ('d') or captured ('c') a flag.
struct FlagEvent { std::string player; char what = 0; };
std::optional<FlagEvent> readFlag(const std::string& line, const std::vector<std::string>& names);
// ezQuake's "090" (each digit 0 to 9) as "#RRGGBB"; "R G B" is fine too. "" when it is neither.
std::string trackerRgb(const std::string& text);

// ezQuake's names for frags in a row without dying ("on a killing spree" from 5), "" for fewer. exact: only when `frags` is the number that earns the name.
std::string streakName(int frags, bool exact);

// The line with the two names in colour (&cRGB...&r). css "#rrggbb", "" = left as it is; dark ones are made light enough to read.
std::string colourNames(std::string line, const std::string& a, const std::string& cssA, const std::string& b, const std::string& cssB);

}  // namespace qw
