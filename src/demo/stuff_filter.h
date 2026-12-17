// Removes "packet" commands from the server's stuffed command stream before it goes into a demo,
// splitting commands the way ezQuake's cbuf_svc does (cmd.c Cbuf_ExecuteEx): text accumulates
// across messages, only complete commands (ended by '\n', or ';' outside quotes and comments)
// are released, and kept commands go out byte for byte with their separator.
// ponytail: models cl_curlybraces 0 (the default); with braces on, '{' '}' also quote and
// "\\\n" escapes a newline. Add that mode if a server relies on it.
#pragma once
#include <string>

namespace qw {

class StuffFilter {
public:
    // Feed one svc_stufftext; returns the text to write in its place (may be empty).
    std::string feed(const std::string& text);

private:
    std::string pending_;
};

// The command name as ezQuake's tokenizer reads it: skips spaces, '\r' and leading "//" comments,
// strips quotes. Lowercased.
std::string stuffCommandName(const std::string& cmd);

}  // namespace qw
