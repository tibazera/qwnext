#version 450
layout(set = 0, binding = 0) uniform sampler2D tex;  // premultiplied RGBA; white for untextured geometry
layout(push_constant) uniform PC { vec4 screen; vec4 mode; vec4 geo; } pc;  // see OverlayDraw
layout(location = 0) in vec4 vcolor;
layout(location = 1) in vec2 vuv;
layout(location = 2) in vec2 vpos;
layout(location = 0) out vec4 color;
void main() {
    if (pc.mode.x < 0.5) { color = vcolor * texture(tex, vuv) * (1.0 - pc.mode.y); return; }
    float t;
    vec2 v = vpos - pc.geo.xy;
    if (pc.mode.x < 1.5) t = dot(v, pc.geo.zw) / max(dot(pc.geo.zw, pc.geo.zw), 1e-6);
    else if (pc.mode.x < 2.5) t = length(v / max(pc.geo.zw, vec2(1e-3)));
    else t = fract((atan(v.x, -v.y) - pc.geo.z) / 6.2831853);  // CSS conic: 0 = up, clockwise
    t = (t - pc.mode.z) / pc.mode.w;
    t = pc.mode.y > 0.5 ? fract(t) : clamp(t, 0.0, 1.0);
    color = vcolor * texture(tex, vec2((t * 255.0 + 0.5) / 256.0, 0.5));
}
