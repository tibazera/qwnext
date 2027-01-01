// The client that updates itself: a small text file of the last release says what there is; the package is fetched beside
// the frames, checked by its SHA-256 and put in place of the old files. See docs/modulos/updater.md.
#pragma once
#include <atomic>
#include <filesystem>
#include <functional>
#include <future>
#include <optional>
#include <string>
#include <vector>
#include "fs/vfs.h"

namespace qw {

// Every system has its own list in a release, and its own package.
#ifdef _WIN32
inline constexpr const char *kProgram = "qwnext.exe", *kReleaseList = "update.txt";
#else
inline constexpr const char *kProgram = "qwnext.x86_64", *kReleaseList = "update-linux.txt";
#endif

struct Release {
    std::string version, file, sha256, notes;
    uintmax_t size = 0;  // bytes of the file; 0: not said
};
std::optional<Release> parseRelease(const std::string& text);        // update.txt: "version 0.2.0", "file NAME.zip", "sha256 HEX", "notes TEXT", "size BYTES"
bool newerVersion(const std::string& there, const std::string& here);  // 0.10.0 is newer than 0.9.3
std::string sha256(const std::vector<uint8_t>& bytes);               // lower-case hex
// Puts what is in `from` over `to`, but for qwnext/configs. What was there is renamed to NAME.old, which works for a program
// that is running too; if anything fails all goes back as it was and err says why.
bool installFiles(const std::filesystem::path& from, const std::filesystem::path& to, std::string& err);
void removeOld(const std::filesystem::path& program);  // the .old files of the last update

// The command line that fetches url into a file: curl of the system, given up after `seconds` or past `most` bytes.
std::vector<std::string> downloadArgs(const std::string& url, const std::filesystem::path& to, const char* seconds, uintmax_t most);

class Updater {
public:
    using Run = std::function<bool(const std::vector<std::string>&)>;  // a program with its arguments; true when it ended well
    enum class State { Idle, Checking, Current, Found, Fetching, Ready, Failed };

    // program: the folder of the client; url: where the last release's files are, ending in '/'.
    Updater(std::filesystem::path program, std::string url, std::string here, Run run);
    void check();                 // looks for a release
    void fetch();                 // State::Found: gets it and checks it
    void again() { again_ = true; }  // the next check() offers our own version too: its files are put back
    bool install(std::string& err);  // State::Ready: puts it in place; the caller then starts the program again
    State poll();                 // call it every frame
    int progress() const;         // State::Fetching: percent of the package that is here, -1 = not known
    const Release& release() const { return release_; }
    const std::string& error() const { return error_; }

private:
    std::filesystem::path program_, work_;
    std::string url_, here_, error_;
    Run run_;
    Release release_;
    State state_ = State::Idle;
    bool again_ = false;
    std::future<std::string> job_;  // "" = done, otherwise what went wrong
};

// The archives stay in a staging directory until all have passed SHA-256.
class ArtDownload {
public:
    using Run = std::function<bool(const std::vector<std::string>&, const std::atomic<bool>&)>;
    enum class State { Idle, Downloading, Paused, Failed, Ready };
    ArtDownload(std::filesystem::path own, std::string url, Run run, std::vector<ArtPack> packs = {std::begin(kArtPacks), std::end(kArtPacks)});
    void start(bool check = false);  // check: also reads what is installed, and gets again what is damaged
    void pause();
    State poll();
    int progress() const;
    bool installed() const;       // every pack this version knows of
    bool some() const;            // at least one of them
    uintmax_t missing() const;    // bytes of the packs that are not installed

private:
    State download(bool check);
    bool has(const ArtPack& pack) const;
    std::filesystem::path own_, work_;
    std::string url_;
    Run run_;
    std::vector<ArtPack> packs_;
    State state_ = State::Idle;
    std::atomic<bool> stop_{false};
    std::future<State> job_;
};

}  // namespace qw
