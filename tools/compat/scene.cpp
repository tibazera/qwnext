// Made-up games on check_move's box map, compared with examples/scene.rs.
#include <bit>
#include <cstdio>
#include <fstream>
#include <iterator>
#include "client/effects.h"
#include "client/motion.h"
#include "client/particles.h"
#include "render/camera.h"
#include "render/sky.h"

using namespace qw;

static void floats(const auto& values) {
    for (float x : values) std::printf(" f%08x", std::bit_cast<uint32_t>(x));
}
static void bytes(const auto& values) {
    for (auto x : values) std::printf("%02x", unsigned(x));
    std::puts("");
}
static void picture() {
    for (int i = 0; i < 48; ++i) {
        SplitLook look{SplitLook::Kind(i % 3), bool(i & 4), bool(i & 8), i * .015f};
        for (int n = 1; n <= 4; n++)
            for (int k = 0; k < n; k++) {
                auto v = viewPart(k, n, 1333, 771, look);
                std::printf("part %u %u %u %u\n", v[0], v[1], v[2], v[3]);
            }
        Camera c{{43, -24, 34}, {i * 1.3f, i * 17.f, i * -3.f}, 60.f + i, 0, 8000.f + i};
        float aspect = 1.2f + i * .01f;
        Wide w(i / 50.f, c.fovX);
        float u = -.8f, v = .47f;
        w.place(u, v);
        std::printf("camera");
        floats(std::array{partFov(c.fovX, aspect, .85f), w.tx, w.edge, w.zoom(), u, v});
        floats(viewProjection(c, aspect));
        floats(fromPicture(c, aspect));
        std::puts("");
    }
    std::array<uint8_t,768> pal;
    for (int i = 0; i < 768; ++i) pal[i] = uint8_t(i * 73);
    for (int i = 0; i <= 34; ++i) bytes(playerPalette(pal, colorPair(i, 34-i)));
    for (int i = 0; i < 3; ++i) {
        WorldTexture t;
        t.width = 16; t.height = 8;
        for (int k = 0; k < 128; k++) t.pixels.push_back(i == 2 || (i == 1 && k % 16 < 8) ? 0 : k % 5 ? k * 3 : 255);
        auto tones = skyTones(t, pal);
        std::printf("sky %d", int(tones.clouds));
        floats(std::array{tones.cover});
        for (auto x : tones.tone) std::printf(" %u", x);
        for (auto x : dyed(tones.tone, {.3f,.6f,.9f})) std::printf(" %u", x);
        std::puts("");
        Picture p{24,16};
        for (int j = 0; j < 1536; j++) p.rgba.push_back(j * 39);
        cutHoles(t, p); bytes(p.rgba);
        skyAlpha(t, p.rgba); bytes(p.rgba);
    }
    bytes(skyNoise());
}

static void snapshot(const Scene& s) {
    std::printf("scene %s %d %.9f", s.map.c_str(), s.tracked, s.now);
    floats(s.eye); floats(s.angles);
    for (auto b : s.beamEnds) floats(b);
    std::puts("");
    for (auto& e : s.entities) {
        std::printf("entity %s _%s %d %d %d %d %d %d %d %d %d %d %d %d %d %d", e.model.c_str(), e.skin.c_str(),
                    e.frame, e.colors, e.number, e.effects, e.skinnum, e.holder, e.slot, e.tint, e.tintMode, int(e.shines), e.shell, e.outline, e.xray, flameKind(e));
        floats(e.origin); floats(e.angles); floats(std::array{e.alpha}); std::puts("");
    }
    for (auto& l : s.lights) {
        std::printf("light %d", int(l.extra)); floats(l.origin); floats(l.color); floats(std::array{l.radius}); std::puts("");
    }
}

