#version 450
// 2D overlay (HUD, menus): pixel coordinates, premultiplied colour.
layout(push_constant) uniform PC { vec4 screen; } pc;  // xy = 2/width, 2/height; zw = translation in pixels
layout(location = 0) in vec2 pos;
layout(location = 1) in vec4 color;
layout(location = 2) in vec2 uv;
layout(location = 0) out vec4 vcolor;
layout(location = 1) out vec2 vuv;
void main() {
    gl_Position = vec4((pos + pc.screen.zw) * pc.screen.xy - 1.0, 0.0, 1.0);
    vcolor = color;
    vuv = uv;
}
