// The corpus inserts calls to #900 around each QuakeC call.
#include "client/ezpredict.h"
#include "proto/msg.h"
#include <bit>
#include <cstring>
#include <iostream>
using namespace qw;
using std::cout;

static bool quiet;  // no messages from the network: a real module knows only those of its own server

static void vec(const float* v) {
    for (int k = 0; k < 3; ++k) cout << ' ' << std::bit_cast<uint32_t>(v[k]);
}

static void predict(SvcParser& p, const Vfs& files, const Collision* world, MsgReader& r) {
    p.stats[0]=100;
    p.sounds={"","shot.wav"};
    EzPredictor ez(p,files,world,[](const std::string& n){
        return n=="cl_predict_weaponsound" || n=="cl_predict_projectiles" || n=="cl_predict_beam" ? "1" : "0";
    });
    ez.setup(r);
    ez.packet(1,1);
    ez.updateEntity(100,r);
    Motion motion;
    CsqcFrame f;
    f.motion=&motion;
    f.origin[2]=24;
    PendingMoves moves;
    for (int q=2;q<30;++q) {
        const double now=1+q*0.013;
        Usercmd c;
        c.buttons=q<19;
        ez.command(q,c,13,now);
        moves.sequence=q;
        motion.frame(p,now,{});
        if (q==4) ez.updateEntity(200,r);
        if (q==15) ez.removeEntity(200);
        const auto& out=ez.frame(f,moves);
        Beam b; b.entity=1;
        cout << " |" << r.pos() << ' ' << out.weaponModel << ' ' << out.weaponFrame << ' ' << ez.flights()
             << ' ' << ez.ownBeam(b) << ' ' << ez.heard(1,1,"shot.wav",1,1,f.origin);
        for (const auto& e:out.entities) {
            cout << " e " << e.number << ' ' << e.model;
            vec(e.origin); vec(e.angles);
        }
        for (const auto& sound:ez.takeSounds()) cout << " s " << sound.name << ' ' << sound.channel;
        for (const auto& beam:p.beams) if (beam.type) {
            cout << " b " << std::bit_cast<uint64_t>(beam.endTime); vec(beam.start); vec(beam.end);
        }
    }
}
static void run(const std::vector<uint8_t>& file, const Collision* world) {
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/x.bsp", "progs/thing.mdl"};
    p.serverinfo["sv_antilag"] = "1";
    p.stats[15] = 80;
    p.statNumbers[15] = 80;
    p.statTexts[15] = "abc";
    p.players[0].userinfo = "\\name\\42";
    Vfs files(".", "qw");
    if (file.at(0)==1) {
        MsgReader r(file.data(),file.size());
        return predict(p,files,world,r);
    }
    CsqcHost h(file,p,files,world,[](const std::string& n){return n == "test_setting" ? "4" : "";});
    auto& m = h.module();
    auto& v = m.vm();
    int count;
    std::memcpy(&count,file.data()+52,4);
    auto snapshot = [&] {
        cout << " |" << v.strings();
        for (int i=0; i<count+2; ++i) cout << ' ' << v.i(i);
        for (int e=0; e<v.edictCount(); ++e) {
            cout << " e" << v.alive(e);
            for (int k=0; k<v.fieldWords(); ++k) cout << ' ' << v.ei(e,k);
        }
    };
    v.builtin(900,[&](csqc::Vm&){snapshot();});
    if (!h.start()) throw csqc::VmError(m.error());
    snapshot();
    h.packet(4,1.0);
    snapshot();
    for (int i=0; i<2; ++i) {
        Usercmd c;
        c.forward = 280;
        c.buttons = i ? 4 : 1;
        h.command(9+i,c,13,1.0);
        cout << " cmd " << int(c.buttons) << ' ' << c.msec << ' ' << int(c.impulse) << ' ' << c.forward << ' ' << c.side << ' ' << c.up;
        vec(c.angles);
        snapshot();
    }
    const uint8_t data[] = {42,254,1,0,0,0,0,0};
    MsgReader r(data,sizeof data);
    if (!quiet) {
    for (int i=0;i<2;++i) {
        bool ok=m.updateEntity(7,r);
        cout << " u " << ok << ' ' << m.entityOf(7) << ' ' << r.pos();
        snapshot();
    }
    m.removeEntity(7);
    snapshot();
    bool event=m.event(r);
    cout << " event " << event << ' ' << r.pos();
    snapshot();
    bool temp=m.tempEntity(r);
    cout << " temp " << temp << ' ' << r.pos();
    snapshot();
    }
    for (int i=0;i<2;++i) {
        Motion motion;
        motion.frame(p,1.0+i*0.05,{});
        CsqcFrame f;
        f.motion=&motion;
        f.origin[0]=100;
        f.width=800; f.height=600;
        PendingMoves moves;
        moves.sequence=9;
        moves.ms=7;
        const auto& out=h.frame(f,moves);
        cout << " view " << out.drawn << out.engineEntities << out.engineWeapon << out.moved << out.turned;
        vec(out.origin); vec(out.velocity); vec(out.angles);
        cout << ' ' << p.setAngleCount; vec(p.setAngles);
        for (auto list : {&out.entities,&out.weapons}) {
            cout << " list";
            for (const auto& e:*list) {
                cout << ' ' << e.model << ' ' << e.frame << ' ' << e.skinnum;
                vec(e.origin); vec(e.angles);
            }
        }
        for (const auto& l:out.lights) {
            cout << " l " << std::bit_cast<uint32_t>(l.radius); vec(l.origin); vec(l.color);
        }
        for (const auto& t:out.trails) {
            cout << " t " << t.key << ' ' << t.flags; vec(t.from); vec(t.to);
        }
        for (const auto& s:h.takeSounds()) {
            cout << " s " << s.entity << ' ' << s.channel << ' ' << s.name << ' ' << std::bit_cast<uint32_t>(s.volume) << ' ' << std::bit_cast<uint32_t>(s.attenuation);
            vec(s.pos);
        }
        for (const auto& b:p.beams) if (b.type) {
            cout << " b " << b.entity << ' ' << b.type << ' ' << std::bit_cast<uint64_t>(b.endTime); vec(b.start); vec(b.end);
        }
        for (const auto& t:p.tempEvents) {
            cout << " fx " << t.type << ' ' << t.count << ' ' << std::bit_cast<uint64_t>(t.time); vec(t.pos);
        }
        snapshot();
        float a[3]={0,45,0};
        bool heard=h.heard(7+i,1,"a.wav",1,1,a);
        bool turned=m.turned(a);
        cout << " heard " << heard << turned;
        snapshot();
    }
    if (!m.ok()) throw csqc::VmError(m.error());
}
int main(int argc, char**){
    quiet = argc>1;
    std::optional<Collision> world;
    std::string line;
    while (std::getline(std::cin,line)) {
        std::vector<uint8_t> file;
        for (size_t i=0;i+1<line.size();i+=2)
            file.push_back(static_cast<uint8_t>(std::stoi(line.substr(i,2),nullptr,16)));
        if (!world) { world=Collision::load(file); if (!world) return 2; continue; }
        try { run(file,&*world); } catch (const csqc::VmError& e) { std::cerr << e.what() << "\n"; return 1; }
        cout << '\n';
    }
}
