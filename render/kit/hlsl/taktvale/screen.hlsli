#pragma once

struct Screen {
    float4 position : SV_Position;
    float2 uv : UV;
};

float2 clip_to_uv(float2 clip) {
    return float2(clip.x * .5 + .5, .5 - clip.y * .5);
}
float2 uv_to_clip(float2 uv) {
    return float2(uv.x * 2. - 1., 1. - uv.y * 2.);
}
Screen screen_triangle(uint corner) {
    float2 clip = float2(corner == 1 ? 3.f : -1.f, corner == 2 ? 3.f : -1.f);
    Screen o;
    o.position = float4(clip, 0., 1.);
    o.uv = clip_to_uv(clip);
    return o;
}
float reversed_to_metres(float depth, float near, float far) {
    return far * near / (near + depth * (far - near));
}
// The texel under `uv`, for formats without a filter. The offset is the grid of
// 1/256 texel a sampler snaps to. Without it rounding picks between two texels
// when a pass of half the size reads exactly between them.
template <typename T> T nearest(Texture2D<T> image, float2 uv) {
    float2 size;
    image.GetDimensions(size.x, size.y);
    return image.Load(int3(clamp(int2(floor(uv * size + 1. / 512.)), 0, int2(size) - 1), 0));
}
