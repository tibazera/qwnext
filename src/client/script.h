// The scripting of Quake configs: $names, if, calculations, and which weapon a list of them picks. No I/O: the client
// runs the commands. Rules after ezQuake's cmd.c, cl_input.c and teamplay.c.
#pragma once
#include <array>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <vector>

namespace qw {

// Names are case-insensitive in Quake: everything is looked up in lower case.
std::string lowerName(std::string s);

// The value of a macro or cvar, by lower-case name.
using Lookup = std::function<std::optional<std::string>(const std::string&)>;

// $NAME outside quotes becomes its value. NAME runs to a space or the next '$', and its longest beginning that has a
// value counts: "$qtdm2$qt" is "\"dm2\"". Unknown names stay as they are.
std::string expandNames(const std::string& line, const Lookup& value);

// if A OP B [then] COMMAND [else COMMAND], already split and expanded. The command to run ("" = none), or nothing if the
// line is wrong. OP: = == != <> > < >= <= isin !isin =~ !~. Also if (A OP B and A OP B...) then ..., with 'text' in quotes.
std::optional<std::string> ifCommand(const std::vector<std::string>& words);

// set_calc NAME A OP B, or A alone: + - * / % div and or. Nothing if it cannot be worked out.
std::optional<std::string> calculate(const std::vector<std::string>& words, const Lookup& value = {});
// A whole expression: numbers, names of variables, ( ) ! - * / % + < <= > >= == != and or. No value = not understood.
std::optional<std::string> evaluate(const std::string& text, const Lookup& value = {});
bool validPlace(const std::string& element, const std::string& target, const Lookup& value);
bool validRate(const std::string& s);
std::optional<double> demoMultiplier(const std::string& percent);
std::optional<std::vector<std::string>> matchingNames(const std::string& pattern, const std::map<std::string, std::string>& vars);
bool recordName(const std::string& name);
std::string easyRecordName(const std::string& date, const std::string& map, const std::vector<std::string>& players);

std::string numberText(double v);  // as Quake prints a cvar: no zeros at the end

// Quake's own characters: $x8d, $R and friends; ^x (not in chat) for x in the second colour.
std::string funChars(const std::string& s, bool chat);
// The "$" code that a key with Ctrl types (con_funchars_mode): leds, brackets, yellow numbers. "" = none.
std::string funKey(char key);

// The text without its colour codes: &cRGB, &r and the {} around coloured words. For what cannot show them.
std::string plainText(const std::string& s);
// A message made of parts ("a: b. c 12 s"): each part in the language of T, which gives back what it does not know. Of a part
// with a value at its end, the words before the value.
std::string translatedParts(const std::string& s, const std::function<std::string(const std::string&)>& t);
// ezQuake's cvar_in and alias_in (in) and cvar_out and alias_out: `piece` put before `text` (options 1: after; 2: only if it is not
// there yet) or its first copy taken out (options 1: only looked for). Nothing when there is nothing to do.
std::optional<std::string> spliced(std::string text, const std::string& piece, int options, bool in);

// The text in pieces of one colour: &cRGB starts one, &r ends it. css: "#rrggbb", or normal where there is none. Never empty.
struct TextRun {
    std::string css, text;
    bool operator==(const TextRun&) const = default;
};
std::vector<TextRun> colorRuns(const std::string& s, const std::string& normal);

// The commands of an alias with %1..%9 (its arguments), %0 (its name), %* (all of them) filled in.
// A link of a page, qw://HOST[:PORT][/join, /observe, /spectate or /qtv[/PASSWORD]], as a command line: "join HOST:PORT".
// Empty for anything else: whoever wrote the page chose it, so it may only name an address.
std::string linkCommand(const std::string& url);
std::string aliasArguments(const std::string& body, const std::vector<std::string>& words);

// The colour over the view (red, green, blue, strength, 0..1): pain (red, paler when the armour took it), an item just taken,
// and the powerup held, by its bit in STAT_ITEMS. strength: the v_...cshift settings.
std::array<float, 4> screenTint(int items, double damage, bool armour, double bonus, const std::function<double(const char*)>& strength);

// A line of the server as shown: level 3 (chat) starts again at a carriage return and loses its {}; the colour codes stay (colorRuns, plainText); "" = not to be shown.
std::string printLine(int level, const std::string& raw);

// cvars that exist only for scripts and messages, with ezQuake's defaults.
const std::map<std::string, std::string>& scriptDefaults();
// A name that only ezQuake's own settings have (gl_..., vid_...): never a command of the server.
bool graphicsName(const std::string& name);

// The first weapon (1 axe to 8 lightning) of the list that the player has with ammunition for a shot, or `otherwise`.
using WeaponOrder = std::array<int, 10>;
int bestWeapon(const WeaponOrder& order, const std::array<int, 32>& stats, int otherwise);
// The weapon in hand by STAT_ACTIVEWEAPON, 0 = none.
int heldWeapon(const std::array<int, 32>& stats);
// The whole answer to `weapon ...`: numbers in order, or 10 / 12 for the next / previous one. False if a word is no number.
bool readWeapons(const std::vector<std::string>& words, const std::array<int, 32>& stats, WeaponOrder& order);

// demo_jump_status: what to look for in a demo, as in ezQuake. "rl", "ya", "quad": held; "+rl": in hand; "h<1", "a>100", "s=", "n",
// "r", "c": health, armor and ammo; "!" before one: not. All must hold; "A or B" counts as one.
struct StatusSearch {
    struct Term { int stat = 0; char how = 0; int value = 0; bool negated = false; };
    std::vector<std::vector<Term>> all;  // each: any of these
    static std::optional<StatusSearch> parse(const std::vector<std::string>& words, std::string& wrong);  // words[0] is the command
    bool holds(const std::array<int, 32>& stats) const;
};

}  // namespace qw
