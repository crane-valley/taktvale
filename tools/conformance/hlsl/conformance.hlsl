#include "taktvale/draw.hlsli"
#include "taktvale/pixel.hlsli"
#include "taktvale/turn.hlsli"
#include "taktvale/written.hlsli"

struct Tinted {
    float4 position : SV_Position;
    nointerpolation float4 tint : TINT;
};
static const float2 QUAD[6] = {
    float2(0, 0), float2(1, 0), float2(1, 1), float2(0, 0), float2(1, 1), float2(0, 1),
};
float2 whole(uint v) { return float2(v == 1 ? 3 : -1, v == 2 ? 3 : -1); }

float4 tint_fragment(Tinted p) : SV_Target { return p.tint; }
float4 white_fragment() : SV_Target { return 1; }

Tinted column_vertex(uint column : ATTR0, uint instance : SV_InstanceID, uint v : SV_VertexID) {
    Tinted o;
    float2 at = (QUAD[v] + float2(column, 0)) / float2(4, 1);
    o.position = float4(at * 2 - 1, .5, 1);
    o.tint = float4((instance + 1) * 40, column * 40, 0, 255) / 255;
    return o;
}
Tinted corner_vertex(float2 at : ATTR0, float4 tint : ATTR1, uint instance : SV_InstanceID) {
    Tinted o;
    o.position = float4(at, .5, 1);
    o.tint = float4(tint.rgb, (instance + 1) * 100. / 255);
    return o;
}

float4 ramp_vertex(uint v : SV_VertexID) : SV_Position {
    float2 at = whole(v);
    return float4(at, at.x * .5 + .5, 1);
}
float4 half_vertex(uint v : SV_VertexID) : SV_Position { return float4(whole(v), .5, 1); }
float4 deep_vertex(uint v : SV_VertexID) : SV_Position { return float4(whole(v) * 2, 1, 2); }
float4 position_fragment(float4 p : SV_Position) : SV_Target { return p; }

float4 faces_vertex(uint v : SV_VertexID) : SV_Position {
    static const float2 at[6] = {
        float2(-1, -1), float2(0, -1), float2(-1, 1), float2(0, -1), float2(0, 1), float2(1, -1),
    };
    return float4(at[v], .5, 1);
}
float4 faces_fragment(float4 p : SV_Position, bool front : SV_IsFrontFace) : SV_Target {
    return front ? float4(1, 0, 0, 1) : float4(0, 1, 0, 1);
}

Texture2D<float> depth_map : register(t0, space0);
float4 depth_fragment(float4 p : SV_Position) : SV_Target {
    return float4(depth_map.Load(int3(p.xy, 0)), 0, 0, 1);
}
SamplerComparisonState closer : register(s1, space0);
float4 compare_fragment(float4 p : SV_Position) : SV_Target {
    return float4(depth_map.SampleCmpLevelZero(closer, p.xy / 64, .5), 0, 0, 1);
}

PIXEL_INPUT(float4, color_input, 0, t1, space0);
PIXEL_INPUT(float, depth_input, 1, t2, space0);
float4 inputs_fragment(float4 p : SV_Position) : SV_Target {
    float4 color = AT_PIXEL(color_input, p);
    return float4(color.r, AT_PIXEL(depth_input, p).r, color.b, 1);
}

struct Small {
    float4 area;
    float4 tint;
};
#ifndef COMPUTE_STAGE
INLINE_DATA(Small, small);
Tinted small_vertex(uint v : SV_VertexID) {
    Tinted o;
    o.position = float4(lerp(small.area.xy, small.area.zw, QUAD[v]), .5, 1);
    o.tint = 0;
    return o;
}
float4 small_fragment(Tinted p) : SV_Target { return small.tint; }
Tinted turned_vertex(uint v : SV_VertexID) {
    Tinted o = small_vertex(v);
    o.position = to_surface(o.position, small.tint.xy);
    o.tint = 1;
    return o;
}
#endif

struct Large {
    float4 area;
    float4 pad[9];
    float4 tint;
};
ConstantBuffer<Large> large : register(b0, space3);
Tinted large_vertex(uint v : SV_VertexID) {
    Tinted o;
    o.position = float4(lerp(large.area.xy, large.area.zw, QUAD[v]), .5, 1);
    o.tint = 0;
    return o;
}
float4 large_fragment(Tinted p) : SV_Target { return large.tint; }

struct Count {
    uint start;
    uint step;
    uint2 pad;
};
#ifdef COMPUTE_STAGE
INLINE_DATA(Count, count);
ConstantBuffer<Count> more : register(b0, space1);
StructuredBuffer<uint> given : register(t0, space1);
RWStructuredBuffer<uint> filled : register(u0, space1);
[numthreads(8, 1, 1)]
void fill_compute(uint3 id : SV_DispatchThreadID) {
    filled[id.x] = count.start + id.x * count.step + more.start + given[id.x % 4];
}

