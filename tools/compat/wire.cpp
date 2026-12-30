#include "proto/msg.h"
#include <iostream>

int main() {
    const uint8_t bytes[]{255, 254, 255, 0, 0, 0, 128, 0, 0, 192, 63, 128, 255, 65, 0};
    qw::MsgReader r(bytes, sizeof bytes);
    std::cout << int(r.s8()) << '\n' << r.s16() << '\n' << r.s32() << '\n' << r.f32() << '\n';
    const auto text = r.str();
    for (unsigned char c : text) std::cout << unsigned(c) << '\n';
    std::cout << r.pos() << '\n';
    try { r.s32(); }
    catch (const qw::BadRead&) { std::cout << "past-end " << r.pos() << '\n'; }
}
