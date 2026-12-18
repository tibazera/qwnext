// Client console (` key): a scrollback of lines and one input line. SDL- and UI-free; the client runs the
// commands (connect, playdemo, name...), the console only keeps text and splits command lines.
#pragma once

#include <deque>
#include <string>
#include <vector>

namespace qw {

class Console {
public:
    static constexpr size_t kMaxLines = 200;
    bool open = false;
    std::string input;

    void print(const std::string& line);  // splits on '\n', drops the oldest past kMaxLines
    const std::deque<std::string>& lines() const { return lines_; }
    void clear() { lines_.clear(); }
    // Takes the input line: echoes it, keeps it in history, returns its words ("" words dropped, "quoted words" kept).
    std::vector<std::string> submit();
    void historyUp();
    void historyDown();

    static std::vector<std::string> split(const std::string& line);

private:
    std::deque<std::string> lines_;
    std::vector<std::string> history_;
    size_t historyPos_ = 0;
};

}  // namespace qw
