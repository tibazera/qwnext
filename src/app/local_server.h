// The server behind the console command `map NAME`: MVDSV inside this program (src/server/host.c), on 127.0.0.1 only.
// The game it runs, KTX, comes in server/ next to the program (tools/build-server.sh).
#pragma once

#include <SDL3/SDL.h>

#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "demo/qwd.h"
#include "fs/vfs.h"
#include "net/udp.h"
#include "server/host.h"

namespace qw {

class LocalServer {
public:
    LocalServer() = default;
    LocalServer(const LocalServer&) = delete;
    LocalServer& operator=(const LocalServer&) = delete;
    ~LocalServer() { stop(); }

    // The name goes into the server's command line, so only what map files use passes.
    static bool safeMap(const std::string& map) {
        return !map.empty() && map.size() < 64 && map.find("..") == std::string::npos && map[0] != '-' && map[0] != '+' && map[0] != '/' &&
               map.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-+.[]()!~/") == std::string::npos;
    }

    // Starts the server on the map and waits until it answers. Returns its address, or "" with the reason in err.
    std::string start(const std::string& programDir, const std::string& basedir, const std::string& map, std::string& err) {
        namespace fs = std::filesystem;
        stop();
        std::error_code ec;
        const std::string game = programDir + "server/" + kMod;
        if (!fs::is_directory(utf8Path(game), ec)) { err = "the game of the local server is missing: " + game; return {}; }
        // MVDSV reads the mod from the Quake folder. Our copy has its own name, so a KTX the user already has stays as it is.
        const fs::path mod = utf8Path(basedir) / kMod;
        fs::copy(utf8Path(game), mod, fs::copy_options::recursive | fs::copy_options::update_existing, ec);
        // Once the server has run, its qwprogs is in use and cannot be written; the copy is already there.
        if (ec && !port_) { err = "cannot copy KTX to the Quake folder: " + ec.message(); return {}; }

        // The server does not read qwnext/, so a map of that folder goes into the copy.
        if (const fs::path ours = utf8Path(basedir) / kOwnFolder / "maps" / utf8Path(map + ".bsp"); fs::is_regular_file(ours, ec)) {
            fs::create_directories((mod / "maps" / utf8Path(map)).parent_path(), ec);
            fs::copy_file(ours, mod / "maps" / utf8Path(map + ".bsp"), fs::copy_options::update_existing, ec);
        } else if (artInstalled(utf8Path(basedir) / kOwnFolder)) {
            // MVDSV cannot see the client's art archives. Only materialize maps that came from the pack.
            const std::string path = "maps/" + map + ".bsp";
            Vfs files(basedir, "");
            if (const auto bytes = files.readArt(path)) {
                const auto target = mod / utf8Path(path);
                fs::create_directories(target.parent_path(), ec);
                std::ofstream out(target, std::ios::binary);
                if (!out.write(reinterpret_cast<const char*>(bytes->data()), bytes->size()) || !out.flush()) {
                    err = "cannot copy the map to the local server";
                    return {};
                }
            }
        }

        if (!port_) port_ = freeUdpPort();  // kept: the server starts once and then changes map
        if (!port_) { err = "no free port for the local server"; return {}; }
        const std::string portText = std::to_string(port_), address = "127.0.0.1:" + portText;
        const std::vector<const char*> args = {"qwnext", "-basedir", basedir.c_str(), "-game", kMod, "-ip", "127.0.0.1", "-port", portText.c_str(),
                                               "-nopriority", "-noconinput", "-mem", "128", "+set", "k_defmap", map.c_str(), "+map", map.c_str()};  // k_defmap: KTX goes there while the server is empty
        if (!qwserver_start(static_cast<int>(args.size()), args.data(), map.c_str())) { err = "the local server ended with an error: open QWNext again to use it"; return {}; }
        running_ = true;

        const auto to = Addr::resolve(address);
        UdpSocket probe;
        std::vector<uint8_t> reply;
        Addr from;
        static const uint8_t ask[] = "\xff\xff\xff\xffstatus\n";
        for (const Uint64 end = SDL_GetTicks() + 5000; to && SDL_GetTicks() < end;) {
            if (qwserver_dead()) { err = "the local server closed while opening " + map; stop(); return {}; }
            probe.send(*to, ask, sizeof ask - 1);
            if (probe.recv(reply, from, 50) && from == *to && std::string(reply.begin(), reply.end()).find("\\map\\" + map) != std::string::npos) return address_ = address;
            SDL_Delay(20);
        }
        err = "the local server did not answer";
        stop();
        return {};
    }

    const std::string& address() const { return address_; }  // "" when not running

    void stop() {
        address_.clear();
        if (running_) qwserver_stop();
        running_ = false;
    }

private:
    static constexpr const char* kMod = "qwnext-ktx";
    bool running_ = false;
    uint16_t port_ = 0;
    std::string address_;
};

}  // namespace qw
