#include "client/scene.h"

#include <algorithm>

namespace qw {

static int newestPlayerSequence(const SvcParser& p) {
    int newest = 0;
    for (const PlayerState& s : p.playerStates) newest = std::max(newest, s.sequence);
    return newest;
}

bool playerCurrent(const SvcParser& p, int slot) {
    if (slot < 0 || slot >= kMaxClients) return false;
    const int newest = newestPlayerSequence(p);
    return newest != 0 && p.playerStates[slot].sequence == newest &&
           p.players[slot].userinfo.find("\\*spectator\\1") == std::string::npos;  // spectators have no body
}

void buildScene(const SvcParser& p, int track, Scene& out) {
    out = Scene{};
    if (p.models.size() >= 2) out.map = p.models[1];
    auto modelName = [&](int idx) { return idx > 0 && static_cast<size_t>(idx) < p.models.size() ? p.models[idx] : std::string(); };

    if (!playerCurrent(p, track)) {
        track = -1;
        for (int i = 0; i < kMaxClients && track < 0; i++)
            if (playerCurrent(p, i)) track = i;
    }
    out.tracked = track;
    if (track >= 0) {
        const PlayerState& s = p.playerStates[track];
        for (int k = 0; k < 3; k++) { out.eye[k] = s.origin[k]; out.angles[k] = s.viewangles[k]; }
        out.eye[2] += 22;  // DEFAULT_VIEWHEIGHT
    }
    if (p.validSequence)
        for (const EntityState& e : p.frames[p.validSequence & kUpdateMask].entities) {
            SceneEntity se{modelName(e.modelindex), e.frame, {e.origin[0], e.origin[1], e.origin[2]}, {e.angles[0], e.angles[1], e.angles[2]}};
            if (!se.model.empty()) out.entities.push_back(se);
        }
    if (p.rdValid)  // FTE replacement deltas keep their own entity table (M2-D5)
        for (const RdEntity& e : p.rdEntities) {
            if (!e.number || e.number <= kMaxClients) continue;  // players come from playerinfo
            SceneEntity se{modelName(e.modelindex), e.frame, {e.origin[0], e.origin[1], e.origin[2]}, {e.angles[0], e.angles[1], e.angles[2]}};
            if (!se.model.empty()) out.entities.push_back(se);
        }
    for (int j = 0; j < kMaxClients; j++) {
        if (j == track || !playerCurrent(p, j)) continue;
        const PlayerState& o = p.playerStates[j];
        // CL_LinkPlayers: the body pitches a third of the view pitch, the other way.
        SceneEntity se{modelName(o.modelindex), o.frame, {o.origin[0], o.origin[1], o.origin[2]}, {-o.viewangles[0] / 3, o.viewangles[1], 0}};
        if (!se.model.empty()) out.entities.push_back(se);
    }
}

}  // namespace qw
