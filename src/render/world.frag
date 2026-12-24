#version 450
layout(push_constant) uniform PC { mat4 mvp; vec2 texSize; float lit; float ambient; vec3 eye; float time; float kind; float lerp; vec3 tint; } pc;  // kind: 0 plain, 1 water, 2 sky, 3 sprite, 4 flat sky, 5 flat wall, 6 flat liquid
layout(set = 0, binding = 0) uniform sampler2D tex;      // rgb = palette colour, a = 1 for fullbright indices
layout(set = 1, binding = 0) uniform sampler2D lightmap; // r = Quake luxel / 255 (0.5 = normal light)
layout(set = 2, binding = 0) uniform Lights { vec4 count; vec4 light[32]; vec4 lightColor[32]; } dl;  // count: x lights, y gamma, z extra light of fullbright texels (bloom on); light: xyz origin, w radius (MAX_DLIGHTS)
layout(location = 0) in vec2 uv;
layout(location = 1) in vec2 lmuv;
layout(location = 2) in vec3 wpos;
layout(location = 0) out vec4 color;
void main() {
    if (pc.kind > 3.5 && pc.kind < 4.5) {  // r_fastsky: the sky texture's average colour (its smallest mip), no layers
        color = vec4(pow(textureLod(tex, vec2(0.75, 0.5), 16.0).rgb, vec3(dl.count.y)), 1.0);
        return;
    }
    if (pc.kind > 2.5 && pc.kind < 3.5) {  // sprite: index 255 (alpha 0) is see-through, the rest fullbright
        vec4 s = texture(tex, uv);
        if (s.a < 0.5) discard;
        color = vec4(pow(s.rgb, vec3(dl.count.y)), 1.0);
        return;
    }
    if (pc.kind > 1.5 && pc.kind < 2.5) {  // sky (GLQuake EmitSkyPolys): back layer scrolls at 8 units/s, front at 16, index 0 see-through
        vec3 dir = wpos - pc.eye;
        dir.z *= 3.0;
        dir *= 378.0 / length(dir);  // 6 * 63
        vec2 back = fract((pc.time * 8.0 + dir.xy) / 128.0), front = fract((pc.time * 16.0 + dir.xy) / 128.0);
        vec3 f = texture(tex, vec2(front.x * 0.5, front.y)).rgb;
        color = vec4(pow(dot(f, vec3(1.0)) > 0.0 ? f : texture(tex, vec2(0.5 + back.x * 0.5, back.y)).rgb, vec3(dl.count.y)), 1.0);
        return;
    }
    vec2 tc = uv;
    if (pc.kind > 5.5) {  // r_fastturb: liquids in one colour, fullbright
        color = vec4(pow(textureLod(tex, vec2(0.5), 16.0).rgb, vec3(dl.count.y)), 1.0);
        return;
    }
    if (pc.kind > 0.5 && pc.kind < 1.5) {  // water, slime, lava (GLQuake EmitWaterPolys): 8-texel sine warp, fullbright
        vec2 st = uv * pc.texSize;
        tc = (st + 8.0 * sin(st.yx * 0.125 + pc.time)) / pc.texSize;
    }
    vec4 t = pc.kind > 4.5 && pc.kind < 5.5 ? textureLod(tex, vec2(0.5), 16.0) : texture(tex, tc);  // 5: r_drawflat, one colour per texture
    vec3 light = pc.ambient + pc.tint;  // tint: what coloured lights add to an alias model, per channel
    if (pc.lit > 0.5) {  // R_AddDynamicLights: (radius - distance) luxels per light; wpos is model space (moved doors: off)
        light = vec3(texture(lightmap, lmuv).r * 2.0);
        for (int i = 0; i < int(dl.count.x); i++) light += dl.lightColor[i].rgb * (max(dl.light[i].w - distance(wpos, dl.light[i].xyz), 0.0) / 127.5);
    }
    color = vec4(pow(t.rgb * mix(light, vec3(1.0), t.a), vec3(dl.count.y)) * (1.0 + t.a * dl.count.z), 1.0);
}
