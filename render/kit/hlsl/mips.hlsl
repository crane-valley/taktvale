#include "taktvale/draw.hlsli"
#include "taktvale/math.hlsli"

struct Step {
    float4 size;
    float4 spacing;
};
INLINE_DATA(Step, data);
Texture2DArray<float4> source : register(t0, space0);
RWStructuredBuffer<uint> texels : register(u0, space0);
SamplerState smooth : register(s0, space0);

[numthreads(8, 8, 1)]
void compute(uint3 at : SV_DispatchThreadID) {
    uint2 size = uint2(data.size.xy);
    if (any(at.xy >= size)) return;
    float3 uv = float3((float2(at.xy) + .5) / data.size.xy, float(at.z));
    float4 c = source.SampleLevel(smooth, uv, 0.);
    if (data.size.z > .5) c.rgb = srgb(c.rgb);
    uint4 b = uint4(round(saturate(c) * 255.));
    uint place = at.x + at.y * uint(data.spacing.x) + at.z * uint(data.spacing.y);
    texels[place] = b.x | b.y << 8 | b.z << 16 | b.w << 24;
}
