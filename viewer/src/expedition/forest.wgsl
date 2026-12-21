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
    let phase=g.frame.x*1.84+dot(t.root.xz,vec2f(0.31,0.52));
    let flutter=dot(horizontal,vec2f(3.71,2.93))+p.y*2.45;
    let sway=sin(phase)*0.76+sin(phase*2.17+flutter)*0.24;
    let flex=t.axis.z*clamp(p.y,0.,1.16);
    return at+vec3f(sway,0.,sin(phase+0.94)*0.47)*flex;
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
