#include "csqc/vm.h"

#include <algorithm>
#include <cstring>

namespace qw::csqc {

namespace {

constexpr int64_t kBudget = 10'000'000;            // statements in one outermost call
constexpr size_t kMaxTempBytes = 64u << 20;        // strings a module may hold
int toInt(float x) { return x >= -2147483648.0f && x < 2147483648.0f ? static_cast<int>(x) : 0; }

constexpr char kTypes[] = {0, 's', 'f', 'v', 'e', 'd', 'n', 'p'};

struct Lump { size_t ofs, count; };

template <class T> T rd(const std::vector<uint8_t>& b, size_t at) { T x; std::memcpy(&x, b.data() + at, sizeof x); return x; }

}  // namespace

float Vm::bitsToFloat(uint32_t b) { float x; std::memcpy(&x, &b, 4); return x; }
uint32_t Vm::floatToBits(float x) { uint32_t b; std::memcpy(&b, &x, 4); return b; }

void Vm::bad(const std::string& what) const {
    throw VmError("csqc: " + what + (current_ > 0 ? " in " + functions_[current_].name : ""));
}

Vm::Vm(const std::vector<uint8_t>& b) {
    if (b.size() < 60) bad("file too short");
    if (rd<int32_t>(b, 0) != 6) bad("bytecode version " + std::to_string(rd<int32_t>(b, 0)) + ", expected 6");
    auto lump = [&](int n, size_t size) {
        const int64_t ofs = rd<int32_t>(b, 8 + 8 * n), count = rd<int32_t>(b, 12 + 8 * n);
        if (ofs < 0 || count < 0 || ofs + count * static_cast<int64_t>(size) > static_cast<int64_t>(b.size())) bad("lump outside the file");
        return Lump{static_cast<size_t>(ofs), static_cast<size_t>(count)};
    };
    const Lump st = lump(0, 8), gd = lump(1, 8), fd = lump(2, 8), fn = lump(3, 36), str = lump(4, 1), gl = lump(5, 4);
    fieldWords_ = rd<int32_t>(b, 56);
    if (fieldWords_ < 1 || fieldWords_ > 65536 || gl.count < 28 || gl.count > 65536 || !fn.count || !st.count) bad("impossible sizes");
    text_.assign(reinterpret_cast<const char*>(b.data()) + str.ofs, str.count);
    if (text_.empty() || text_.back()) text_.push_back(0);
    auto name = [&](int32_t at) { return at < 0 || at >= static_cast<int32_t>(text_.size()) ? std::string() : std::string(text_.c_str() + at); };

    globals_.resize(gl.count + 2);  // a vector at the last offset stays inside
    std::memcpy(globals_.data(), b.data() + gl.ofs, gl.count * 4);
    code_.resize(st.count);
    std::memcpy(code_.data(), b.data() + st.ofs, st.count * sizeof(Statement));
    for (size_t k = 0; k < fn.count; k++) {
        const size_t at = fn.ofs + k * 36;
        Function f{rd<int32_t>(b, at), rd<int32_t>(b, at + 4), rd<int32_t>(b, at + 8), {}, name(rd<int32_t>(b, at + 16))};
        const int n = rd<int32_t>(b, at + 24);
        if (f.first >= static_cast<int>(st.count)) bad("function starts outside the code");
        if (f.first > 0) {
            if (n < 0 || n > 8 || f.locals < 0 || f.parmStart < 0 || f.parmStart + static_cast<int64_t>(f.locals) > static_cast<int64_t>(gl.count)) bad("function with impossible locals");
            int words = 0;
            for (int p = 0; p < n; p++) { f.parms.push_back(b[at + 28 + p]); if (f.parms.back() > 3) bad("parameter too big"); words += f.parms.back(); }
            if (words > f.locals) bad("function with impossible parameters");
        }
        if (!f.name.empty()) functionByName_.emplace(f.name, static_cast<int>(k));
        functions_.push_back(std::move(f));
    }
    auto defs = [&](Lump l, std::map<std::string, Def, std::less<>>& to, int limit) {
        for (size_t k = 0; k < l.count; k++) {
            const int type = rd<uint16_t>(b, l.ofs + k * 8) & 0x7fff, ofs = rd<uint16_t>(b, l.ofs + k * 8 + 2);
            const std::string n = name(rd<int32_t>(b, l.ofs + k * 8 + 4));
            if (n.empty() || type > 7) continue;
            if (ofs + (type == 3 ? 3 : 1) > limit) bad("definition out of range: " + n);
            to.emplace(n, Def{kTypes[type], ofs});
        }
    };
    defs(gd, globalByName_, static_cast<int>(gl.count));
    defs(fd, fieldByName_, fieldWords_);
    live_.assign(1, 1);
    fields_.assign(fieldWords_, 0);
}

void Vm::builtin(int number, Builtin f) {
    if (number >= static_cast<int>(builtins_.size())) builtins_.resize(number + 1);
    builtins_[number] = std::move(f);
}

int Vm::function(std::string_view n) const { const auto it = functionByName_.find(n); return it == functionByName_.end() ? 0 : it->second; }
int Vm::global(std::string_view n) const { const auto it = globalByName_.find(n); return it == globalByName_.end() ? -1 : it->second.ofs; }
int Vm::field(std::string_view n) const { const auto it = fieldByName_.find(n); return it == fieldByName_.end() ? -1 : it->second.ofs; }

std::vector<std::pair<std::string, int>> Vm::globalsWithPrefix(std::string_view prefix) const {
    std::vector<std::pair<std::string, int>> out;
    for (auto it = globalByName_.lower_bound(prefix); it != globalByName_.end() && it->first.compare(0, prefix.size(), prefix) == 0; ++it)
        out.push_back({it->first, it->second.ofs});
    return out;
}

char Vm::globalType(int ofs) const {
    char part = 0;  // the "_x" of a vector is a float of its own at the same offset
    for (const auto& [n, d] : globalByName_) if (d.ofs == ofs) { if (d.type != 'f') return d.type; part = 'f'; }
    return part;
}

size_t Vm::fieldAt(int ent, int field) const {
    if (ent < 0 || ent >= static_cast<int>(live_.size())) bad("entity " + std::to_string(ent) + " does not exist");
    if (field < 0 || field >= fieldWords_) bad("field out of range");
    return static_cast<size_t>(ent) * fieldWords_ + field;
}

int Vm::spawn() {
    int e;
    if (!freeEdicts_.empty()) { e = freeEdicts_.back(); freeEdicts_.pop_back(); live_[e] = 1; }
    else {
        if (static_cast<int>(live_.size()) >= kMaxEdicts) bad("no free entities");
        e = static_cast<int>(live_.size());
        live_.push_back(1);
        fields_.resize(fields_.size() + fieldWords_);
    }
    std::fill_n(fields_.begin() + static_cast<ptrdiff_t>(e) * fieldWords_, fieldWords_, 0u);
    return e;
}

void Vm::remove(int e) {
    if (e == 0) bad("remove(world)");
    if (!alive(e)) return;
    live_[e] = 0;
    std::fill_n(fields_.begin() + static_cast<ptrdiff_t>(e) * fieldWords_, fieldWords_, 0u);
    freeEdicts_.insert(freeEdicts_.begin(), e);  // reused as late as possible: the module may still hold the number
}

std::string Vm::string(int h) const {
    if (h >= 0) {
        if (h >= static_cast<int>(text_.size())) bad("string out of range");
        return text_.c_str() + h;
    }
    const int64_t k = -static_cast<int64_t>(h) - 1;
    return k < static_cast<int64_t>(temps_.size()) && temps_[k].used ? temps_[k].text : std::string();
}

int Vm::newString(std::string t) {
    if (t.empty()) return 0;
    tempBytes_ += t.size();
    if (tempBytes_ > kMaxTempBytes) bad("out of string memory");
    int k;
    if (!freeTemps_.empty()) { k = freeTemps_.back(); freeTemps_.pop_back(); }
    else { k = static_cast<int>(temps_.size()); temps_.emplace_back(); }
    temps_[k].text = std::move(t);
    temps_[k].used = true;
    return -(k + 1);
}

// Drops the strings no global and no field holds. Any word that looks like a handle keeps its string.
void Vm::collect() {
    for (Temp& t : temps_) t.mark = false;
    auto see = [&](const std::vector<uint32_t>& words) {
        for (const uint32_t w : words) {
            const int64_t k = -static_cast<int64_t>(static_cast<int32_t>(w)) - 1;
            if (k >= 0 && k < static_cast<int64_t>(temps_.size())) temps_[k].mark = true;
        }
    };
    see(globals_);
    see(fields_);
    freeTemps_.clear();
    tempBytes_ = 0;
    for (size_t k = 0; k < temps_.size(); k++) {
        Temp& t = temps_[k];
        if (!t.mark) { t.used = false; std::string().swap(t.text); }
        if (t.used) tempBytes_ += t.text.size();
        else freeTemps_.push_back(static_cast<int>(k));
    }
    collectAt_ = std::max<size_t>(4096, strings() * 2);
}

void Vm::call(int fn, int argc) {
    if (fn <= 0 || fn >= static_cast<int>(functions_.size())) bad("call of a null function");
    if (depth_ == 0) budget_ = kBudget;
    const int before = current_, depth = depth_;
    argc_ = argc;
    try { run(fn, depth_ + 1); }
    catch (...) { current_ = before; depth_ = depth; throw; }
    current_ = before;
    depth_ = depth;
    if (depth_ == 0 && strings() > collectAt_) collect();
}

void Vm::run(int fn, int depth) {
    const Function& me = functions_[fn];
    if (me.first <= 0) {  // a builtin
        const int n = -me.first;
        if (n == 0) {
            const auto it = named_.find(me.name);
            if (it == named_.end()) bad("builtin " + me.name + " is not implemented");
            return it->second(*this);
        }
        if (!hasBuiltin(n)) bad("builtin #" + std::to_string(n) + " (" + me.name + ") is not implemented");
        return builtins_[n](*this);
    }
    if (depth > kMaxDepth) bad("calls too deep");
    depth_ = depth;
    current_ = fn;
    // The locals are the caller's again on the way out; a fault ends the module, so there is nothing to restore then.
    if (depth_ == 1) saved_.clear();
    const size_t base = saved_.size();
    saved_.insert(saved_.end(), globals_.begin() + me.parmStart, globals_.begin() + me.parmStart + me.locals);
    int to = me.parmStart;
    for (size_t p = 0; p < me.parms.size(); p++)
        for (int k = 0; k < me.parms[p]; k++) globals_[to++] = globals_[kParm + 3 * p + k];

    int64_t pc = me.first;
    auto truth = [&](int at) { return (word(at) & 0x7fffffffu) != 0; };  // -0 is false
    for (;; pc++) {
        if (pc < 0 || pc >= static_cast<int64_t>(code_.size())) bad("jump outside the code");
        if (--budget_ < 0) bad("runaway loop");
        const Statement st = code_[pc];
        const int a = static_cast<uint16_t>(st.a), b = static_cast<uint16_t>(st.b), c = static_cast<uint16_t>(st.c);
        auto each = [&](auto op) { const auto x = v(a), y = v(b); setV(c, {op(x[0], y[0]), op(x[1], y[1]), op(x[2], y[2])}); };
        auto pointer = [&](int words) -> uint32_t* {  // made by OP_ADDRESS: an index into the fields
            const uint32_t at = word(b);
            if (at < static_cast<uint32_t>(fieldWords_) && !worldWritable) bad("write to the world");
            if (at + static_cast<uint64_t>(words) > fields_.size()) bad("write outside the entities");
            return &fields_[at];
        };
        switch (st.op) {
            case 0: case 43:  // DONE, RETURN
                for (int k = 0; k < 3; k++) globals_[kReturn + k] = word(a + k);
                std::copy(saved_.begin() + static_cast<ptrdiff_t>(base), saved_.end(), globals_.begin() + me.parmStart);
                saved_.resize(base);
                return;
            case 1: setF(c, f(a) * f(b)); break;
            case 2: { const auto x = v(a), y = v(b); setF(c, x[0] * y[0] + x[1] * y[1] + x[2] * y[2]); break; }
            case 3: { const float k = f(a); const auto y = v(b); setV(c, {k * y[0], k * y[1], k * y[2]}); break; }
            case 4: { const float k = f(b); const auto x = v(a); setV(c, {x[0] * k, x[1] * k, x[2] * k}); break; }
            case 5: setF(c, f(b) == 0 ? 0 : f(a) / f(b)); break;
            case 6: setF(c, f(a) + f(b)); break;
            case 7: each([](float x, float y) { return x + y; }); break;
            case 8: setF(c, f(a) - f(b)); break;
            case 9: each([](float x, float y) { return x - y; }); break;
            case 10: setF(c, f(a) == f(b)); break;
            case 11: setF(c, v(a) == v(b)); break;
            case 12: setF(c, i(a) == i(b) || s(a) == s(b)); break;
            case 13: case 14: setF(c, i(a) == i(b)); break;
            case 15: setF(c, f(a) != f(b)); break;
            case 16: setF(c, v(a) != v(b)); break;
            case 17: setF(c, i(a) != i(b) && s(a) != s(b)); break;
            case 18: case 19: setF(c, i(a) != i(b)); break;
            case 20: setF(c, f(a) <= f(b)); break;
            case 21: setF(c, f(a) >= f(b)); break;
            case 22: setF(c, f(a) < f(b)); break;
            case 23: setF(c, f(a) > f(b)); break;
            case 24: case 26: case 27: case 28: case 29: word(c) = fieldWord(i(a), i(b)); break;
            case 25: { const int e = i(a), at = i(b); for (int k = 0; k < 3; k++) word(c + k) = fieldWord(e, at + k); break; }
            case 30: word(c) = static_cast<uint32_t>(fieldAt(i(a), i(b))); break;
            case 31: case 33: case 34: case 35: case 36: word(b) = word(a); break;
            case 32: { const uint32_t x[3] = {word(a), word(a + 1), word(a + 2)}; for (int k = 0; k < 3; k++) word(b + k) = x[k]; break; }
            case 37: case 39: case 40: case 41: case 42: *pointer(1) = word(a); break;
            case 38: { uint32_t* p = pointer(3); for (int k = 0; k < 3; k++) p[k] = word(a + k); break; }
            case 44: setF(c, !truth(a)); break;
            case 45: setF(c, f(a) == 0 && f(a + 1) == 0 && f(a + 2) == 0); break;
            case 46: setF(c, i(a) == 0 || s(a).empty()); break;
            case 47: case 48: setF(c, i(a) == 0); break;
            case 49: if (truth(a)) pc += st.b - 1; break;
            case 50: if (!truth(a)) pc += st.b - 1; break;
            case 51: case 52: case 53: case 54: case 55: case 56: case 57: case 58: case 59: {
                argc_ = st.op - 51;
                const int g = i(a);
                if (g <= 0 || g >= static_cast<int>(functions_.size())) bad("call of a null function");
                run(g, depth + 1);
                depth_ = depth;
                current_ = fn;
                break;
            }
            case 60: {
                if (onState) { onState(*this, f(a), i(b)); break; }
                const int self = global("self"), time = global("time");
                if (self < 0) bad("state without self");
                setEf(i(self), field("frame"), f(a));
                setEi(i(self), field("think"), i(b));
                setEf(i(self), field("nextthink"), (time < 0 ? 0 : f(time)) + 0.1f);
                break;
            }
            case 61: pc += st.a - 1; break;
            case 62: setF(c, truth(a) && truth(b)); break;
            case 63: setF(c, truth(a) || truth(b)); break;
            case 64: setF(c, static_cast<float>(toInt(f(a)) & toInt(f(b)))); break;
            case 65: setF(c, static_cast<float>(toInt(f(a)) | toInt(f(b)))); break;
            default: bad("opcode " + std::to_string(st.op));
        }
    }
}

}  // namespace qw::csqc
