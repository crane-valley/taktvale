#pragma once

static const float PI = 3.14159265;

float grain(float2 p) {
    return frac(52.9829189 * frac(dot(p, float2(.06711056, .00583715))));
}
float hash1(float n) {
    return frac(sin(n * 12.9898) * 43758.5453);
}
float2 hash2(float2 p) {
    float3 q = frac(p.xyx * float3(.1031, .1030, .0973));
    q += dot(q, q.yzx + 33.33);
    return frac((q.xx + q.yz) * q.zy);
}
float luma(float3 c) {
    return dot(c, float3(.2126, .7152, .0722));
}
// The columns of the matrix in the order they are written.
float2 turned(float4 columns, float2 v) {
    return float2(columns.x * v.x + columns.z * v.y, columns.y * v.x + columns.w * v.y);
}
// By the golden angle, so that equal steps never meet.
float2 golden(float2 v) {
    return turned(float4(-.73737, .67549, -.67549, -.73737), v);
}
// A unit vector on the square from -1 to 1.
float2 fold(float3 n) {
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 s = float2(n.x >= 0.f ? 1.f : -1.f, n.y >= 0.f ? 1.f : -1.f);
    return n.z >= 0.f ? n.xy : (1.f - abs(n.yx)) * s;
}
float3 unfold(float2 e) {
    float3 n = float3(e, 1. - abs(e.x) - abs(e.y));
    float t = max(-n.z, 0.);
    n.x += n.x >= 0.f ? -t : t;
    n.y += n.y >= 0.f ? -t : t;
    return normalize(n);
}
float3 srgb(float3 c) {
    return select(c <= .0031308, c * 12.92, 1.055 * pow(max(c, 1e-9), 1. / 2.4) - .055);
}
