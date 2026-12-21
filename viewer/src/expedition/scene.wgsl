struct Lamp{
    position:vec4f,
    tint:vec4f,
    disc:vec4f,
}
fn source_count(q:Lamp)->u32{return select(1u,4u,q.disc.w>0.);}
fn source_point(q:Lamp,j:u32)->vec3f{
    let x=select(-1.,1.,(j&1u)!=0u);
    let z=select(-1.,1.,(j&2u)!=0u);
    return q.position.xyz+vec3f(x,0.,z)*(q.disc.w*0.70710678);
}
struct Globals {
    eye:vec4f,
    right:vec4f,
    up:vec4f,
    forward:vec4f,
    focus:vec4f,
    sun:vec4f,
    lens:vec4f,
    frame:vec4f,
    style:vec4f,
    grid:vec4f,
    lamps:array<Lamp,24>,
    footprints:array<vec4f,12>,
}
@group(0) @binding(0) var<uniform> g:Globals;
@group(0) @binding(1) var shadows:texture_depth_2d;
@group(0) @binding(2) var shadow_sampler:sampler_comparison;

struct Vertex{
    @location(0) p:vec3f,
    @location(1) normal:vec3f,
    @location(2) colour:vec3f,
    @location(3) kind:f32,
}
struct Varying{
    @builtin(position) pos:vec4f,
    @location(0) p:vec3f,
    @location(1) n:vec3f,
    @location(2) colour:vec3f,
    @location(3) @interpolate(flat) kind:u32,
    @location(4) depth:f32,
    @location(5) spray:vec3f,
}
fn light_space(p:vec3f)->vec3f {
    let x=normalize(cross(g.sun.xyz,vec3f(0,1,0)));
    let y=cross(x,g.sun.xyz);
    let d=p-g.focus.xyz;
    return vec3f(dot(d,x)/26.,dot(d,y)/26.,0.5-dot(g.sun.xyz,d)/110.);
}
fn animated(v:Vertex)->vec3f {
    var p=v.p;
    if v.kind==4. || v.kind==11. || v.kind==15. {
        p+=wind_flex(p,g.focus.xyz)*0.074*clamp(p.y,0.,1.8);
    }else if v.kind>=32. && v.kind<33.{
        let u=2.*(v.kind-32.);
        let flow=wind_flex(p,g.focus.xyz);
        let billow=0.35+0.65*u;
        p+=vec3f(flow.x,abs(flow.y)*0.81,flow.z)*(u*billow*1.3);
    }
    return p;
}
@vertex fn shadow(v:Vertex)->@builtin(position) vec4f {
    if v.kind==27. {return vec4f(2.,2.,2.,1.);}
    return vec4f(light_space(animated(v)),1.);
}
@vertex fn scene(v:Vertex)->Varying {return project_vertex(v);}
@vertex fn page(@location(0) p:vec3f,@location(1) normal_kind:vec4i,@location(2) tint:vec4i)->Varying{
    let n=vec3f(normal_kind.xyz)/127.;
    let c=vec3f(tint.xyz)*(1./4096.);
    return project_vertex(Vertex(p,n,c,f32(normal_kind.w)));
}
fn project_vertex(v:Vertex)->Varying {
    return project_world(v,animated(v));
}
fn project_world(v:Vertex,world:vec3f)->Varying {
    var o:Varying;
    o.n=v.normal;
    o.colour=v.colour;
    o.kind=u32(v.kind);
    if o.kind==32u {o.kind=8u;}
    if o.kind==27u {o.kind=9u;}
    if o.kind==20u {
        o.pos=vec4f(v.p.xy,1.,1.);
        o.p=g.eye.xyz+g.forward.xyz*g.lens.x+g.right.xyz*v.p.x*g.lens.y+g.up.xyz*v.p.y;
        o.depth=g.lens.w;
    }else{
        o.p=world;
        if v.kind==27. {o.p+=vec3f(g.focus.x,0.,g.focus.z);}
        let d=o.p-g.eye.xyz;
        let z=dot(d,g.forward.xyz);
        let ndc_z=(z-g.lens.z)*g.lens.w/(g.lens.w-g.lens.z);
        o.pos=vec4f(dot(d,g.right.xyz)*g.lens.x/g.lens.y,dot(d,g.up.xyz)*g.lens.x,ndc_z,z);
        o.depth=z;
    }
    return o;
}

