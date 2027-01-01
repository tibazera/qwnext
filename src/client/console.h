// Client console (` key): a scrollback of lines and one input line. SDL- and UI-free; the client runs the
// commands (connect, playdemo, name...), the console only keeps text and splits command lines.
#pragma once

#include <algorithm>
#include <deque>
#include <functional>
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
    static constexpr size_t kMaxLines = 200, kMaxInput = 1024;
    bool open = false;
    std::string input;
    size_t after = 0;            // bytes of the input that stand after the cursor
    std::string* log = nullptr;  // match_auto_logconsole: every line goes here too

    void print(const std::string& line);  // splits on '\n', drops the oldest past kMaxLines
    const std::deque<std::string>& lines() const { return lines_; }
    void clear() { lines_.clear(); }
    // Takes the input line: echoes it, keeps it in history, returns it.
    std::string submit();
    void write(const std::string& line) { input = line; after = 0; }
    // Editing at the cursor. insert() takes one line: what comes after a line break of a pasted text is left out, so
    // that a paste never runs or joins commands by itself.
    size_t cursor() const { return input.size() - std::min(after, input.size()); }
    void insert(const std::string& text);
    void erase(bool forward);
    void move(int to);           // -1 and 1 a character, -2 the beginning, 2 the end
    // The history as text, one command a line, without the ones that carry a password or a token; and back.
    std::string history() const;
    void remember(const std::string& text);
    void historyUp();
    void historyDown();
    // Tab on the last word, with the cursor at the end: extends it to the longest common prefix of the matching names (a space after a single
    // match); when that adds nothing and several match, prints them.
    // TELL writes the line of one of several that fit, its value and all; "" = names only. With more than 20 it is names anyway.
    void complete(const std::vector<std::string>& names, const std::function<std::string(const std::string&)>& tell = nullptr);

    static std::vector<std::string> split(const std::string& line);
    static bool isChat(const std::string& line, int mode, const std::function<bool(const std::string&)>& known);
    // Quake Cbuf: ';' outside quotes separates commands, "//" outside quotes ends the line.
    static std::vector<std::string> statements(const std::string& line);

private:
    std::deque<std::string> lines_;
    std::vector<std::string> history_;
    size_t historyPos_ = 0;
};

}  // namespace qw
