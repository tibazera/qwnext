#version 450

layout(set = 0, binding = 0) uniform sampler2D baseTexture;
layout(set = 0, binding = 1) uniform sampler2D lightmapTexture;

layout(location = 0) in vec2 uv;
layout(location = 1) in vec3 color;
layout(location = 0) out vec4 fragment;

void main() {
    vec3 base = texture(baseTexture, uv).rgb;
    vec3 lightmap = texture(lightmapTexture, uv).rgb;
    fragment = vec4(base * lightmap * 2.0 * color, 1.0);
}
