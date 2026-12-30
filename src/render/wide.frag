#version 450
// fov_natural: the wide picture without its stretched sides. The Panini projection keeps upright lines upright and the middle
// as it is; pc.d goes from 0 (the usual flat picture) to 1. The same sums are in camera.h (Wide), for what the HUD places.
layout(push_constant) uniform PC { float tx; float aspect; float d; float spare; } pc;  // tx: tangent of half the field of view
layout(set = 0, binding = 0) uniform sampler2D src;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
void main() {
    float c0 = 1.0 / sqrt(1.0 + pc.tx * pc.tx), n = pc.d + 1.0, edge = n * pc.tx * c0 / (pc.d + c0);
    vec2 q = (uv * 2.0 - 1.0) * vec2(edge, edge / pc.aspect);
    float k = q.x * q.x / (n * n);
    float c = (sqrt(max(k * k * pc.d * pc.d - (k + 1.0) * (k * pc.d * pc.d - 1.0), 0.0)) - k * pc.d) / (k + 1.0);
    vec2 at = q * (pc.d + c) / (n * c * pc.tx) * vec2(0.5, 0.5 * pc.aspect) + 0.5;
    // near the sides one pixel covers several of the flat picture: all of them count, or they would shimmer
    vec2 dx = dFdx(at), dy = dFdy(at), size = vec2(textureSize(src, 0)), wide = (abs(dx) + abs(dy)) * size;
    ivec2 m = clamp(ivec2(ceil(wide * 0.6)), ivec2(1), ivec2(5, 3));
    vec3 sum = vec3(0.0);
    for (int y = 0; y < m.y; y++)
        for (int x = 0; x < m.x; x++) sum += textureLod(src, at + ((vec2(x, y) + 0.5) / vec2(m) - 0.5) * wide / size, 0.0).rgb;
    color = vec4(sum / float(m.x * m.y), 1.0);
}
