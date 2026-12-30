// MVDSV (GPLv2, QW-Group) as three functions that lib.rs calls, instead of its main(). Its layer of the system is taken whole.
#define main qwhost_unused_main
#ifdef _WIN32
#include "sv_sys_win.c"
#else
#include "sv_sys_posix.c"
#endif
#undef main

void qwhost_start(int argc, char **argv) {
#ifdef _WIN32
	SetErrorMode(SetErrorMode(0) | SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);  // a fault ends it, and no box asks about it
#else
	signal(SIGPIPE, SIG_IGN);
#endif
	setvbuf(stdout, NULL, _IONBF, 0);  // the client reads why it ended, however it does
	Host_Init(argc, argv, DEFAULT_MEM_SIZE);
}

// As if written in the console of the server; `quit` ends the process.
void qwhost_command(const char *line) {
	Cbuf_AddText((char *)line);
	Cbuf_AddText("\n");
}

void qwhost_frame(void) {
	static double old;
	qbool watched = false;
	int i;
	double now;

	// KTX loads the map again ten seconds after the last person stops playing, and the bots go: not while that person watches them.
	for (i = 0; i < MAX_CLIENTS; i++) watched |= svs.clients[i].state == cs_spawned && svs.clients[i].spectator;
	if (watched != (Cvar_Value("k_lockmap") != 0)) Cbuf_AddText(watched ? "set k_lockmap 1\n" : "set k_lockmap 0\n");

	if (!old) old = Sys_DoubleTime();
	NET_Sleep(10, false);
	now = Sys_DoubleTime();
	curtime += now - old;
	SV_Frame(now - old);
	old = now;
}
