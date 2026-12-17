#include "demo/stuff_filter.h"

#include <cctype>

namespace qw {

std::string stuffCommandName(const std::string& raw) {
    std::string cmd;  // ezQuake drops every '\r' from the line before tokenizing
    for (char c : raw)
        if (c != '\r') cmd.push_back(c);
    size_t i = 0;
    while (i < cmd.size() && (cmd[i] == ' ' || cmd[i] == '\t' || cmd[i] == '\r' || cmd[i] == '\n')) ++i;
    if (cmd.compare(i, 2, "//") == 0) return "";  // the rest of the line is a comment
    std::string name;
    if (i < cmd.size() && cmd[i] == '"') {
        for (++i; i < cmd.size() && cmd[i] != '"'; ++i)
            name.push_back(cmd[i]);
    } else {
        for (; i < cmd.size() && static_cast<unsigned char>(cmd[i]) > ' '; ++i) name.push_back(cmd[i]);
    }
    for (auto& c : name) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return name;
}

std::string StuffFilter::feed(const std::string& text) {
    if (pending_.size() + text.size() > kMaxPending) {
        overflow_ = true;  // more than cbuf_svc holds: the stream can no longer be mirrored
        return "";
    }
    pending_ += text;
    std::string out;
    size_t start = 0;
    for (;;) {
        bool quoted = false, comment = false;
        size_t i = start;
        for (; i < pending_.size(); ++i) {
            char c = pending_[i];
            if (c == '\n') break;
            if (c == '"') quoted = !quoted;
            if (comment || quoted) continue;
            if (c == '/' && i + 1 < pending_.size() && pending_[i + 1] == '/') comment = true;
            else if (c == ';') break;
        }
        if (i == pending_.size()) break;  // incomplete: cbuf_svc waits for the rest
        std::string cmd = pending_.substr(start, i + 1 - start);
        // A '$' in the name expands at run time to something we cannot see: drop it too.
        std::string name = stuffCommandName(cmd.substr(0, cmd.size() - 1));
        if (name != "packet" && name.find('$') == std::string::npos) out += cmd;
        start = i + 1;
    }
    pending_.erase(0, start);
    return out;
}

}  // namespace qw
