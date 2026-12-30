#version 450
// r_fsr 2: a thing that moved, drawn again over the depth of the scene to tell where each of its points was a frame ago.
layout(push_constant) uniform PC { mat4 mvp; vec4 before[3]; vec2 jitter; float lerp; float lerpBefore; } pc;  // before: x, y and w of the last frame
layout(location = 0) in vec3 pos;
layout(location = 3) in vec3 prevPos;
layout(location = 0) out vec3 now;
layout(location = 1) out vec3 then;
void main() {
    gl_Position = pc.mvp * vec4(mix(prevPos, pos, pc.lerp), 1.0);  // as world.vert
    now = gl_Position.xyw;
    gl_Position.z -= 1e-6 * gl_Position.w;  // it lies on its own depth
    vec4 p = vec4(mix(prevPos, pos, pc.lerpBefore), 1.0);
    then = vec3(dot(pc.before[0], p), dot(pc.before[1], p), dot(pc.before[2], p));
}
