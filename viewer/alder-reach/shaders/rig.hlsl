struct Joint {
    uint4 span;
    float4 origin;
    float4 x;
    float4 y;
    float4 z;
    float4 bend;
    uint4 dyes;
};
StructuredBuffer<uint> book : register(t0, space0);
StructuredBuffer<Joint> joints : register(t1, space0);
StructuredBuffer<uint> tiles : register(t2, space0);
RWStructuredBuffer<float> posed : register(u0, space0);

float3 rgb_bytes(uint v) {
    return float3(v & 255, (v >> 8) & 255, (v >> 16) & 255) / 255.0;
}
int3 sign_extended(uint3 v, uint bits) {
    return int3(v << (32 - bits)) >> int(32 - bits);
}

[numthreads(128, 1, 1)]
void articulate(uint3 block : SV_GroupID, uint lane : SV_GroupIndex) {
    Joint joint = joints[tiles[block.x]];
    uint i = (block.x - joint.span.w) * 128 + lane;
    if (i >= joint.span.z) return;
    uint from = book[joint.span.x + i];
    uint4 packed = uint4(book[from], book[from + 1], book[from + 2], book[from + 3]);
    float3 local = sign_extended(uint3(packed.x, packed.x >> 16, packed.y), 16) / 8192.0;
    uint3 octets = uint3(packed.z, packed.z >> 8, packed.z >> 16);
    float3 normal = max(sign_extended(octets, 8) / 127.0, -1.0);
    float weight = float(packed.z >> 24) / 255.0;
    float3 colour = rgb_bytes(packed.w) * rgb_bytes(joint.dyes[packed.y >> 24]).zyx;

    float3 at = joint.origin.xyz + joint.x.xyz * local.x + joint.y.xyz * local.y
              + joint.z.xyz * local.z + joint.bend.xyz * weight;
    float3 n = normal * float3(joint.x.w, joint.y.w, joint.z.w);
    n = joint.x.xyz * n.x + joint.y.xyz * n.y + joint.z.xyz * n.z;
    // A clamp to the floor would leave every layer of cloth at one depth.
    float floor_height = joint.bend.w;
    if (joint.origin.w > 0.0 && at.y < floor_height + 0.04) {
        float scale = 0.04 / (0.08 + floor_height - at.y);
        at.y = floor_height + 0.04 * scale;
        n.xz *= scale * scale;
    }
    n = normalize(n);
    float material = float((packed.y >> 16) & 255);
    float vertex[10] = {at.x, at.y, at.z, n.x, n.y, n.z, colour.x, colour.y, colour.z, material};
    uint to = (joint.span.y + i) * 10;
    [unroll] for (uint k = 0; k < 10; ++k) posed[to + k] = vertex[k];
}
