#version 450

layout(location = 0) in vec3 position;
layout(location = 1) in vec2 texCoord;
layout(location = 2) in vec3 tint;

layout(location = 0) out vec2 uv;
layout(location = 1) out vec3 color;

void main() {
    gl_Position = vec4(position, 1.0);
    uv = texCoord;
    color = tint;
}
