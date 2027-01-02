#version 450
layout(constant_id = 0) const int plain = 0;
layout(set = 0, binding = 0) uniform sampler2D picture;
layout(push_constant) uniform Push { vec4 tint; float depth; } push;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
void main() { color = plain != 0 ? push.tint : texture(picture, uv) * push.tint; }
