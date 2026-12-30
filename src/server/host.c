// The game server inside the program, as ezQuake has it: MVDSV (GPLv2, QW-Group) in a thread of ours, see host.h.
// Its system layer is taken whole; only its main() and its exits are replaced, so that the server ending never ends the client.
#include <stdlib.h>
#include <string.h>

static void hostPark(void);  // instead of exit()
#define exit(code) hostPark()
#define main qwserver_unused_main
#ifdef _WIN32
#include "sv_sys_win.c"
#else
#include "sv_sys_posix.c"
#endif
#undef main
#undef exit

#include "server/host.h"

static sys_mutex_t lock;
static qbool ready, running, idle, dead, change;
static char wanted[64];

static qbool take(qbool *what) {
    Sys_MutexLock(&lock);
    const qbool v = *what;
    Sys_MutexUnlock(&lock);
    return v;
}

static void put(qbool *what, qbool v) {
    Sys_MutexLock(&lock);
    *what = v;
    Sys_MutexUnlock(&lock);
}

// The server gave up. Its globals cannot be used again, so its thread stays here and the client goes on.
static void hostPark(void) {
    put(&dead, true);
    for (;;) Sys_Sleep(1000);
}

typedef struct { int argc; char *argv[24]; } Args;

static int hostMain(void *data) {
    Args *args = data;
    Host_Init(args->argc, args->argv, DEFAULT_MEM_SIZE);
    for (double old = Sys_DoubleTime(), stopped = 0;;) {
        char line[160] = "";
        Sys_MutexLock(&lock);
        if (change) snprintf(line, sizeof line, "set k_defmap \"%s\"\nmap \"%s\"\n", wanted, wanted);
        change = false;
        const qbool on = running;
        Sys_MutexUnlock(&lock);

        const double now = Sys_DoubleTime();
        if (on) stopped = 0;
        else if (!stopped) {  // nobody plays any more: everyone out (bots too), a few frames to say so, then no work at all
            stopped = now;
            for (int i = 0; i < MAX_CLIENTS; i++)
                if (svs.clients[i].state >= cs_preconnected) SV_DropClient(&svs.clients[i]);
        } else if (now - stopped > 0.1) {
            put(&idle, true);
            Sys_Sleep(10);
            old = Sys_DoubleTime();
            continue;
        }
        if (*line) Cbuf_AddText(line);
        // KTX loads the map again ten seconds after the last person stops playing, and the bots go: not while that person watches them.
        qbool watched = false;
        for (int i = 0; i < MAX_CLIENTS; i++) watched |= svs.clients[i].state == cs_spawned && svs.clients[i].spectator;
        if (on && watched != (Cvar_Value("k_lockmap") != 0)) Cbuf_AddText(watched ? "set k_lockmap 1\n" : "set k_lockmap 0\n");
        NET_Sleep(10, false);
        const double t = Sys_DoubleTime();
        curtime += t - old;
        SV_Frame(t - old);
        old = t;
    }
    return 0;
}

int qwserver_start(int argc, const char *const *argv, const char *map) {
    if (!ready) {
        Args *args = calloc(1, sizeof *args);
        if (!args || argc >= (int)(sizeof args->argv / sizeof *args->argv) || !Sys_MutexInit(&lock)) { free(args); return 0; }
        for (args->argc = 0; args->argc < argc; args->argc++) args->argv[args->argc] = strdup(argv[args->argc]);  // the server keeps them
        ready = running = true;
        if (Sys_CreateDetachedThread(hostMain, args) != 0) { ready = running = false; return 0; }
        return 1;
    }
    if (take(&dead)) return 0;
    Sys_MutexLock(&lock);
    strlcpy(wanted, map, sizeof wanted);
    change = running = true;
    idle = false;
    Sys_MutexUnlock(&lock);
    return 1;
}

int qwserver_dead(void) { return ready && take(&dead); }

void qwserver_stop(void) {
    if (!ready) return;
    put(&running, false);
    for (int i = 0; i < 100 && !take(&idle) && !take(&dead); i++) Sys_Sleep(10);
}
