#include "demo/player.h"
#include "demo/stuff_filter.h"
#include "demo/moments.h"
#include "demo/item_clock.h"
#include <iostream>
#include <fstream>
#include <iomanip>
#include <iterator>
#include <filesystem>
using namespace qw;
static void hex(const std::vector<uint8_t>& bytes) { for(auto b:bytes)std::cout<<std::hex<<std::setw(2)<<std::setfill('0')<<unsigned(b);std::cout<<std::dec<<'\n'; }
static void play(const std::string& label,DemoPlayer& d){
    std::cout<<"open "<<label<<' '<<d.ok()<<' '<<d.length()<<'\n';d.watch(0);int step=0;
    for(double dt:{0.0,0.1,0.1,0.1,0.3}){d.setPaused(step==1);bool ok=d.advance(dt);const auto&p=d.parser();
        std::cout<<"step "<<step<<' '<<ok<<' '<<d.finished()<<' '<<d.time()<<' '<<p.stats[0]<<' '<<p.playerStats[1][0]<<' '<<d.serverdataCount()<<' '<<d.marks()<<' '<<p.playerStates[0].viewangles[1]<<'\n';
        for(const auto&print:d.takePrints()) { std::cout<<"print "<<print.level<<'|'<<print.text<<'\n'; }
        ++step;
    }
}
int main(int argc,char**argv){
    if(argc!=2) { return 2; }
    std::cout<<std::fixed<<std::setprecision(3);const std::filesystem::path root=argv[1];
    for(const char*name:{"fixture.qwd","wide.qwd","fixture.mvd",".MVD","gzip.mvd","cut.qwd","cut.mvd"}){DemoPlayer d((root/name).string());play(name,d);}
    std::ifstream stream(root/"fixture.mvd",std::ios::binary);std::vector<uint8_t>bytes((std::istreambuf_iterator<char>(stream)),{});
    DemoPlayer live(std::make_unique<QtvStream>(bytes),1);play("qtv",live);
    const auto recorded=(root/"recorded.qwd").string();QwdWriter writer(recorded);writer.set(0,1,2);Usercmd cmd;cmd.angles[0]=10;cmd.angles[1]=20;cmd.angles[2]=30;cmd.forward=1;cmd.side=-2;cmd.up=3;cmd.buttons=3;cmd.impulse=7;writer.cmd(.05f,10,cmd);writer.finish(.5f);
    std::ifstream file(recorded,std::ios::binary);std::vector<uint8_t>written((std::istreambuf_iterator<char>(file)),{});std::cout<<"writer ";hex(written);
    StuffFilter filter;for(const char*text:{"say keep;pa","cket host hi\n","say \"a;b\";\"packet\" host hi\n","p\ra\rc\rk\re\rt bad\n$name bad\n","//comment;packet bad\n"}){const auto out=filter.feed(text);std::cout<<"filter ";hex(std::vector<uint8_t>(out.begin(),out.end()));}
    MomentFinder find;find.powerups(10,"ana",4194304);for(double t:{12.,13.})find.death(t,{"ana","caio","rl"});find.powerups(40,"ana",0);find.death(41,{"ana","caio","rl"});for(double t:{50.,54.,58.,70.})find.death(t,{"bia","caio","rl"});find.mark(60);find.powerups(80,"bia",4194304|1048576);
    find.items(1,"ana",100,100,1|8192);find.items(2,"ana",100,200,1|32768|32);find.items(3,"ana",100,150,1|32768|32);find.items(4,"ana",200,200,1|32768|32|65536);const auto found=find.finish();
    for(const auto&m:found.moments) { std::cout<<"moment "<<m.time<<'|'<<m.kind<<'|'<<m.who<<'|'<<m.frags<<'\n'; }
    for(const auto&t:found.taken) { std::cout<<"taken "<<t.time<<'|'<<t.who<<'|'<<t.item<<'\n'; }
    SvcParser parser({});parser.models.push_back("progs/quaddama.mdl");parser.baselines[9].modelindex=1;ItemClock clock;int now=10;
    for(const char*text:{"//ktx took 9 30 1","//ktx timer 9 10","//ktx drop 50 32 1","//ktx bp 50 2","//ktx expire 9"}){std::cout<<"item "<<clock.read(text,parser,now)<<' '<<clock.due(now,60).size()<<' '<<clock.takenCount<<'\n';++now;}
    std::ifstream deaths(root/"deaths.txt");for(std::string line;std::getline(deaths,line);){const auto o=readObituary(line,{"ana","bia"});if(!o)std::cout<<"death none\n";else std::cout<<"death "<<o->killer<<'|'<<o->victim<<'|'<<o->weapon<<'|'<<o->suicide<<'|'<<o->teamkill<<'\n';}
    std::atomic<bool>cancel{false};for(const char*name:{"fixture.qwd","fixture.mvd"}){const auto result=demoMoments((root/name).string(),cancel);std::cout<<"scan "<<name<<' '<<result.moments.size()<<' '<<result.deaths.size()<<' '<<result.taken.size()<<'\n';}
}
