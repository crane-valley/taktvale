// Repeat four quad-aligned 256x128 panels with hardware and explicit coverage.
@group(0) @binding(0) var atlas:texture_2d_array<f32>;
@group(0) @binding(1) var linear:sampler;
@group(0) @binding(2) var aniso:sampler;
@group(0) @binding(3) var image:texture_multisampled_2d<f32>;
@group(0) @binding(4) var<storage,read_write> masks:array<u32>;

@vertex fn screen(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    return vec4f(f32(i & 1u)*4.-1.,f32(i & 2u)*2.-1.,0.,1.);
}

fn opacity(pos:vec4f)->f32 {
    let panel = (u32(pos.y)/128u)%4u;
    let uv = vec2f(pos.x/256.,0.34+(f32(u32(pos.y)%128u)+0.5)/1024.);
    let fixed = textureSampleLevel(atlas,linear,uv,0,3.).a;
    let tri = textureSample(atlas,linear,uv,0).a;
    let high = textureSample(atlas,aniso,uv,0).a;
    var a = smoothstep(0.24,0.72,select(fixed,select(tri,high,panel==3u),panel>=2u));
    if panel == 0u { a = select(floor(pos.x)/256.,1.,pos.x>=255.); }
    else if a < 0.06 { discard; }
    return a;
}
@fragment fn alpha(@builtin(position) pos:vec4f)->@location(0) vec4f {
    return vec4f(1.,0.,0.,opacity(pos));
}

struct Controlled {
    @location(0) colour:vec4f,
    @builtin(sample_mask) mask:u32,
}
@fragment fn controlled(@builtin(position) pos:vec4f)->Controlled {
    let a=opacity(pos);
    let n=u32(a*4.+0.5);
    return Controlled(vec4f(1.,0.,0.,a),(1u<<n)-1u);
}

@compute @workgroup_size(8,8)
fn read_masks(@builtin(global_invocation_id) pos:vec3u) {
    var m=0u;
    for(var i=0u;i<4u;i++) {
        if textureLoad(image,vec2i(pos.xy),i32(i)).r>0.5 { m |= 1u<<i; }
    }
    masks[pos.x+pos.y*256u]=m;
}
