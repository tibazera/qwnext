// Windows-only: the Windows keys do nothing while the mouse is held by the game, the program's priority, and helpers
// run without a window.
#pragma once
#include <string>
#include <vector>

namespace qw {

void holdWindowsKeys(bool on);  // sys_disablewinkeys: only the left and right Windows keys; Alt+Tab goes on working
bool setPriority(int level);    // sys_highpriority: 1 high, 0 normal, -1 below normal
std::string takeLinks();        // qw:// links of the browser open this program, for this user of the computer; empty, or why not

#ifdef _WIN32
// A console program with no terminal window (SDL can hide it too, but then does not tell how it ended). Null: not started.
void* startHidden(const std::vector<std::string>& args);
bool hiddenEnded(void* process, int& code);  // looks, does not wait; closes it once it has ended
void killHidden(void* process);              // ends and closes it
#endif

}  // namespace qw
