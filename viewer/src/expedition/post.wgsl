@group(0) @binding(12) var hdr_texture:texture_2d<f32>;
@group(0) @binding(13) var camera_z:texture_depth_multisampled_2d;
@group(0) @binding(14) var optics_sampler:sampler;
@group(0) @binding(15) var visibility:texture_2d<f32>;
@group(0) @binding(16) var wide_glow:texture_2d<f32>;
@group(0) @binding(17) var narrow_glow:texture_2d<f32>;

struct Screen{
    @builtin(position) p:vec4f,
    @location(0) uv:vec2f,
}
@vertex fn screen(@builtin(vertex_index) i:u32)->Screen{
    let xy=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return Screen(vec4f(2.*xy.x-1.,1.-2.*xy.y,0.,1.),xy);
}

fn depth_at(pixel:vec2i)->f32{
    let coord=clamp(pixel,vec2i(0),vec2i(textureDimensions(camera_z))-1);
    let d=textureLoad(camera_z,coord,0);
    return g.lens.z*g.lens.w/max(g.lens.z,g.lens.w-d*(g.lens.w-g.lens.z));
}
fn eye_point(pixel:vec2i,res:vec2f)->vec3f{
    let slope=(vec2f(pixel)+0.5-0.5*res)*(2./(g.lens.x*res.y));
    return vec3f(slope,1.)*depth_at(pixel);
}

fn gradient(p:vec3f,at:vec2i,axis:vec2i,res:vec2f)->vec3f{
    let forward=eye_point(at+axis,res)-p;
    let backward=p-eye_point(at-axis,res);
    return select(backward,forward,abs(forward.z)<abs(backward.z));
}

fn sun_column(p:vec3f,screen_position:vec2f)->vec2f{
    if g.up.w==2.{return vec2f(0.,1.);}
    let ray=normalize(g.right.xyz*p.x-g.up.xyz*p.y+g.forward.xyz*p.z);
    let alignment=max(0.,dot(ray,g.sun.xyz));
    let reach=min(length(p),29.);
    let start=light_space(g.eye.xyz);
    let travel=light_space(g.eye.xyz+reach*ray)-start;
    let jitter=fract(dot(screen_position,vec2f(0.75487766,0.56984029)));
    let size=vec2f(textureDimensions(shadows));
    let samples=24;
    var light=0.;
    var span=0.;
    for(var k=0;k<samples;k++){
        let t=(f32(k)+jitter)/f32(samples);
        let at=start+travel*t;
        let weight=max(abs(at.x),abs(at.y));
        if weight>=0.994 || at.z<0. || at.z>1.{continue;}
        let uv=at.xy*vec2f(0.5,-0.5)+0.5;
        let z=textureLoad(shadows,vec2i(uv*size),0);
        let h=g.eye.y+t*ray.y*reach;
        let density=(1.-smoothstep(0.79,0.994,weight))*(1.-smoothstep(2.,14.,h));
        span+=density;
        light+=density*select(0.,1.,at.z-0.00012<=z);
    }
    let sunward=0.06+0.41*pow(alignment,3.)+1.32*pow(alignment,14.);
    let scale=(0.0042+0.0055*dusk()+0.0014*night())*reach/f32(samples);
    let cover=skylight_visibility(g.eye.xyz+0.54*reach*ray);
    return vec2f(scale*sunward*light*cover,exp(-0.46*scale*span));
}

@fragment fn ambient_occlusion(v:Screen)->@location(0) vec4f{
    let res=vec2f(textureDimensions(camera_z));
    let pixel=vec2i(v.uv*res);
    let p=eye_point(pixel,res);
    let shaft=sun_column(p,v.p.xy);
    if p.z>45.||g.up.w==4.{return vec4f(1.,p.z,shaft);}
    let dx=gradient(p,pixel,vec2i(1,0),res);
    let dy=gradient(p,pixel,vec2i(0,1),res);
    let norm=cross(dy,dx);
    let normal=norm*inverseSqrt(max(1e-20,dot(norm,norm)));
    let radius=clamp(0.105+0.038*p.z,0.14,0.72);
    let extent=clamp(g.lens.x*res.y*radius*0.5/p.z,3.,68.);
    let phase=fract(52.982*fract(dot(v.p.xy,vec2f(0.06711056,0.00583715))))*6.283185;
    let turn=mat2x2f(vec2f(-0.7373689,0.6754903),vec2f(-0.6754903,-0.7373689));
    var dir=vec2f(cos(phase),sin(phase));
    var occlusion=0.;
    let bias=0.0007+0.00069*p.z;
    for(var i=0;i<16;i++){
        let u=(f32(i)+0.62)/16.;
        let delta=vec2i(round(dir*(1.62+extent*u*u)));
        let q=eye_point(pixel+delta,res);
        let ray=q-p;
        let d2=dot(ray,ray);
        let cosine=max(0.,(dot(ray,normal)-bias)*inverseSqrt(max(d2,1e-7))-0.038);
        let weight=max(0.,1.-d2/(radius*radius));
        occlusion+=cosine*weight*weight;
        dir=turn*dir;
    }
    let amount=(1.-smoothstep(29.,45.,p.z))*min(0.71,occlusion*(3.45/16.));
    return vec4f(1.-amount,p.z,shaft);
}

