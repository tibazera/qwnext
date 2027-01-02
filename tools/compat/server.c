/* ezquakesv itself, one step of a script at a time: what every step changed in the entities and the globals of the game.
 * Arguments: the game directory (qw/qwprogs.dat, qw/maps/test.bsp, qw/server.cfg), the script, a port and the name of the map.
 * See check_server.py, and check_ktx.py for a native module. */
#include "qwsvdef.h"

extern void SV_PreRunCmd(void);
extern void SV_RunCmd(usercmd_t *ucmd, int sequence, qbool inside, qbool second);
extern void SV_PostRunCmd(void);
extern void SV_UpdateClientStats(client_t *client);
extern void SV_Map(qbool now);
extern void SV_RunBots(void);
extern dfunction_t *ED_FindFunction(char *name);

static char fieldKind[4096], globalKind[65536];
static int frames[2];
static int *oldFields, oldGlobals[65536], oldAlive[MAX_EDICTS], sounds, step, resultAt;

static int entityOf(const char *s) {
    if (*s == 'r') return ((int *)pr_globals)[resultAt] / pr_edict_size;
    const int n = atoi(s + 1);
    return *s == 'e' ? n : sv.num_edicts > MAX_CLIENTS + 1 ? MAX_CLIENTS + 1 + n % (sv.num_edicts - MAX_CLIENTS - 1) : 0;
}

static int function(const char *name) {
    dfunction_t *f = ED_FindFunction((char *)name);
    return f ? (int)(f - pr_functions) : 0;
}

static int word(const char *s) {
    if (*s == 'x') return (int)strtoul(s + 1, NULL, 16);
    return *s == '@' ? function(s + 1) : entityOf(s) * pr_edict_size;
}

static void value(char kind, int w) {
    if (kind == 'e') printf(" e%d\n", w / pr_edict_size);
    else printf(" %08x\n", (unsigned)w);
}

static void hex(const char *what, int who, const sizebuf_t *b) {
    printf("= %s %d ", what, who);
    for (int i = 0; i < b->cursize; i++) printf("%02x", b->data[i]);
    printf("\n");
}

static void dump(void) {
    const int width = pr_edict_size / 4;
    printf("= step %d %d\n", step++, sv.num_edicts);
    for (int e = 0; e < sv.num_edicts; e++) {
        const int alive = !EDICT_NUM(e)->e.free, *v = (int *)EDICT_NUM(e)->v;
        if (alive != oldAlive[e]) printf("= %d %s\n", e, (oldAlive[e] = alive) ? "lives" : "dies");
        for (int f = 0; f < width; f++) {
            if (!fieldKind[f] || oldFields[e * width + f] == v[f]) continue;
            printf("= %d.%d", e, f);
            value(fieldKind[f], oldFields[e * width + f] = v[f]);
        }
    }
    for (int g = 0; g < (sv_vm ? 86 : progs->numglobals); g++) {
        const int w = ((int *)pr_globals)[g];
        if (!globalKind[g] || w == oldGlobals[g]) continue;
        printf("= g%d", g);
        value(globalKind[g], oldGlobals[g] = w);
    }
    for (int who = 1; who < 3; who++) {
        sizebuf_t *heard = &svs.clients[who - 1].datagram;
        if (sounds && heard->cursize) hex("hears", who, heard);
        SZ_Clear(heard);
    }
    fflush(stdout);
}

/* As with every message to the clients, which are not sent here. */
static void limits(void) {
    for (int i = 0; i < MAX_CLIENTS; i++) {
        client_t *cl = &svs.clients[i];
        if (cl->state != cs_spawned) continue;
        cl->entgravity = EdictFieldFloat(cl->edict, fofs_gravity);
        cl->maxspeed = EdictFieldFloat(cl->edict, fofs_maxspeed);
    }
}

static void join(int who) {
    client_t *cl = sv_client = &svs.clients[who - 1];
    sv_player = cl->edict;
    cl->state = cs_spawned;
    cl->entgravity = 1;
    cl->maxspeed = 320;
    memset(cl->stats, 0, sizeof cl->stats);
    SZ_Init(&cl->netchan.message, cl->netchan.message_buf, sizeof cl->netchan.message_buf);
    SZ_Init(&cl->datagram, cl->datagram_buf, sizeof cl->datagram_buf);
    sv_player->v->colormap = who;
    EdictFieldFloat(sv_player, fofs_gravity) = 1;
    EdictFieldFloat(sv_player, fofs_maxspeed) = 320;
    pr_global_struct->time = sv.time;
    pr_global_struct->self = EDICT_TO_PROG(sv_player);
    PR_GameSetNewParms();
    PR_GameClientConnect(0);
    PR_GamePutClientInServer(0);
}

