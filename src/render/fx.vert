#version 450
// QWNext effects: one instance per particle, a quad placed from its start values and the clock (see render/fx.h).
layout(push_constant) uniform PC { mat4 mvp; vec4 right; vec4 up; vec4 eye; vec4 misc; } pc;  // right.w: clock; eye.w, misc.x: depth to distance; misc.y: light boost, z: half a pixel; w: what see-through water lets by, up.w: 1 = the eye is in it
layout(location = 0) in vec4 orgBorn;
layout(location = 1) in vec4 velLife;
layout(location = 2) in vec4 motion;  // drag, gravity, size0, size1
layout(location = 3) in vec4 color0;
layout(location = 4) in vec4 color1;
layout(location = 5) in vec2 look;    // shape, seed; -1 - seed = it began under water
layout(location = 0) out vec2 quad;   // -1..1 across the quad
layout(location = 1) out vec4 tint;
layout(location = 2) flat out vec2 vlook;
layout(location = 3) out float age;   // 0..1
layout(location = 4) out float dist;  // distance along the view
layout(location = 5) flat out float softness;
layout(location = 6) out float along;  // Ribbon: units from where the trail began; Wave: 1 = on a wall
layout(location = 7) flat out vec3 cool;  // the colour it dies with, whatever its age
layout(location = 8) flat out vec3 hot;
const vec2 corners[6] = vec2[](vec2(-1, -1), vec2(1, -1), vec2(1, 1), vec2(-1, -1), vec2(1, 1), vec2(-1, 1));
void main() {
    float t = pc.right.w - orgBorn.w;
    age = t / velLife.w;
    quad = corners[gl_VertexIndex];
    bool wet = look.y < 0.0;
    float seed = wet ? -1.0 - look.y : look.y;
    vlook = vec2(look.x, seed);
    tint = mix(color0, color1, clamp(age, 0.0, 1.0));
    if (wet != (pc.up.w > 0.5)) tint.a *= pc.misc.w;  // the surface lies between it and the eye
    dist = 0.0;
    softness = 1.0;
    along = motion.y;
    cool = color1.rgb;
    hot = color0.rgb;
    if (age < 0.0 || age >= 1.0) { gl_Position = vec4(0.0, 0.0, 2.0, 1.0); return; }  // not born yet or dead: clipped away
    float decay = exp(-motion.x * t);
    bool still = look.x > 8.5 && look.x < 12.5 || look.x > 14.5;  // Wave, Scar, Ribbon, Stain, Halo
    vec3 p = orgBorn.xyz;
    if (!still) p += velLife.xyz * (motion.x > 0.001 ? (1.0 - decay) / motion.x : t);
    if (!still) p.z -= 0.5 * motion.y * t * t;
    float grow = look.x == 1.0 || look.x == 3.0 || look.x == 4.0 || (look.x > 6.5 && look.x < 9.5) ? 1.0 - (1.0 - age) * (1.0 - age) : age;  // puffs open fast
    float size = look.x == 6.0 ? motion.z : mix(motion.z, motion.w, grow);
    softness = clamp(size * 0.5, 0.5, 16.0);
    vec3 ax = pc.right.xyz, ay = pc.up.xyz;
    if (look.x > 14.5) {  // halo: pulled towards the eye, out of the wall, and gone when the lamp is seen from the side
        vec3 to = pc.eye.xyz - p;
        float far = max(length(to), 0.1);
        tint.a *= smoothstep(0.0, 0.6, abs(dot(velLife.xyz, to / far))) * smoothstep(40.0, 140.0, far) * smoothstep(1600.0, 1100.0, far);
        p += to / far * min(size * 0.7, far * 0.5);
    }
    if (look.x == 14.0) {  // mote: its way winds more and more, and it turns
        float w = min(t * 1.6, 1.0) * 5.0, h = seed * 40.0;
        p += vec3(sin(t * 3.1 + h) + sin(t * 5.3 + h * 1.7) * 0.5, cos(t * 2.7 + h * 1.3) + sin(t * 4.9 + h) * 0.5, sin(t * 2.3 + h * 2.1)) * w;
        float a = h + t * (seed * 14.0 - 7.0);
        ax = pc.right.xyz * cos(a) + pc.up.xyz * sin(a);
        ay = (pc.up.xyz * cos(a) - pc.right.xyz * sin(a)) * 3.2;
        tint.a *= 0.55 + 0.45 * sin(t * (17.0 + seed * 14.0) + h);
    } else if (look.x == 2.0 || look.x == 13.0) {  // spark: a streak along the way it moves
        vec3 v = velLife.xyz * decay;
        v.z -= motion.y * t;
        float speed = length(v);
        vec3 dir = speed > 1.0 ? v / speed : ay;
        vec3 side = cross(dir, p - pc.eye.xyz);
        ax = side / max(length(side), 0.001);
        ay = dir * (1.0 + min(speed * 0.02, 14.0) / max(size, 0.1));
    } else if (look.x == 1.0 || look.x == 4.0) {  // smoke and fire: a slow turn, either way
        float a = seed * 6.2831853 + (seed - 0.5) * 2.0 * t;
        ax = pc.right.xyz * cos(a) + pc.up.xyz * sin(a);
        ay = pc.up.xyz * cos(a) - pc.right.xyz * sin(a);
    }
    if (look.x == 6.0) {  // a flame of the map stands up whatever the view, leaning a little so that it shows from above
        vec3 side = cross(vec3(0.0, 0.0, 1.0), p - pc.eye.xyz);
        ax = side / max(length(side), 0.001);
        ay = normalize(vec3(0.0, 0.0, 1.0) + pc.up.xyz * 0.3) * motion.w / motion.z;
    }
    if (look.x == 9.0 || look.x == 10.0 || look.x == 12.0) {  // flat on what it faces
        vec3 n = normalize(velLife.xyz);
        float a = look.x == 12.0 ? 0.0 : seed * 6.2831853;  // a stain runs down
        vec3 s = normalize(cross(n, abs(n.z) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 0.0, 1.0))), u = cross(n, s);
        ax = s * cos(a) + u * sin(a);
        ay = u * cos(a) - s * sin(a);
        softness = 0.5;
    } else if (look.x == 11.0) {
        float end = quad.y * 0.5 + 0.5;
        along = mix(motion.x, motion.y, end);
        p += velLife.xyz * end;
        vec3 side = cross(velLife.xyz, p - pc.eye.xyz);
        ax = side / max(length(side), 0.001);
        ay = vec3(0.0);
        softness = 2.0;
    }
    // a particle thinner than about a pixel keeps a pixel's width and dims instead, so far sparks do not flicker
    float d = max(dot(p - pc.eye.xyz, cross(pc.up.xyz, pc.right.xyz)), 1.0);
    float least = d * pc.misc.z;
    if (size < least) { tint.a *= size / least; size = least; }
    gl_Position = pc.mvp * vec4(p + (ax * quad.x + ay * quad.y) * size, 1.0);
    dist = gl_Position.w;
}