fn seed(v:vec2f)->f32 {
    let k=bitcast<vec2u>(vec2i(v));
    var z=k.x*1973u+k.y*9277u+26699u;
    z=(z^(z>>16u))*2246822519u;
    z=(z^(z>>13u))*3266489917u;
    return f32((z^(z>>16u))&0x00ffffffu)*(1./16777216.);
}
fn noise(p:vec2f)->f32{
    let i=floor(p);
    let f=fract(p);
    let t=f*f*(vec2f(3.)-2.*f);
    return mix(mix(seed(i),seed(i+vec2f(1,0)),t.x),mix(seed(i+vec2f(0,1)),seed(i+vec2f(1,1)),t.x),t.y);
}
fn octave(p:vec2f)->vec2f{
    return mat2x2f(1.64,1.23,-1.23,1.64)*p+vec2f(-1.4,2.3);
}
fn field(p:vec2f)->f32{
    let q=octave(p);
    let r=octave(q);
    let s=octave(r);
    return noise(p)*0.508+noise(q)*0.272+noise(r)*0.134+noise(s)*0.086;
}
fn rock_random(cell:vec4u)->vec4f{
    var h=(cell^(cell>>vec4u(16u)))*vec4u(0x7feb352du);
    h=(h^(h>>vec4u(15u)))*vec4u(0x846ca68bu);
    return vec4f(h>>vec4u(8u))*(1./16777216.);
}
fn mineral(p:vec3f)->f32{
    let cell=bitcast<vec3u>(vec3i(floor(p)));
    let q=fract(p);
    let t=q*q*(3.-2.*q);
    let idx=cell.x+cell.y*751u+cell.z*131071u;
    let corners=vec4u(idx)+vec4u(0u,751u,131071u,131822u);
    let u=mix(rock_random(corners),rock_random(corners+1u),vec4f(t.x));
    let v=mix(u.xz,u.yw,vec2f(t.y));
    return mix(v.x,v.y,t.z);
}
fn dusk()->f32{return select(0.,1.,g.style.x==1.);}
fn night()->f32{return select(0.,1.,g.style.x==2.);}
fn tint(a:vec3f,b:vec3f,c:vec3f)->vec3f{
    return mix(mix(a,b,dusk()),c,night());
}
fn sunbeam()->vec3f {
    return tint(vec3f(1.16,0.946,0.653),vec3f(1.84,0.645,0.237),vec3f(0.176,0.276,0.498));
}
fn horizon()->vec3f {
    return tint(vec3f(0.698,0.879,0.955),vec3f(1.247,0.501,0.339),vec3f(0.104,0.143,0.295));
}
fn tone(colour:vec3f)->vec3f{
    let c=max(colour,vec3f(0.));
    return clamp(c*(2.15*c+0.126)/(c*(2.02*c+0.97)+0.206),vec3f(0.),vec3f(1.));
}
fn surface_light(rgb:vec3f,coverage:f32)->vec4f{
    if g.up.w==0.{return vec4f(tone(rgb),1.);}
    return vec4f(clamp(rgb,vec3f(0.),vec3f(64.)),coverage);
}
fn sky(ray:vec3f)->vec3f{
    let sunny=max(0.,dot(ray,g.sun.xyz));
    let blue=tint(vec3f(0.028,0.278,0.807),vec3f(0.263,0.205,0.48),vec3f(0.016,0.043,0.145));
    let zenith=tint(vec3f(0.012,0.101,0.427),vec3f(0.043,0.065,0.242),vec3f(0.002,0.008,0.038));
    var sky_rgb=mix(horizon(),blue,smoothstep(-0.055,0.246,ray.y));
    sky_rgb=mix(sky_rgb,zenith,smoothstep(0.14,0.64,ray.y));
    sky_rgb+=sunbeam()*(0.027*pow(sunny,5.)+0.524*pow(sunny,56.)+1.18*pow(sunny,640.)+10.*smoothstep(0.9993,0.99946,sunny));
    if ray.y>0.008{
        let wind=g.frame.x*0.012;
        let uv=ray.xz/(ray.y+0.130);
        if g.style.y<0.5{
            let high=field(uv*vec2f(1.8,4.6)-vec2f(wind,0.));
            sky_rgb=mix(sky_rgb,horizon()+0.24,0.24*smoothstep(0.6,0.89,high));
        }
        let q=ray.xz/(0.56+ray.y)*vec2f(3.71,4.0)+vec2f(wind*0.91,0.13);
        let warp=vec2f(field(q*1.57),field(q*1.36+vec2f(3.1,1.7)))-0.5;
        let p=q+warp*0.49+vec2f(0.97,-0.42);
        let body=field(p);
        let wisp=field(p*6.+vec2f(wind,0.));
        let cumulus=body+0.203*wisp+0.024*noise(p*60.)-0.162*ray.y;
        let cover=smoothstep(0.551,0.642,cumulus)*smoothstep(0.011,0.084,ray.y);
        let light_dir=vec2f(g.sun.x,g.sun.z);
        let ridges=field(p+light_dir*0.095-ray.xz*0.031);
        let silver=0.74*(1.-smoothstep(0.574,0.698,cumulus));
        let lit=clamp(0.52+5.8*(body-ridges)+0.67*(wisp-0.51)+silver,0.,1.);
        let shadow=tint(vec3f(0.296,0.429,0.689),vec3f(0.308,0.142,0.269),vec3f(0.019,0.026,0.088));
        let puff=mix(shadow,horizon()*0.78+sunbeam()*0.921,lit);
        sky_rgb=mix(sky_rgb,puff+sunbeam()*pow(sunny,36.)*(1.13-cover),cover);
        if night()>0.{
            let stars=ray.xz/(0.32+ray.y)*241.;
            let luminance=seed(floor(stars));
            let r=length(fract(stars)-vec2f(0.5));
            sky_rgb+=vec3f(smoothstep(0.991,1.,luminance)*(1.-smoothstep(0.,0.27,r))*(1.-cover));
        }
    }
    return sky_rgb;
}

