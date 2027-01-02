#version 450
// A quad per instance: corner, and where and how large it is. Constants: how deep.
layout(location = 0) in vec2 corner;
layout(location = 1) in vec4 place;
layout(push_constant) uniform Push { vec4 tint; float depth; } push;
layout(location = 0) out vec2 uv;
void main() {
    uv = corner;
    gl_Position = vec4(place.xy + corner * place.zw, push.depth, 1.0);
}
