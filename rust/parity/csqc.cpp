// Runs every function of the modules with the C++ virtual machine and prints what it leaves: see parity/csqc.sh.
#include "csqc/vm.h"

#include <algorithm>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <optional>

using qw::csqc::Vm;

static uint64_t sum(uint64_t h, uint32_t w) {
    if (w == 0xffc00000u) w = 0x7fc00000u;  // the sign of a number that is none
    return (h ^ w) * 0x100000001b3u;
}

int main(int argc, char** argv) {
    for (int k = 1; k < argc; k++) {
        std::ifstream in(argv[k], std::ios::binary);
        const std::vector<uint8_t> file((std::istreambuf_iterator<char>(in)), {});
        std::printf("module %d\n", k);
        std::optional<Vm> vm;
        uint32_t dice = 0;
        int32_t functions = 0;
        std::copy(file.begin() + 36, file.begin() + 40, reinterpret_cast<uint8_t*>(&functions));
        uint32_t words = 0;
        std::copy(file.begin() + 52, file.begin() + 56, reinterpret_cast<uint8_t*>(&words));
        for (int f = 1; f < std::min(functions, 2000); f++) {
            try {
                if (!vm) {
                    vm.emplace(file);
                    addPureBuiltins(*vm);
                    dice = 0x2545f491u;
                    vm->builtin(7, [&](Vm& m) {  // the dice of the Rust one
                        dice = dice * 1103515245u + 12345u;
                        const float x = (static_cast<float>(dice >> 16 & 0x7fff) + 0.5f) / 32768, a = m.f(Vm::arg(0)), b = m.f(Vm::arg(1));
                        m.setF(Vm::kReturn, m.argc() == 0 ? x : m.argc() == 1 ? x * a : a + x * (b - a));
                    });
                    for (int e = 0; e < 4; e++) vm->spawn();
                }
                vm->worldWritable = f % 2;
                for (int a = 0; a < 8; a++) vm->setI(Vm::arg(a), a % 2 ? a : static_cast<int>(Vm::floatToBits(1.5f * static_cast<float>(a))));
                vm->call(f, f % 9);
            } catch (const qw::csqc::VmError& e) {
                std::printf("%d fault\n", f);
                if (!vm) break;
                vm.reset();
                continue;
            }
            uint64_t h = 0xcbf29ce484222325u;
            for (uint32_t g = 0; g < words; g++) h = sum(h, static_cast<uint32_t>(vm->i(static_cast<int>(g))));
            for (int e = 0; e < vm->edictCount(); e++) {
                h = sum(h, vm->alive(e));
                for (int w = 0; w < vm->fieldWords(); w++) h = sum(h, static_cast<uint32_t>(vm->ei(e, w)));
            }
            for (int s = -1; s > -200; s--) for (const char c : vm->string(s)) h = sum(h, static_cast<uint8_t>(c));
            std::printf("%d done %zu %016llx\n", f, vm->strings(), static_cast<unsigned long long>(h));
        }
    }
}