/* A packet for the player: what it is shown, and the numbers of its status bar. */
static void view(int who, int delta) {
    client_t *cl = &svs.clients[who - 1];
    byte data[MAX_DATAGRAM];
    sizebuf_t msg;
    SZ_InitEx(&msg, data, sizeof data, true);
    cl->delta_sequence = delta && frames[who - 1] ? frames[who - 1] & 255 : -1;
    cl->netchan.incoming_sequence = ++frames[who - 1];
    SV_WriteClientdataToMessage(cl, &msg);
    SV_WriteEntitiesToClient(cl, &msg, false);
    hex("sees", who, &msg);
    SZ_Clear(&cl->netchan.message);
    SV_UpdateClientStats(cl);
    hex("stats", who, &cl->netchan.message);
    SZ_Clear(&cl->netchan.message);
}

int main(int argc, char **argv) {
    char *args[] = {argv[0], "-basedir", argv[1], "-port", argc > 3 ? argv[3] : "28000"};
    char line[4096], name[64], text[3][64];
    FILE *script = argc > 2 ? fopen(argv[2], "r") : NULL;
    if (!script) return 2;
    Host_Init(5, args, 64 << 20);
    // Once more: on the first map nothing falls in the two frames that settle it, as gravity is set after them.
    Cbuf_AddText(va("map %s\n", argc > 4 ? argv[4] : "test"));
    Cbuf_Execute();
    SV_Map(true);
    sv.edicts->v->impulse = sv.edicts->v->items = 0;  // its version and how many functions it has, for the game to read
    oldFields = calloc(sv.max_edicts, pr_edict_size);
    srand(1);
    while (fgets(line, sizeof line, script)) {
        int a, n;
        char kind;
        double dt;
        if (sscanf(line, "F %d %c", &a, &kind) == 2) fieldKind[a] = kind;
        else if (sscanf(line, "G %d %c", &a, &kind) == 2) globalKind[a] = kind;
        else if (sscanf(line, "R %d", &a) == 1) resultAt = a;
        else if (sscanf(line, "S %d", &a) == 1) sounds = a;
        else if (sscanf(line, "j %d", &a) == 1) { join(a); dump(); }
        else if (sscanf(line, "v %d %d", &a, &n) == 2) { view(a, n); dump(); }
        else if (sscanf(line, "t %lf", &dt) == 1) {
            sv.time += dt;
            Cbuf_Execute();
            SV_Physics();
            if (sv_vm) {
                limits();
                SV_RunBots();
            }
            dump();
        }
        else if (*line == 'x') Cbuf_AddText(line + 2);
        else if (sscanf(line, "n %d %63s", &a, name) == 2) {
            client_t *cl = &svs.clients[a - 1];
            cl->_userinfo_ctx_.max = cl->_userinfoshort_ctx_.max = MAX_CLIENT_INFOS;
            Info_Set(&cl->_userinfo_ctx_, "name", name);
            Info_Set(&cl->_userinfoshort_ctx_, "name", name);
            strlcpy(cl->name, name, sizeof cl->name);
        } else if (sscanf(line, "k %d %4000[^\n]", &a, line + 2000) == 2) {
            sv_client = &svs.clients[a - 1];
            sv_player = sv_client->edict;
            Cmd_TokenizeString(line + 2000);
            pr_global_struct->time = sv.time;
            pr_global_struct->self = EDICT_TO_PROG(sv_player);
            PR_ClientCmd();
            dump();
        } else if (sscanf(line, "w %63s %d %63s", text[0], &a, text[1]) == 3) ((int *)EDICT_NUM(entityOf(text[0]))->v)[a] = word(text[1]);
        else if (sscanf(line, "g %d %63s", &a, text[0]) == 2) ((int *)pr_globals)[a] = word(text[0]);
        else if (sscanf(line, "c %63s %63s", text[0], name) == 2) {
            pr_global_struct->time = sv.time;
            pr_global_struct->self = EDICT_TO_PROG(EDICT_NUM(entityOf(text[0])));
            pr_global_struct->other = 0;
            PR_ExecuteProgram(function(name));
            dump();
        } else if (sscanf(line, "m %d %d", &a, &n) == 2) {
            char *s = strtok(line, " \n");
            strtok(NULL, " \n");
            strtok(NULL, " \n");
            usercmd_t u = {0};
            sv_client = &svs.clients[a - 1];
            sv_player = sv_client->edict;
            SV_PreRunCmd();
            if (sv_vm) limits();
            while (n-- > 0) {
                int x[8];
                for (int i = 0; i < 8; i++) x[i] = (s = strtok(NULL, " \n")) ? *s == 'x' ? word(s) : atoi(s) : 0;
                u.msec = x[0];
                memcpy(&u.angles[0], &x[1], 4);
                memcpy(&u.angles[1], &x[2], 4);
                u.forwardmove = x[3];
                u.sidemove = x[4];
                u.upmove = x[5];
                u.buttons = x[6];
                u.impulse = x[7];
                SV_RunCmd(&u, 0, false, false);
            }
            SV_PostRunCmd();
            sv_client->lastcmd = u;
            sv_client->lastcmd.buttons = 0;
            sv_client->localtime = sv.time;
            dump();
        }
    }
    fflush(stdout);
    _Exit(0);
}
