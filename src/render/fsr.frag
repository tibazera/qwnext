#version 450
#extension GL_GOOGLE_include_directive : require
// AMD FidelityFX Super Resolution 1 (fsr1/, MIT, unchanged): mode 0 enlarges the 3D scene along its edges (EASU), mode 1
// sharpens the result (RCAS). Both want what the screen shows, not linear light: the scene already comes that way.
layout(push_constant) uniform PC { vec2 texel; float mode; float strength; } pc;  // texel: 1 / output size; strength: RCAS, in stops
layout(set = 0, binding = 0) uniform sampler2D src;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
#define A_GPU 1
#define A_GLSL 1
#include "fsr1/ffx_a.h"
#define FSR_EASU_F 1
AF4 FsrEasuRF(AF2 p) { return textureGather(src, p, 0); }
AF4 FsrEasuGF(AF2 p) { return textureGather(src, p, 1); }
AF4 FsrEasuBF(AF2 p) { return textureGather(src, p, 2); }
#define FSR_RCAS_F 1
AF4 FsrRcasLoadF(ASU2 p) { return texelFetch(src, clamp(p, ivec2(0), textureSize(src, 0) - 1), 0); }
void FsrRcasInputF(inout AF1 r, inout AF1 g, inout AF1 b) {}
#include "fsr1/ffx_fsr1.h"
void main() {
    AU2 at = AU2(gl_FragCoord.xy);
    AU4 c0, c1, c2, c3;
    AF3 c;
    if (pc.mode < 0.5) {
        vec2 size = vec2(textureSize(src, 0)), full = round(1.0 / pc.texel);
        FsrEasuCon(c0, c1, c2, c3, size.x, size.y, size.x, size.y, full.x, full.y);
        FsrEasuF(c, at, c0, c1, c2, c3);
    } else {
        FsrRcasCon(c0, pc.strength);
        FsrRcasF(c.r, c.g, c.b, at, c0);
    }
    color = vec4(c, 1.0);
}
