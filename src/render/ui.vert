#version 450
// 2D overlay (HUD, menus): pixel coordinates, premultiplied colour.
layout(push_constant) uniform PC { vec4 screen; vec4 mode; vec4 geo; } pc;  // screen: xy = 2/size, zw = translation
layout(location = 0) in vec2 pos;
layout(location = 1) in vec4 color;
layout(location = 2) in vec2 uv;
layout(location = 3) in float z;
layout(location = 0) out vec4 vcolor;
layout(location = 1) out vec2 vuv;
layout(location = 2) out vec2 vpos;  // geometry-local position: RmlUi gives gradient shapes in these coordinates
void main() {
    vpos = pos;
    gl_Position = vec4((pos + pc.screen.zw) * pc.screen.xy - 1.0, z, 1.0);
    vcolor = color;
    vuv = uv;
}
