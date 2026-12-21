// One point per referenced vertex, three instances starting at instance 1.
// All dimensions are in pixels. The target is cleared to zero.
struct Vertex {
    @location(0) position:vec3f,
    @location(1) normal:vec4f,
    @location(2) tangent:vec4f,
    @location(3) uv:vec2f,
    @location(4) hinge:vec4f,
    @location(5) x:vec4f,
    @location(6) y:vec4f,
    @location(7) z:vec4f,
    @location(8) style:vec4f,
}
struct Point {
    @builtin(position) clip:vec4f,
    @location(0) @interpolate(flat) words:vec4u,
}
@group(0) @binding(0) var<uniform> extent:vec4f;
@vertex fn fetch(v:Vertex, @builtin(vertex_index) i:u32)->Point {
    let lane = u32((v.style.w-2.25)*2.);
    let xy = vec2f(f32(i%256u),f32(i/256u*3u+lane)) + 0.5;
    let clip = vec4f((xy/extent.xy*2.-1.)*vec2f(1.,-1.),0.5,1.);
    let m = mat3x3f(v.x.xyz,v.y.xyz,v.z.xyz);
    let world = m*v.position + vec3f(v.x.w,v.y.w,v.z.w);
    var words = bitcast<vec4u>(vec4f(world,v.style.w));
    if lane==1u {
        words = vec4u(pack4x8snorm(v.normal),pack4x8snorm(v.tangent),
                      pack2x16snorm(v.hinge.xy),pack2x16snorm(v.hinge.zw));
    }
    if lane==2u {
        let tint = dot(v.style.xyz,vec3f(1.,2.,4.));
        words = bitcast<vec4u>(vec4f(v.uv,tint,v.style.w));
    }
    return Point(clip,words);
}
@fragment fn capture(p:Point)->@location(0) vec4u { return p.words; }
