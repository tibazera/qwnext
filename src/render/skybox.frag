#version 450
// A sky of six pictures (r_skyname), endlessly far: only where one looks counts, not where one stands.
layout(push_constant) uniform PC { mat4 mvp; uvec4 tone; vec3 eye; float time; } pc;
layout(set = 1, binding = 0) uniform samplerCube box;
layout(set = 2, binding = 0) uniform Lights { vec4 count; vec4 look; vec4 fog; } dl;  // count.y gamma, look.x contrast, fog rgb and how much of it the sky takes
layout(location = 2) in vec3 wpos;
layout(location = 0) out vec4 color;
void main() {
    vec3 d = wpos - pc.eye;
    color = vec4(pow(texture(box, vec3(-d.y, d.z, d.x)).rgb, vec3(dl.count.y)) * dl.look.x, 1.0);
    color.rgb = mix(color.rgb, dl.fog.rgb, dl.fog.a);
}
