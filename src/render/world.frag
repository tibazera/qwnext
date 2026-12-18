#version 450
layout(push_constant) uniform PC { mat4 mvp; vec2 texSize; float lit; float ambient; } pc;
layout(set = 0, binding = 0) uniform sampler2D tex;      // rgb = palette colour, a = 1 for fullbright indices
layout(set = 1, binding = 0) uniform sampler2D lightmap; // r = Quake luxel / 255 (0.5 = normal light)
layout(location = 0) in vec2 uv;
layout(location = 1) in vec2 lmuv;
layout(location = 0) out vec4 color;
void main() {
    vec4 t = texture(tex, uv);
    float light = pc.lit > 0.5 ? texture(lightmap, lmuv).r * 2.0 : pc.ambient;
    color = vec4(t.rgb * mix(light, 1.0, t.a), 1.0);
}
