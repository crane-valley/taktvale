RWStructuredBuffer<uint> words : register(u0);
#ifdef __spirv__
[[vk::image_format("rgba8")]]
#endif
RWTexture2D<float4> picture : register(u1);

[RootSignature("DescriptorTable(UAV(u0), UAV(u1))")]
[numthreads(8, 8, 1)]
void fill(uint3 id : SV_DispatchThreadID) {
    uint at = id.y * 64 + id.x;
    uint word = words[at] * 2 + 1;
    words[at] = word;
    picture[id.xy] = float4(id.xy, word & 255, 255) / 255;
}

struct Point {
    float4 at : SV_Position;
};
[RootSignature("RootFlags(0)")]
[outputtopology("triangle")]
[numthreads(1, 1, 1)]
void mesh(out vertices Point points[3], out indices uint3 triangles[1]) {
    SetMeshOutputCounts(3, 1);
    points[0].at = float4(-1, -1, 0, 1);
    points[1].at = float4(-1, 3, 0, 1);
    points[2].at = float4(3, -1, 0, 1);
    triangles[0] = uint3(0, 1, 2);
}

float4 green() : SV_Target { return float4(0, 1, 0, 1); }
