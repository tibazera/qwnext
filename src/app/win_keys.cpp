#include "app/win_keys.h"

#ifdef _WIN32
#include <windows.h>

#include <atomic>
#include <thread>
#endif

namespace qw {

#ifdef _WIN32
static std::atomic<bool> held{false};

static LRESULT CALLBACK keys(int code, WPARAM what, LPARAM data) {
    if (code == HC_ACTION && held && (what == WM_KEYDOWN || what == WM_SYSKEYDOWN))  // going up always passes: none stays down
        if (const DWORD k = reinterpret_cast<const KBDLLHOOKSTRUCT*>(data)->vkCode; k == VK_LWIN || k == VK_RWIN) return 1;
    return CallNextHookEx(nullptr, code, what, data);
}

void holdWindowsKeys(bool on) {
    held = on;
    static bool started = false;
    if (!on || started) return;
    started = true;
    std::thread([] {  // a thread of its own answers at once: every key of the PC passes here, and must not wait for a frame
        if (!SetWindowsHookExW(WH_KEYBOARD_LL, keys, GetModuleHandleW(nullptr), 0)) return;
        MSG m;
        while (GetMessageW(&m, nullptr, 0, 0) > 0) {}
    }).detach();
}

bool setPriority(int level) {
    return SetPriorityClass(GetCurrentProcess(), level > 0 ? HIGH_PRIORITY_CLASS : level < 0 ? BELOW_NORMAL_PRIORITY_CLASS : NORMAL_PRIORITY_CLASS) != 0;
}
#else
void holdWindowsKeys(bool) {}
bool setPriority(int) { return false; }
#endif

}  // namespace qw
