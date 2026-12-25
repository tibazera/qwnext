// Client console (` key): a scrollback of lines and one input line. SDL- and UI-free; the client runs the
// commands (connect, playdemo, name...), the console only keeps text and splits command lines.
#pragma once

#include <deque>
#include <string>
#include <vector>

namespace qw {

// Drops the last UTF-8 code point (a whole multi-byte character).
inline void popUtf8(std::string& s) {
    size_t i = s.size();
    while (i > 0 && (static_cast<unsigned char>(s[--i]) & 0xC0) == 0x80) {}
    s.resize(i);
}

class Console {
public:
    static constexpr size_t kMaxLines = 200;
    bool open = false;
    std::string input;
    std::string* log = nullptr;  // match_auto_logconsole: every line goes here too

    void print(const std::string& line);  // splits on '\n', drops the oldest past kMaxLines
    const std::deque<std::string>& lines() const { return lines_; }
    void clear() { lines_.clear(); }
    // Takes the input line: echoes it, keeps it in history, returns it.
    std::string submit();
    void historyUp();
    void historyDown();
    // Tab on the first word: extends it to the longest common prefix of the matching names (a space after a single
    // match); when that adds nothing and several match, prints them.
    void complete(const std::vector<std::string>& names);

    static std::vector<std::string> split(const std::string& line);
    // Quake Cbuf: ';' outside quotes separates commands, "//" outside quotes ends the line.
    static std::vector<std::string> statements(const std::string& line);

private:
    std::deque<std::string> lines_;
    std::vector<std::string> history_;
    size_t historyPos_ = 0;
};

}  // namespace qw
