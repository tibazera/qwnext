#version 450
// QWNext effects: every shape is computed, no textures. Output is premultiplied: alpha 0 adds light, alpha 1 covers.
layout(push_constant) uniform PC { mat4 mvp; vec4 right; vec4 up; vec4 eye; vec4 misc; } pc;
layout(set = 0, binding = 0) uniform sampler2D depthTex;  // the scene's depth, to fade where a quad meets a wall
layout(location = 0) in vec2 quad;
layout(location = 1) in vec4 tint;
layout(location = 2) flat in vec2 vlook;
layout(location = 3) in float age;
layout(location = 4) in float dist;
layout(location = 5) flat in float softness;
layout(location = 0) out vec4 color;
float hash(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float fbm(vec2 p) { return noise(p) * 0.55 + noise(p * 2.1 + 7.3) * 0.3 + noise(p * 4.3 + 3.1) * 0.15; }
void main() {
    float r = length(quad);
    if (r >= 1.0 && vlook.x != 2.0) discard;
    float wall = pc.misc.x / (texelFetch(depthTex, ivec2(gl_FragCoord.xy), 0).r - pc.eye.w);
    float soft = clamp((wall - dist) / softness, 0.0, 1.0) * clamp((dist - 6.0) / 24.0, 0.0, 1.0);  // and near the eye
    float body = (1.0 - r * r) * (1.0 - r * r), a = tint.a * soft;
    vec2 np = quad * 1.7 + vlook.y * 91.0;
    if (vlook.x < 0.5) {         // glow
        color = vec4(tint.rgb * body * a * (1.0 - age), 0.0);
    } else if (vlook.x < 1.5) {  // smoke: wears away from the thin parts of its noise
        float n = fbm(np + vec2(0.0, -age * 0.6));
        float d = clamp(body * 1.6 * smoothstep(age * 0.55, age * 0.55 + 0.45, n + body * 0.25), 0.0, 1.0);
        d *= a * smoothstep(0.0, 0.08, age) * (1.0 - age);
        color = vec4(tint.rgb * (0.7 + 0.6 * n) * d, d);
    } else if (vlook.x < 2.5) {  // spark: hot core
        float across = 1.0 - quad.x * quad.x, along = 1.0 - quad.y * quad.y;
        color = vec4((tint.rgb + across * across * 0.35) * across * along * a * (1.0 - age * age) * pc.misc.y * 1.5, 0.0);
    } else if (vlook.x < 3.5) {  // shock ring
        float w = (r - 0.86) / 0.13;
        color = vec4(tint.rgb * max(1.0 - w * w, 0.0) * a * (1.0 - age) * (1.0 - age), 0.0);
    } else if (vlook.x < 4.5) {  // fire: noise eaten away with age; it covers what is behind, so stacked puffs keep their colour
        float n = fbm(np * 1.2 + vec2(age * 0.5, -age * 1.4));
        float d = clamp(body * 2.0, 0.0, 1.0) * smoothstep(age * 0.8, age * 0.8 + 0.35, n + body * 0.35) * a;
        vec3 hot = mix(tint.rgb * (0.25 + 1.1 * n), min(tint.rgb * 1.2 + 0.22, vec3(1.0)), smoothstep(0.55, 1.0, d * n * 1.6) * (1.0 - age));
        color = vec4(hot * d * mix(1.0, pc.misc.y, 0.4 * (1.0 - age)), d * 0.88);
    } else {                     // drop: a small lit bead
        float d = smoothstep(1.0, 0.6, r) * a * (1.0 - age * age);
        color = vec4(tint.rgb * (0.7 + 0.5 * max(0.0, -quad.x * 0.4 + quad.y * 0.6)) * d, d);
    }
}
