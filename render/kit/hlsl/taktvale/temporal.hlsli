#pragma once
#include "taktvale/math.hlsli"

float3 squash(float3 c) {
    return c / (1. + luma(c));
}
float3 stretch(float3 c) {
    return c / max(1e-4, 1. - luma(c));
}
float3 to_ycc(float3 c) {
    return float3(dot(c, float3(.25, .5, .25)), dot(c, float3(.5, 0., -.5)), dot(c, float3(-.25, .5, -.25)));
}
float3 from_ycc(float3 c) {
    float t = c.x - c.z;
    return float3(t + c.y, c.x + c.z, t - c.y);
}
// Catmull-Rom from five filtered reads. The corners are left out.
float3 sharp_history(Texture2D<float4> image, SamplerState smooth, float2 uv, float4 size) {
    float2 p = uv * size.xy, c = floor(p - .5) + .5, f = p - c;
    float2 w0 = f * (-.5 + f * (1. - .5 * f)), w1 = 1. + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (.5 + f * (2. - 1.5 * f)), w3 = f * f * (-.5 + .5 * f);
    float2 w = w1 + w2, m = (c + w2 / w) * size.zw, a = (c - 1.) * size.zw, b = (c + 2.) * size.zw;
    float3 s = image.SampleLevel(smooth, float2(m.x, a.y), 0.).rgb * w.x * w0.y
        + image.SampleLevel(smooth, float2(a.x, m.y), 0.).rgb * w0.x * w.y
        + image.SampleLevel(smooth, m, 0.).rgb * w.x * w.y
        + image.SampleLevel(smooth, float2(b.x, m.y), 0.).rgb * w3.x * w.y
        + image.SampleLevel(smooth, float2(m.x, b.y), 0.).rgb * w.x * w3.y;
    float k = w.x * w0.y + w0.x * w.y + w.x * w.y + w3.x * w.y + w.x * w3.y;
    return max(s / k, 0.);
}
