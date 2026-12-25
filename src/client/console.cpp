#include "client/console.h"

namespace qw {

void Console::print(const std::string& text) {
    if (log) *log += text + "\n";
    size_t i = 0;
    while (i <= text.size()) {
        size_t e = text.find('\n', i);
        if (e == std::string::npos) e = text.size();
        if (e > i || e < text.size()) lines_.push_back(text.substr(i, e - i));
        i = e + 1;
    }
    while (lines_.size() > kMaxLines) lines_.pop_front();
}

std::vector<std::string> Console::statements(const std::string& line) {
    std::vector<std::string> out(1);
    bool quoted = false;
    for (size_t i = 0; i < line.size(); ++i) {
        const char c = line[i];
        if (c == '"') quoted = !quoted;
        if (!quoted && c == '/' && i + 1 < line.size() && line[i + 1] == '/') break;
        if (!quoted && c == ';') { out.emplace_back(); continue; }
        out.back() += c;
    }
    return out;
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

std::string Console::submit() {
    std::string line;
    line.swap(input);
    if (line.empty()) return {};
    print("] " + line);
    if (history_.empty() || history_.back() != line) history_.push_back(line);
    if (history_.size() > 64) history_.erase(history_.begin());
    historyPos_ = history_.size();
    return line;
}

void Console::complete(const std::vector<std::string>& names) {
    if (input.find(' ') != std::string::npos) return;
    std::vector<std::string> hits;
    for (const std::string& n : names)
        if (n.compare(0, input.size(), input) == 0) hits.push_back(n);
    if (hits.empty()) return;
    std::string common = hits[0];
    for (const std::string& h : hits)
        while (h.compare(0, common.size(), common) != 0) common.pop_back();
    if (hits.size() == 1) input = common + " ";
    else if (common.size() > input.size()) input = common;
    else {
        std::string all;
        for (const std::string& h : hits) all += (all.empty() ? "" : "  ") + h;
        print(all);
    }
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
