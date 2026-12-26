#version 450
// r_fsr 2: what stands still, moved by the camera alone. before leads from a point of the picture and its depth to the last frame.
layout(push_constant) uniform PC { mat4 mvp; vec4 before[3]; vec2 jitter; float lerp; float lerpBefore; } pc;
layout(set = 0, binding = 0) uniform sampler2D depthTex;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec2 motion;
void main() {
    vec2 here = uv * 2.0 - 1.0 - pc.jitter;
    vec4 p = vec4(here, texelFetch(depthTex, ivec2(gl_FragCoord.xy), 0).r, 1.0);
    vec3 then = vec3(dot(pc.before[0], p), dot(pc.before[1], p), dot(pc.before[2], p));
    motion = then.z > 0.0 ? 0.5 * (then.xy / then.z - here) : vec2(0.0);
}
