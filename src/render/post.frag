#version 450
// Bloom: mode 0 keeps the light above 1 and halves the size, 1 halves again, 2 spreads a level into the one above
// (added by the blend state), 3 puts scene and bloom together for the screen.
layout(push_constant) uniform PC { vec2 texel; float mode; float strength; } pc;  // texel: of the image in set 0
layout(set = 0, binding = 0) uniform sampler2D src;
layout(set = 1, binding = 0) uniform sampler2D bloom;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
vec3 bright(vec3 c) {
    float m = max(c.r, max(c.g, c.b));
    return min(c * smoothstep(0.95, 1.5, m), vec3(8.0));
}
void main() {
    vec2 o = pc.texel;
    vec3 c = vec3(0.0);
    if (pc.mode < 1.5) {
        for (int i = 0; i < 4; i++) {
            vec3 s = texture(src, uv + o * vec2((i & 1) * 2 - 1, (i & 2) - 1)).rgb;
            c += pc.mode < 0.5 ? bright(s) : s;
        }
        c *= 0.25;
    } else if (pc.mode < 2.5) {
        for (int y = -1; y <= 1; y++)
            for (int x = -1; x <= 1; x++) c += texture(src, uv + o * vec2(x, y)).rgb * float((2 - abs(x)) * (2 - abs(y)));
        c *= pc.strength / 16.0;
    } else {
        c = texture(src, uv).rgb + texture(bloom, uv).rgb * pc.strength;
        if (pc.mode > 3.5) {  // kept in its color: the last quarter holds all that is brighter
            float m = max(c.r, max(c.g, c.b));
            if (m > 0.75) c *= (1.0 - 0.25 * exp(-(m - 0.75) * 4.0)) / m;
            color = vec4(c, 1.0);
            return;
        }
        // light above 1 leaks into the other channels: a very hot orange goes yellow, then white
        vec3 over = max(c - 1.0, 0.0);
        c += (over.r + over.g + over.b) * 0.12;
    }
    color = vec4(c, 1.0);
}
