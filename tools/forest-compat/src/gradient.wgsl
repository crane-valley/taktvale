// Binary fractions keep the prescribed derivatives independent of UV interpolation.
@group(0) @binding(0) var levels:texture_2d_array<f32>;
@group(0) @binding(1) var<storage,read_write> output:array<vec4f>;
@group(0) @binding(2) var linear:sampler;
@group(0) @binding(3) var aniso2:sampler;
@group(0) @binding(4) var aniso8:sampler;

@compute @workgroup_size(32)
fn footprint(@builtin(global_invocation_id) i: vec3u) {
    let major = f32(1u << (i.x >> 5u)) * (1. + f32(i.x & 31u)/32.) / 2048.;
    let minor = major / f32(1u << (i.y % 6u));
    let axis = select(vec2f(1.,0.),vec2f(0.75,0.5),i.y >= 6u);
    let dx = major * axis;
    let dy = minor * vec2f(-axis.y,axis.x);
    let uv = vec2f(0.5);
    let base = 3u*(i.y*256u+i.x);
    output[base] = vec4f(
        textureSampleLevel(levels,linear,uv,0,f32(i.x % 10u)).a,
        textureSampleGrad(levels,linear,uv,0,dx,dy).a,
        textureSampleGrad(levels,aniso2,uv,0,dx,dy).a,
        textureSampleGrad(levels,aniso8,uv,0,dx,dy).a);
    let lod = f32(i.x)/32.;
    let lo = textureSampleLevel(levels,linear,uv,0,floor(lod)).a;
    let hi = textureSampleLevel(levels,linear,uv,0,floor(lod)+1.).a;
    output[base+1u] = vec4f(
        textureSampleLevel(levels,linear,uv,0,lod).a,
        textureSampleLevel(levels,aniso2,uv,0,lod).a,
        textureSampleLevel(levels,aniso8,uv,0,lod).a,
        mix(lo,hi,fract(lod)));
    output[base+2u] = vec4f(dx,dy);
}
