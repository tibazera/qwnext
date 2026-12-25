#include "ui/netgraph.h"

#include <array>
#include <cstdio>
#include <vector>

namespace qw {
namespace {
using Color = std::array<uint8_t, 4>;
constexpr Color kText{244, 246, 250, 255}, kDim{164, 172, 184, 255}, kGood{102, 221, 136, 255}, kWarn{255, 190, 80, 255}, kBad{255, 96, 80, 255};

void rect(Overlay& o, float x, float y, float w, float h, const Color& c) {
    const auto base = static_cast<uint32_t>(o.vertices.size()), first = static_cast<uint32_t>(o.indices.size());
    for (int k = 0; k < 4; k++) {
        OverlayVertex v{};
        v.pos[0] = k & 1 ? x + w : x;
        v.pos[1] = k & 2 ? y + h : y;
        for (size_t i = 0; i < 3; i++) v.color[i] = static_cast<uint8_t>(c[i] * c[3] / 255);
        v.color[3] = c[3];
        o.vertices.push_back(v);
    }
    for (const uint32_t i : {0u, 1u, 2u, 2u, 1u, 3u}) o.indices.push_back(base + i);
    if (!o.draws.empty() && o.draws.back().texture == -1 && !o.draws.back().scissor && o.draws.back().mode[0] == 0 && o.draws.back().translate[0] == 0 &&
        o.draws.back().translate[1] == 0 && o.draws.back().firstIndex + o.draws.back().indexCount == first) {
        o.draws.back().indexCount += 6;
        return;
    }
    OverlayDraw d;
    d.firstIndex = first;
    d.indexCount = 6;
    o.draws.push_back(d);
}

std::string number(float v, int digits) {
    char b[32];
    std::snprintf(b, sizeof b, "%.*f", digits, static_cast<double>(v));
    return b;
}
}  // namespace

void drawNetGraph(Overlay& o, const Font& font, const NetTrace& trace, const NetSummary& s, const NetGraphExtra& extra, int mode, int corner,
                  float scale, int width, int height, const std::function<std::string(const std::string&)>& t) {
    constexpr size_t kBars = 150;  // two seconds
    const float line = static_cast<float>(font.lineHeight()) + 2 * scale, pad = 10 * scale, bar = std::max(1.0f, std::round(2 * scale));
    const float w = bar * kBars + 2 * pad, graph = 46 * scale;
    static const char* const kSay[] = {"Good connection", "The server went silent", "Packets held back: raise the rate", "Packets skipped on the way",
                                       "The ping swings", "Far server"};
    const NetVerdict verdict = judge(s);
    const Color mark = verdict == NetVerdict::Good ? kGood : verdict == NetVerdict::Silent || verdict == NetVerdict::Skipping ? kBad : kWarn;
    struct Row { std::string name, value; Color color; };
    std::vector<Row> rows;
    const auto rate = [&](float limit, float bad, float v) { return v >= bad ? kBad : v >= limit ? kWarn : kText; };
    if (mode >= 2) {
        rows = {
            {t("Ping"), number(s.ping, 1) + " ms  (" + number(s.least, 0) + " - " + number(s.most, 0) + ")", rate(60, 100, s.ping)},
            {t("Ping change"), number(s.jitter, 1) + " ms", rate(2, 4, s.jitter)},
            {t("Longest wait"), number(s.worstGap, 0) + " ms", rate(35, 60, s.worstGap)},
            {t("Skipped / held back"), number(s.skipped, 1) + "% / " + number(s.choked, 1) + "%", rate(1, 3, std::max(s.skipped, s.choked))},
            {t("Loss counted by the server"), std::to_string(extra.serverLoss) + "%", rate(1, 3, static_cast<float>(extra.serverLoss))},
            {t("Received"), number(s.packetsIn, 0) + "/s  " + number(s.bytesIn / 1024, 1) + " KB/s", kText},
            {t("Sent"), number(s.packetsOut, 0) + "/s  " + number(s.bytesOut / 1024, 1) + " KB/s", rate(1, 1, s.packetsOut > 0 && s.packetsOut < 70 ? 1.0f : 0.0f)},
            {t("Your moves leave late by"), number(extra.sendWait, 2) + " ms", rate(2, 5, extra.sendWait)},
            {t("Frame, mean / worst"), number(extra.fps > 0 ? 1000 / extra.fps : 0, 2) + " / " + number(extra.worstFrame, 1) + " ms", rate(5, 14, extra.worstFrame)},
        };
    }
    const float h = pad * 2 + graph + line * (1 + static_cast<float>(rows.size())), margin = 12 * scale;
    const float x = corner & 1 ? margin : static_cast<float>(width) - w - margin, y = corner & 2 ? 90 * scale : static_cast<float>(height) - h - 110 * scale;
    rect(o, x, y, w, h, {8, 10, 14, 205});
    rect(o, x, y, 3 * scale, h, mark);
    // The bars: height = ping, on a scale that fits what is there.
    const float top = std::max(30.0f, s.most * 1.25f), floor = y + pad + graph;
    rect(o, x + pad, floor, bar * kBars, std::max(1.0f, scale), {255, 255, 255, 50});
    for (size_t k = 0; k < std::min(kBars, trace.size()); k++) {
        const NetSample& p = trace[k];
        const float at = x + pad + bar * static_cast<float>(kBars - 1 - k);
        if (p.kind != NetSample::Answer) { rect(o, at, y + pad, bar, graph, p.kind == NetSample::Choked ? kWarn : kBad); continue; }
        const float tall = std::max(bar, graph * std::min(1.0f, p.ping / top));
        rect(o, at, floor - tall, bar, tall, p.ping > s.ping + 15 || p.gap > 40 ? kWarn : Color{86, 170, 230, 255});
    }
    const auto put = [&](float px, float py, const std::string& text, const Color& c) { font.draw(o, std::round(px), std::round(py), text, c.data()); };
    float row = floor + 4 * scale;
    put(x + pad, row, t(kSay[static_cast<int>(verdict)]), mark);
    const std::string ping = number(s.ping, 0) + " ms";
    if (mode < 2 && verdict != NetVerdict::Choked) put(x + w - pad - font.width(ping), row, ping, kText);
    for (const Row& r : rows) {
        row += line;
        put(x + pad, row, r.name, kDim);
        put(x + w - pad - font.width(r.value), row, r.value, r.color);
    }
}

}  // namespace qw
