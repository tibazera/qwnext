#version 450
layout(push_constant) uniform PC { mat4 mvp; vec2 texSize; float lit; float ambient; vec3 eye; float time; float kind; float lerp; vec3 tint; } pc;
layout(location = 0) in vec3 pos;
layout(location = 1) in vec2 st;
layout(location = 2) in vec2 lm;
layout(location = 3) in vec3 prevPos;  // previous animation pose (alias models); the same vertex elsewhere
layout(location = 0) out vec2 uv;
layout(location = 1) centroid out vec2 lmuv;
layout(location = 2) out vec3 wpos;  // model space; equal to world space for the world model (sky)
void main() {
    vec3 p = mix(prevPos, pos, pc.lerp);
    gl_Position = pc.mvp * vec4(p, 1.0);
    uv = st / pc.texSize;
    lmuv = lm;
    wpos = p;
}