fn skylight_visibility(p:vec3f)->f32{
    if g.style.y>0.5{return 1.;}
    let shadow=p.xz+(10.-p.y)*g.sun.xz/max(g.sun.y,0.18);
    let w=shadow*0.049+vec2f(g.frame.x*0.024,0.043);
    let clouds=0.68*noise(w)+0.32*noise(octave(w));
    return 1.-0.34*smoothstep(0.47,0.76,clouds);
}
const POISSON=array<vec2f,12>(
    vec2f(-0.077,0.084),vec2f(0.348,-0.139),vec2f(-0.256,-0.408),
    vec2f(0.116,0.475),vec2f(-0.578,0.289),vec2f(0.301,-0.625),
    vec2f(0.646,0.294),vec2f(-0.853,-0.161),vec2f(-0.163,0.846),
    vec2f(-0.658,-0.757),vec2f(0.817,-0.477),vec2f(0.519,0.854)
);
fn shadow_at(p:vec3f,n:vec3f)->f32{
    let q=light_space(p+n*0.018);
    let edge=max(abs(q.x),abs(q.y));
    if edge>0.996 || q.z<0. || q.z>1. {return 1.;}
    let uv=q.xy*vec2f(0.5,-0.5)+0.5;
    let depth=q.z-0.00013;
    if g.style.y>0.5{return textureSampleCompareLevel(shadows,shadow_sampler,uv,depth);}
    let size=vec2f(textureDimensions(shadows));
    let x=normalize(cross(g.sun.xyz,vec3f(0,1,0)));
    let y=cross(x,g.sun.xyz);
    // Approximate the receiver plane in the fixed orthographic shadow volume.
    let facing=dot(g.sun.xyz,n);
    let slope=vec2f(dot(x,n),-dot(y,n))*(52./110.)*sign(facing)/max(abs(facing),0.22);
    var blockers=0.;
    var separation=0.;
    for(var i=0;i<8;i++){
        let o=POISSON[i]*7.;
        let pixel=clamp(floor(uv*size+o),vec2f(0.),size-1.);
        let gap=depth+dot(slope,(pixel+0.5)/size-uv)-textureLoad(shadows,vec2i(pixel),0);
        if gap>0.00074{
            separation+=gap;
            blockers+=1.;
        }
    }
    let distance_to_blocker=110.*separation/max(1.,blockers);
    let radius=clamp(1.01+distance_to_blocker*(0.89+0.35*dusk()),1.,5.2);
    var total=0.;
    for(var i=0;i<12;i++){
        let delta=POISSON[i]*radius/size;
        let compare=depth+clamp(dot(slope,delta),-0.0019,0.0019);
        total+=textureSampleCompareLevel(shadows,shadow_sampler,uv+delta,compare);
    }
    return mix(total/12.,1.,smoothstep(0.926,0.996,edge));
}
fn ambient_light(n:vec3f)->vec3f{
    let high=tint(vec3f(0.257,0.367,0.622),vec3f(0.371,0.254,0.471),vec3f(0.069,0.137,0.267));
    let ground=tint(vec3f(0.176,0.124,0.138),vec3f(0.245,0.123,0.086),vec3f(0.021,0.032,0.075));
    return mix(ground,high,0.56+0.44*n.y);
}
fn points(p:vec3f,n:vec3f,d:vec3f)->vec3f {
    var light=vec3f(0.);
    for(var i=0u;i<u32(g.style.z);i++){
        let q=g.lamps[i];
        let centre=q.position.xyz-p;
        let r=q.position.w;
        let limit=r+q.disc.w;
        if dot(centre,centre)>=limit*limit{continue;}
        let count=source_count(q);
        for(var j=0u;j<count;j++){
            let l=source_point(q,j)-p;
            let s=dot(l,l);
            if s>=r*r{continue;}
            let a=l*inverseSqrt(max(0.0001,s));
            let attenuation=pow(1.-s/(r*r),2.)/(0.65+s);
            let diffuse=0.13+0.87*max(0.,dot(a,n));
            let shine=0.23*pow(max(0.,dot(n,normalize(a-d))),24.);
            let energy=q.tint.w*attenuation*(diffuse+shine)*local_visibility(p,n,l);
            light+=q.tint.rgb*q.tint.rgb*(energy/f32(count));
        }
    }
    return light*(0.85+0.6*dusk()+1.3*night());
}
fn grounding(p:vec3f)->f32{
    var value=1.;
    for(var i=0u;i<u32(g.style.w);i++){
        let f=g.footprints[i];
        let v=(p-f.xyz)/f.w;
        value*=1.-0.685*max(0.,1.-dot(v,v)-abs(v.y)*3.);
    }
    return max(value,0.24);
}

