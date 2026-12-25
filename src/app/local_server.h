// The server behind the console command `map NAME`: MVDSV and KTX (both GPLv2) as a hidden child process, on 127.0.0.1 only.
// It comes in server/ next to the program (tools/build-server.sh).
#pragma once

#include <SDL3/SDL.h>

#include <filesystem>
#include <string>
#include <vector>

#include "demo/qwd.h"
#include "fs/vfs.h"
#include "net/udp.h"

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
#ifdef _WIN32
        const std::string exe = programDir + "server/mvdsv.exe";
#else
        const std::string exe = programDir + "server/mvdsv";
#endif
        std::error_code ec;
        if (!fs::is_regular_file(utf8Path(exe), ec)) { err = "the local server is missing: " + exe; return {}; }
        // MVDSV reads the mod from the Quake folder. Our copy has its own name, so a KTX the user already has stays as it is.
        const fs::path mod = utf8Path(basedir) / kMod;
        fs::copy(utf8Path(programDir + "server/" + kMod), mod, fs::copy_options::recursive | fs::copy_options::update_existing, ec);
        if (ec) { err = "cannot copy KTX to the Quake folder: " + ec.message(); return {}; }

        // The server does not read qwnext/, so a map of that folder goes into the copy.
        if (const fs::path ours = utf8Path(basedir) / kOwnFolder / "maps" / utf8Path(map + ".bsp"); fs::is_regular_file(ours, ec)) {
            fs::create_directories((mod / "maps" / utf8Path(map)).parent_path(), ec);
            fs::copy_file(ours, mod / "maps" / utf8Path(map + ".bsp"), fs::copy_options::update_existing, ec);
        }

        const uint16_t port = freeUdpPort();
        if (!port) { err = "no free port for the local server"; return {}; }
        const std::string portText = std::to_string(port), address = "127.0.0.1:" + portText;
        const std::vector<const char*> args = {exe.c_str(), "-basedir", basedir.c_str(), "-game", kMod, "-ip", "127.0.0.1", "-port", portText.c_str(),
                                               "-minimize", "-noerrormsgbox", "+set", "k_defmap", map.c_str(), "+map", map.c_str(), nullptr};  // k_defmap: KTX goes there while the server is empty
        process_ = SDL_CreateProcess(args.data(), false);
        if (!process_) { err = std::string("the local server did not start: ") + SDL_GetError(); return {}; }

        const auto to = Addr::resolve(address);
        UdpSocket probe;
        std::vector<uint8_t> reply;
        Addr from;
        static const uint8_t ask[] = "\xff\xff\xff\xffstatus\n";
        for (const Uint64 end = SDL_GetTicks() + 5000; to && SDL_GetTicks() < end;) {
            int code = 0;
            if (SDL_WaitProcess(process_, false, &code)) { err = "the local server closed while opening " + map; stop(); return {}; }
            probe.send(*to, ask, sizeof ask - 1);
            if (probe.recv(reply, from, 50) && from == *to) return address_ = address;
            SDL_Delay(20);
        }
        err = "the local server did not answer";
        stop();
        return {};
    }

    const std::string& address() const { return address_; }  // "" when not running

    // ponytail: if the client crashes the server stays (its tray icon closes it); a Windows job object would end it too.
    void stop() {
        address_.clear();
        if (!process_) return;
        SDL_KillProcess(process_, true);
        SDL_WaitProcess(process_, true, nullptr);
        SDL_DestroyProcess(process_);
        process_ = nullptr;
    }

private:
    static constexpr const char* kMod = "qwnext-ktx";
    SDL_Process* process_ = nullptr;
    std::string address_;
};

}  // namespace qw
