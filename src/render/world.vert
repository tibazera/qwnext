#version 450
layout(push_constant) uniform PC { mat4 mvp; vec2 texSize; float lit; float ambient; vec3 eye; float time; float kind; float lerp; vec2 shade; vec3 tint; } pc;  // shade: where the light of an alias model comes from, seen from the model (the height is 0.7), zero = from everywhere, twice as long = in facets
layout(location = 0) in vec3 pos;
layout(location = 1) in vec2 st;
layout(location = 2) in vec2 lm;
layout(location = 3) in vec3 prevPos;  // previous animation pose (alias models); the same vertex elsewhere
layout(location = 0) out vec2 uv;
layout(location = 1) centroid out vec2 lmuv;
layout(location = 2) out vec3 wpos;  // model space; equal to world space for the world model (sky)
vec3 unpack(vec2 e) {  // unpackNormal of world/mdl.cpp
    vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = max(-n.z, 0.0);
    n.xy += vec2(n.x >= 0.0 ? -t : t, n.y >= 0.0 ? -t : t);
    return normalize(n);
}
// kind 9, an edge of the map: pos is this end of the line, prevPos the other, st.x the side; ambient half its width in pixels
vec4 edge() {
    vec4 a = pc.mvp * vec4(pos, 1.0), b = pc.mvp * vec4(prevPos, 1.0);
    if (a.w < 1.0 && b.w < 1.0) return vec4(0.0, 0.0, 2.0, 1.0);  // behind the eye
    if (a.w < 1.0) a = mix(a, b, (1.0 - a.w) / (b.w - a.w));
    if (b.w < 1.0) b = mix(b, a, (1.0 - b.w) / (a.w - b.w));
    vec2 way = (b.xy / b.w - a.xy / a.w) / pc.texSize;
    float len = length(way);
    way = len > 0.001 ? way / len : vec2(1.0, 0.0);
    float half_ = pc.ambient * clamp(700.0 / a.w, 0.3, 1.0);
    a.xy += (vec2(-way.y, way.x) * st.x - way) * half_ * pc.texSize * a.w;
    a.z = 1.000244 * (1.0 - 4.0 / max(a.w * 0.998 - 0.1, 0.5)) * a.w;  // viewProjection's depth of a point a little nearer: it lies on two faces
    return a;
}
void main() {
    vec3 p = mix(prevPos, pos, pc.lerp);
    if (pc.kind > 8.5) {
        gl_Position = edge();
        uv = lmuv = vec2(0.0);
        wpos = pos;
        return;
    }
    if (pc.kind > 7.5) p += unpack(lm) * pc.ambient * max((pc.mvp * vec4(p, 1.0)).w, 0.0);  // the hull of an outline
    gl_Position = pc.mvp * vec4(p, 1.0);
    uv = st / pc.texSize;
    lmuv = pc.shade == vec2(0.0) ? lm : vec2(1.0 + 0.4 * dot(unpack(lm), vec3(pc.shade, 0.7071)), 0.0);
    wpos = p;
}