Texture2D<float4> finer : register(t0, space0);
TEXTURE_WRITE(Texture2D, float4, colors, "rgba8", u1, space0);
TEXTURE_WRITE(Texture2DArray, float4, sheets, "rgba8", u1, space0);
TEXTURE_WRITE(Texture2DArray, float4, halves, "rgba16f", u1, space0);
TEXTURE_WRITE(Texture2D, uint, words, "r32ui", u1, space0);
TEXTURE_WRITE(Texture3D, float4, bricks, "rgba8", u1, space0);
[numthreads(8, 8, 1)]
void colors_compute(uint3 id : SV_DispatchThreadID) {
    colors[id.xy] = float4(id.xy, id.x ^ id.y, 255) / 255;
}
[numthreads(8, 8, 1)]
void layers_compute(uint3 id : SV_DispatchThreadID) { sheets[id] = float4(id, 255) / 255; }
[numthreads(8, 8, 1)]
void halves_compute(uint3 id : SV_DispatchThreadID) { halves[id] = float4(id.xy, id.z + .5, -1); }
[numthreads(8, 8, 1)]
void words_compute(uint3 id : SV_DispatchThreadID) { words[id.xy] = id.x + id.y * 1000 + 7; }
[numthreads(8, 8, 1)]
void bricks_compute(uint3 id : SV_DispatchThreadID) { bricks[id] = float4(id, 255) / 255; }
[numthreads(8, 8, 1)]
void coarser_compute(uint3 id : SV_DispatchThreadID) {
    colors[id.xy] = finer.Load(int3(id.xy * 2, 0)).gbra;
}
[numthreads(8, 8, 1)]
void sum_compute(uint3 id : SV_DispatchThreadID) { words[id.xy] = words[id.xy] * 3 + id.x; }
#endif

StructuredBuffer<float4> tints : register(t0, space2);
Tinted stored_vertex(uint instance : SV_InstanceID, uint v : SV_VertexID) {
    Tinted o;
    o.position = float4((QUAD[v] + float2(instance, 0)) / float2(4, 1) * 2 - 1, .5, 1);
    o.tint = tints[instance];
    return o;
}

TextureCube<float4> cube : register(t0, space0);
Texture2DArray<float4> layers : register(t1, space0);
Texture3D<float4> volume : register(t2, space0);
SamplerState nearest : register(s0, space0);
float4 views_fragment(float4 p : SV_Position) : SV_Target {
    static const float3 at[6] = {
        float3(1, .5, .5), float3(-1, .5, -.5), float3(-.5, 1, -.5),
        float3(-.5, -1, .5), float3(-.5, .5, 1), float3(.5, .5, -1),
    };
    uint column = uint(p.x) / 8;
    if (column < 6) return cube.SampleLevel(nearest, at[column], 0);
    if (column == 6) return layers.SampleLevel(nearest, float3(.25, .25, 1), 1);
    return volume.SampleLevel(nearest, float3(.25, .25, .75), 0);
}

struct Together {
    uint first, sum, least, most, odd, before, all, alone;
};
RWStructuredBuffer<Together> together : register(u0, space1);
[numthreads(64, 1, 1)]
void subgroups_compute(uint3 id : SV_DispatchThreadID) {
    Together t;
    t.first = WaveReadLaneFirst(id.x);
    t.sum = WaveActiveSum(id.x);
    t.least = WaveActiveMin(id.x);
    t.most = WaveActiveMax(id.x);
    t.odd = countbits(WaveActiveBallot(id.x % 2 == 1).x) + countbits(WaveActiveBallot(id.x % 2 == 1).y) +
            countbits(WaveActiveBallot(id.x % 2 == 1).z) + countbits(WaveActiveBallot(id.x % 2 == 1).w);
    t.before = WavePrefixCountBits(true);
    t.all = WaveActiveAllTrue(id.x < 128);
    t.alone = WaveActiveAllEqual(id.x);
    together[id.x] = t;
}

struct Wide {
    uint64_t value;
};
RWStructuredBuffer<Wide> wide : register(u0, space1);
[numthreads(64, 1, 1)]
void long_compute(uint3 id : SV_DispatchThreadID) {
    uint64_t v = wide[id.x].value;
    wide[id.x].value = (v * 0x100000001B3ull + id.x) ^ (v >> 29);
}

#ifdef __HLSL_ENABLE_16_BIT
struct Narrow {
    uint16_t number;
    float16_t value;
};
RWStructuredBuffer<Narrow> narrow : register(u0, space1);
[numthreads(64, 1, 1)]
void short_compute(uint3 id : SV_DispatchThreadID) {
    Narrow n = narrow[id.x];
    n.number = n.number * uint16_t(3) + uint16_t(id.x);
    n.value = n.value * float16_t(2) + float16_t(1);
    narrow[id.x] = n;
}
#endif
