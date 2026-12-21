struct GroundPlant{
    at:vec3f, size:f32,
    direction:u32, tint:u32, spin:vec2f,
}
@group(1) @binding(2) var<storage,read> ground_plants:array<GroundPlant>;

struct Cushion{
    @location(4) p:vec3f,
    @location(5) normal:vec3f,
    @location(6) colour:vec3f,
    @location(7) weight:f32,
}
fn sprig(grass:Vertex,pad:Cushion,t:GroundPlant)->Vertex{
    let moss=t.size<0.;
    var v=grass;
    if moss{v=Vertex(pad.p,pad.normal,pad.colour,pad.weight);}
    let far=select(12.7,6.95,g.style.y>0.);
    let fade=1.-smoothstep(0.67*far,far,distance(t.at.xz,g.focus.xz));
    let scale=abs(t.size)*fade;
    let up=normalize(unpack4x8snorm(t.direction).xyz);
    let east=normalize(cross(up,select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),abs(up.z)>0.94)));
    let right=t.spin.x*east+t.spin.y*cross(east,up);
    let side=cross(right,up);
    let across=right*v.p.x+side*v.p.z;
    let normal=right*v.normal.x+side*v.normal.z;
    let dye=unpack4x8unorm(t.tint);
    let blade=select(mix(up,vec3f(0.,1.,0.),0.66),up,moss);
    let wide=select(1.,1.18,moss);
    let bend=wind_flex(t.at,g.focus.xyz)*(v.kind*v.kind*dye.w);
    let p=t.at+scale*(across*wide+blade*v.p.y+bend);
    let n=normalize(normal+up*select(0.79,v.normal.y,moss));
    return Vertex(p,n,dye.rgb*v.colour,select(4.,28.,moss));
}
@vertex fn ground_cover(v:Vertex,pad:Cushion,@builtin(instance_index) id:u32)->Varying{
    let leaf=sprig(v,pad,ground_plants[id]);
    return project_world(leaf,leaf.p);
}
@vertex fn ground_shadow(v:Vertex,pad:Cushion,@builtin(instance_index) id:u32)->@builtin(position) vec4f{
    return vec4f(light_space(sprig(v,pad,ground_plants[id]).p),1.);
}
