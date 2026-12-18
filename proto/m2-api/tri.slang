// Same triangle as tri.vert/tri.frag, in Slang (M2-D2 comparison).
struct VOut { float4 pos : SV_Position; float3 c : COLOR0; };
[shader("vertex")]
VOut vsMain(uint id : SV_VertexID) {
  const float2 p[3] = { float2(0,-0.6), float2(0.6,0.6), float2(-0.6,0.6) };
  const float3 k[3] = { float3(1,0,0), float3(0,1,0), float3(0,0,1) };
  VOut o; o.pos = float4(p[id],0,1); o.c = k[id]; return o;
}
[shader("fragment")]
float4 fsMain(VOut i) : SV_Target { return float4(i.c,1); }
