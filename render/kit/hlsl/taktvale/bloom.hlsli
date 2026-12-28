#pragma once

float3 bloom_up(Texture2D<float4> image, SamplerState smooth, float2 uv, float2 texel) {
    float3 c = image.SampleLevel(smooth, uv, 0.).rgb * 4.;
    for (int i = 0; i < 4; i++) {
        float2 a = i < 2 ? float2(float(i * 2 - 1), 0.f) : float2(0.f, float(i * 2 - 5));
        c += image.SampleLevel(smooth, uv + a * texel, 0.).rgb * 2.;
        float2 b = float2(i % 2 == 0 ? -1.f : 1.f, i < 2 ? -1.f : 1.f);
        c += image.SampleLevel(smooth, uv + b * texel, 0.).rgb;
    }
    return c / 16.;
}
