#include "csqc/module.h"

#include "proto/msg.h"

namespace qw::csqc {

Module::Module(const std::vector<uint8_t>& file)
    : vm_(file), self_(vm_.global("self")), entnum_(vm_.field("entnum")), spawn_(vm_.function("CSQC_Ent_Spawn")),
      update_(vm_.function("CSQC_Ent_Update")), remove_(vm_.function("CSQC_Ent_Remove")), event_(vm_.function("CSQC_Parse_Event")),
      temp_(vm_.function("CSQC_Parse_TempEntity")) {
    if (event_ == 0) event_ = temp_;
    addPureBuiltins(vm_);
    vm_.builtin(14, [this](Vm& vm) {
        const int e = vm.spawn();
        // A removed entity keeps its server number until something else takes its place.
        for (auto it = numbers_.begin(); it != numbers_.end();) it = it->second == e ? numbers_.erase(it) : std::next(it);
        vm.setI(Vm::kReturn, e);
    });
    auto reader = [this](int number, auto get) {
        vm_.builtin(number, [this, get](Vm& vm) {
            if (!in_) throw VmError("read outside of a message");
            float x = -1;
            try { x = static_cast<float>(get(*in_)); } catch (const BadRead&) { shortRead_ = true; }
            vm.setF(Vm::kReturn, x);
        });
    };
    reader(360, [](MsgReader& r) { return r.u8(); });
    reader(361, [](MsgReader& r) { return r.s8(); });
    reader(362, [](MsgReader& r) { return r.s16(); });
    reader(363, [](MsgReader& r) { return r.s32(); });
    reader(364, [](MsgReader& r) { return r.coord(); });
    reader(365, [](MsgReader& r) { return r.angle(); });
    reader(367, [](MsgReader& r) { return r.f32(); });
    reader(368, [](MsgReader& r) { return r.u16(); });
    vm_.builtin(366, [this](Vm& vm) {
        if (!in_) throw VmError("read outside of a message");
        std::string s;
        try { s = in_->str(); } catch (const BadRead&) { shortRead_ = true; }
        vm.setS(Vm::kReturn, std::move(s));
    });
}

bool Module::run(int function, int argc) {
    if (!ok() || function <= 0) return false;
    try {
        vm_.call(function, argc);
        return true;
    } catch (const VmError& e) {
        error_ = *e.what() ? e.what() : "failed";
    }
    if (onError) onError(error_);
    return false;
}

bool Module::start() {
    vm_.worldWritable = true;
    if (const int init = vm_.function("CSQC_Init")) {
        vm_.setF(Vm::arg(0), 1);
        vm_.setS(Vm::arg(1), "ezQuake");  // modules look for this name before they use its extensions
        vm_.setF(Vm::arg(2), 3.7f);
        run(init, 3);
    }
    run(vm_.function("CSQC_WorldLoaded"));
    vm_.worldWritable = false;
    return ok();
}

bool Module::read(int function, int argc, MsgReader& r) {
    in_ = &r;
    shortRead_ = false;
    const bool done = run(function, argc);
    in_ = nullptr;
    if (done && shortRead_) throw BadRead("the module read past the end of the message");
    return done;
}

void Module::context(int entity, int number) {
    if (self_ >= 0) vm_.setI(self_, entity);
    vm_.setEf(entity, entnum_, static_cast<float>(number));
}

bool Module::updateEntity(int number, MsgReader& r) {
    if (!ok() || update_ == 0) return false;
    int e = entityOf(number);
    const bool isNew = e == 0;
    if (isNew && spawn_) {  // the module makes the entity and leaves it in self; it may refuse
        if (self_ >= 0) vm_.setI(self_, 0);
        vm_.setF(Vm::arg(0), static_cast<float>(number));
        if (!run(spawn_, 1)) return false;
        e = self_ >= 0 ? vm_.i(self_) : 0;
        if (!vm_.alive(e)) e = 0;
    } else if (isNew) {
        try { e = vm_.spawn(); } catch (const VmError&) { return false; }  // full: this entity is lost, the module goes on
        for (auto it = numbers_.begin(); it != numbers_.end();) it = it->second == e ? numbers_.erase(it) : std::next(it);
    }
    if (e) { numbers_[number] = e; context(e, number); }
    vm_.setF(Vm::arg(0), isNew);
    if (!read(update_, 1, r)) return false;
    if (spawn_ && self_ >= 0) {  // such a module may also hand the number to another entity
        const int now = vm_.i(self_);
        if (now == e) return true;
        if (now > 0 && vm_.alive(now)) numbers_[number] = now;
        else numbers_.erase(number);
    }
    return true;
}

void Module::removeEntity(int number) {
    const int e = entityOf(number);
    if (e == 0) return;
    numbers_.erase(number);
    if (ok() && remove_) {  // the module frees it
        context(e, number);
        run(remove_);
    } else {
        vm_.remove(e);
    }
}

bool Module::event(MsgReader& r) { return ok() && event_ && read(event_, 0, r); }

bool Module::turned(const float angles[3]) {
    const int f = vm_.function("CSQC_Parse_SetAngles");
    if (!f) return false;
    vm_.setV(Vm::arg(0), {angles[0], angles[1], angles[2]});
    vm_.setF(Vm::arg(1), 0);
    return run(f, 2) && vm_.f(Vm::kReturn) != 0;
}

bool Module::tempEntity(MsgReader& r) {
    if (!ok() || temp_ == 0) return false;
    const size_t at = r.pos();
    bool taken = false;
    try { taken = read(temp_, 0, r) && vm_.f(Vm::kReturn) != 0; } catch (const BadRead&) {}
    if (!taken) r.seek(at);
    return taken;
}

}  // namespace qw::csqc
