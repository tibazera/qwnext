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
layout(location = 6) in float along;
layout(location = 7) flat in vec3 cool;
layout(location = 8) flat in vec3 hot;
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
float hash3(vec3 p) {
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}
float noise3(vec3 p) {
    vec3 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash3(i), hash3(i + vec3(1, 0, 0)), f.x), mix(hash3(i + vec3(0, 1, 0)), hash3(i + vec3(1, 1, 0)), f.x), f.y),
               mix(mix(hash3(i + vec3(0, 0, 1)), hash3(i + vec3(1, 0, 1)), f.x), mix(hash3(i + vec3(0, 1, 1)), hash3(i + vec3(1, 1, 1)), f.x), f.y), f.z);
}
float ridge(float n) { return 1.0 - abs(n * 2.0 - 1.0); }  // bright threads where the noise crosses its middle
vec3 heatOf(float t) {  // the particle's own two colours, and white above them
    vec3 c = mix(cool * 0.35, cool, smoothstep(0.0, 0.3, t));
    c = mix(c, hot, smoothstep(0.25, 0.65, t));
    return mix(c, vec3(1.0, 0.95, 0.86), smoothstep(0.7, 1.1, t));
}
// How near p is to a line between two cells: 0 on it.
float cracks(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    float a = 8.0, b = 8.0;
    for (int y = -1; y <= 1; y++)
        for (int x = -1; x <= 1; x++) {
            vec2 g = vec2(x, y), o = vec2(hash(i + g), hash(i + g + 17.7)) + g - f;
            float d = length(o);
            if (d < a) { b = a; a = d; } else b = min(b, d);
        }
    return b - a;
}
void main() {
    float r = length(quad);
    if (r >= 1.0 && vlook.x != 2.0 && vlook.x != 6.0 && vlook.x != 11.0 && vlook.x < 12.5) discard;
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
    } else if (vlook.x > 14.5) {  // halo: a bright middle and a wide veil
        float d = max(1.0 - r, 0.0);
        color = vec4(tint.rgb * (d * d * 0.55 + pow(d, 6.0) * 0.6) * a, 0.0);
    } else if (vlook.x > 13.5) {  // mote: a sliver, sharp at both ends
        float d = max(1.0 - abs(quad.x) - quad.y * quad.y, 0.0);
        color = vec4((heatOf(0.85 - age * 0.8) + vec3(d * d * 0.6)) * smoothstep(0.0, 0.25, d) * a * (1.0 - age * age) * pc.misc.y * 1.3, 0.0);
    } else if (vlook.x > 12.5) {  // thread: a drop drawn out along its way, thick in front
        float y = quad.y * 0.5 + 0.5, wide = 0.75 * sqrt(y) * sqrt(max(1.0 - y * y * y * y, 0.0)) + 0.05, x = quad.x / wide;
        float d = smoothstep(1.0, 0.6, abs(x)) * a * (1.0 - age * age);
        color = vec4((tint.rgb * (0.65 + 0.45 * y) + vec3(0.35) * smoothstep(0.45, 0.0, length(vec2(x + 0.35, (y - 0.7) * 5.0)))) * d, d);
    } else if (vlook.x > 11.5) {  // stain: a splash on the wall, that runs down it and dries
        vec2 q = quad * 1.35;
        float n = fbm(quad * 2.6 + vlook.y * 47.0), run = noise(vec2(quad.x * 7.0 + vlook.y * 90.0, 0.5));
        q.y *= q.y < 0.0 ? mix(1.0, 1.0 - 0.55 * run, smoothstep(0.0, 0.5, age)) : 1.0;
        float spot = noise(quad * 9.0 + vlook.y * 23.0), d = smoothstep(0.62, 0.5, length(q) + (n - 0.5) * 1.1);
        d = max(d, smoothstep(0.74, 0.8, spot) * smoothstep(1.0, 0.7, r));
        d *= (1.0 - smoothstep(3.0, 12.0, wall - dist)) * tint.a * soft * smoothstep(1.0, 0.7, age);
        color = vec4(mix(tint.rgb, tint.rgb * 0.45, clamp(n * age * 2.0, 0.0, 1.0)) * d, d);
    } else if (vlook.x > 10.5) {  // ribbon: two threads wound around a hot core, that open and fray as they cool
        float turn = along * 0.11, open = 0.12 + 0.5 * sqrt(age), thin = 0.07 + 0.10 * age;
        float s = sin(turn) * open, x1 = (quad.x - s) / thin, x2 = (quad.x + s) / thin;
        float n = noise(vec2(along * 0.09, quad.x * 1.5 + vlook.y * 40.0 + age * 2.0));
        float keep = smoothstep(age * 1.15 - 0.15, age * 1.15 + 0.1, n);
        float threads = (exp(-x1 * x1) * (0.65 + 0.35 * cos(turn)) + exp(-x2 * x2) * (0.65 - 0.35 * cos(turn))) * keep * (1.0 - age);
        float core = exp(-quad.x * quad.x * 60.0) * pow(1.0 - age, 7.0);
        float veil = exp(-quad.x * quad.x * 5.0) * (1.0 - quad.x * quad.x) * keep * (1.0 - age);
        vec3 c = heatOf(0.75 - age * 0.75) * threads * 1.1 + vec3(1.0, 0.95, 0.86) * core + cool * veil * 0.22;
        color = vec4(c * a * mix(1.0, pc.misc.y, 0.4), veil * a * 0.18);
    } else if (vlook.x > 9.5) {  // scar: cracks in the wall that glow and cool, in a stain of soot
        float d = cracks(quad * 3.2 + vlook.y * 53.0), far = r + (fbm(quad * 3.0 + vlook.y * 31.0) - 0.5) * 0.7;
        float in1 = smoothstep(0.95, 0.35, far), heat = clamp(1.15 - age * 1.5 - far * 0.55, 0.0, 1.0);
        float vein = smoothstep(0.03 + 0.12 * heat, 0.0, d);
        float near = 1.0 - smoothstep(3.0, 12.0, wall - dist), fade = in1 * near * tint.a * soft * smoothstep(1.0, 0.7, age);
        color = vec4(heatOf(heat) * vein * heat * fade * mix(1.0, pc.misc.y, heat), fade * 0.62 * smoothstep(0.0, 0.05, age));
    } else if (vlook.x > 8.5) {  // wave: a ring that runs along the ground, torn into tongues
        float ang = atan(quad.y, quad.x), n = noise(vec2(ang * 5.0 + vlook.y * 60.0, age * 3.0)), at = 0.9 - 0.22 * n * age;
        float w = (r - at) / (0.05 + 0.05 * n), tail = smoothstep(at - 0.55, at, r) * step(r, at) * ridge(noise(vec2(ang * 9.0 + vlook.y * 20.0, r * 3.0)));
        float near = along > 0.5 ? 1.0 - smoothstep(4.0, 14.0, wall - dist) : 1.0, k = (exp(-w * w) + tail * 0.35) * near * a * (1.0 - age) * (1.0 - age);
        color = vec4(heatOf(0.8 - age * 0.7) * k * mix(1.0, pc.misc.y, 0.5), 0.0);
    } else if (vlook.x > 7.5) {  // shell: the skin of a ball, bright at its rim, with threads of light running over it
        float z = sqrt(max(1.0 - r * r, 0.0)), rim = pow(1.0 - z, 2.5) * smoothstep(1.0, 0.94, r);
        float thread = pow(ridge(noise3(vec3(quad, z) * 3.1 + vlook.y * 70.0 + vec3(0.0, 0.0, age * 2.0))), 14.0);
        color = vec4(heatOf(0.75 - age * 0.6) * (rim + thread * 0.7 * smoothstep(1.0, 0.9, r)) * a * (1.0 - age) * (1.0 - age), 0.0);
    } else if (vlook.x > 6.5) {  // plasma: a ball of it, walked through from front to back, that tears open and burns out
        float h = sqrt(max(1.0 - r * r, 0.0)), through = 1.0;
        vec3 sum = vec3(0.0);
        float start = hash(gl_FragCoord.xy);
        for (int i = 0; i < 9 && through > 0.05; i++) {
            vec3 q = vec3(quad, mix(h, -h, (float(i) + start) / 9.0));
            float deep = length(q);
            vec3 at = q * (2.6 - 0.8 * age) + vlook.y * 80.0 - q / max(deep, 0.1) * age * 1.3;  // the noise flows outwards
            float n = noise3(at) * 0.62 + noise3(at * 2.3 + 5.1) * 0.38;
            float d = clamp((n + (1.0 - deep) * 0.75 - 0.52 - age * 0.5) * 4.0, 0.0, 1.0);
            float t = 0.78 - age * 0.95 - deep * 0.3 + pow(ridge(n), 6.0) * 0.6;  // its threads are the hottest
            sum += through * d * heatOf(t) * (0.12 + max(t, 0.0) * max(t, 0.0) * 1.5);
            through *= 1.0 - d * 0.5;
        }
        color = vec4(sum * 0.8 * a, (1.0 - through) * a * (1.0 - age * age) * 0.9);
    } else if (vlook.x > 5.5) {  // flame: noise that climbs and bends it, more towards the tip, where tongues break off
        float y = quad.y * 0.5 + 0.5, t = pc.right.w + vlook.y * 97.0;
        float slow = noise(vec2(vlook.y * 31.0 + quad.x * 0.7, y * 1.6 - t * 2.2)), quick = fbm(vec2(quad.x * 2.6 + vlook.y * 57.0, y * 4.2 - t * 4.6));
        float x = quad.x + ((slow - 0.5) * 1.2 + (quick - 0.5) * 0.9) * y;
        float wide = 0.66 * sqrt(clamp(y * 9.0, 0.0, 1.0)) * pow(1.0 - y, 0.65) + 0.02;
        float d = 1.0 - abs(x) / wide + (quick - 0.58) * 3.2 * y;  // 1 in the middle, 0 at the edge
        float b = smoothstep(0.0, 0.35, d) * smoothstep(1.0, 0.8, y);
        float vein = fbm(vec2(x * 3.4 + vlook.y * 11.0, y * 5.0 - t * 3.6));  // cooler streaks that climb inside it
        float heat = clamp(d * 0.85 - y * 0.55 + 0.12 + (vein - 0.45) * 1.7, 0.0, 1.0);
        vec3 fire = mix(vec3(0.62, 0.07, 0.01), vec3(1.0, 0.36, 0.05), smoothstep(0.0, 0.4, heat));
        fire = mix(fire, vec3(1.0, 0.78, 0.36), smoothstep(0.35, 0.9, heat));
        color = vec4(fire * tint.rgb * b * a * mix(0.92, pc.misc.y, heat * heat * 0.12), b * a * 0.88);
    } else {                     // drop: a small lit bead
        float d = smoothstep(1.0, 0.6, r) * a * (1.0 - age * age);
        color = vec4(tint.rgb * (0.7 + 0.5 * max(0.0, -quad.x * 0.4 + quad.y * 0.6)) * d, d);
    }
    // what adds light also hides a little of what is behind it: over a pale wall it keeps its colour, where a plain sum is white
    color.a = max(color.a, min(max(color.r, max(color.g, color.b)), 1.0) * 0.85);
}
