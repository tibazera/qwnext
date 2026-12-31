// The module testCsqcHost runs: it uses what the engine offers a module and shows the results as a scene.
// Compile: fteqcc -srcfile host.src (writes host.dat, which is committed with it).
entity self, other, world;
float time, frametime, clientcommandframe, servercommandframe, input_timelength, input_buttons;
vector view_angles, input_angles, input_movevalues;
float trace_fraction;
vector trace_endpos;
void end_sys_globals;
.float modelindex, drawmask, renderflags, frame, solid, flags, entnum;
.vector origin, angles, velocity, mins, maxs, size;
.string model;
.float() predraw;
.entity owner;
void end_sys_fields;

float autocvar_test_setting = 3;
float autocvar_test_default = 5;
entity spinner, gun;

entity() spawn = #14;
void(entity e, string m) setmodel = #3;
void(entity e, float chan, string name, float vol, float att) sound = #8;
void(string name, optional float channel, optional float volume) localsound = #177;
float(string name) cvar = #45;
float(string name, optional float queryonly) getmodelindex = #200;
void() clearscene = #300;
void(float mask) addentities = #301;
void(entity e) addentity = #302;
float(float prop, vector v) setproperty = #303;
vector(float prop) getproperty = #309;
void() renderscene = #304;
float(vector org, float radius, vector colour) dynamiclight_add = #305;
float(float stat, optional float first, optional float count) getstatf = #331;
float(string name) particleeffectnum = #335;
void(float effect, entity e, vector from, vector to) trailparticles = #336;
float(float seq) getinputstate = #345;
string(string key) serverkey = #354;
float(string s) stof = #81;
void(entity e, vector from, vector to) te_lightning2 = #429;

float() Spinner_Predraw = { self.frame = self.frame + 1; return self.frame == 2; };

void(float api, string engine, float version) CSQC_Init =
{
	spinner = spawn();
	setmodel(spinner, "progs/thing.mdl");
	spinner.drawmask = 1;
	spinner.predraw = Spinner_Predraw;
	gun = spawn();
	setmodel(gun, "progs/thing.mdl");
	gun.renderflags = 1;
	gun.origin = '1 2 3';
};

float(vector to, float delta) CSQC_Parse_SetAngles = { return to_y == 45; };

void() CSQC_Input_Frame = { if (input_buttons == 1) input_buttons = 3; if (input_buttons == 4) input_timelength = 0.0235; };

float(float ent, float chan, string name, float vol, float att, vector org, float pitch, float flags) CSQC_Event_Sound = { return ent == 7 && name == "a.wav"; };

void(float w, float h, float notmenu) CSQC_UpdateView =
{
	clearscene();
	// what we know, as numbers in a place the test can see
	spinner.origin_x = autocvar_test_setting * 10 + autocvar_test_default;
	spinner.origin_y = getstatf(15, 4, 3) * 10 + stof(serverkey("sv_antilag"));
	spinner.origin_z = getmodelindex("progs/thing.mdl");
	if (getinputstate(clientcommandframe)) spinner.angles_x = input_timelength * 1000;
	if (getinputstate(clientcommandframe - 1)) spinner.angles_y = input_buttons;
	spinner.angles_z = getinputstate(clientcommandframe + 1) * 10 + servercommandframe;
	dynamiclight_add('5 6 7', 200, '2 1 0');
	trailparticles(particleeffectnum("TR_ROCKET"), spinner, '0 0 0', '10 0 0');
	te_lightning2(spinner, '0 0 0', '100 0 0');
	sound(spinner, 1, "b.wav", 0.5, 1);
	localsound("local.wav", -2, 0.25);
	setproperty(11, getproperty(11) + '0 0 10');
	setproperty(33, '0 90 0');
	addentities(1);
	addentity(gun);
	renderscene();
};
