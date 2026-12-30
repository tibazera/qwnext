#version 450
layout(push_constant) uniform PC { mat4 mvp; vec2 texSize; float lit; float ambient; vec3 eye; float time; float kind; float lerp; vec2 shade; vec3 tint; } pc;  // kind: 0 plain, 0.25 plain with holes (a = 0), 1 water, 2 sky, 3 sprite, 4 flat sky, 5 flat wall, 6 flat liquid, 7 QWNext water (ambient = opacity), 8 and 9 outlines (tint = colour), -1..0 plain, see-through: minus its opacity
layout(constant_id = 0) const bool kPlain = false;  // a pipeline for kind 0 alone: short, and with no discard the depth test comes first
#ifdef REFRACT  // kind 7 alone, r_refraction: set 1 holds the picture without the water, set 3 its depth
#define KIND 7.0
layout(set = 3, binding = 0) uniform sampler2D sceneDepth;
vec4 behind = vec4(0.0), mirrored = vec4(0.0);  // what the water covers, bent; what it mirrors, a = how much of it
#else
#define KIND (kPlain ? 0.0 : pc.kind)
#endif
layout(set = 0, binding = 0) uniform sampler2D tex;      // rgb = palette colour, a = 1 for fullbright indices
layout(set = 1, binding = 0) uniform sampler2D lightmap; // rgb = Quake luxel / 255 (0.5 = normal light), the same three times in a map with grey light
layout(set = 2, binding = 0) uniform Lights { vec4 count; vec4 look; vec4 fog; vec4 more; vec4 light[32]; vec4 lightColor[32]; vec4 shade[32]; } dl;  // count: x lights, y gamma, z extra light of fullbright texels (bloom on), w most a wall gets from dynamic lights (0 = Quake's limit alone); look: x contrast, y light of the map, z start of the fog or its density, w its end, or -1 (exponential), -2 (squared), 0 (none); fog: colour, a how much of it the sky takes; more: x shadows, y strength of the caustics, z whether water mirrors; shade: xyz who casts it, w its radius; light: xyz origin, w radius (MAX_DLIGHTS)
layout(location = 0) in vec2 uv;
layout(location = 1) centroid in vec2 lmuv;  // x is 2 more on faces under water; centroid: with MSAA a pixel's centre may lie off the face, in another one's lightmap
layout(location = 2) in vec3 wpos;
layout(location = 0) out vec4 color;
// r_watercolor and the like: pc.tint is the colour wanted, the texture keeps its light and dark (all zero: untouched)
vec3 dye(vec3 c) {
    float sum = pc.tint.r + pc.tint.g + pc.tint.b;
    return sum > 0.0 ? min(pc.tint * (c.r + c.g + c.b) / sum, 1.0) : c;
}
// The net of light that waves throw on the bottom: where three crossing waves cancel out.
float caustic(vec2 p) {
    float t = pc.time;
    p = p * 0.06 + 0.5 * sin(p.yx * 0.035 + t * vec2(0.6, 0.5));
    float a = sin(p.x + t * 0.9) + sin(dot(p, vec2(-0.5, 0.866)) + t * 1.1) + sin(dot(p, vec2(-0.5, -0.866)) - t * 0.8);
    p *= 1.7;
    float b = sin(p.y - t * 1.2) + sin(dot(p, vec2(0.866, -0.5)) + t) + sin(dot(p, vec2(-0.866, -0.5)) + t * 0.7);
    vec2 line = 1.0 - min(abs(vec2(a, b)), 1.0);
    line *= line * line;
    return line.x + line.y * 0.6;
}
#ifdef REFRACT
float farAt(vec2 at) {  // how far the scene is at a pixel, by viewProjection's depth
    return 4.0 / max(1.0 - texelFetch(sceneDepth, ivec2(at), 0).r / 1.000244, 1e-6);
}
vec3 onScreen(vec3 p) {  // pixel and distance of a point
    vec4 c = pc.mvp * vec4(p, 1.0);
    return vec3((c.xy / max(c.w, 0.01) * 0.5 + 0.5) * vec2(textureSize(lightmap, 0)), c.w);
}
void look(vec3 n, vec3 bent, vec3 view, float edge) {
    vec2 size = vec2(textureSize(lightmap, 0));
    float here = 1.0 / gl_FragCoord.w, slant = length(pc.eye - wpos) / here;
    float deep = max(farAt(gl_FragCoord.xy) - here, 0.0) * slant;  // along the line of sight
    vec2 at = clamp(onScreen(wpos - view * deep - (bent - n) * min(deep, 90.0) * 2.2).xy, vec2(0.5), size - 0.5);
    if (farAt(at) < here) at = gl_FragCoord.xy;  // that is something in front of the water
    behind = vec4(textureLod(lightmap, at / size, 0.0).rgb, deep * abs(dot(n, view)));
    if (dl.more.z < 0.5 || edge < 0.02) return;
    vec3 way = reflect(-view, bent);
    if (dot(way, n) < 0.02) return;
    float gone = 0.0, stride = 6.0;
    for (int i = 0; i < 24; i++) {
        gone += stride;
        vec3 q = onScreen(wpos + way * gone);
        if (q.z < 4.0 || any(lessThan(q.xy, vec2(0.0))) || any(greaterThanEqual(q.xy, size))) return;
        float over = q.z - farAt(q.xy);
        if (over > 0.0 && over < stride * 2.0) {
            vec2 rim = min(q.xy, size - q.xy) / size;  // fades towards the rim of the picture, past which nothing is known
            mirrored = vec4(textureLod(lightmap, q.xy / size, 0.0).rgb, edge * smoothstep(0.0, 0.12, min(rim.x, rim.y)));
            return;
        }
        stride *= 1.22;
    }
}
#endif
vec3 facing() {  // of the triangle; one thinner than a pixel may have none, and dividing by 0 would paint it black
    vec3 n = cross(dFdx(wpos), dFdy(wpos));
    float l = length(n);
    return l > 0.0 ? n / l : vec3(0.0, 0.0, 1.0);
}
void paint() {
    if (KIND > 8.5) {  // what a wall hides of a player (gl_spec_xray)
        color = vec4(pc.tint, 1.0) * 0.6;
        return;
    }
    if (KIND > 7.5) {  // the lines of gl_outline
        color = vec4(pc.tint, 1.0);
        return;
    }
    if (KIND > 3.5 && KIND < 4.5) {  // r_fastsky: the sky texture's average colour (its smallest mip), no layers
        color = vec4(pow(dye(textureLod(tex, vec2(0.75, 0.5), 16.0).rgb), vec3(dl.count.y)) * dl.look.x, 1.0);
        return;
    }
    if (KIND > 2.5 && KIND < 3.5) {  // sprite: index 255 (alpha 0) is see-through, the rest fullbright
        vec4 s = texture(tex, uv);
        if (s.a < 0.5) discard;
        color = vec4(pow(s.rgb, vec3(dl.count.y)) * dl.look.x, 1.0);
        return;
    }
    if (KIND > 1.5 && KIND < 2.5) {  // sky (GLQuake EmitSkyPolys): back layer scrolls at 8 units/s, front at 16, alpha 0 see-through
        vec3 dir = wpos - pc.eye;
        dir.z *= 3.0;
        dir *= 378.0 / length(dir);  // 6 * 63
        vec2 back = fract((pc.time * 8.0 + dir.xy) / 128.0), front = fract((pc.time * 16.0 + dir.xy) / 128.0);
        float in_ = 0.5 / float(textureSize(tex, 0).x);  // half a texel inside each half of the texture, or the halves bleed into each other
        vec4 f = textureLod(tex, vec2(clamp(front.x * 0.5, in_, 0.5 - in_), front.y), 0.0);
        vec3 b = textureLod(tex, vec2(0.5 + clamp(back.x * 0.5, in_, 0.5 - in_), back.y), 0.0).rgb;
        color = vec4(pow(dye(mix(b, f.rgb, f.a)), vec3(dl.count.y)) * dl.look.x, 1.0);
        return;
    }
    vec2 tc = uv;
    if (KIND > 6.5) {  // QWNext water: see-through, moving ripples, glints of the dynamic lights
        vec3 n = normalize(cross(dFdx(wpos), dFdy(wpos)));
        vec3 view = pc.eye - wpos;
        float dist = length(view);
        view /= dist;
        if (dot(n, view) < 0.0) n = -n;
        vec2 grad = vec2(0.0);  // slope of four crossing waves, on the two axes the face lies along
        vec3 an = abs(n);
        vec2 p = an.z > 0.7 ? wpos.xy : an.x > an.y ? wpos.yz : wpos.xz;
        vec2 dir = vec2(1.0, 0.3);
        float freq = 0.045, amp = 1.0;
        for (int i = 0; i < 4; i++) {
            grad += dir * cos(dot(dir, p) * freq + pc.time * (1.1 + 0.45 * float(i))) * amp;
            dir = mat2(-0.61, 0.79, -0.79, -0.61) * dir;
            freq *= 1.9;
            amp *= 0.72;
        }
        float calm = 1.0 / (1.0 + dist * 0.002);  // far ripples would only shimmer
        vec2 slope = grad * 0.055 * calm;
        vec3 bent = normalize(n + (an.z > 0.7 ? vec3(slope, 0.0) : an.x > an.y ? vec3(0.0, slope) : vec3(slope.x, 0.0, slope.y)));
        vec2 st = uv * pc.texSize;
        vec3 body = dye(texture(tex, (st + 8.0 * sin(st.yx * 0.125 + pc.time) + grad * 5.0) / pc.texSize).rgb);
        float edge = pow(1.0 - clamp(dot(bent, view), 0.0, 1.0), 4.0);  // Fresnel: more mirror than glass at a shallow angle
        vec3 mean = dye(textureLod(tex, vec2(0.5), 16.0).rgb);
        vec3 c = body * (1.1 + 0.45 * dot(grad, vec2(0.4, 0.3))) + mean * edge * 1.5;
        // a light from above that the map does not have: thin bright lines on the crests, in the water's own colour
        float crest = pow(max(dot(bent, normalize(view + vec3(0.35, 0.2, 1.0) * sign(n.z + 0.001))), 0.0), 60.0);
        vec3 glint = (mean + 0.04) * crest * 2.2 * step(0.7, an.z);
        for (int i = 0; i < int(dl.count.x); i++) {
            vec3 l = dl.light[i].xyz - wpos;
            float ld = length(l), power = max(dl.light[i].w * 1.5 - ld, 0.0) / 127.5;
            vec3 h = l / max(ld, 1.0) + view;
            h /= max(length(h), 0.001);  // zero when the light is straight behind this spot
            glint += dl.lightColor[i].rgb * power * (pow(max(dot(bent, h), 0.0), 90.0) * 0.9 + 0.12 * mean);
        }
        float a = clamp(mix(pc.ambient, min(pc.ambient + 0.35, 1.0), edge), 0.0, 1.0);
#ifdef REFRACT
        look(n, bent, view, 0.03 + pow(1.0 - clamp(dot(bent, view), 0.0, 1.0), 2.2) * 0.85);
        // foam where the water is thin, along walls and around who stands in it: a solid rim, then a lace that thins out
        float reach = 14.0 + 5.0 * dot(grad, vec2(0.5, 0.4)), thin = 1.0 - clamp(behind.a / max(reach, 4.0), 0.0, 1.0);
        float foam = max(smoothstep(0.72, 0.95, thin), smoothstep(0.25, 0.75, caustic(p * 4.0) + thin * 0.45) * thin) * calm * 0.7;
        c = mix(c, mean * 1.5 + 0.3, foam);
        a = max(a, foam);
#endif
        color = vec4(pow(max(c, vec3(0.0)), vec3(dl.count.y)) * dl.look.x * a + glint, a);
        return;
    }
    if (KIND > 5.5) {  // r_fastturb: liquids in one colour, fullbright
        color = vec4(pow(dye(textureLod(tex, vec2(0.5), 16.0).rgb), vec3(dl.count.y)) * dl.look.x, 1.0);
        return;
    }
    if (KIND > 0.5 && KIND < 1.5) {  // water, slime, lava (GLQuake EmitWaterPolys): 8-texel sine warp, fullbright
        vec2 st = uv * pc.texSize;
        tc = (st + 8.0 * sin(st.yx * 0.125 + pc.time)) / pc.texSize;
    }
    vec4 t = texture(tex, tc);
    if (KIND > 0.2 && KIND < 0.3) {
        if (t.a < 0.333) discard;  // ezQuake's limit
        t.a = 0.0;
    }
    if (KIND > 4.5 && KIND < 5.5) {  // r_drawflat: tint.x is the colour of floors and ceilings, y that of walls (0xRRGGBB; -1 the texture's average, -2 textured), z r_drawflat_mode
        vec3 n = normalize(cross(dFdx(wpos), dFdy(wpos)));
        float want = abs(n.z) > 0.5 ? pc.tint.x : pc.tint.y;
        if (pc.tint.z > 0.5) {  // the texture stays: 1 in this colour, 2 only how bright it is (ezQuake's weights); no colour is white
            vec3 c = want > -0.5 ? vec3(ivec3(int(want)) >> ivec3(16, 8, 0) & 255) / 255.0 : vec3(1.0);
            if (want > -1.5) t.rgb = pc.tint.z < 1.5 ? t.rgb * c : c * sqrt(dot(t.rgb * t.rgb, vec3(0.241, 0.691, 0.068)));
        } else if (want > -0.5) t = vec4(vec3(ivec3(int(want)) >> ivec3(16, 8, 0) & 255) / 255.0, 0.0);
        else if (want > -1.5) t = textureLod(tex, vec2(0.5), 16.0);
    }
    if (KIND > 0.5 && KIND < 1.5) t.rgb = dye(t.rgb);
    vec3 light = pc.ambient + (KIND > 0.5 ? vec3(0.0) : pc.tint);  // tint: what coloured lights add to an alias model, per channel
    if (pc.lit > 0.5) {  // R_AddDynamicLights: (radius - distance) luxels per light; wpos is model space (moved doors: off)
        light = vec3(texture(lightmap, vec2(lmuv.x - (lmuv.x > 1.5 ? 2.0 : 0.0), lmuv.y)).rgb * 2.0 * dl.look.y);
        if (dl.more.y > 0.0 && lmuv.x > 1.5) {
            vec3 an = abs(facing());
            // walls: both sides mixed; taking the nearest axis flickers on a wall that stands at 45 degrees
            float net = an.z > 0.707 ? caustic(wpos.xy) : mix(caustic(wpos.yz), caustic(wpos.xz), smoothstep(0.3, 0.7, an.y * an.y / max(an.x * an.x + an.y * an.y, 1e-6)));
            light = light * (1.0 + dl.more.y * (net - 0.35)) + dl.more.y * net * 0.12;  // the second part shows where the map has no light
        }
        if (dl.more.x > 0.0 && pc.eye.z > wpos.z) {  // floors: what is seen from above
            vec3 n = facing();
            float dark = 0.0;
            if (abs(n.z) > 0.7)
                for (int i = 0; i < int(dl.more.x); i++) {
                    vec3 d = dl.shade[i].xyz - wpos;
                    if (d.z < -4.0 || d.z > 150.0) continue;
                    float high = max(d.z - 28.0, 0.0) / 122.0;  // above the ground it is on: wider and fainter
                    dark = max(dark, (1.0 - smoothstep(0.35, 1.0, length(d.xy) / (dl.shade[i].w * (1.0 + high)))) * (1.0 - high));
                }
            light *= 1.0 - 0.6 * dl.more.w * dark;
        }
        vec3 dyn = vec3(0.0);
        for (int i = 0; i < int(dl.count.x); i++) dyn += dl.lightColor[i].rgb * (max(dl.light[i].w - distance(wpos, dl.light[i].xyz), 0.0) / 127.5);
        float most = max(dyn.r, max(dyn.g, dyn.b));
        if (dl.count.w > 0.0 && most > 0.0) {  // a flash beside a wall keeps its colour, and a pale wall its picture: it only fills what is left up to white
            float pale = max(max(t.r, max(t.g, t.b)), 0.05), lit = max(light.r, max(light.g, light.b));
            float room = min(max(1.0 - pale * lit, 0.1) / pale, dl.count.w);
            dyn *= room * (1.0 - exp(-most / room)) / most;
        }
        light = min(light + dyn, 2.0);  // R_BuildLightMap stops at twice the texture
    }
    else if (pc.shade != vec2(0.0))  // an alias model, lit from above and one side
        light *= dot(pc.shade, pc.shade) < 1.0 ? lmuv.x : 1.0 - 0.4 * dot(facing(), vec3(pc.shade * 0.5, 0.7071));
    color = vec4(pow(t.rgb * mix(light, vec3(1.0), t.a), vec3(dl.count.y)) * dl.look.x * (1.0 + t.a * dl.count.z * (1.0 + min(pc.lit, 0.0))), 1.0) * (KIND < 0.0 ? -KIND : 1.0);
}
void fogged() {
    if (dl.look.w == 0.0) return;
    float far = 1.0 / gl_FragCoord.w, clear;  // the depth, whatever the model's own space
    if (KIND > 1.5 && KIND < 2.5 || KIND > 3.5 && KIND < 4.5) clear = 1.0 - dl.fog.a;
    else if (dl.look.w > 0.0) clear = (dl.look.w - far) / max(dl.look.w - dl.look.z, 1.0);
    else clear = exp(-pow(far * dl.look.z, -dl.look.w));
    color.rgb = mix(dl.fog.rgb * color.a, color.rgb, clamp(clear, 0.0, 1.0));
}
void main() {
    paint();
    fogged();
#ifdef REFRACT  // these two have their fog already
    color = vec4(mix(color.rgb + behind.rgb * (1.0 - color.a), mirrored.rgb, mirrored.a), 1.0);
#endif
}
