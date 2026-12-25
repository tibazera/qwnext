#version 450
// QWNext sky (r_sky3d): clouds with volume in a shell above the player, in the colours of the map's own sky texture.
// They hang at a height in map units, so walking shifts near ones more than far ones.
layout(push_constant) uniform PC { mat4 mvp; uvec4 tone; vec3 eye; float time; float kind; float lerp; } pc;  // tone: SkyTones
layout(set = 1, binding = 0) uniform sampler3D noise;  // skyNoise: r cloud shapes, g frayed edges
layout(set = 2, binding = 0) uniform Lights { vec4 count; vec4 look; vec4 fog; } dl;  // count.y gamma, look.x contrast, fog rgb and how much of it the sky takes
layout(location = 2) in vec3 wpos;
layout(location = 0) out vec4 color;

const float kRound = 60000.0;                 // the shell's bend: how far the horizon is
const float kLow = 2200.0, kHigh = 4300.0;    // where the clouds begin and end, above the eye
const int kSteps = 32;
const vec3 kLight = vec3(0.5203, 0.2838, 0.8055);  // where the light comes from

float reach(float up, float h) {  // how far along the view the shell is at height h
    float b = kRound * up, c = h * (2.0 * kRound + h);
    return c / (b + sqrt(b * b + c));
}
float hash(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}
// 0 outside a cloud, 1 deep inside. p: map units, z above kLow; flat below, heaped above.
float cloud(vec3 p, float cover) {
    float h = p.z / (kHigh - kLow);
    float most = cover * smoothstep(0.0, 0.18, h) * smoothstep(1.0, 0.35, h);
    return clamp((textureLod(noise, p / 9000.0, 0.0).r - 1.0 + most) / max(most, 0.05), 0.0, 1.0);
}

void main() {
    vec3 dir = normalize(wpos - pc.eye);
    float up = abs(dir.z);  // below the horizon there is sky again, as in Quake
    vec4 front = unpackUnorm4x8(pc.tone.x);
    vec3 bright = unpackUnorm4x8(pc.tone.y).rgb, back = unpackUnorm4x8(pc.tone.z).rgb;
    float cover = mix(0.30, 0.62, front.a);

    // so that the whole picture is about as light as the map's own sky
    vec3 lit = max(bright * 1.75, front.rgb * 2.1), shade = mix(back, front.rgb, 0.45) * 0.62;
    vec3 haze = mix(back, front.rgb, 0.65);
    vec3 behind = mix(back * 0.8, haze, pow(1.0 - up, 2.5));

    // stars, only where the sky behind is dark; they have no distance, so the clouds slide over them
    float dark = 1.0 - smoothstep(0.05, 0.16, dot(back, vec3(0.3, 0.59, 0.11)));
    if (dark > 0.0) {
        vec3 s = dir * 70.0, cell = floor(s);
        float r = hash(cell);
        if (r > 0.93) {
            vec3 at = vec3(hash(cell + 17.0), hash(cell + 41.0), hash(cell + 73.0)) * 0.5 + 0.25;
            float d = length(s - cell - at);
            behind += vec3(0.75, 0.8, 0.9) * dark * smoothstep(0.16, 0.02, d) * (r - 0.93) * 9.0 * smoothstep(0.05, 0.4, up);
        }
    }

    vec2 wind = pc.time * vec2(64.0, 23.0) + (dir.z < 0.0 ? vec2(4100.0, 2900.0) : vec2(0.0));  // other clouds there, or it would mirror
    float t0 = reach(up, kLow), t1 = reach(up, kHigh), dt = (t1 - t0) / float(kSteps);
    // big fields with more and with fewer clouds, or the repeating noise would show
    float field = textureLod(noise, vec3((pc.eye.xy + dir.xy * t0 + wind * 0.5) / 41000.0, 0.31), 0.0).r;
    cover *= 0.72 + 0.56 * field;
    vec2 px = floor(gl_FragCoord.xy / dFdx(gl_FragCoord.x));  // the shader may run once per 2x2 pixels
    float jitter = fract(52.9829189 * fract(dot(px, vec2(0.06711056, 0.00583715))) + pc.time * 61.803);
    float clear = 1.0, seen = 0.0, reached = 0.0;
    vec3 sum = vec3(0.0);
    lit *= 0.8 + 0.7 * pow(max(dot(vec3(dir.xy, up), kLight), 0.0), 5.0);
    lit /= max(1.0, max(lit.r, max(lit.g, lit.b)));  // over 1 the hue would go
    for (int i = 0; i < kSteps; i++) {
        float t = t0 + (float(i) + jitter) * dt;
        vec3 p = vec3(pc.eye.xy + dir.xy * t + wind, t * up + t * t * (1.0 - up * up) / (2.0 * kRound) - kLow);
        float d = cloud(p, cover);
        if (d <= 0.0) continue;
        // the thin parts fray, in two sizes
        float fray = 1.0 - textureLod(noise, (p + vec3(wind * 0.4, -pc.time * 14.0)) / 2300.0, 0.0).g;
        d -= fray * 0.45 * (1.0 - d);
        if (d <= 0.0) continue;
        float fine = 1.0 - textureLod(noise, (p + vec3(wind * 0.7, -pc.time * 22.0)) / 640.0, 0.0).g;
        d -= fine * 0.22 * (1.0 - d);
        if (d <= 0.0) continue;
        float above = cloud(p + kLight * 260.0, cover) * 0.9 + cloud(p + kLight * 700.0, cover) * 1.3;  // cloud between here and the light
        float light = exp(-above * 1.9) * 0.85 + 0.15 * clamp(p.z / (kHigh - kLow), 0.0, 1.0);
        light = clamp(light + (0.5 - fray) * 0.20 + (0.5 - fine) * 0.10, 0.0, 1.0);  // folds the two samples towards the light miss
        float a = 1.0 - exp(-d * dt * 0.0065);
        sum += clear * a * mix(shade, lit, light);
        seen += clear * a;
        reached += clear * a * t;
        clear *= 1.0 - a;
        if (clear < 0.02) break;
    }
    if (seen > 0.0) {
        float far = max(1.0 - exp(-pow(reached / seen / 15000.0, 2.0)), smoothstep(0.12, 0.0, up));
        sum = mix(sum, haze * seen, far);
    }
    vec3 c = behind * clear + sum;
    c = pow(max(c, vec3(0.0)), vec3(dl.count.y)) * dl.look.x;
    c = mix(c, dl.fog.rgb, dl.fog.a);
    color = vec4(c + (jitter - 0.5) / 255.0, 1.0);  // dark slopes in 8 bits would show steps
}
