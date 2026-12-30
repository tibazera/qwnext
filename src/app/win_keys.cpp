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

std::string takeLinks() {
#ifdef _WIN32
    wchar_t exe[1024];
    const DWORD n = GetModuleFileNameW(nullptr, exe, 1024);
    if (!n || n >= 1024) return "the path of the program is too long";
    const std::wstring root = L"Software\\Classes\\qw", run = L"\"" + std::wstring(exe, n) + L"\" \"%1\"";
    const auto put = [](const std::wstring& key, const wchar_t* name, const std::wstring& value) {
        return RegSetKeyValueW(HKEY_CURRENT_USER, key.c_str(), name, REG_SZ, value.c_str(), static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t))) == ERROR_SUCCESS;
    };
    return put(root, nullptr, L"URL:QuakeWorld") && put(root, L"URL Protocol", L"") && put(root + L"\\shell\\open\\command", nullptr, run) ? "" : "Windows did not let the setting be written";
#else
    return "only on Windows; elsewhere, a .desktop file with MimeType=x-scheme-handler/qw does it";
#endif
}

}  // namespace qw
