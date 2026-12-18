#version 450
layout(set = 0, binding = 0) uniform sampler2D tex;  // premultiplied RGBA; white for untextured geometry
layout(location = 0) in vec4 vcolor;
layout(location = 1) in vec2 vuv;
layout(location = 0) out vec4 color;
void main() { color = vcolor * texture(tex, vuv); }
