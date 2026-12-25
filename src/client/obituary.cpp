#include "client/obituary.h"

#include "client/settings.h"

#include <cctype>
#include <cstdio>

#include <utility>

namespace qw {
namespace {
enum Kind { By, Kills, Alone, Suicide, Mate, KillsMate };  // Y killed X, X killed Y, X died, X killed themself, a teammate killed X, X killed a teammate
constexpr struct { Kind kind; const char *before, *after, *weapon; } kLines[] = {
    {By, " was ax-murdered by ", "", "axe"}, {By, " was axed to pieces by ", "", "axe"},
    {By, " chewed on ", "'s boomstick", "sg"}, {By, " was lead poisoned by ", "", "sg"},
    {By, " ate 2 loads of ", "'s buckshot", "ssg"}, {By, " ate 8 loads of ", "'s buckshot", "ssg"},
    {By, " was nailed by ", "", "ng"}, {By, " was body pierced by ", "", "ng"},
    {By, " was punctured by ", "", "sng"}, {By, " was perforated by ", "", "sng"}, {By, " was ventilated by ", "", "sng"}, {By, " was straw-cuttered by ", "", "sng"},
    {By, " eats ", "'s pineapple", "gl"}, {By, " was gibbed by ", "'s grenade", "gl"},
    {By, " rides ", "'s rocket", "rl"}, {By, " was gibbed by ", "'s rocket", "rl"}, {By, " was brutalized by ", "'s quad rocket", "rl"},
    {By, " was smeared by ", "'s quad rocket", "rl"}, {Kills, " rips ", " a new one", "rl"},
    {By, " accepts ", "'s shaft", "lg"}, {By, " accepts ", "'s discharge", "lg"}, {By, " drains ", "'s batteries", "lg"}, {By, " gets a natural disaster from ", "", "lg"},
    {By, " was railed by ", "", "rail"}, {By, " was instagibbed by ", "", "rail"},
    {By, " was telefragged by ", "", "tele"}, {Mate, " was telefragged by his teammate", "", "tele"}, {Mate, " was telefragged by her teammate", "", "tele"},
    {By, " softens ", "'s fall", "stomp"}, {By, " tried to catch ", "", "stomp"}, {By, " was crushed by ", "", "stomp"}, {By, " was jumped by ", "", "stomp"},
    {By, " was literally stomped into particles by ", "", "stomp"}, {Kills, " stomps ", "", "stomp"},
    {Mate, " was crushed by his teammate", "", "stomp"}, {Mate, " was crushed by her teammate", "", "stomp"},
    {Mate, " was jumped by his teammate", "", "stomp"}, {Mate, " was jumped by her teammate", "", "stomp"},
    {Kills, " squishes ", "", "squish"}, {KillsMate, " squished a teammate", "", "squish"}, {Alone, " was squished", "", "squish"},
    {KillsMate, " mows down a teammate", "", "team"}, {KillsMate, " checks his glasses", "", "team"}, {KillsMate, " checks her glasses", "", "team"},
    {KillsMate, " gets a frag for the other team", "", "team"}, {KillsMate, " loses another friend", "", "team"},
    {Suicide, " tries to put the pin back in", "", "gl"}, {Suicide, " becomes bored with life", "", "rl"}, {Suicide, " discovers blast radius", "", "rl"},
    {Suicide, " electrocutes himself", "", "lg"}, {Suicide, " electrocutes herself", "", "lg"}, {Suicide, " railcutes himself", "", "rail"}, {Suicide, " railcutes herself", "", "rail"},
    {Suicide, " discharges into the slime", "", "lg"}, {Suicide, " discharges into the lava", "", "lg"}, {Suicide, " discharges into the water", "", "lg"},
    {Suicide, " heats up the water", "", "lg"}, {Suicide, " suicides", "", ""},
    {Alone, " sleeps with the fishes", "", "water"}, {Alone, " sucks it down", "", "water"},
    {Alone, " gulped a load of slime", "", "slime"}, {Alone, " can't exist on slime alone", "", "slime"},
    {Alone, " burst into flames", "", "lava"}, {Alone, " turned into hot slag", "", "lava"}, {Alone, " visits the Volcano God", "", "lava"},
    {Alone, " cratered", "", "fall"}, {Alone, " fell to his death", "", "fall"}, {Alone, " fell to her death", "", "fall"},
    {Alone, " blew up", "", "trap"}, {Alone, " was spiked", "", "trap"}, {Alone, " was zapped", "", "trap"}, {Alone, " ate a lavaball", "", "trap"},
    {Alone, " died", "", ""}, {Alone, " tried to leave", "", ""},
};
}  // namespace

std::optional<Obituary> readObituary(const std::string& line, const std::vector<std::string>& names) {
    for (const std::string& a : names) {
        if (a.empty() || !line.starts_with(a)) continue;
        const std::string_view rest = std::string_view(line).substr(a.size());
        for (const auto& l : kLines) {
            if (!rest.starts_with(l.before)) continue;
            const std::string_view tail = rest.substr(std::string_view(l.before).size());
            if (l.kind == Alone || l.kind == Suicide || l.kind == Mate || l.kind == KillsMate) {
                if (!tail.empty()) continue;
                Obituary o{l.kind == KillsMate ? a : "", l.kind == KillsMate ? "" : a, l.weapon, l.kind == Suicide, l.kind == Mate || l.kind == KillsMate};
                return o;
            }
            for (const std::string& b : names) {  // "'" alone after a name that ends in s; "!" closes KTX's instagib lines
                if (b.empty() || !tail.starts_with(b)) continue;
                std::string_view end = tail.substr(b.size());
                if (end.ends_with('!')) end.remove_suffix(1);
                const std::string_view after = l.after;
                if (end != after && !(after.starts_with("'s") && end.starts_with("'") && end.substr(1) == after.substr(2))) continue;
                return l.kind == By ? Obituary{b, a, l.weapon} : Obituary{a, b, l.weapon};
            }
        }
    }
    return std::nullopt;
}

const char* trackerColor(const Obituary& o, bool killerOurs, bool victimOurs, bool killerUs, bool victimUs, bool lost) {
    if (o.suicide) return victimUs || (o.victim.empty() && killerUs) ? "suicide" : (victimOurs || (o.victim.empty() && killerOurs)) != lost ? "bad" : "good";
    if (o.teamkill) return killerOurs || victimOurs ? "tkbad" : "tkgood";
    if (killerUs) return "myfrag";
    if (victimUs) return "fragonme";
    return killerOurs ? "good" : victimOurs ? "bad" : "";
}

std::optional<FlagEvent> readFlag(const std::string& line, const std::vector<std::string>& names) {
    const std::string* who = nullptr;
    for (const std::string& n : names)
        if (!n.empty() && line.rfind(n + " ", 0) == 0 && (!who || n.size() > who->size())) who = &n;
    if (!who) return std::nullopt;
    std::string rest = line.substr(who->size());
    for (char& c : rest) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    if (rest.find(" flag") == std::string::npos && rest.find(" key") == std::string::npos) return std::nullopt;
    static const std::pair<const char*, char> kWords[] = {{" captured ", 'c'}, {" capped ", 'c'}, {" got ", 't'}, {" took ", 't'}, {" has taken ", 't'}, {" grabbed ", 't'},
        {" stole ", 't'}, {" lost ", 'd'}, {" tossed ", 'd'}, {" dropped ", 'd'}};
    for (const auto& [word, what] : kWords)
        if (rest.rfind(word, 0) == 0) return FlagEvent{*who, what};
    return std::nullopt;
}

std::string trackerRgb(const std::string& text) {
    int rgb = -1;
    if (text.size() == 3 && text.find_first_not_of("0123456789") == std::string::npos) {
        rgb = 0;
        for (const char c : text) rgb = rgb << 8 | (c - '0') * 255 / 9;
    } else if (!Settings::parseRgb(text, rgb) || rgb < 0) return "";
    char out[8];
    std::snprintf(out, sizeof out, "#%06x", static_cast<unsigned>(rgb) & 0xffffffu);
    return out;
}

std::string streakName(int frags, bool exact) {
    static constexpr std::pair<int, const char*> kNames[] = {{100, "teh chet"}, {50, "the master now"}, {20, "godlike"}, {15, "unstoppable"}, {10, "on a rampage"}, {5, "on a killing spree"}};
    for (const auto& [n, name] : kNames)
        if (frags >= n) return exact && frags != n ? "" : name;
    return "";
}

}  // namespace qw
