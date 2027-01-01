// What the client needs before its window: the command line, and the files it looks for by itself.
#pragma once
#include <deque>
#include <filesystem>
#include <string>
#include <utility>
#include <vector>

#include "ui/screens.h"

struct Options {
    std::string updateUrl, updatedTo;  // --update-from URL: another place for the releases (tests); --updated VERSION: started by the updater
    std::string basedir, game = "qw", demoPath, server;
    int track = -1, w = 1280, h = 720;
    bool sized = false;  // --size given
    double selftest = 0;
    bool timedemo = false, capped = false;
    bool selftestEof = false;
    bool selftestScores = false;  // --selftest-scores: scoreboard held from the start (capture it)
    std::deque<std::pair<double, std::string>> selftestDo;  // --selftest-do SECONDS:LINE (repeatable, in order): console lines typed then
    std::string uiDir;  // --ui DIR: folder with rml/ and rcss/
    std::string uiFont;  // --font also sets the UI font; otherwise the UI folder's own DejaVu, then the system font
    std::string configPath;  // --config FILE: settings file (default <basedir>/qwnext/configs/qwnext.cfg; the selftest uses its own)
    std::string captureOut, captureFirst, pageName, pageOut, pageQuery;  // --selftest-page servers[:SEARCH]|settings[:SEARCH]|demos[:SEARCH]|home FILE.ppm  // captureFirst: --selftest-capture-first MAP
    std::string uiSource;  // --selftest-ui SOURCE: drive the menu with synthetic input events (A5)  // --selftest-capture FILE.ppm: last source frame with HUD, same draw path (A1, D6)
    std::vector<std::string> selftestBad;  // --selftest-bad SOURCE (repeatable): must fail in the menu, process lives on
    bool validation = false;
    std::string startLines;  // +map dm3 +skill 2: console lines, run after the config and autoexec.cfg, as in Quake

    bool parse(int argc, const char* const* argv);  // false: something is not understood, or two things exclude each other
};

bool parseIntIn(const std::string& t, int lo, int hi, int& out);  // the whole text an integer in lo..hi
bool blank(std::string s);  // only ASCII whitespace and no-break spaces (U+00A0)
bool isQwd(const std::string& path);  // case-insensitive, shared by the Demos list and openSource
std::string utf8(const std::filesystem::path& p);
// The demo after (or before) this one in its folder, by name; past the last, the first again.
std::string demoBeside(const std::string& path, int by);
std::vector<qw::DemoFile> listDemos(const std::string& basedir, const std::string& demoDir);
// Where the settings are: qwnext/configs/ in the Quake folder. The files of before, loose in the Quake folder, are copied there once and stay.
// With in-home.txt there (cfg_folder home), in the folder of the user instead.
std::string settingsFile(const std::string& basedir);
std::filesystem::path gameConfigs(const std::string& basedir);
std::filesystem::path homeConfigs();  // empty: the system tells of no such folder
// Copies what is in FROM to TO; a file of another content there is kept as NAME.old. False if something could not be copied.
bool copyConfigs(const std::filesystem::path& from, const std::filesystem::path& to);
// Without --basedir: the folder that has id1/pak0.pak, the working directory first, then the executable's folder.
std::string findBasedir();
