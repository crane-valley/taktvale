#include "taktvale/draw.hlsli"

struct Look {
    float4 clip[4];
    float4 eye;
    float4 tint;
    float4 size;
};
INLINE_DATA(Look, look);

Texture2D<float4> albedo : register(t0);
SamplerState between_texels : register(s0);

struct Lit {
    float4 clip : SV_Position;
    float3 at : AT;
    float3 normal : NORMAL;
    float3 colour : COLOUR;
    float2 uv : UV;
};

Lit placed(float3 at, float3 normal) {
    Lit o = (Lit)0;
    float4 p = float4(at, 1);
    o.clip = float4(dot(look.clip[0], p), dot(look.clip[1], p), dot(look.clip[2], p), dot(look.clip[3], p));
    o.at = at;
    o.normal = normal;
    return o;
}
float4 lit(Lit i, float3 colour, bool front) {
    float3 n = normalize(i.normal) * (front ? 1 : -1);
    float rim = 1 - saturate(dot(n, normalize(look.eye.xyz - i.at)));
    return float4(colour * (.65 + .35 * n.y) + .045 * rim * rim, 1);
}

Lit solid_vertex(float3 at : ATTR0, float3 normal : ATTR1, float3 colour : ATTR2) {
    Lit o = placed(at, normal);
    o.colour = colour;
    return o;
}
float4 solid_fragment(Lit i, bool front : SV_IsFrontFace) : SV_Target {
    return lit(i, i.colour, front);
}

Lit textured_vertex(float3 at : ATTR0, float3 normal : ATTR1, float2 uv : ATTR2) {
    Lit o = placed(at, normal);
    o.uv = uv;
    return o;
}
float4 textured_fragment(Lit i, bool front : SV_IsFrontFace) : SV_Target {
    return lit(i, albedo.Sample(between_texels, i.uv).rgb * look.tint.rgb, front);
}

struct Mark {
    float4 clip : SV_Position;
    float4 colour : COLOUR;
};

Mark overlay_vertex(float2 at : ATTR0, float4 colour : ATTR1) {
    Mark o;
    o.clip = float4(at * float2(2, -2) / look.size.xy + float2(-1, 1), 0, 1);
    o.colour = colour;
    return o;
}
float4 overlay_fragment(Mark i) : SV_Target {
    return i.colour;
}
