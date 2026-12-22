// The tail of the 512-byte main camera slot holds the last rendered basis.
struct Reprojection {
    current:Camera,
    eye:vec4f,
    right:vec4f,
    up:vec4f,
    forward:vec4f,
    wind:vec4f,
}
@group(2) @binding(1) var history_image:texture_2d<f32>;
@group(2) @binding(2) var<uniform> repro:Reprojection;

@group(0) @binding(30) var previous_wind:texture_3d<f32>;
@group(2) @binding(3) var wind_motion:texture_multisampled_2d<f32>;

fn previous_projection(p:vec3f)->vec2f{
    let q=p-repro.eye.xyz;
    let lens=repro.current.lens;
    let z=max(dot(q,repro.forward.xyz),lens.z);
    return vec2f(dot(q,repro.right.xyz)/lens.y,-dot(q,repro.up.xyz))*(0.5*lens.x/z);
}
@vertex fn moving_model(v:Vertex)->Surface{
    var out=base_model(v);
    let kind=u32(v.style.w);
    if repro.eye.w>0. && ((kind>=2u&&kind<=8u)||kind==11u) {
        let old=posed(v,previous_wind,repro.wind.xyz,repro.wind.w);
        out.motion=clamp(previous_projection(old)-previous_projection(out.p),vec2f(-1.),vec2f(1.));
    }
    return out;
}
struct MovingColour{
    @location(0) colour:vec4f,
    @location(1) motion:vec2f,
}
@fragment fn moving_ground(v:Surface)->MovingColour{
    return MovingColour(shade_surface(v,0u,soil(v)),vec2f(0.));
}
@fragment fn moving_prop(v:Surface)->MovingColour{
    return MovingColour(shade_surface(v,u32(v.style.w),sample_layer(v.uv,0)),v.motion);
}
@fragment fn moving_plant(v:Surface)->MovingColour{
    let kind=clamp(u32(v.style.w),2u,8u);
    return MovingColour(shade_surface(v,kind,sample_layer(v.uv,0)),v.motion);
}

@fragment fn accumulate(v:Screen)->@location(0) vec4f{
    let xy=vec2i(v.pos.xy);
    let current=textureLoad(scene,xy,0).rgb;
    let lens=repro.current.lens;
    let raw=textureLoad(depth,xy,0);
    let z=lens.z*lens.w/(lens.w-raw*(lens.w-lens.z));
    let fresh=vec4f(current,z);
    if repro.eye.w<=0. {return fresh;}

    let uv=(2.*v.uv-1.)*vec2f(lens.y,-1.)/lens.x;
    let direction=repro.current.forward.xyz+repro.current.right.xyz*uv.x+repro.current.up.xyz*uv.y;
    let world=repro.current.eye.xyz+direction*z;
    let relative=world-repro.eye.xyz;
    let d=dot(relative,repro.forward.xyz);
    if d<=lens.z {return fresh;}
    let previous=0.5+previous_projection(world)+textureLoad(wind_motion,xy,0).xy;
    let size=vec2i(textureDimensions(scene));
    let edge_uv=vec2f(0.5)/vec2f(size);
    if any(previous<edge_uv)||any(previous>1.-edge_uv){return fresh;}

    // Match depth per bilinear tap so thin foreground coverage does not
    // borrow the sky or discard the other three taps at an edge.
    let target_xy=previous*vec2f(size)-0.5;
    let texel=select(target_xy,round(target_xy),abs(target_xy-round(target_xy))<vec2f(0.0005));
    let fraction=fract(texel);
    let origin=vec2i(floor(texel));
    var history=vec3f(0.);
    var confidence=0.;
    for(var j=0;j<4;j++) {
        let offset=vec2i(j&1,j>>1u);
        let filter_xy=select(1.-fraction,fraction,offset>vec2i(0));
        let sample=textureLoad(history_image,clamp(origin+offset,vec2i(0),size-1),0);
        let dz=abs(sample.a-d)/max(d,0.5);
        let valid=filter_xy.x*filter_xy.y*(1.-smoothstep(0.006,0.034,dz));
        history+=sample.rgb*valid;
        confidence+=valid;
    }
    if confidence<0.15 {return fresh;}
    let old=history/confidence;
    var low=current;
    var high=current;
    var sum=vec3f(0.);
    const cross_offsets=array<vec2i,4>(vec2i(0,1),vec2i(1,0),vec2i(0,-1),vec2i(-1,0));
    for(var i=0;i<4;i++){
        let tap=textureLoad(scene,clamp(xy+cross_offsets[i],vec2i(0),size-1),0).rgb;
        sum+=tap;
        low=min(low,tap);
        high=max(high,tap);
    }
    let clipped=clamp(old,low,high);
    let difference=abs(luma(current)-luma(clipped))/(0.09+luma(current)+luma(clipped));
    let light=1.-smoothstep(1.,4.,max(luma(current),luma(old)));
    let trust=smoothstep(0.15,0.8,confidence)*light*(1.-smoothstep(0.10,0.72,difference));
    // Keep emerging detail responsive. Moderate changes from moving
    // subpixel coverage benefit more from a stable history sample.
    let weight=mix(0.29,0.60,smoothstep(0.04,0.26,difference))*trust;
    let accumulated=mix(current,clipped,weight);

    // A moving bright or dark tip can alternate between the extremes
    // of the clamp. Reuse the cross taps only where that contrast changes.
    let mean=sum*0.25;
    let contrast=abs(luma(current)-luma(mean))/(0.09+luma(current)+luma(mean));
    let peak=smoothstep(0.10,0.42,contrast);
    let change=smoothstep(0.005,0.11,difference);
    let limit=light*(1.-smoothstep(1.,4.,luma(mean)));
    return vec4f(mix(accumulated,mean,0.24*peak*change*limit),z);
}
