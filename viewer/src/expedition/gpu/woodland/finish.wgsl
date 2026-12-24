@group(1) @binding(4) var scene:texture_2d<f32>;
@group(1) @binding(5) var depth:texture_depth_multisampled_2d;
@group(1) @binding(6) var mirror:texture_2d<f32>;
@group(1) @binding(7) var scatter_map:texture_2d<f32>;

fn distance_at(pixel:vec2i)->f32{
    let at=clamp(pixel,vec2i(0),vec2i(textureDimensions(scene))-1);
    let z=textureLoad(depth,at,0);
    return g.lens.z*g.lens.w/(g.lens.w-z*(g.lens.w-g.lens.z));
}
fn read_scene(uv:vec2f)->vec3f{return textureSampleLevel(scene,edge,uv,0.).rgb;}
fn light_cone(p:vec3f)->f32{
    let a=projection(p,0u);
    let edge_factor=max(abs(a.x),abs(a.y));
    if edge_factor<=0.82{return shadow_tap(a,0u,vec2f(0.));}
    let b=projection(p,1u);
    if max(abs(b.x),abs(b.y))>0.99{return 0.;}
    let far=shadow_tap(b,1u,vec2f(0.));
    if edge_factor>=0.984{return far;}
    return mix(shadow_tap(a,0u,vec2f(0.)),far,smoothstep(0.82,0.984,edge_factor));
}
@fragment fn scatter(v:Screen)->@location(0) vec4f{
    let size=vec2f(textureDimensions(scene));
    let dir=ray(v.uv);
    let limit=min(38.,distance_at(vec2i(v.uv*size)));
    let jitter=noise_hash(v.pos.xy);
    let count=select(26u,12u,g.right.w>0.);
    var sum=0.;
    if g.optics.w==0.{
        for(var i=0u;i<count;i++){
            let t=limit*((f32(i)+jitter)/f32(count));
            let p=g.eye.xyz+dir*t;
            let density=exp(-max(0.,p.y)*0.091-t*0.026);
            sum+=density*light_cone(p);
        }
    }
    let shafts=(sum/f32(count))*limit*g.light.y;
    let d=0.8/size;
    var bright=vec3f(0.);
    for(var j=0;j<4;j++){
        let offset=array<vec2f,4>(vec2f(1.,1.),vec2f(-1.,1.),vec2f(1.,-1.),vec2f(-1.,-1.))[j];
        let c=min(read_scene(v.uv+offset*d),vec3f(16.));
        bright+=c*smoothstep(0.73,3.1,luma(c))*0.25;
    }
    return vec4f(bright,shafts);
}
fn response(x:vec3f)->vec3f{
    let c=max(vec3f(0.),x*g.light.z);
    let f=(c*(2.51*c+0.03))/(c*(2.43*c+0.59)+0.14);
    return clamp(f,vec3f(0.),vec3f(1.));
}
fn visibility(uv:vec2f,z:f32)->f32{
    if z>32.||g.frame.z==0.{return 1.;}
    let size=vec2f(textureDimensions(scene));
    let point=uv*size;
    let scale=clamp(g.lens.x*size.y*0.15/z,4.,62.);
    var v=0.;
    let a=noise_hash(point)*6.2831853;
    var direction=vec2f(cos(a),sin(a));
    let step=mat2x2f(-0.73737,0.67549,-0.67549,-0.73737);
    for(var i=0u;i<6u;i++){
        let t=(f32(i)+1.)/6.;
        let radius=t*t*scale+2.;
        let offset=direction*radius;
        let h=z-distance_at(vec2i(point+offset));
        let k=z-distance_at(vec2i(point-offset));
        let span=radius*z/(g.lens.x*size.y);
        let p=vec2f(h,k);
        let slope=clamp(p/max(0.001,span*2.7),vec2f(-1.),vec2f(1.));
        let fade=1.-smoothstep(vec2f(0.04),vec2f(0.56),abs(p));
        v+=max(0.,dot(slope,fade)-0.12);
        direction=step*direction;
    }
    return max(0.43,1.-v*0.104);
}
// Thin lens, in pixels. Use the authored eye-to-target distance as the focus plane.
fn defocus(z:f32)->f32{
    let scale=g.optics.y*g.lens.x*f32(textureDimensions(scene).y)*0.25;
    return clamp(scale*(1./max(0.06,z)-1./max(g.optics.x,0.06)),-17.,17.);
}
fn lens_sample(uv:vec2f,z:f32,centre:vec3f)->vec3f{
    let coc=defocus(z);
    let r=abs(coc);
    if r<0.65{return centre;}
    let size=vec2f(textureDimensions(scene));
    let offset=noise_hash(uv*size)*2.4;
    var direction=vec2f(cos(offset),sin(offset));
    let golden=mat2x2f(-0.73737,0.67549,-0.67549,-0.73737);
    var total=centre;
    var weight=1.;
    let count=select(36u,16u,r<4.);
    for(var i=0u;i<count;i++){
        let radius=r*sqrt((f32(i)+0.5)/f32(count));
        let q=uv+radius*direction/size;
        let other=distance_at(vec2i(q*size));
        let disc=defocus(other);
        let w=select(1.,smoothstep(radius-1.,radius+0.8,-disc),coc<0.);
        total+=read_scene(q)*w;
        weight+=w;
        direction=golden*direction;
    }
    return mix(centre,total/weight,smoothstep(0.65,1.52,r));
}
fn wave(q:vec2f,t:f32)->f32{
    let bends=vec2f(sin(q.y*3.13+t),cos(q.x*4.1-t))*0.07;
    let p=q+bends;
    let ripples=noise(p*vec2f(9.,18.)-vec2f(t,3.7*t));
    let r=noise(p*vec2f(24.,51.)+vec2f(9.2*t,-15.3*t));
    let s=noise(p*vec2f(3.1,5.4)-vec2f(0.3*t,2.05*t));
    return 0.74*s+0.32*ripples+0.079*r;
}
fn creek(uv:vec2f,p:vec3f,ray_dir:vec3f,thickness:f32,background:vec3f)->vec3f{
    let t=g.frame.x*g.water.y*0.79;
    let q=p.xz;
    let h=wave(q,t);
    var slope=vec2f(wave(q+vec2f(0.014,0.),t),wave(q+vec2f(0.,0.014),t))-h;
    slope+=vec2f(0.011,-0.019)*cos(dot(q,vec2f(6.,12.))-t*3.1);
    let bump=g.water.x*(0.47+0.46*noise(q*0.93));
    let n=normalize(vec3f(-slope.x*bump,1.,-slope.y*bump));
    let reflection=reflect(ray_dir,n);
    let offset=vec2f(dot(n,g.right.xyz),dot(n-vec3f(0.,1.,0.),g.up.xyz)+0.6*n.z);
    let sample_uv=uv+offset*vec2f(0.074,-0.14);
    let f=0.025+0.975*pow(1.-clamp(dot(-ray_dir,n),0.,1.),4.6);
    let wet_depth=thickness/max(0.21,-ray_dir.y);
    let refracted=uv+offset*clamp(wet_depth*0.06,0.,0.053);
    let refraction_depth=distance_at(vec2i(refracted*vec2f(textureDimensions(scene))));
    let below=-(g.eye.y+ray(refracted).y*refraction_depth);
    let bed=mix(background,read_scene(refracted),smoothstep(0.,0.15,min(below,thickness)));
    let sunlight_at=sun_visible(p,vec3f(0.,1.,0.));
    let shadow_colour=vec3f(0.019,0.035,0.036)*g.light.x;
    let pool=shadow_colour+sunlight()*sunlight_at*vec3f(0.002,0.006,0.004);
    let absorb=exp(-vec3f(2.48,1.69,2.11)*g.water.z*wet_depth);
    let lensing=0.56*h+0.44*wave(q.yx*1.26+4.8,-t*0.92);
    let caustic=1.-smoothstep(0.006,0.043,abs(lensing-0.57));
    let caustics=bed*(0.83+0.42*caustic*sunlight_at*smoothstep(0.03,0.2,thickness));
    let shallows=mix(pool,caustics,absorb);
    let env=environment_at(reflection,2.1);
    var reflected=select(shallows,env,g.sy.w>0. && g.frame.w==1.);
    if g.water.w>0.{
        let edge_mask=smoothstep(0.,0.04,min(min(sample_uv.x,1.-sample_uv.x),min(sample_uv.y,1.-sample_uv.y)));
        reflected=mix(env,textureSampleLevel(mirror,edge,sample_uv,0.).rgb,edge_mask);
    }
    if g.sy.w==2.{return reflected;}
    let spark=pow(max(0.,dot(g.sun.xyz,reflection)),610.);
    let glint=sunlight_at*sunlight()*(spark*7.+0.08*pow(max(0.,dot(g.sun.xyz,reflection)),35.));
    let rapids=noise(q*vec2f(106.,31.)-t*vec2f(6.,11.));
    let foam=(1.-smoothstep(0.017,0.119,thickness))*smoothstep(0.69,0.92,h*0.64+rapids*0.36);
    let water=mix(shallows,reflected,clamp(f,0.,1.))+glint+vec3f(0.24,0.29,0.274)*foam*(0.3+sunlight_at);
    return mix(background,water,smoothstep(0.,0.053,thickness));
}
// Keep visibility and shafts at the centre. A neighbour can have
// different occlusion or sit across the edge of a light shaft.
fn filter_subpixel_detail(pixel:vec2i,centre:vec3f,alpha:f32,scale:f32,add:vec3f)->vec3f{
    let size=vec2i(textureDimensions(scene));
    const taps=array<vec2i,4>(vec2i(-1,0),vec2i(1,0),vec2i(0,-1),vec2i(0,1));
    let y=luma(centre);
    var low=y;
    var high=y;
    var min_alpha=alpha;
    var sum=vec3f(0.);
    for(var i=0u;i<4u;i++){
        let at=clamp(pixel+taps[i],vec2i(0),size-1);
        let sample=textureLoad(scene,at,0);
        min_alpha=min(min_alpha,sample.a);
        let colour=response(sample.rgb*scale+add);
        let value=luma(colour);
        high=max(high,value);
        low=min(low,value);
        sum+=colour;
    }
    let mean=sum*0.25;
    let span=high-low;
    let contrast=smoothstep(0.044,0.084+0.29*high,span);
    let excursion=abs(y-luma(mean))/(span+0.0001);
    let peak=smoothstep(0.24,0.846,excursion);
    // Partial alpha after MSAA resolve hints at a cutout in this cross.
    // History stores depth in alpha and bypasses this spatial filter.
    let cutout=1.-smoothstep(0.79,1.,min_alpha);
    let extra=0.22*smoothstep(0.12,0.72,excursion)*cutout
        *smoothstep(0.19,0.49,high);
    return mix(centre,mean,(0.32*peak+extra)*contrast);
}
@fragment fn develop(v:Screen)->@location(0) vec4f{
    let uv=v.uv;
    let ray_dir=ray(uv);
    let dir=normalize(ray_dir);
    let z=distance_at(vec2i(v.pos.xy));
    if g.frame.w==2.{return vec4f(response(read_scene(uv)*3.6),1.);}
    let ao=select(visibility(uv,z),1.,g.sy.w==2.);
    let hdr=textureSampleLevel(scene,edge,uv,0.);
    var c=hdr.rgb*ao;
    var water=false;
    if ray_dir.y< -0.0001{
        let d=-g.eye.y/ray_dir.y;
        if d>0. && d<z && d<65.{
            let p=g.eye.xyz+ray_dir*d;
            water=true;
            c=creek(uv,p,dir,(d-z)*ray_dir.y,c);
        }
    }
    if g.sy.w==2.||g.frame.z==0.{return vec4f(response(c),1.);}
    let px=1./vec2f(textureDimensions(scene));
    var light=textureSampleLevel(scatter_map,edge,uv,0.);
    for(var i=0u;i<12u;i++){
        let a=f32(i)*2.39996;
        let offset=vec2f(cos(a),sin(a))*px*(2.+f32(i)*1.04);
        light+=textureSampleLevel(scatter_map,edge,uv+offset,0.);
    }
    light/=13.;
    let glow=light.rgb*0.122;
    let facing=max(0.,dot(dir,g.sun.xyz));
    let shafts=light.a*sunlight()*(0.043+0.48*pow(facing,4.5));
    if g.frame.z==2.{return vec4f(vec3f(ao),1.);}
    if g.frame.z==3.{return vec4f(response(glow*4.),1.);}
    if g.frame.z==4.{return vec4f(response(shafts*4.),1.);}
    if g.frame.z>0.{c+=glow+shafts;}
    let vignette=1.-0.49*dot(uv-0.5,uv-0.5);
    if g.optics.y>0.{return vec4f(c*vignette,1.);}
    let mapped=response(c*vignette);
    if g.eye.w>0. && !water{
        return vec4f(filter_subpixel_detail(vec2i(v.pos.xy),mapped,hdr.a,ao*vignette,(glow+shafts)*vignette),1.);
    }
    return vec4f(mapped,1.);
}
@fragment fn focus_lens(v:Screen)->@location(0) vec4f{
    let z=distance_at(vec2i(v.pos.xy));
    return vec4f(response(lens_sample(v.uv,z,read_scene(v.uv))),1.);
}
