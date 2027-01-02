#include "client/updater.h"
#include "fs/download.h"
#include <iostream>

int main() {
    for (int n : {0, 3, 55, 56, 64, 1024, 1048577})
        std::cout << qw::sha256(std::vector<uint8_t>(n, 'a')) << '\n';
    for (const char* a : {"0.1", "0.1.0", "0.1.0.1", "0.1.0.0.1", "0.10", "1"})
        for (const char* b : {"0.1", "0.9.3", "1.0"})
            std::cout << qw::newerVersion(a, b) << '\n';
    for (const char* name : {"maps/dm6.bsp", "skins/x+y.pcx", "maps/NUL.a.bsp", "maps/../x.bsp", "maps/a..bsp", "maps/a;b.bsp"})
        std::cout << qw::mapDownloadName(name) << '\n';
    for (const char* name : {"a.zip", "a.tar.gz", "../a", "-a", ".a", "a:b"}) {
        const std::string s = std::string("version 0.2.0\r\nfile ") + name + "\nsize 1234\nnotes two\t words\nsha256 " + qw::sha256({});
        for (size_t i = 0; i <= s.size(); ++i) {
            auto r = qw::parseRelease(s.substr(0, i));
            if (r) std::cout << r->version << ' ' << r->file << ' ' << r->size << ' ' << r->notes << '\n';
            else std::cout << "-\n";
        }
    }
}