fn weathering(p:vec3f)->vec2f{
    return p.xz+vec2f(p.y*0.384,p.y*0.924);
}

fn pavement(p:vec3f,t:vec2f,n:vec3f)->vec4f{
    let st=t*vec2f(0.77,1.085);
    let cell=st+vec2f(0.5*f32(i32(floor(st.y))&1),0.);
    let offset=floor(cell);
    let u=fract(cell);
    let grain=field(t*2.1);
    let pores=noise(t*93.);
    let wear=0.024*(noise(t*14.)-0.6)+0.09*max(0.,grain-0.56);
    let seam=min(u,1.-u);
    let edge=min(seam.x,seam.y);
    let w=clamp(length(p-g.eye.xyz)*0.00079,0.002,0.046);
    let gap=smoothstep(0.004+wear-w,0.013+wear+w,edge);
    let tile=0.71+0.3*seed(offset)+0.22*(grain-0.55)+0.12*(pores-0.45);
    let lichen=smoothstep(0.50,0.69,field(t*0.52)+0.1*noise(t*11.));
    let fill=mix(vec3f(0.34,0.29,0.28),vec3f(0.35,0.598,0.205),lichen);
    let shoulder=1.-smoothstep(0.004+wear,0.041+wear+w,edge);
    let bevel=select(vec2f(0.,sign(u.y-0.5)),vec2f(sign(u.x-0.5),0.),seam.x<seam.y);
    let shade=dot(bevel,g.sun.xz)*shoulder*gap*0.36;
    let patina=lichen*(0.173+shoulder*0.31)*smoothstep(4.,13.,length(p.xz));
    return vec4f(mix(mix(fill,vec3f(tile+shade),gap),vec3f(0.367,0.614,0.265),patina),gap);
}


