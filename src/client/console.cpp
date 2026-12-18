#include "client/console.h"

namespace qw {

void Console::print(const std::string& text) {
    size_t i = 0;
    while (i <= text.size()) {
        size_t e = text.find('\n', i);
        if (e == std::string::npos) e = text.size();
        if (e > i || e < text.size()) lines_.push_back(text.substr(i, e - i));
        i = e + 1;
    }
    while (lines_.size() > kMaxLines) lines_.pop_front();
}

std::vector<std::string> Console::split(const std::string& line) {
    std::vector<std::string> words;
    for (size_t i = 0; i < line.size();) {
        if (line[i] == ' ' || line[i] == '\t') { ++i; continue; }
        if (line[i] == '"') {
            const size_t e = line.find('"', i + 1);
            words.push_back(line.substr(i + 1, (e == std::string::npos ? line.size() : e) - i - 1));
            i = e == std::string::npos ? line.size() : e + 1;
        } else {
            size_t e = line.find_first_of(" \t", i);
            if (e == std::string::npos) e = line.size();
            words.push_back(line.substr(i, e - i));
            i = e;
        }
    }
    return words;
}

std::vector<std::string> Console::submit() {
    std::string line;
    line.swap(input);
    if (line.empty()) return {};
    print("] " + line);
    if (history_.empty() || history_.back() != line) history_.push_back(line);
    if (history_.size() > 64) history_.erase(history_.begin());
    historyPos_ = history_.size();
    return split(line);
}

void Console::historyUp() {
    if (history_.empty()) return;
    if (historyPos_ > 0) --historyPos_;
    input = history_[historyPos_];
}

void Console::historyDown() {
    if (historyPos_ + 1 >= history_.size()) {
        historyPos_ = history_.size();
        input.clear();
        return;
    }
    input = history_[++historyPos_];
}

}  // namespace qw
