@group(0) @binding(25) var world_wind:texture_3d<f32>;
@group(0) @binding(26) var wind_sampler:sampler;

// Texel centres match the CPU lattice. Sample the same field in every view.
fn air_at(p:vec3f,focus:vec3f)->vec4f{
    let first=floor(focus*0.8)-vec3f(15.,1.,15.);
    let uvw=(p*0.8-first+0.5)/vec3f(textureDimensions(world_wind));
    return textureSampleLevel(world_wind,wind_sampler,uvw,0.)*vec4f(16.,16.,16.,1.);
}
fn wind_flex(at:vec3f,focus:vec3f)->vec3f{
    let sample=air_at(at,focus);
    let v=sample.xyz;
    let flat=vec3f(v.x,0.,v.z);
    let pressure=dot(flat,flat);
    let deflect=(v+vec3f(-v.z,0.,v.x)*sample.w*0.24)*inverseSqrt(19.+dot(v,v));
    return deflect-vec3f(0.,0.29*pressure/(36.+pressure),0.);
}