fn fog_lit(p:vec3f,d:vec3f,dist:f32)->vec4f{
    let z=max(0.,dist-16.);
    let air=1.-exp(-z*(0.0047+0.000025*z));
    let low=exp(-max(0.,p.y+2.)*0.144);
    let scatter=mix(vec3f(0.104,0.353,0.566),horizon(),0.32+0.68*smoothstep(32.,164.,dist));
    let glow=pow(max(dot(d,g.sun.xyz),0.),9.);
    let fog=mix(scatter,horizon(),0.65*dusk()+0.89*night())+sunbeam()*glow*0.24;
    return vec4f(fog,clamp(air*(0.7+0.73*low),0.,0.983));
}

fn shade_scene(v:Varying)->vec4f{
    let d=normalize(v.p-g.eye.xyz);
    if g.frame.y==1. {
        let z=clamp((v.depth-g.frame.z)/g.frame.w,0.,1.);
        let a=mix(vec3f(0.006,0.025,0.09),vec3f(0.026,0.64,0.69),smoothstep(0.,0.68,z));
        let b=mix(a,vec3f(1.,0.93,0.59),smoothstep(0.60,1.,z));
        return vec4f(b*(0.86+0.14*smoothstep(0.,0.06,fract(v.depth))),1.);
    }
    let kind=v.kind;
    let reflective=kind==2u||kind==6u||kind==16u||kind==19u||kind==21u||kind==25u||kind==26u;
    if g.sun.w==2. && !reflective{return vec4f(0.,0.,0.,1.);}
    if kind==20u {
        if g.eye.w==2.||g.right.w>0.{return vec4f(0.,0.,0.,1.);}
        return surface_light(sky(d),0.);
    }
    if kind==5u && g.eye.w!=2. {return vec4f(v.colour*v.colour*1.23,select(1.,-1.,g.up.w!=0.));}
    let p=v.p;
    let dist=length(p-g.eye.xyz);
    let t=weathering(p);
    let sun=g.sun.xyz;
    var n=v.n*inverseSqrt(max(0.000001,dot(v.n,v.n)));
    let leaf=kind==4u||kind==11u||kind==15u;
    if (leaf||kind==23u||kind==21u) && dot(n,d)>0. {n=-n;}
    var albedo=v.colour*v.colour;
    var gloss=0.018;
    var shiny=12.;
    var occlusion=1.;
    if kind==28u{
        let f=mineral(p*73.);
        let h=mineral(p*156.);
        let pile=mineral(p*26.);
        let detail=1.-smoothstep(3.,12.,dist);
        let grit=f*0.40+h*0.37+pile*0.23;
        let flecks=smoothstep(0.49,0.76,grit);
        albedo*=mix(vec3f(0.9),vec3f(0.28+grit*0.92)+flecks*vec3f(0.81,0.56,0.24),detail);
        n=normalize(n+(vec3f(f,h,pile)-0.5)*0.76*detail);
        occlusion*=0.92;
    }
    if kind==0u || kind==14u {
        let flow=vec2f(t.x*0.87+t.y*0.44,p.y*1.93+p.x*0.33-p.z*0.26);
        var grain=field(flow*0.98);
        var flakes=noise(t*24.);
        if kind==14u{
            grain=0.71*mineral(p*1.54)+0.29*mineral(p*4.6);
            flakes=mineral(p*28.);
        }
        albedo*=0.61+grain*0.61+flakes*0.16;
        if kind==14u{
            let shelf=smoothstep(0.23,0.76,n.y+0.92*grain-0.56);
            let stripe=abs(fract(p.y*0.36+mineral(p*0.34)*0.71)-0.50);
            let crevices=mineral(p*vec3f(2.37,0.68,2.41)+0.56*grain);
            albedo*=0.53+0.28*smoothstep(0.013,0.079,stripe)+0.39*smoothstep(0.36,0.72,crevices);
            let weather=mineral(p*0.76)+grain*0.091;
            let pores=mix(0.5,mineral(p*102.),1.-smoothstep(4.,19.,dist));
            let lichen=mineral(p*7.45+grain);
            let fibres=lichen*0.58+pores*0.17+flakes*0.25;
            let flecks=smoothstep(0.31,0.59,fibres+0.52*weather-0.24);
            let moss=max(shelf*(0.29+0.71*flecks),0.85*smoothstep(0.69,0.91,weather+0.36*fibres));
            let velvet=mix(vec3f(0.025,0.082,0.034),vec3f(0.214,0.348,0.053),smoothstep(0.34,0.74,fibres));
            albedo=mix(albedo,velvet,moss*0.94)*(0.65+0.57*fibres);
            n=normalize(n+(vec3f(lichen,flakes,pores)-0.5)*0.39*moss);
        }
        occlusion*=mix(0.45,1.,smoothstep(-8.,0.5,p.y));
    }
    if kind==9u{
        let folds=vec2f(p.x*0.35+p.z*0.185,p.y*0.17+p.z*0.12);
        let grain=field(folds);
        let ridges=abs(fract(1.73*grain+noise(t*0.18)*0.28)-0.5);
        albedo*=0.58+0.52*grain+0.23*smoothstep(0.011,0.109,ridges);
        let rock=vec3f(0.105,0.165,0.218)*(0.63+grain*0.77);
        let frost=smoothstep(0.36,0.97,n.y+grain*0.68+noise(folds*3.18)*0.11);
        albedo=mix(rock*0.61,albedo,frost);
        n=normalize(n+vec3f(grain-0.52,0.,noise(folds*2.14+grain)-0.5)*0.80);
    }
    if kind==1u {
        let field_value=field(t*0.68);
        let splotch=smoothstep(0.22,0.77,field_value);
        albedo=mix(albedo*vec3f(0.28,0.52,0.54),albedo*vec3f(1.39,1.13,0.64),splotch);
        albedo*=0.78+0.29*noise(t*17.)+0.18*noise(t*46.);
    }
    if kind==7u||kind==12u {
        let flow=vec2f((p.x+p.z)*4.3+p.y*0.32,p.y*0.73+p.z*0.4);
        let fibre=noise(flow*6.+field(flow));
        albedo*=0.56+0.41*noise(flow)+0.34*fibre;
        if kind==12u{albedo=mix(albedo,vec3f(0.106,0.191,0.06),0.53*smoothstep(0.51,0.80,field(flow*0.24)));}
    }
    if kind==10u {
        let patina=pavement(p,t,n);
        albedo*=patina.rgb;
        occlusion*=0.75+0.25*patina.w;
        let grit=vec3f(noise(t*8.7)-0.5,0.,noise(t*7.4+20.)-0.5);
        n=normalize(n+grit*0.069);
        gloss=0.024+0.13*smoothstep(0.49,0.74,field(t*0.25)+0.073*noise(t*2.9));
        shiny=38.;
    }
    if kind==6u||kind==16u {
        albedo*=0.84+noise(t*89.)*0.27;
        gloss=0.994;
        shiny=58.;
    }
    if kind==8u{
        let jacquard=abs(sin((t.x+t.y)*216.))*abs(sin((t.x-t.y)*203.));
        albedo*=0.93+0.139*jacquard;
    }
    if kind==19u||kind==21u{
        gloss=select(0.58,1.34,kind==21u);
        shiny=select(72.,124.,kind==21u);
    }
    if kind==22u{
        gloss=0.14;
        shiny=31.;
    }
    let NdotL=dot(sun,n);
    let NdotV=clamp(dot(n,-d),0.,1.);
    let specular=pow(max(dot(normalize(sun-d),n),0.),shiny);
    let rim=pow(1.-NdotV,3.);
    let shadow=shadow_at(p,n)*skylight_visibility(p);
    let key=sunbeam()*max(0.,NdotL)*shadow;
    var ambient=ambient_light(n);
    if leaf{
        let translucency=0.21+0.71*max(0.,-NdotL);
        ambient+=sunbeam()*shadow*translucency;
        ambient+=vec3f(0.014,0.027,0.015);
        if kind==11u{albedo*=0.88+0.22*noise(t*7.);}
    }
    if n.y>0.34 && !leaf && dist<39.{
        occlusion*=grounding(p);
    }
    var lamps=vec3f(0.);
    if dist<55. {lamps=points(p,n,d);}
    var indirect=vec4f(0.);
    if g.eye.w>0. && kind!=5u && kind!=3u{
        indirect=bounce(p,n);
        ambient*=1.-0.71*indirect.w;
    }
    let reflected=albedo*indirect.rgb;
    if g.eye.w==2.{return vec4f(tone(reflected*3.6),1.);}
    if g.right.w>0.{return vec4f(tone(reflected+albedo*lamps),1.);}
    var col=(albedo*(ambient+lamps+key)+reflected)*occlusion;
    let conductor=select(vec3f(1.),mix(albedo,vec3f(1.),0.36),kind==6u||kind==16u);
    col+=sunbeam()*specular*gloss*shadow*conductor;
    col+=(ambient*0.114+sunbeam()*shadow*max(0.,dot(sun,d)*0.55))*rim;
    if kind==8u||kind==23u {col+=albedo*ambient*rim*1.14;}
    let coverage=select(0.,1.-smoothstep(35.,72.,dist),g.sun.w>0.);
    var specular_view=vec3f(0.);
    if reflective && kind!=2u && coverage>0.{
        var roughness=select(0.19,0.27,kind==19u);
        if kind==21u{roughness=0.11;}
        if kind==25u{roughness=0.028;}
        if kind==26u{roughness=0.44;}
        let ray=reflect(d,n);
        specular_view=reflection(p,n,ray,roughness)*coverage;
        let strength=select(0.18,0.094,kind==19u);
        let fresnel=select(strength,0.34,kind==21u)+0.39*rim;
        if kind==25u||kind==26u{
            col=mix(col,specular_view,0.94);
        }else{
            col=col*(1.-strength*coverage*0.46)+specular_view*conductor*fresnel;
        }
    }
    if kind==19u||kind==21u{
        let env=reflect(d,n);
        let line=smoothstep(0.03,0.19,env.y);
        let shine=select(0.036,0.20,kind==21u);
        col+=mix(vec3f(0.14,0.09,0.05),horizon(),line)*(shine+0.34*rim)*(1.-coverage);
        col+=albedo*rim*ambient*1.6;
    }
    if kind==2u {
        let uv=p.xz;
        let now=g.frame.x;
        let scale=mix(1.,0.25,smoothstep(25.,92.,dist));
        let r=uv*scale;
        let wave=field(r*vec2f(0.22,1.)) + 0.63*noise(r*vec2f(0.63,2.8)+vec2f(0.,0.48*now));
        let flow=0.22*sin(r.x*0.64+now)+0.10*sin(r.y*1.18-now);
        let normal=normalize(vec3f(0.088*flow,1.,0.135*(wave-0.85)));
        let glint=pow(max(dot(reflect(d,normal),sun),0.),123.);
        let base=mix(vec3f(0.012,0.126,0.199),vec3f(0.029,0.483,0.494),field(uv*0.11));
        let reflected_sky=horizon()*(0.39+0.35*wave);
        col=mix(base*(key+ambient),reflected_sky,pow(1.-NdotV,2.))+sunbeam()*(glint*1.94+0.58*smoothstep(1.28,1.47,wave));
        if coverage>0. {
            let light=reflection(p,normal,reflect(d,normal),0.092);
            let fresnel=0.18+0.79*pow(1.-saturate(dot(normal,-d)),3.);
            let water=mix(base*(0.63*key+ambient),light,fresnel)+sunbeam()*glint*0.71;
            specular_view=light*coverage;
            col=mix(col,water,coverage);
        }
    }
    if g.sun.w==2.{return vec4f(tone(specular_view),1.);}
    if kind==13u{
        let u=v.colour.x;
        let vdrop=v.colour.z;
        let scroll=g.frame.x*1.47;
        let w=u+0.033*noise(vec2f(1.47*u,vdrop*6.2-scroll));
        let channel=vec2f(w*4.16,vdrop*3.7-scroll);
        let jet=field(channel)+0.29*noise(channel*vec2f(5.11,1.83));
        let veins=pow(abs(sin(w*27.+noise(channel*2.)*3.9)),7.);
        let rim_foam=smoothstep(0.72,1.,v.colour.y);
        let pool=smoothstep(0.71,0.99,vdrop+jet*0.08);
        let foam=max(0.87*pool,clamp(smoothstep(0.58,0.89,jet)+0.19*veins+0.41*rim_foam,0.,1.));
        let river=mix(vec3f(0.016,0.198,0.259),vec3f(0.081,0.585,0.772),0.34+0.56*jet);
        col=mix(river,vec3f(1.21,1.39,1.44),foam)*(ambient+sunbeam()*0.54);
        col+=0.19*sunbeam()*veins;
    }
    if kind==17u{
        col=mix(vec3f(0.218,0.711,0.791),vec3f(1.21),field(p.xz*4.+g.frame.x))*(ambient+sunbeam()*0.73);
    }
    if kind==18u{col=albedo*(0.48+1.93*dusk()+3.6*night());}
    if kind==3u{col=albedo*(1.51+0.87*rim+night());}
    var haze=fog_lit(p,d,dist);
    if kind==9u{
        let high=smoothstep(-5.,23.,p.y);
        haze.w*=0.86-0.36*high;
        haze=vec4f(mix(haze.xyz,horizon()*vec3f(0.61,0.76,0.83),0.55*high),haze.w);
    }
    if p.y<1.35 && dist>22. && g.style.y<0.5{
        let w=vec2f(p.x+p.z*0.6,p.y*2.6+p.z*0.15);
        let fog=field(w*0.11+vec2f(g.frame.x*0.021,0.));
        haze.w+=smoothstep(-1.35,8.5,-p.y)*smoothstep(22.,64.,dist)*(1.-haze.w)*(0.219+0.724*fog);
    }
    col=mix(col,haze.xyz,haze.w);
    if g.frame.y==2. {
        let grey=dot(col,vec3f(0.24,0.64,0.12));
        col=mix(col,grey*vec3f(0.62,0.86,1.0),0.7)*0.76;
    }
    let receives=select(select(1.,0.32,leaf),0.,kind==3u||kind==18u);
    return surface_light(col,receives);
}
@fragment fn colour(v:Varying)->@location(0) vec4f{
    return shade_scene(v);
}
fn cutaway(v:Varying){
    if v.kind!=20u && v.kind!=5u && g.frame.y!=1.{
        let sight=g.focus.xyz+vec3f(0.,0.484,0.)-g.eye.xyz;
        let span=length(sight);
        let t=v.depth/max(0.01,span);
        let gap=span-v.depth;
        if gap>0.53{
            let off=length(v.p-(g.eye.xyz+sight*t));
            let radius=0.36+0.29*t;
            let screen=1.-smoothstep(radius*0.69,radius*1.35,off);
            let near_eye=1.-smoothstep(0.38,1.1,v.depth);
            let fade=max(screen,near_eye)*smoothstep(0.53,0.82,gap);
            let noise_value=fract(52.982*fract(dot(floor(v.pos.xy),vec2f(0.06711,0.00584))));
            if fade>noise_value{discard;}
        }
    }
}
@fragment fn follow(v:Varying)->@location(0) vec4f{
    cutaway(v);
    return shade_scene(v);
}
struct HudOut{
    @builtin(position) pos:vec4f,
    @location(0) colour:vec4f,
}
@vertex fn hud(@location(0) p:vec2f,@location(1) c:vec4f)->HudOut{
    var o:HudOut;
    o.pos=vec4f(p,0.,1.);
    o.colour=vec4f(c.rgb*c.rgb,c.a);
    return o;
}
@fragment fn overlay(v:HudOut)->@location(0) vec4f{return v.colour;}
