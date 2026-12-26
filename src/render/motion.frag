#version 450
layout(push_constant) uniform PC { mat4 mvp; vec4 before[3]; vec2 jitter; float lerp; float lerpBefore; } pc;
layout(location = 0) in vec3 now;
layout(location = 1) in vec3 then;
layout(location = 0) out vec2 motion;  // from here to the place in the last frame, 1 = the whole picture
void main() { motion = then.z > 0.1 ? 0.5 * (then.xy / then.z - now.xy / now.z + pc.jitter) : vec2(0.0); }