fn visibility_at(pixel:vec2i,z:f32)->vec3f{
    let size=vec2i(textureDimensions(visibility));
    let centre=(vec2f(pixel)+0.5)/vec2f(textureDimensions(camera_z))*vec2f(size)-0.5;
    let q=vec2i(round(centre));
    var result=vec3f(0.);
    var total=0.;
    let falloff=1./(0.015+z*0.018);
    for(var i=0;i<9;i++){
        let coord=clamp(q+vec2i(i%3-1,i/3-1),vec2i(0),size-1);
        let sample_value=textureLoad(visibility,coord,0);
        let d=centre-vec2f(coord);
        let w=max(0.,1.-dot(d,d)*0.363)*max(0.,1.-abs(z-sample_value.y)*falloff);
        total+=w;
        result+=w*sample_value.xzw;
    }
    let ambient=(result.x+0.032)/(total+0.032);
    // Thin leaves can occupy an entire depth neighbourhood in the reduced
    // buffer while a full-resolution sample sees the sky through a gap.
    if total<0.08{
        let p=eye_point(pixel,vec2f(textureDimensions(camera_z)));
        return vec3f(ambient,sun_column(p,vec2f(pixel)+0.5));
    }
    return vec3f(ambient,result.yz/total);
}

fn highlight_at(uv:vec2f)->vec3f{
    let v=textureSampleLevel(hdr_texture,optics_sampler,uv,0.);
    let luminance=dot(v.rgb,vec3f(0.23,0.68,0.09));
    let peak=max(v.r,max(v.g,v.b));
    let intensity=0.6*luminance+0.4*peak;
    let contribution=smoothstep(0.75,1.86,intensity);
    let bloom=min(v.rgb,vec3f(7.5))*contribution;
    return bloom*select(0.,1.,v.a>=0.);
}
@fragment fn bright_pass(v:Screen)->@location(0) vec4f{
    let d=1./vec2f(textureDimensions(hdr_texture));
    let sum=highlight_at(v.uv+d)+highlight_at(v.uv-d)
        +highlight_at(v.uv+vec2f(d.x,-d.y))+highlight_at(v.uv+vec2f(-d.x,d.y));
    return vec4f(sum*0.25,1.);
}
fn blur(uv:vec2f,axis:vec2f)->vec4f{
    let step=axis/vec2f(textureDimensions(hdr_texture));
    var value=textureSampleLevel(hdr_texture,optics_sampler,uv,0.)*0.227027;
    value+=0.316216*(textureSampleLevel(hdr_texture,optics_sampler,uv+step*1.384615,0.)
        +textureSampleLevel(hdr_texture,optics_sampler,uv-step*1.384615,0.));
    value+=0.07027027*(textureSampleLevel(hdr_texture,optics_sampler,uv+step*3.230769,0.)
        +textureSampleLevel(hdr_texture,optics_sampler,uv-step*3.230769,0.));
    return value;
}
@fragment fn horizontal(v:Screen)->@location(0) vec4f{return blur(v.uv,vec2f(1.,0.));}
@fragment fn vertical(v:Screen)->@location(0) vec4f{return blur(v.uv,vec2f(0.,1.));}

@fragment fn composite(v:Screen)->@location(0) vec4f{
    let pixel=vec2i(v.p.xy);
    let colour=textureLoad(hdr_texture,pixel,0);
    if g.up.w==0.{return vec4f(colour.rgb,1.);}
    var light=vec3f(1.,0.,1.);
    if g.up.w!=3.{light=visibility_at(pixel,depth_at(pixel));}
    let visibility_factor=mix(1.,light.x,clamp(colour.a,0.,1.));
    if g.up.w==2.{return vec4f(vec3f(visibility_factor*visibility_factor),1.);}
    let shafts=sunbeam()*light.y;
    if g.up.w==4.{return vec4f(tone(shafts*6.),1.);}
    let small=textureSampleLevel(narrow_glow,optics_sampler,v.uv,0.).rgb;
    let wide=textureSampleLevel(wide_glow,optics_sampler,v.uv,0.).rgb;
    let radiance=(0.086*small+0.086*wide)*(1.+0.61*dusk()+1.3*night());
    if g.up.w==3.{return vec4f(tone(3.*radiance),1.);}
    if colour.a<0.{return vec4f(colour.rgb,1.);}
    let energy=dot(colour.rgb,vec3f(0.23,0.68,0.09));
    let obscured=1.-(1.-visibility_factor)*(1.-0.64*smoothstep(0.49,2.4,energy));
    let result=tone(colour.rgb*(obscured*light.z)+radiance+shafts);
    return vec4f(result,1.);
}
