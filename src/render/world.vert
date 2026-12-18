#version 450
layout(push_constant) uniform PC { mat4 mvp; vec2 texSize; float lit; float ambient; } pc;
layout(location = 0) in vec3 pos;
layout(location = 1) in vec2 st;
layout(location = 2) in vec2 lm;
layout(location = 0) out vec2 uv;
layout(location = 1) out vec2 lmuv;
void main() {
    gl_Position = pc.mvp * vec4(pos, 1.0);
    uv = st / pc.texSize;
    lmuv = lm;
}
