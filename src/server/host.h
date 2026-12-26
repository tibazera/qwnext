// The server that runs inside the client (host.c). One per run of the program: MVDSV keeps its state in globals, so it starts once and
// then changes map, or rests while nobody plays. Call these from one thread only.
#pragma once
#ifdef __cplusplus
extern "C" {
#endif
int qwserver_start(int argc, const char* const* argv, const char* map);  // the first call takes the arguments; later ones only the map. 0 = cannot
int qwserver_dead(void);   // it ended with an error, and does not come back in this run
void qwserver_stop(void);  // drops everyone and rests; waits for that, up to 1 s
#ifdef __cplusplus
}
#endif
