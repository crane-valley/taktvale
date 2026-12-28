@group(1) @binding(0) var base_map:texture_2d_array<f32>;
@group(1) @binding(1) var normals:texture_2d_array<f32>;
@group(1) @binding(2) var packed_map:texture_2d_array<f32>;
@group(1) @binding(3) var<uniform> flags:vec4f;

struct Vertex{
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
struct Surface{
    @builtin(position) screen:vec4f,
    @location(0) p:vec3f,
    @location(1) normal:vec3f,
    @location(2) tangent:vec4f,
    @location(3) uv:vec2f,
    @location(4) extra:vec3f,
    @location(5) @interpolate(flat) style:vec4f,
    @location(6) local:vec3f,
    @location(7) motion:vec2f,
}
fn posed(v:Vertex, field:texture_3d<f32>, origin:vec3f, t:f32)->vec3f{
    let kind=u32(v.style.w);
    let m=mat3x3f(v.x.xyz,v.y.xyz,v.z.xyz);
    let centre=vec3f(v.x.w,v.y.w,v.z.w);
    let rel=m*v.position;
    var p=centre+rel;
    if g.frame.y<3. && kind>=2u && kind<=8u{
        let root=bend_at(field,centre+vec3f(0.,2.,0.),origin);
        let h=max(0.,rel.y);
        if kind<=4u{
            let pivot=m*(v.hinge.xyz*31.999);
            let phase=dot(pivot+centre,vec3f(0.84,0.39,1.61));
            let branch=bend_at(field,centre+pivot,origin);
            let height=clamp(h*0.085,0.,1.);
            let stem=root*h*(0.009+height*0.016);
            let w=v.hinge.w*(0.069+0.023*sin(phase+t*4.1));
            let fork=branch*(w+length(rel.xz)*0.021*smoothstep(0.,1.,h));
            p+=stem+fork;
            if kind>=3u && dot(v.hinge.xyz,v.hinge.xyz)<0.0000001{
                let spread=length(rel.xz)*smoothstep(0.,0.39,h);
                let wave=sin(t*4.9+phase+dot(rel,vec3f(3.8,6.2,4.9)));
                p+=branch*spread*(0.047+0.027*wave);
            }
        }else{
            let factor=select(0.19,0.38,kind==6u);
            let flutter=0.85+0.15*sin(7.*t+dot(p,vec3f(6.4,0.,11.)));
            p+=root*(h*factor*flutter);
        }
    }else if g.frame.y<3. && kind==11u{
        let v0=bend_at(field,p,origin);
        p+=v0*(0.058*v.hinge.x);
    }
    return p;
}
fn base_model(v:Vertex)->Surface{
    let m=mat3x3f(v.x.xyz,v.y.xyz,v.z.xyz);
    let p=posed(v,world_wind,g.focus.xyz,g.frame.x);
    var clip:vec4f;
    if g.frame.y>=3.{
        let face=u32(g.frame.y)-3u;
        let source=select(g.fire.xyz,g.lantern.xyz,face>=6u);
        clip=point_clip(p-source,face%6u);
    }else if g.frame.y>0.{
        clip=vec4f(projection(p,u32(g.frame.y)-1u),1.);
    }else{
        let d=p-g.eye.xyz;
        let z=dot(d,g.forward.xyz);
        clip=vec4f(dot(d,g.right.xyz)*g.lens.x/g.lens.y,dot(d,g.up.xyz)*g.lens.x,
            (z-g.lens.z)*g.lens.w/(g.lens.w-g.lens.z),z);
    }
    let n=safe_dir(m*v.normal.xyz);
    return Surface(clip,p,n,vec4f(safe_dir(m*v.tangent.xyz),v.normal.w),v.uv,v.hinge.xyz,v.style,v.position,vec2f(0.));
}
@vertex fn model(v:Vertex)->Surface{return base_model(v);}
@fragment fn occlude(v:Surface){
    if flags.x>0. && textureSample(base_map,tile,v.uv,0).a<0.48{discard;}
}

struct Material{
    base:vec4f,
    bump:vec2f,
    info:vec4f,
}
fn sample_layer(uv:vec2f,index:i32)->Material{
    let c=textureSample(base_map,tile,uv,index);
    let xy=textureSample(normals,tile,uv,index).xy*2.-1.;
    let a=textureSample(packed_map,tile,uv,index);
    return Material(c,xy,a);
}
fn layer(a:Material,b:Material,w:f32)->Material{
    return Material(mix(a.base,b.base,w),mix(a.bump,b.bump,w),mix(a.info,b.info,w));
}
fn soil(v:Surface)->Material{
    let p=v.p;
    let ground=v.extra;
    let uv=p.xz;
    let twist=vec2f(noise(uv*0.84),noise(uv*1.3+39.));
    let s=uv*0.475+0.045*twist;
    let moss_layer=sample_layer(s,1);
    let path=sample_layer(mat2x2f(0.78,0.625,-0.625,0.78)*s,0);
    let gravel=sample_layer(uv*0.414,2);
    let rock=sample_layer(uv*0.343,3);
    let w=smoothstep(0.064,0.96,ground.x*0.92+(twist.x-0.53)*0.43+(path.info.w-moss_layer.info.w)*0.86);
    var mat=layer(moss_layer,path,w);
    let moss=smoothstep(0.36,0.74,ground.y+twist.y*0.24-0.07)*(1.-w)*(1.-smoothstep(0.21,0.81,ground.x))*clamp(g.sky.w,0.,1.4);
    let patches=mix(vec3f(0.79,0.74,0.7),vec3f(0.56,1.23,0.48),min(1.,moss*1.44));
    mat.base=vec4f(mat.base.rgb*patches*(0.76+0.4*twist.x),1.);
    let mix_rock=smoothstep(0.165,0.53,1.-v.normal.y+(twist.x-0.42)*0.28+0.24*(rock.info.w-mat.info.w));
    mat=layer(mat,rock,mix_rock);
    let stones=1.-smoothstep(0.03,0.74,ground.z+0.14*(twist.y-0.5)+0.24*(mat.info.w-gravel.info.w));
    return layer(mat,gravel,stones);
}
fn specular(n:vec3f,v:vec3f,l:vec3f,rough:f32,f0:vec3f)->vec3f{
    let h=safe_dir(v+l);
    let nv=max(0.025,dot(n,v));
    let nl=max(0.,dot(n,l));
    let nh=max(0.,dot(n,h));
    let a=rough*rough;
    let a2=a*a;
    let den=nh*nh*(a2-1.)+1.;
    let d=a2/(pi*den*den);
    let k=(rough+1.)*(rough+1.)*0.125;
    let geom=0.25*nl/max(0.0001,(nl*(1.-k)+k)*(nv*(1.-k)+k));
    return d*geom*mix(f0,vec3f(1.),pow(max(0.,1.-dot(h,v)),5.));
}
fn lamp(p:vec3f,n:vec3f,at:vec4f,energy:vec3f,slot:u32)->vec3f{
    let delta=at.xyz-p;
    let a=max(0.06,dot(delta,delta));
    if a>=29.||at.w==0.{return vec3f(0.);}
    let w=max(0.,dot(n,delta*inverseSqrt(a)))*0.82+0.18;
    return energy*at.w*(w/(a+0.075))*(1.-smoothstep(4.,29.,a))*point_shadow(-delta,n,slot);
}
@fragment fn shade(v:Surface)->@location(0) vec4f{
    if u32(v.style.w)==0u {return shade_surface(v,0u,soil(v));}
    return shade_surface(v,u32(v.style.w),sample_layer(v.uv,0));
}
@fragment fn shade_ground(v:Surface)->@location(0) vec4f{
    return shade_surface(v,0u,soil(v));
}
@fragment fn shade_prop(v:Surface)->@location(0) vec4f{
    return shade_surface(v,u32(v.style.w),sample_layer(v.uv,0));
}
@fragment fn shade_plant(v:Surface)->@location(0) vec4f{
    let kind=clamp(u32(v.style.w),2u,8u);
    return shade_surface(v,kind,sample_layer(v.uv,0));
}
fn shade_surface(v:Surface,kind:u32,mat:Material)->vec4f{
    let p=v.p;
    let V=safe_dir(g.eye.xyz-p);
    var alpha=1.;
    if flags.x>0.{
        alpha=smoothstep(0.24,0.72,mat.base.a);
        if alpha<0.06||(g.forward.w>0. && alpha<0.48){discard;}
    }
    let transition=fract(v.style.w);
    if transition>0.{
        let pixel=noise_hash(v.screen.xy);
        let fade_in=transition>=0.5;
        let cut=4.*select(transition,transition-0.5,fade_in);
        if (pixel<cut)!=fade_in{discard;}
    }
    if g.forward.w>0. && p.y< -0.01{discard;}
    let sky_uv=p.xz/51.2+0.5;
    let shade_mask=textureSample(foot,edge,sky_uv).rg;
    let margin=1.-smoothstep(21.,25.4,max(abs(p.x),abs(p.z)));
    let cavity=mix(vec2f(1.),shade_mask,margin);
    var base=mat.base.rgb*v.style.rgb;
    var N=safe_dir(v.normal);
    let T=safe_dir(v.tangent.xyz-N*dot(v.tangent.xyz,N));
    let B=cross(N,T)*v.tangent.w;
    let d=mat.bump;
    let strength=select(0.87,1.12,kind==0u);
    let z=sqrt(max(0.08,1.-dot(d,d)));
    N=safe_dir(N*z+strength*(T*d.x-B*d.y));
    if dot(N,V)<0. && (kind==11u||flags.x>0.){N=-N;}
    let needles=flags.z>0.||flags.y>0.;
    let leaf=needles||((kind>=5u)&&(kind<=8u));
    let facing=N;
    if leaf{
        let wrap=select(0.34,0.7,flags.y>0.);
        N=safe_dir(mix(N,vec3f(0.,1.,0.),wrap));
        base*=select(vec3f(0.76,0.91,0.63),vec3f(0.79,1.04,0.71),kind>=5u);
    }
    let wet=(1.-smoothstep(-0.06,0.16,p.y))*(0.67+0.33*noise(p.xz*11.));
    let rough=select(clamp(mat.info.y*(1.-0.48*wet),select(0.2,0.5,leaf),1.),0.97,kind==11u);
    let metallic=clamp(mat.info.z,0.,1.);
    let ao=mix(0.32,1.,mat.info.x);
    let incoming=g.sun.xyz;
    var visible=1.;
    if g.optics.z==0.{visible=sun_visible(p,N);}
    let grazing=clamp(dot(incoming,N),0.,1.);
    let height=select(0.,v.local.y,kind>=2u&&kind<=8u);
    if kind==12u{
        let patchy=noise(p.xz*2.15)*0.58+0.25*noise(p.xz*8.74)+0.17*noise(p.xy*26.5);
        let wet_moss=smoothstep(0.29,0.73,patchy+v.normal.y*0.23-0.093)*smoothstep(0.01,0.19,p.y);
        let velvet=vec3f(0.42,1.,0.135)*(0.36+0.58*noise(p.zy*55.));
        base=mix(base,velvet*(0.027+0.92*luma(base)),min(0.94,wet_moss*g.sky.w));
    }
    if flags.w>0.{
        let streak=noise(p.xz*4.7+0.4*p.y);
        let moss=(1.-smoothstep(0.03,0.72,height))*streak*streak*g.sky.w;
        base=mix(base,base*vec3f(0.48,1.49,0.39),clamp(moss,0.,0.9));
    }
    if kind==11u{
        let border=smoothstep(0.001,0.014,min(v.uv.x,min(v.uv.y,1.-v.uv.y)));
        base*=0.41+0.59*border;
        let seams=abs(fract(v.uv*vec2f(3.,2.)+0.5)-0.5);
        base*=0.7+0.3*smoothstep(0.001,0.015,min(seams.x,seams.y));
    }
    if kind==14u||kind==15u{
        let edge_dist=abs(v.uv.y-0.5);
        let stripe=abs(edge_dist-select(0.33,0.29,kind==15u));
        let accent=1.-smoothstep(0.014,0.02,stripe);
        let piping=1.-smoothstep(0.003,0.007,abs(stripe-0.034));
        let contrast=select(vec3f(0.47,0.27,0.124),vec3f(0.032,0.112,0.098),kind==15u);
        base=mix(base,contrast,0.66*max(accent,piping));
        base*=0.86+0.14*smoothstep(0.,0.062,edge_dist);
    }
    if kind>=14u && kind<=16u{
        let contact=1.-smoothstep(0.19,0.45,abs(v.local.x)-0.13);
        base*=0.72+0.28*contact;
        if kind==16u{base*=0.39+0.61*smoothstep(0.88,1.2,v.local.z);}
    }
    let hot=1.-smoothstep(0.12,0.39,distance(p.xz,g.fire.xz));
    if kind==10u{base*=mix(vec3f(0.71,0.61,0.54),vec3f(0.081,0.059,0.036),hot);}
    base*=1.-0.4*wet;
    let f0=mix(vec3f(0.028),base,metallic);
    let contact=select(1.,max(0.125,cavity.y),kind==0u);
    let canopy=mix(cavity.x,1.,smoothstep(1.,12.,p.y));
    let sky_light=sky_diffuse(N)*(0.32+0.91*canopy);
    var reflected=vec3f(0.013,0.017,0.009)*(1.-N.y*0.8)*g.light.x;
    if g.frame.w>0.{
        let floor_bounce=floor_light(p,N,sky_uv)*margin;
        if g.frame.w==2.{return vec4f(floor_bounce,alpha);}
        reflected+=floor_bounce;
    }
    let diffuse=base*(1.-metallic);
    var indirect=diffuse*(sky_light+reflected)*ao*contact;
    // Wrapping the diffuse normal up can turn an entire crown away from
    // the viewer and drive its grazing reflection to the maximum.
    let spec_n=select(N,facing,needles);
    let refl=reflect(-V,spec_n);
    // A cutout represents a bundle of needles. Limit its grazing peak
    // with roughness while preserving reflectance at normal incidence.
    let nv=mix(dot(V,spec_n),1.,select(0.,0.35*rough*rough,needles));
    let fresnel=f0+(1.-f0)*pow(clamp(1.-nv,0.,1.),5.)*(1.-rough*0.61);
    let gloss=environment_at(refl,rough*7.8);
    let env_reflection=min(gloss,vec3f(2.))*fresnel*(1.-rough*0.83)*canopy*ao*contact;
    if g.frame.w==1. && g.sy.w>0.{indirect+=env_reflection;}
    if g.sy.w==2. && g.forward.w==0.{return vec4f(env_reflection,alpha);}
    var lambert=grazing/pi;
    if kind==12u{lambert*=1.-wet*0.15;}
    if kind==11u{lambert+=0.044;}
    if leaf{
        let back=max(0.,dot(-N,incoming));
        let glow=pow(max(0.,dot(-V,incoming)),3.);
        lambert+=g.light.w*(0.061+back*0.4+glow*0.67);
        indirect+=diffuse*g.light.x*0.031;
    }
    var direct=(diffuse*lambert+specular(spec_n,V,incoming,rough,f0))*sunlight()*visible;
    direct*=mix(0.5,1.,mat.info.x);
    let hearth=lamp(p,N,g.fire,vec3f(1.68,0.44,0.063),0u);
    let flame=lamp(p,N,g.lantern,vec3f(0.51,0.216,0.056),1u);
    var lit=(hearth+flame)*diffuse*ao;
    if kind==9u{
        let rim=abs(dot(N,V));
        let y=(p.y-g.lantern.y)*20.;
        let flare=exp(-3.5*y*y)*smoothstep(0.12,0.92,rim);
        let wick=0.94+0.067*sin(g.frame.x*8.47);
        let edge_glow=vec3f(2.81,0.61,0.053)*(0.34+0.65*rim);
        lit+=(edge_glow+vec3f(7.2,3.4,0.96)*flare*wick)*g.lantern.w;
    }
    if kind==0u{
        let ash=1.-smoothstep(0.39,0.65,distance(p.xz,g.fire.xz));
        lit*=1.-ash*0.9;
        indirect*=1.-ash*0.9;
        direct*=1.-ash*0.9;
    }
    if kind==13u{
        let coal=smoothstep(0.34,0.7,noise(p.zx*75.)+0.13*sin(g.frame.x*3.4+p.x*18.));
        lit+=vec3f(2.4,0.091,0.002)*coal*hot*g.fire.w;
    }
    if kind==10u{
        let cracks=noise(v.uv*48.)*0.43+0.36*noise(v.uv*82.)+0.21*noise(p.xz*59.);
        let ember=smoothstep(0.47,0.66,cracks+0.045*sin(g.frame.x*2.+dot(p,vec3f(27.,9.,18.))));
        lit+=vec3f(2.8,0.17,0.002)*(0.016+ember*ember)*hot*hot*g.fire.w;
    }
    let fog=mist(p,-V);
    let c=direct+indirect+lit;
    return vec4f(mix(c,fog.rgb,fog.a),alpha);
}
