// Two Windows-only choices for who plays: the Windows keys do nothing while the mouse is held by the game, and the
// program's priority. Elsewhere both do nothing.
#pragma once

namespace qw {

void holdWindowsKeys(bool on);  // sys_disablewinkeys: only the left and right Windows keys; Alt+Tab goes on working
bool setPriority(int level);    // sys_highpriority: 1 high, 0 normal, -1 below normal

}  // namespace qw
