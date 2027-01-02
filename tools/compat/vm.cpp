// One hex module per line. Snapshot raw words, including the return vector and padding.
#include "csqc/module.h"
#include "proto/msg.h"
#include <iostream>
#include <cstdlib>

using namespace qw::csqc;

static void snapshot(const std::vector<uint8_t>& file, char mode) {
    Module m(file);
    Vm& v = m.vm();
    if (mode == 'h') v.builtin(3, [](Vm&) {});
    std::srand(1);
    std::cout << m.start();
    if (mode == 'h') {
        std::cout << m.turned(std::array<float, 3>{0,45,0}.data());
        v.setF(v.global("input_buttons"), 4);
        std::cout << m.run(v.function("CSQC_Input_Frame"));
    }
    if (const int f = v.function("main")) std::cout << m.run(f, 3);
    if (mode == 's' && m.ok()) {
        for (unsigned char c : v.s(Vm::kReturn)) std::cout << ',' << int(c);
    }
    if (mode == 'r') {
        const uint8_t data[] = {42, 254, 1, 0};
        qw::MsgReader r(data, sizeof data);
        try {
            std::cout << m.updateEntity(7, r) << m.entityOf(7) << m.event(r) << m.tempEntity(r);
        } catch (const qw::BadRead&) { std::cout << "short"; }
        std::cout << ':' << r.pos();
        m.removeEntity(7);
    }
    std::cout << '|' << m.error() << '|' << v.strings();
    int32_t count;
    std::memcpy(&count, file.data()+52, 4);
    for (int i=0; i<count+2; ++i) std::cout << ' ' << v.i(i);
    for (int e=0; e<v.edictCount(); ++e) {
        std::cout << '|' << v.alive(e);
        for (int k=0; k<v.fieldWords(); ++k) std::cout << ' ' << v.ei(e,k);
    }
}

int main() {
    std::string line;
    while (std::getline(std::cin,line)) {
        std::vector<uint8_t> file;
        for (size_t i=1; i+1<line.size(); i+=2)
            file.push_back(static_cast<uint8_t>(std::stoi(line.substr(i,2),nullptr,16)));
        try { snapshot(file,line[0]); }
        catch (const VmError& e) { std::cout << "error " << e.what(); }
        std::cout << '\n';
    }
}
