// One 4x4 block around the centre of each (layer, mip), in subresource order.
@group(0) @binding(0) var image:texture_2d_array<f32>;
@group(0) @binding(1) var<storage,read_write> out_samples:array<vec4f>;

@compute @workgroup_size(4,4)
fn sample_view(@builtin(workgroup_id) group:vec3u,
               @builtin(local_invocation_id) local:vec3u) {
    let size = textureDimensions(image,group.x);
    // Naga 26 guards integer vector division with a vector ternary rejected by HLSL 2021.
    let xy = min(size-1u,(size >> vec2u(3u))*4u + local.xy);
    let id = (group.y*textureNumLevels(image)+group.x)*16u + local.y*4u + local.x;
    out_samples[id] = textureLoad(image,vec2i(xy),i32(group.y),i32(group.x));
}
