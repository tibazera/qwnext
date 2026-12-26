// QWNext: what AMD's files expect of Microsoft's compiler, for GCC and Clang. The build includes it before each of them.
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <wchar.h>
#ifdef __GNUC__
#define FFX_GCC 1
#endif
#include <algorithm>
#include <cmath>
#include <codecvt>
#include <cstdlib>
#include <locale>
#include <string>
using std::abs;  // or abs(0.5f) is the one of C for whole numbers, 0, and the table of weights that ffx_fsr2.cpp makes blurs the picture
#ifndef _WIN32
#define _countof(a) (sizeof(a) / sizeof((a)[0]))
template <size_t N>
inline void wcscpy_s(wchar_t (&to)[N], const wchar_t* from) {
    wcsncpy(to, from, N - 1);
    to[N - 1] = 0;
}
#endif
