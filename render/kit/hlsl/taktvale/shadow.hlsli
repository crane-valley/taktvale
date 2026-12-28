#pragma once
#include "taktvale/math.hlsli"
#include "taktvale/screen.hlsli"

// Depth is 1 at the light and 0 at its reach, so the nearest caster is the
// largest value.
float caster(Texture2D<float> still, Texture2D<float> live, float2 uv) {
    return max(nearest(still, uv), nearest(live, uv));
}

struct CubePlace {
    float face;
    float2 across;
    float along;
};
// Faces and their axes in the order of the contract, seen from inside.
CubePlace cube_place(float3 q) {
    float3 a = abs(q);
    CubePlace o;
    o.along = max(a.x, max(a.y, a.z));
    if (a.y >= max(a.x, a.z)) {
        o.face = q.y > 0.f ? 2.f : 3.f;
        o.across = q.y > 0.f ? float2(q.x, -q.z) : float2(q.x, q.z);
    } else if (a.x > a.z) {
        o.face = q.x > 0.f ? 0.f : 1.f;
        o.across = q.x > 0.f ? float2(-q.z, q.y) : float2(q.z, q.y);
    } else {
        o.face = q.z > 0.f ? 4.f : 5.f;
        o.across = q.z > 0.f ? float2(q.x, q.y) : float2(-q.x, q.y);
    }
    return o;
}

struct CubeLight {
    float first_layer;
    float width;
    float near;
    float far;
};
float cube_light(Texture2DArray<float> maps, SamplerComparisonState closer, CubeLight light,
                 float3 q, float soft, float seed, int taps) {
    CubePlace at = cube_place(q);
    float depth = light.near * (light.far - at.along) / (at.along * (light.far - light.near));
    float2 middle = at.across / at.along * (.5 / light.width);
    float2 w = float2(cos(seed * 6.2831), sin(seed * 6.2831)) * soft;
    float sum = 0.;
    for (int i = 0; i < taps; i++) {
        float2 s = clamp(middle + w * sqrt((float(i) + .4) / float(taps)), -.498, .498);
        float3 uv = float3(.5 + s.x, .5 - s.y, light.first_layer + at.face);
        sum += maps.SampleCmpLevelZero(closer, uv, depth);
        w = golden(w);
    }
    return sum / float(taps);
}
