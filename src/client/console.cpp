#include "client/console.h"

namespace qw {

bool Console::isChat(const std::string& line, int mode, const std::function<bool(const std::string&)>& known) {
    const size_t first = line.find_first_not_of(" \t");
    if (!mode || first == std::string::npos || line[first] == '/' || line[first] == '\\') return false;
    const auto words = split(line.substr(first));
    if (words.empty() || words[0].empty()) return false;
    std::string name = words[0];
    for (char& c : name) if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
    return mode == 1 || !known(name);
}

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
    after = 0;
    if (line.empty()) return {};
    print("] " + line);
    if (history_.empty() || history_.back() != line) history_.push_back(line);
    if (history_.size() > 64) history_.erase(history_.begin());
    historyPos_ = history_.size();
    return line;
}

void Console::complete(const std::vector<std::string>& names, const std::function<std::string(const std::string&)>& tell) {
    if (after) return;
    const size_t space = input.rfind(' ');
    const std::string before = space == std::string::npos ? "" : input.substr(0, space + 1), word = input.substr(before.size());
    std::vector<std::string> hits;
    for (const std::string& n : names)
        if (n.compare(0, word.size(), word) == 0) hits.push_back(n);
    if (hits.empty()) return;
    std::string common = hits[0];
    for (const std::string& h : hits)
        while (h.compare(0, common.size(), common) != 0) common.pop_back();
    if (hits.size() == 1) input = before + common + " ";
    else if (common.size() > word.size()) input = before + common;
    else if (tell && hits.size() <= 20) for (const std::string& h : hits) print("  " + tell(h));
    else {
        std::string all;
        for (size_t i = 0; i < hits.size() && i < 60; ++i) all += (all.empty() ? "" : "  ") + hits[i];
        if (hits.size() > 60) all += "  ... " + std::to_string(hits.size() - 60) + " more";
        print(all);
    }
}

void Console::insert(const std::string& text) {
    std::string line = text.substr(0, text.find_first_of("\r\n"));
    std::replace(line.begin(), line.end(), '\t', ' ');
    if (input.size() + line.size() <= kMaxInput) input.insert(cursor(), line);
}

void Console::erase(bool forward) {
    if (forward) {
        if (!after) return;
        move(1);
    }
    const size_t end = cursor();
    std::string head = input.substr(0, end);
    popUtf8(head);
    input.erase(head.size(), end - head.size());
}

void Console::move(int to) {
    size_t at = cursor();
    if (to == -2) at = 0;
    else if (to == 2) at = input.size();
    else if (to < 0 && at > 0) do --at; while (at > 0 && (static_cast<unsigned char>(input[at]) & 0xC0) == 0x80);
    else if (to > 0 && at < input.size()) do ++at; while (at < input.size() && (static_cast<unsigned char>(input[at]) & 0xC0) == 0x80);
    after = input.size() - at;
}

std::string Console::history() const {
    std::string text;
    for (const std::string& h : history_) {
        std::string low = h;
        for (char& c : low) c = c >= 'A' && c <= 'Z' ? static_cast<char>(c + 32) : c;
        if (low.find("pass") == std::string::npos && low.find("auth") == std::string::npos && low.find("_token") == std::string::npos) text += h + "\n";
    }
    return text;
}

void Console::remember(const std::string& text) {
    history_.clear();
    for (size_t i = 0; i < text.size();) {
        const size_t e = std::min(text.find('\n', i), text.size());
        if (e > i) history_.push_back(text.substr(i, e - i - (text[e - 1] == '\r')));
        i = e + 1;
    }
    if (history_.size() > 64) history_.erase(history_.begin(), history_.end() - 64);
    historyPos_ = history_.size();
}

void Console::historyUp() {
    after = 0;
    if (history_.empty()) return;
    if (historyPos_ > 0) --historyPos_;
    input = history_[historyPos_];
}

void Console::historyDown() {
    after = 0;
    if (historyPos_ + 1 >= history_.size()) {
        historyPos_ = history_.size();
        input.clear();
        return;
    }
    input = history_[++historyPos_];
}

}  // namespace qw
