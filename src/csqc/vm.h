// QuakeC virtual machine for client modules (csprogs.dat, bytecode version 6). The module comes from a server, so nothing
// in it is trusted: every offset, string, entity and jump is checked, and a fault is a VmError, never undefined behaviour.
#pragma once
#include <array>
#include <cstdint>
#include <functional>
#include <map>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace qw::csqc {

struct VmError : std::runtime_error { using std::runtime_error::runtime_error; };

class Vm {
public:
    using Builtin = std::function<void(Vm&)>;
    static constexpr int kMaxEdicts = 4096, kMaxDepth = 64, kReturn = 1, kParm = 4;

    explicit Vm(const std::vector<uint8_t>& progs);  // throws VmError when the file is not a sane module

    void builtin(int number, Builtin f);
    void builtin(const std::string& name, Builtin f) { named_[name] = std::move(f); }  // for functions declared as #0
    bool worldWritable = false;  // only while the module starts
    bool hasBuiltin(int number) const { return number > 0 && number < static_cast<int>(builtins_.size()) && builtins_[number]; }

    int function(std::string_view name) const;  // 0 when the module has none
    int global(std::string_view name) const;    // offset, -1 when the module has none
    int field(std::string_view name) const;     // offset, -1 when the module has none
    std::vector<std::pair<std::string, int>> globalsWithPrefix(std::string_view prefix) const;  // autocvar_*; name, offset
    char globalType(int ofs) const;             // 's', 'f', 'v', 'e' or 0

    // Set the parameters (arg*), call, read the result (ret*). A call may come from inside a builtin.
    void call(int function, int argc = 0);
    int argc() const { return argc_; }

    float f(int ofs) const { return bitsToFloat(word(ofs)); }
    int i(int ofs) const { return static_cast<int>(word(ofs)); }
    std::array<float, 3> v(int ofs) const { return {f(ofs), f(ofs + 1), f(ofs + 2)}; }
    std::string s(int ofs) const { return string(i(ofs)); }
    void setF(int ofs, float x) { word(ofs) = floatToBits(x); }
    void setI(int ofs, int x) { word(ofs) = static_cast<uint32_t>(x); }
    void setV(int ofs, const std::array<float, 3>& x) { for (int k = 0; k < 3; k++) setF(ofs + k, x[k]); }
    void setS(int ofs, std::string x) { setI(ofs, newString(std::move(x))); }
    static int arg(int n) { return kParm + 3 * n; }

    std::string string(int handle) const;
    int newString(std::string text);  // lives while a global or a field holds it

    // Entity 0 is the world. A field offset below zero (the module has no such field) reads as zero and ignores writes.
    int spawn();
    void remove(int ent);
    bool alive(int ent) const { return ent >= 0 && ent < static_cast<int>(live_.size()) && live_[ent]; }
    int edictCount() const { return static_cast<int>(live_.size()); }
    float ef(int ent, int field) const { return field < 0 ? 0 : bitsToFloat(fieldWord(ent, field)); }
    int ei(int ent, int field) const { return field < 0 ? 0 : static_cast<int>(fieldWord(ent, field)); }
    std::array<float, 3> ev(int ent, int field) const { return field < 0 ? std::array<float, 3>{} : std::array<float, 3>{ef(ent, field), ef(ent, field + 1), ef(ent, field + 2)}; }
    void setEf(int ent, int field, float x) { if (field >= 0) fieldWord(ent, field) = floatToBits(x); }
    void setEi(int ent, int field, int x) { if (field >= 0) fieldWord(ent, field) = static_cast<uint32_t>(x); }
    void setEv(int ent, int field, const std::array<float, 3>& x) { if (field >= 0) for (int k = 0; k < 3; k++) setEf(ent, field + k, x[k]); }

    int fieldWords() const { return fieldWords_; }
    const std::string& functionName(int f) const { return functions_.at(f).name; }
    std::function<void(Vm&, float frame, int think)> onState;  // OP_STATE; the default sets frame, think and nextthink
    size_t strings() const { return temps_.size() - freeTemps_.size(); }

    static float bitsToFloat(uint32_t b);
    static uint32_t floatToBits(float x);

private:
    struct Statement { uint16_t op; int16_t a, b, c; };
    struct Function { int first, parmStart, locals; std::vector<uint8_t> parms; std::string name; };
    struct Def { char type; int ofs; };
    struct Temp { std::string text; bool used = false, mark = false; };

    uint32_t word(int ofs) const { if (ofs < 0 || ofs >= static_cast<int>(globals_.size())) bad("global out of range"); return globals_[ofs]; }
    uint32_t& word(int ofs) { if (ofs < 0 || ofs >= static_cast<int>(globals_.size())) bad("global out of range"); return globals_[ofs]; }
    uint32_t fieldWord(int ent, int field) const { return fields_[fieldAt(ent, field)]; }
    uint32_t& fieldWord(int ent, int field) { return fields_[fieldAt(ent, field)]; }
    size_t fieldAt(int ent, int field) const;
    [[noreturn]] void bad(const std::string& what) const;
    void run(int function, int depth);
    void collect();

    std::vector<Statement> code_;
    std::vector<Function> functions_;
    std::map<std::string, int, std::less<>> functionByName_;
    std::map<std::string, Def, std::less<>> globalByName_, fieldByName_;
    std::string text_;                // the module's own strings
    std::vector<uint32_t> globals_, fields_;
    std::vector<uint32_t> saved_;     // the locals of every caller on the way down
    std::vector<char> live_;
    std::vector<int> freeEdicts_;
    std::vector<Temp> temps_;         // handle -(index + 1)
    std::vector<int> freeTemps_;
    std::vector<Builtin> builtins_;
    std::map<std::string, Builtin, std::less<>> named_;
    size_t collectAt_ = 4096, tempBytes_ = 0;
    int fieldWords_ = 0, argc_ = 0, depth_ = 0, current_ = 0;
    int64_t budget_ = 0;
};

// The builtins that need nothing of the game: maths, strings, entities (numbers as in ezQuake and FTE).
void addPureBuiltins(Vm& vm);

}  // namespace qw::csqc
