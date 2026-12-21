struct Planting {
    root:vec4f,
    axis:vec3f,
    tint:u32,
}
@group(1) @binding(1) var<storage,read> plantings:array<Planting>;

fn plant_position(p:vec3f,t:Planting)->vec3f{
    let spin=mat2x2f(t.axis.y,-t.axis.x,t.axis.x,t.axis.y);
    let horizontal=spin*p.xz;
    let at=t.root.xyz+vec3f(horizontal.x,t.root.w*p.y,horizontal.y);
    let flow=wind_flex(at,g.focus.xyz);
    let u=clamp(p.y,0.,1.16);
    let tree=t.root.w>2.;
    let reach=smoothstep(0.024,0.24,length(p.xz));
    let weight=select(u*u,0.56*u*u+0.87*reach,tree);
    return at+flow*(weight*t.axis.z);
}
@vertex fn canopy(v:Vertex,@location(4) id:u32)->Varying{
    let t=plantings[id];
    let spin=mat2x2f(t.axis.y,-t.axis.x,t.axis.x,t.axis.y);
    let h=spin*v.normal.xz/dot(t.axis.xy,t.axis.xy);
    let n=vec3f(h.x,v.normal.y/t.root.w,h.y);
    let c=select(v.colour,v.colour*unpack4x8unorm(t.tint).rgb,v.kind==11.);
    let p=plant_position(v.p,t);
    return project_world(Vertex(p,n,c,v.kind),p);
}
@vertex fn canopy_shadow(v:Vertex,@location(4) id:u32)->@builtin(position) vec4f{
    return vec4f(light_space(plant_position(v.p,plantings[id])),1.);
}
