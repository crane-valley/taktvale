struct Planting {
    root:vec4f,
    axis:vec3f,
    tint:u32,
}
@group(1) @binding(1) var<storage,read> plantings:array<Planting>;

struct ArborJoint{
    base:vec3f, inv_len:f32,
    direction:vec3f, response:f32,
}
@group(1) @binding(3) var<storage,read> tree_joints:array<ArborJoint>;

fn oriented(p:vec3f,t:Planting)->vec3f{
    let spin=mat2x2f(t.axis.y,-t.axis.x,t.axis.x,t.axis.y);
    let horizontal=spin*p.xz;
    return vec3f(horizontal.x,t.root.w*p.y,horizontal.y);
}
fn plant_position(v:Vertex,t:Planting)->vec3f{
    let at=t.root.xyz+oriented(v.p,t);
    let flow=wind_flex(at,g.focus.xyz);
    let slot=u32(fract(v.kind)*512.);
    if slot==0u{
        let u=clamp(v.p.y,0.,1.16);
        return at+flow*(u*u*t.axis.z);
    }
    let limb=tree_joints[slot];
    let offset=v.p-limb.base;
    let reach=length(offset)*min(limb.inv_len,1./0.026);
    let response=smoothstep(0.089,1.05,reach)*limb.response*t.axis.z;
    if response==0.||dot(flow,flow)<1e-10{return at;}
    let axis=normalize(oriented(limb.direction,t));
    let across=flow-axis*(dot(flow,axis)*0.74);
    let ray=oriented(offset,t);
    let bent=ray+across*response;
    let scale=dot(bent,bent);
    if scale<1e-12{return at;}
    let rate=sqrt(dot(ray,ray)/scale);
    return at+(bent*rate-ray);
}

@group(1) @binding(4) var foliage:texture_2d_array<f32>;
@group(1) @binding(5) var leaf_sampler:sampler;
fn sheet(kind:f32)->vec3f{
    if kind<40.{return vec3f(0.);}
    let code=u32(kind)-40u;
    return vec3f(f32(code&1u),f32((code>>1u)&1u),1.+f32(code>>2u));
}
@vertex fn canopy(v:Vertex,@location(4) id:u32)->Varying{
    let t=plantings[id];
    let spin=mat2x2f(t.axis.y,-t.axis.x,t.axis.x,t.axis.y);
    let h=spin*v.normal.xz/dot(t.axis.xy,t.axis.xy);
    let n=vec3f(h.x,v.normal.y/t.root.w,h.y);
    let kind=select(floor(v.kind),11.,v.kind>=40.);
    let c=select(v.colour,v.colour*unpack4x8unorm(t.tint).rgb,kind==11.);
    let p=plant_position(v,t);
    var o=project_world(Vertex(p,n,c,kind),p);
    o.spray=sheet(v.kind);
    return o;
}

struct LeafShadow{
    @builtin(position) pos:vec4f,
    @location(0) spray:vec3f,
}
@vertex fn canopy_shadow(v:Vertex,@location(4) id:u32)->LeafShadow{
    return LeafShadow(vec4f(light_space(plant_position(v,plantings[id])),1.),sheet(v.kind));
}
fn leaf_colour(uv:vec3f)->vec3f{
    let du=dpdx(uv.xy);
    let dv=dpdy(uv.xy);
    if uv.z<0.5{return vec3f(1.);}
    let texel=textureSampleGrad(foliage,leaf_sampler,uv.xy,i32(round(uv.z))-1,du,dv).rg;
    if texel.g<0.39{discard;}
    let warmth=texel.r;
    return mix(vec3f(0.52,0.66,0.81),vec3f(1.44,1.29,0.98),warmth);
}
fn coloured_leaf(v:Varying)->Varying{
    var o=v;
    o.colour*=leaf_colour(v.spray);
    return o;
}
@fragment fn leaf_mask(v:LeafShadow){
    _=leaf_colour(v.spray);
}
@fragment fn leaf_lit(v:Varying)->@location(0) vec4f{
    return shade_scene(coloured_leaf(v));
}
@fragment fn leaf_follow(v:Varying)->@location(0) vec4f{
    let leaf=coloured_leaf(v);
    cutaway(leaf);
    return shade_scene(leaf);
}
@fragment fn leaf_mirror(v:Varying)->@location(0) vec4f{
    let leaf=coloured_leaf(v);
    if leaf.p.y<g.focus.w+0.001{discard;}
    return vec4f(shade_scene(leaf).rgb,v.depth);
}