static void games(const Collision& world, const Collision& water) {
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/box.bsp", "progs/player.mdl", "progs/eyes.mdl", "progs/v_shot.mdl", "progs/missile.mdl", "progs/grenade.mdl", "progs/spike.mdl", "progs/s_spike.mdl", "progs/gib1.mdl", "progs/backpack.mdl", "progs/g_rock.mdl", "progs/flame.mdl", "progs/flame2.mdl", "*1", "progs/armor.mdl", "progs/h_player.mdl"};
    p.playerModel = 2;
    for (int j = 0; j < 7; ++j) {
        p.players[j].userid = 400 + j;
        p.players[j].userinfo = "\\name\\&cf0aABC !" + std::to_string(j) + "\\skin\\My.Skin\\team\\" + (j%2 ? "a" : "b") +
            "\\topcolor\\" + std::to_string(j*7) + "\\bottomcolor\\ +9z" + (j == 5 ? "\\*spectator\\1" : "");
        auto& a = p.playerStates[j];
        a.sequence = j == 6 ? 1 : 2;
        a.modelindex = j == 4 ? 3 : 2;
        a.effects = (j+1)%4*64;
        a.frame = j == 3 ? 55 : 3;
        a.origin[0] = j == 4 ? 2 : j*j*17.f;
        a.origin[2] = 25;
        a.viewangles[0] = 3.5f + j;
        a.viewangles[1] = 11.f * j;
        a.weapon = j%3+1;
        p.playerStats[j][2] = 4;
        p.muzzleFlash[j] = 1;
    }
    p.validSequence = 2;
    for (int j = 2; j <= 17; ++j) {
        EntityState e{};
        e.number = 40+j; e.modelindex = j; e.frame = 49; e.skinnum = 3;
        e.colormap = 2; e.effects = j%2 ? 4 : 8; e.origin[0] = j; e.origin[2] = 24;
        p.frames[2].entities.push_back(e);
    }
    p.rdValid = true;
    RdEntity r{};
    r.number = 100; r.modelindex = 2; r.colormap = 3; r.frame = 60; r.effects = 128;
    p.rdEntities.push_back(r);
    for (int j = 0; j < 3; ++j) {
        EntityState e{};
        e.modelindex = j ? 13 : 12; e.frame = j == 2; e.origin[0] = 90.f*j;
        p.statics.push_back(e);
    }
    for (int j = 0; j < 36; ++j) {
        EntityState e{};
        e.modelindex = 15; e.origin[0] = 800.f - 13*j;
        p.statics.push_back(e);
    }
    p.beams[0] = {1,1,{0,0,40},{511,0,24},1.2};
    p.beams[1] = {2,2,{17,0,42},{60,-70,2},1.18};
    p.beams[2] = {80,3,{0,0,50},{0,0,-51},1.2};
    p.beams[3] = {0,2,{0,0,0},{0,0,5000},1};
    p.explosions[0] = {{40,14,9},.75};
    p.explosions[1] = {{11,3,5},.25};
    Motion m;
    Scene s;
    for (int i = 0; i < 24; ++i) {
        p.now = 1 + .025*i;
        p.mvd = i%4 == 2;
        p.serverinfo["ktxmode"] = i%5 == 1 ? "race" : "";
        p.playerStates[1].origin[0] = 17.f + i;
        m.frame(p,p.now,{});
        const std::vector<std::string> weapons{i%7 ? "progs/vwplayer.mdl" : "-", "progs/w_axe.mdl","progs/w_shot.mdl","-"};
        SceneOptions o;
        o.trackedBody = i%3 != 0; o.motion = i%4 ? &m : nullptr;
        o.world = i%5 ? &world : nullptr; o.fakeShaft = (i%3)*.5f;
        o.muzzleFlash = i%3; o.powerupGlow = (i+1)%3;
        o.explosionLight = (i%4)*.4f; o.vwep = i%6 ? &weapons : nullptr;
        o.explosionSprite = i%2; o.greenExplosions = i%3 == 2;
        o.muzzleScale = .7f; o.glowScale = .6f;
        buildScene(p, i%6 == 3 ? kNobody : i%3 == 0 ? 5 : 0, s, o);
        snapshot(s);
        ForcedLooks f;
        f.teamColors = colorPair(22,2); f.enemyColors = colorPair(3,17);
        f.teamTint = 456; f.enemyTint = 987; f.tintMode = 3; f.tintModeDead = 1;
        f.noSkins = i%2; f.teamByPlayer = i%4; f.enemyByPlayer = (i+1)%4;
        if (i%5 == 0) f.teamSkin = "mine", f.enemySkin = "theirs";
        f.teamPower = {"quad","","both"}; f.enemyPower = {"","pent",""};
        forceLooks(p,0,allowedLooks(f,(i/4%4)*256),s);
        outlineModels(p,0,12,45,89,i%2,s);
        powerupShells(s); xrayPlayers(s,s.eye,i%2 ? 90 : 0);
        colorProjectiles({{101,true},{202,false},{303,true},{404,false}},s);
        for (auto h : shadowsOf(s,i%3,s.eye)) { std::printf("shadow"); floats(h); std::puts(""); }
        if (i%2) rocketsAsGrenades(s);
        filterScene({i%4,bool(i&1),bool(i&2),bool(i&4),bool(i&8),bool(i&16)},s);
        leaveOutAround(s.eye,s); hideTrackedEyes(s);
        snapshot(s);
    }
    Particles classic;
    Effects fx;
    for (int i = 0; i < 36; ++i) {
        p.now = i == 35 ? .4 : 1 + i*.06;
        int kind = std::array{0,1,2,3,4,7,8,10,11,12,13,3}[i%12];
        p.addTempEvent({kind,5,{30,40,2},p.now});
        classic.explosions = fx.explosions = i%11;
        classic.teleports = fx.teleports = i != 32;
        fx.blasts = fx.gates = fx.gore = fx.impacts = fx.bolts = fx.trails = 1 + i/12%2;
        fx.marks = i%3 != 1; fx.boltGlow = .7f;
        fx.blood = .65f; fx.alpha = .8f; fx.blastAlpha = .56f;
        fx.amount = i%2 ? 1.4f : .7f; fx.size = 1.2f; fx.time = .9f;
        fx.blastColor = i%2 ? 0x1290cf : -1; fx.trailColor = i%3 ? -1 : 0x445566; fx.bloodColor = 0x980024;
        classic.feed(p,p.now);
        s.now = p.now;
        fx.feed(p,&world,i%2 ? &s : nullptr);
        fx.bolt(p.beams[0].end,&world,p.now);
        for (int j = 0; j < 14; j++) {
            float org[3] = {float(17*i + (i == 16 ? 250 : 0)), float(j*i), 36};
            auto flags = trailOf(j == 13 ? 128 : 1,j);
            classic.trail(j,flags,org,p.now); fx.trail(j,flags,org,p.now);
        }
        fx.flames(s,s.eye,p.now);
        fx.coronas({{{34,0,12},{0,1,0},40,0x2356ab}},s.eye,p.now,1.4f);
        fx.rain(world,{{-2000,-2000,400,2000,-2000,400,0,2000,460}},s.eye,p.now,.15f);
        bool cleared;
        auto batch = fx.take(cleared,i%3 ? nullptr : &water);
        std::printf("batch %d %d %zu %zu\n", i,int(cleared),classic.live().size(),batch.size());
        for (auto& a : classic.live()) {
            std::printf("particle %d %d %.9f", int(a.type),a.color,a.die);
            floats(a.org); floats(a.vel); floats(std::array{a.ramp}); std::puts("");
        }
        for (auto& a : batch) {
            std::printf("fx"); floats(a.org); floats(std::array{a.born}); floats(a.vel);
            floats(std::array{a.life,a.drag,a.gravity,a.size0,a.size1,a.shape,a.seed});
            std::printf(" "); bytes(std::array{a.color0[0],a.color0[1],a.color0[2],a.color0[3],a.color1[0],a.color1[1],a.color1[2],a.color1[3]});
        }
    }
}
static auto load(const char* path) {
    std::ifstream in(path,std::ios::binary);
    return Collision::load(std::vector<uint8_t>((std::istreambuf_iterator<char>(in)), {}));
}
int main(int argc,char** argv) {
    if (argc != 3) return 1;
    auto world = load(argv[1]), water = load(argv[2]);
    if (!world || !water) return 1;
    picture();
    games(*world,*water);
}

