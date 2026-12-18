// Shared by the prototypes: load SPIR-V, write the PPM.
#pragma once
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <vector>

static inline std::vector<uint8_t> readFile(const char* path) {
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    const auto size = file.tellg();
    if (size <= 0 || !file.seekg(0)) return {};
    std::vector<uint8_t> bytes(static_cast<size_t>(size));
    if (!file.read(reinterpret_cast<char*>(bytes.data()), size)) return {};
    file.close();
    if (!file) return {};
    return bytes;
}

static inline bool writePpm(const char* path, const uint8_t* rgba, int width, int height) {
    FILE* file = std::fopen(path, "wb");
    if (!file) return false;
    bool ok = std::fprintf(file, "P6\n%d %d\n255\n", width, height) > 0;
    for (int i = 0; ok && i < width * height; ++i) {
        ok = std::fwrite(rgba + i * 4, 1, 3, file) == 3;
    }
    return std::fclose(file) == 0 && ok;
}
