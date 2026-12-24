#version 450
// QWNext effects: one instance per particle, a quad placed from its start values and the clock (see render/fx.h).
layout(push_constant) uniform PC { mat4 mvp; vec4 right; vec4 up; vec4 eye; vec4 misc; } pc;  // right.w: clock; eye.w, misc.x: depth to distance; misc.y: light boost
layout(location = 0) in vec4 orgBorn;
layout(location = 1) in vec4 velLife;
layout(location = 2) in vec4 motion;  // drag, gravity, size0, size1
layout(location = 3) in vec4 color0;
layout(location = 4) in vec4 color1;
layout(location = 5) in vec2 look;    // shape, seed
layout(location = 0) out vec2 quad;   // -1..1 across the quad
layout(location = 1) out vec4 tint;
layout(location = 2) flat out vec2 vlook;
layout(location = 3) out float age;   // 0..1
layout(location = 4) out float dist;  // distance along the view
layout(location = 5) flat out float softness;
const vec2 corners[6] = vec2[](vec2(-1, -1), vec2(1, -1), vec2(1, 1), vec2(-1, -1), vec2(1, 1), vec2(-1, 1));
void main() {
    float t = pc.right.w - orgBorn.w;
    age = t / velLife.w;
    quad = corners[gl_VertexIndex];
    vlook = look;
    tint = mix(color0, color1, clamp(age, 0.0, 1.0));
    dist = 0.0;
    softness = 1.0;
    if (age < 0.0 || age >= 1.0) { gl_Position = vec4(0.0, 0.0, 2.0, 1.0); return; }  // not born yet or dead: clipped away
    float decay = exp(-motion.x * t);
    vec3 p = orgBorn.xyz + velLife.xyz * (motion.x > 0.001 ? (1.0 - decay) / motion.x : t);
    p.z -= 0.5 * motion.y * t * t;
    float grow = look.x == 1.0 || look.x == 3.0 || look.x == 4.0 ? 1.0 - (1.0 - age) * (1.0 - age) : age;  // puffs open fast
    float size = look.x == 6.0 ? motion.z : mix(motion.z, motion.w, grow);
    softness = clamp(size * 0.5, 0.5, 16.0);
    vec3 ax = pc.right.xyz, ay = pc.up.xyz;
    if (look.x == 2.0) {  // spark: a streak along the way it moves
        vec3 v = velLife.xyz * decay;
        v.z -= motion.y * t;
        float speed = length(v);
        vec3 dir = speed > 1.0 ? v / speed : ay;
        vec3 side = cross(dir, p - pc.eye.xyz);
        ax = side / max(length(side), 0.001);
        ay = dir * (1.0 + min(speed * 0.02, 14.0) / max(size, 0.1));
    } else if (look.x == 1.0 || look.x == 4.0) {  // smoke and fire: a slow turn, either way
        float a = look.y * 6.2831853 + (look.y - 0.5) * 2.0 * t;
        ax = pc.right.xyz * cos(a) + pc.up.xyz * sin(a);
        ay = pc.up.xyz * cos(a) - pc.right.xyz * sin(a);
    }
    if (look.x == 6.0) {  // a flame of the map stands up whatever the view, leaning a little so that it shows from above
        vec3 side = cross(vec3(0.0, 0.0, 1.0), p - pc.eye.xyz);
        ax = side / max(length(side), 0.001);
        ay = normalize(vec3(0.0, 0.0, 1.0) + pc.up.xyz * 0.3) * motion.w / motion.z;
    }
    // a particle thinner than about a pixel keeps a pixel's width and dims instead, so far sparks do not flicker
    float d = max(dot(p - pc.eye.xyz, cross(pc.up.xyz, pc.right.xyz)), 1.0);
    float least = d * pc.misc.z;
    if (size < least) { tint.a *= size / least; size = least; }
    gl_Position = pc.mvp * vec4(p + (ax * quad.x + ay * quad.y) * size, 1.0);
    dist = gl_Position.w;
}
