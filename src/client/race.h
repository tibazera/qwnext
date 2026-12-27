// Speed jump: what a run was made of (where, how fast, which keys, where the mouse looked), kept to be seen again.
// The server times the run (KTX: "//ktx race start", "cp" and "end"); the client writes down what its own player did.
// Nothing here draws or touches the disk.
#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace qw {

struct RaceRoute {
    std::string name;                           // "Ztricks: 1st room"
    std::vector<std::array<float, 3>> nodes;    // the start, the places to pass, the end
    int timeout = 0;                            // seconds
};
std::vector<RaceRoute> raceRoutes(const std::string& text);  // race/routes/MAP.route of KTX

enum RaceKey : uint8_t { kRaceForward = 1, kRaceBack = 2, kRaceLeft = 4, kRaceRight = 8, kRaceJump = 16 };

struct RaceStep {
    float t = 0;  // seconds since the start
    float at[3] = {0, 0, 0}, velocity[3] = {0, 0, 0};
    float yaw = 0, pitch = 0;
    uint8_t keys = 0;
    float speed() const;  // over the floor, units a second
};

struct RaceJump { float t = 0, speed = 0; float at[3] = {0, 0, 0}; };

struct RaceRun {
    std::string map, route, player, date;  // date: 20261226200159, as the server says it, or of this computer
    float time = 0;                        // the server's; 0: did not get to the end
    std::vector<RaceStep> steps;

    bool finished() const { return time > 0; }
    float length() const { return finished() || steps.empty() ? time : steps.back().t; }
    bool before(const RaceRun& other) const;  // in a list: the best time first, then what did not finish, the newest first
    std::vector<RaceJump> jumps() const;
    size_t stepAt(float t) const;          // the last step at or before t
    RaceStep at(float t) const;            // between two steps, for a picture that moves smoothly
    float topSpeed() const;
    std::string text() const;
    static std::optional<RaceRun> parse(const std::string& text);
};

// The route a run went: the one whose start is nearest to where it began; of several, the one that ends nearest.
const RaceRoute* raceRouteOf(const std::vector<RaceRoute>& routes, const RaceRun& run);

// The name of a course somebody laid out themselves: that of the run in KNOWN between the same two places (the start alone
// while RUN goes on), else a new one: "dm3", "dm3 (2)"...
std::string ownRoute(const std::vector<RaceRun>& known, const RaceRun& run, const std::string& map);

class RaceRecorder {
public:
    static constexpr float kEvery = 0.008f, kLongest = 600;  // a step each 8 ms, and one at every key pressed or let go
    // A line the server put in the console. true: it was one of a race.
    bool line(const std::string& text, double now);
    void frame(double now, const float* at, const float* velocity, float yaw, float pitch, uint8_t keys);
    void drop();  // left the game: what there is of the run is kept as one that did not finish
    bool running() const { return on_; }
    const RaceRun& run() const { return run_; }
    std::optional<RaceRun> take();  // a run that has just ended, at the finish or not (time 0)

private:
    bool on_ = false;
    std::optional<RaceRun> done_;
    double began_ = 0;
    RaceRun run_;
};

}  // namespace qw
