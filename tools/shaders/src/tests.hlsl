struct Seen {
    float4 position : SV_Position;
    float2 uv : UV;
    float3 facing : FACING;
};

Seen vertex(float2 at : ATTR0, uint instance : SV_InstanceID) {
    Seen o;
    o.position = float4(at, 0., 1.);
    o.uv = at * float(instance);
    o.facing = float3(at, 1.);
    return o;
}

float4 gap(float2 at : ATTR1) : SV_Position {
    return float4(at, 0., 1.);
}

#ifdef __spirv__
[[vk::input_attachment_index(2)]] SubpassInput<float> depth : register(t3, space1);
#else
Texture2D<float> depth : register(t3, space1);
#endif

float read(float4 position) {
#ifdef __spirv__
    return depth.SubpassLoad();
#else
    return depth.Load(int3(int2(position.xy), 0));
#endif
}

float4 fragment(Seen i) : SV_Target {
    return float4(i.uv, i.facing.x, read(i.position));
}

struct Other {
    float4 position : SV_Position;
    float3 facing : FACING;
    float2 uv : UV;
};
float4 swapped(Other i) : SV_Target {
    return float4(i.uv, i.facing.x, 1.);
}

struct Less {
    float4 position : SV_Position;
    float2 uv : UV;
};
float4 less(Less i) : SV_Target {
    return float4(i.uv, 0., 1.);
}

RWStructuredBuffer<uint> sums : register(u0, space0);
[numthreads(4, 1, 1)]
void waves(uint3 at : SV_DispatchThreadID) {
    sums[at.x] = WaveActiveSum(at.x);
}

#include "../../../render/kit/hlsl/taktvale/written.hlsli"

RWStructuredBuffer<uint> kept : register(u1, space0);
TEXTURE_WRITE(Texture2D, float4, colors, "rgba8", u0, space0);
TEXTURE_WRITE(Texture2D, uint, counts, "r32ui", u2, space0);
[numthreads(8, 8, 1)]
void write(uint3 id : SV_DispatchThreadID) { colors[id.xy] = 1; }
[numthreads(8, 8, 1)]
void both(uint3 id : SV_DispatchThreadID) { colors[id.xy] = colors[id.xy].gbra; }
[numthreads(8, 8, 1)]
void count(uint3 id : SV_DispatchThreadID) { InterlockedAdd(counts[id.xy], 1); }
[numthreads(8, 1, 1)]
void longs(uint3 id : SV_DispatchThreadID) {
    uint64_t wide = uint64_t(kept[id.x]) * 0x100000001ull;
    kept[id.x] = uint(wide >> 32) ^ uint(wide);
}
#ifdef __HLSL_ENABLE_16_BIT
[numthreads(8, 1, 1)]
void shorts(uint3 id : SV_DispatchThreadID) {
    kept[id.x] = uint(float16_t(kept[id.x]) * float16_t(3));
}
#endif
