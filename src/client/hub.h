// The demos that hub.quakeworld.nu knows of: its list, and one of them fetched into the player's folder. Asked only when
// the player opens that list. What comes from the network is checked here: see docs/modulos/ui.md.
#pragma once
#include <functional>
#include <future>
#include <string>
#include <utility>
#include <vector>

namespace qw {

struct HubDemo {
    std::string file, url;             // file: a plain name ending in .mvd or .qwd, safe to write
    std::string players, match, date;  // "a vs b", "duel, dm6", local time
};
std::vector<HubDemo> parseHubDemos(const std::string& json);

// A map that a demo needs and the player does not have ("maps/dm6.bsp"), from maps.quakeworld.nu into qw/maps.
// Give it to a thread. "" when it is there, otherwise what went wrong.
std::string fetchMap(const std::function<bool(const std::vector<std::string>&)>& run, const std::string& map, const std::string& basedir);
std::string hubSaved(const std::string& folder, const std::string& file);  // where this demo already is, packed or not; "" if nowhere
bool plainMapName(const std::string& map);  // safe to ask for and to write

class Hub {
public:
    using Run = std::function<bool(const std::vector<std::string>&)>;  // a program with its arguments; true when it ended well
    explicit Hub(Run run) : run_(std::move(run)) {}
    void refresh(const std::string& folder);  // asks for the list, at most once a minute; the files go through `folder`
    void fetch(const HubDemo& d, const std::string& folder, bool pack);  // pack: kept as .mvdz
    bool poll();                              // every frame: true when the list or a file has just come, or failed
    bool busy() const { return list_.valid() || file_.valid(); }
    const std::vector<HubDemo>& demos() const { return demos_; }
    std::string takeFile() { return std::exchange(ready_, {}); }  // the demo that has just come, its whole path
    const std::string& error() const { return error_; }           // of the last thing asked
private:
    struct List { bool ok = false; std::vector<HubDemo> demos; };
    Run run_;
    std::future<List> list_;
    std::future<std::string> file_;
    std::vector<HubDemo> demos_;
    std::string ready_, error_;
    double asked_ = -1e9;
};

}  // namespace qw
