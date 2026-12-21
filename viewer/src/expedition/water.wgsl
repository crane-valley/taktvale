@group(1) @binding(0) var lake:texture_2d<f32>;

// This pass uses the reflected camera and a separate uniform buffer.
// Reject submerged fragments before depth writes, including intersecting faces.
@fragment fn mirror(v:Varying)->@location(0) vec4f{
    if v.kind!=20u && (v.kind==2u || v.kind==5u || v.p.y<g.focus.w+0.001){discard;}
    return vec4f(shade_scene(v).rgb,v.depth);
}

fn water_slope(p:vec2f,time:f32,range:f32)->vec2f{
    let a=vec2f(0.46,0.89);
    let b=vec2f(-0.85,0.53);
    let h=field(p*0.37+vec2f(time*0.075,0.));
    let wave=0.47*a*cos(dot(p,a)*3.45-time*2.41+4.*h)
        +0.31*b*cos(dot(p,b)*5.1+time*2.84);
    let fine=vec2f(noise(p*vec2f(3.4,9.1)+vec2f(0.,time*0.62)),
        noise(p*vec2f(4.92,10.3)+vec2f(7.,-time*1.21)))-0.5;
    let chop=0.68*a*sin(dot(p,a)*11.1+time*3.02+7.24*h)+1.32*fine;
    return (wave+chop*(1.-smoothstep(18.,52.,range)))*(1.-0.86*smoothstep(20.,119.,range));
}
fn ripples(v:Varying)->vec4f{
    if g.forward.w==0. || v.kind!=2u || abs(v.p.y-g.focus.w)>0.002 || v.n.y<0.99 {
        return shade_scene(v);
    }
    let from_eye=v.p-g.eye.xyz;
    let d=normalize(from_eye);
    let dist=length(from_eye);
    var slope=water_slope(v.p.xz,g.frame.x,dist);
    for(var i=0u;i<u32(g.style.z);i++){
        let relative=v.p-g.lamps[i].position.xyz;
        let rr=dot(relative.xz,relative.xz);
        if rr<2.56 && abs(relative.y)<0.29 {
            let radius=sqrt(max(0.002,rr));
            let ring=sin(radius*43.-g.frame.x*4.6+f32(i));
            slope+=relative.xz/radius*ring*(1.-smoothstep(0.19,1.6,radius))*0.78;
        }
    }
    let n=normalize(vec3f(0.039*slope.x,1.,0.05*slope.y));
    let uv=vec2f(dot(from_eye,g.right.xyz)/g.lens.y,-dot(from_eye,g.up.xyz))*(g.lens.x*0.5/v.depth)+0.5;
    let edges=min(uv,1.-uv);
    // Fade distortion where a support or a bank meets its own reflection.
    let hit=textureSampleLevel(lake,smooth_field,uv,0.).a;
    let gap=smoothstep(0.028,0.62,hit-v.depth);
    let strength=smoothstep(0.,0.035,min(edges.x,edges.y))*gap;
    let step=1./vec2f(textureDimensions(lake,0));
    let offset=vec2f(dot(n.xz,g.right.xz),slope.y*0.090+slope.x*0.022)*vec2f(0.104,0.172);
    let pos=clamp(uv+strength*offset,step,1.-step);
    let haze=1.2+smoothstep(5.,34.,dist)*1.8;
    let blur=vec2f(0.36,haze)*step*gap;
    let surface=textureSampleLevel(lake,smooth_field,pos,0.).rgb*0.60
        +0.20*(textureSampleLevel(lake,smooth_field,pos+blur,0.).rgb+
               textureSampleLevel(lake,smooth_field,pos-blur,0.).rgb);
    if g.sun.w==2.{return vec4f(tone(surface),1.);}
    let r=reflect(d,n);
    let direction=saturate(dot(n,-d));
    let fresnel=0.28+0.70*pow(1.-direction,3.);
    let glaze=vec3f(0.82,0.956,1.);
    let shimmer=field(v.p.xz*0.25+0.38*slope);
    let tint=mix(vec3f(0.004,0.048,0.073),vec3f(0.015,0.247,0.237),shimmer*shimmer);
    let visibility=shadow_at(v.p,vec3f(0.,1.,0.))*skylight_visibility(v.p);
    let sun=sky_glint(r,visibility);
    let local=points(v.p,n,d);
    let illumination=ambient_light(n)+0.61*sunbeam()*visibility+0.47*local;
    let trough=smoothstep(0.82,0.92,abs(sin(7.*shimmer+0.23*slope.y)));
    let blue=tint*(0.94+0.29*trough)*illumination;
    let colour=mix(blue,glaze*surface,fresnel)+sun+0.014*local;
    let fog=fog_lit(v.p,d,dist);
    return surface_light(mix(colour,fog.xyz,0.65*fog.w),0.24);
}
fn sky_glint(ray:vec3f,visibility:f32)->vec3f{
    let k=saturate(dot(ray,g.sun.xyz));
    return visibility*sunbeam()*(0.15*pow(k,82.)+4.8*pow(k,854.));
}
@fragment fn basin(v:Varying)->@location(0) vec4f{return ripples(v);}
@fragment fn basin_follow(v:Varying)->@location(0) vec4f{
    cutaway(v);
    return ripples(v);
}
