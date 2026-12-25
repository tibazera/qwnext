#version 450
// vid_framebuffer_fxaa: smooths jagged edges in the finished picture, after the idea of Timothy Lottes' FXAA. A pixel on an edge
// looks along it both ways for its ends, and takes from the other side what its place on that step is worth.
layout(push_constant) uniform PC { vec2 texel; float mode; float strength; } pc;  // texel: of the image; strength: 0-1 against single bright pixels
layout(set = 0, binding = 0) uniform sampler2D src;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
float at(vec2 o) { return dot(textureLod(src, uv + o * pc.texel, 0.0).rgb, vec3(0.299, 0.587, 0.114)); }
float luma(vec2 p) { return dot(textureLod(src, p, 0.0).rgb, vec3(0.299, 0.587, 0.114)); }
void main() {
    vec3 own = textureLod(src, uv, 0.0).rgb;
    float m = dot(own, vec3(0.299, 0.587, 0.114));
    float n = at(vec2(0, -1)), s = at(vec2(0, 1)), w = at(vec2(-1, 0)), e = at(vec2(1, 0));
    float hi = max(m, max(max(n, s), max(w, e))), lo = min(m, min(min(n, s), min(w, e))), range = hi - lo;
    color = vec4(own, 1.0);
    if (range < max(0.03, hi * 0.125)) return;  // no edge here: most of the picture leaves now
    float nw = at(vec2(-1, -1)), ne = at(vec2(1, -1)), sw = at(vec2(-1, 1)), se = at(vec2(1, 1));
    float spot = clamp(abs((2.0 * (n + s + w + e) + nw + ne + sw + se) / 12.0 - m) / range, 0.0, 1.0);
    spot = smoothstep(0.0, 1.0, spot);
    spot *= spot * pc.strength;
    bool flatEdge = abs(nw + sw - 2.0 * w) + 2.0 * abs(n + s - 2.0 * m) + abs(ne + se - 2.0 * e) >=
                    abs(nw + ne - 2.0 * n) + 2.0 * abs(w + e - 2.0 * m) + abs(sw + se - 2.0 * s);
    float a = flatEdge ? n : w, b = flatEdge ? s : e;
    float slopeA = abs(a - m), slopeB = abs(b - m);
    vec2 across = flatEdge ? vec2(0.0, pc.texel.y) : vec2(pc.texel.x, 0.0), along = flatEdge ? vec2(pc.texel.x, 0.0) : vec2(0.0, pc.texel.y);
    if (slopeA >= slopeB) across = -across;
    float mean = 0.5 * (m + (slopeA >= slopeB ? a : b)), limit = 0.25 * max(slopeA, slopeB);
    vec2 mid = uv + across * 0.5;  // between the two rows of the edge
    const float stride[8] = float[](1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 4.0, 8.0);
    float to[2] = float[](0.0, 0.0), end[2];
    for (int k = 0; k < 2; k++) {
        float dir = k == 0 ? -1.0 : 1.0;
        for (int i = 0; i < 8; i++) {
            to[k] += stride[i];
            end[k] = luma(mid + along * dir * to[k]) - mean;
            if (abs(end[k]) >= limit) break;
        }
    }
    int near = to[0] < to[1] ? 0 : 1;
    float shift = (end[near] < 0.0) != (m - mean < 0.0) ? 0.5 - to[near] / (to[0] + to[1]) : 0.0;  // the near end turns away from this side
    color.rgb = textureLod(src, uv + across * max(shift, spot), 0.0).rgb;
}
