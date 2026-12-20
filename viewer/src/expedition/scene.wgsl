struct Globals {
    eye:vec4f,
    right:vec4f,
    up:vec4f,
    forward:vec4f,
    focus:vec4f,
    sun:vec4f,
    lens:vec4f,
    frame:vec4f,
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
}
fn light_space(p:vec3f)->vec3f {
    let x=normalize(cross(g.sun.xyz,vec3f(0,1,0)));
    let y=cross(x,g.sun.xyz);
    let d=p-g.focus.xyz;
    return vec3f(dot(d,x)/26.,dot(d,y)/26.,0.5-dot(g.sun.xyz,d)/110.);
}
fn animated(v:Vertex)->vec3f {
    var p=v.p;
    if v.kind==4. {
        p.x+=0.048*sin(g.frame.x*1.9+p.z*0.56+p.x*0.3)*clamp(p.y+0.05,0.,2.);
    }
    return p;
}
@vertex fn shadow(v:Vertex)->@builtin(position) vec4f {
    return vec4f(light_space(animated(v)),1.);
}
@vertex fn scene(v:Vertex)->Varying {
    var o:Varying;
    o.n=v.normal;
    o.colour=v.colour;
    o.kind=u32(v.kind);
    if o.kind==20u {
        o.pos=vec4f(v.p.xy,0.999999,1.);
        o.p=g.eye.xyz+g.forward.xyz*g.lens.x+g.right.xyz*v.p.x*g.lens.y+g.up.xyz*v.p.y;
        o.depth=g.lens.w;
    }else{
        o.p=animated(v);
        let d=o.p-g.eye.xyz;
        let z=dot(d,g.forward.xyz);
        let ndc_z=(z-g.lens.z)*g.lens.w/(g.lens.w-g.lens.z);
        o.pos=vec4f(dot(d,g.right.xyz)*g.lens.x/g.lens.y,dot(d,g.up.xyz)*g.lens.x,ndc_z,z);
        o.depth=z;
    }
    return o;
}
fn hash(p:vec2f)->f32{
    var v=fract(vec3f(p.x,p.y,p.x)*vec3f(0.1031,0.1030,0.0973));
    v+=vec3f(dot(v,v.yzx+vec3f(33.33)));
    return fract((v.x+v.y)*v.z);
}
fn noise(p:vec2f)->f32{
    let i=floor(p);
    let f=fract(p);
    let t=f*f*(vec2f(3.)-2.*f);
    return mix(mix(hash(i),hash(i+vec2f(1,0)),t.x),mix(hash(i+vec2f(0,1)),hash(i+vec2f(1,1)),t.x),t.y);
}
fn sky(ray:vec3f)->vec3f {
    let warm=vec3f(1.0,0.86,0.648);
    let high=vec3f(0.052,0.303,0.553);
    var col=mix(warm,high,smoothstep(-0.07,0.53,ray.y));
    let spot=max(0.,dot(ray,normalize(vec3f(-0.18,0.15,-0.97))));
    col+=vec3f(1.,0.62,0.17)*(pow(spot,18.)*0.55+pow(spot,230.)*0.65+smoothstep(0.998,0.99835,spot));
    return col;
}
fn lighting(p:vec3f,n:vec3f)->f32{
    let q=light_space(p+n*0.022);
    if abs(q.x)>0.997 || abs(q.y)>0.997 || q.z<0. || q.z>1. {return 1.;}
    let uv=q.xy*vec2f(0.5,-0.5)+0.5;
    let depth=q.z-0.00018;
    let delta=0.58/2048.;
    var total=0.;
    for(var i=0;i<4;i++){
        let dir=vec2f(f32(i&1),f32(i>>1))*2.-vec2f(1.);
        total+=textureSampleCompareLevel(shadows,shadow_sampler,uv+dir*delta,depth);
    }
    return total*0.25;
}

@fragment fn colour(v:Varying)->@location(0) vec4f{
    let d=normalize(v.p-g.eye.xyz);
    if g.frame.y==1. {
        let z=clamp((v.depth-g.frame.z)/g.frame.w,0.,1.);
        let a=mix(vec3f(0.006,0.025,0.09),vec3f(0.026,0.64,0.69),smoothstep(0.,0.68,z));
        let b=mix(a,vec3f(1.,0.93,0.59),smoothstep(0.60,1.,z));
        return vec4f(b*(0.86+0.14*smoothstep(0.,0.06,fract(v.depth))),1.);
    }
    if v.kind==20u {return vec4f(sky(d),1.);}
    if v.kind==5u {return vec4f(v.colour*v.colour*1.23,1.);}
    let p=v.p;
    let n=normalize(v.n);
    let projected=p.xz+vec2f(0.56,0.72)*p.y;
    let sun=g.sun.xyz;
    let k=clamp(dot(sun,n),0.,1.);
    let shadow=lighting(p,n);
    let rim=pow(1.-clamp(dot(-d,n),0.,1.),3.);
    var base=v.colour*v.colour;
    let up=n.y*0.5+0.5;
    var ambient=mix(vec3f(0.23,0.17,0.245),vec3f(0.52,0.595,0.69),up);
    let key=vec3f(1.08,0.888,0.545)*k*shadow;
    if v.kind==0u {
        base*=0.84+0.18*noise(projected*4.)+0.14*noise(projected*0.93);
        base*=mix(vec3f(0.48,0.55,0.72),vec3f(1.),smoothstep(-8.,0.6,p.y));
    }
    if v.kind==1u {
        let field_value=noise(projected*0.76);
        base=mix(base*vec3f(0.54,0.81,0.78),base*vec3f(1.36,1.14,0.83),smoothstep(0.25,0.72,field_value));
        base*=0.86+0.22*noise(projected*8.);
    }
    if v.kind==7u {base*=0.86+0.20*noise(projected*vec2f(6.,1.2));}
    if v.kind==4u {ambient+=vec3f(0.065,0.095,0.00);}
    if v.kind==10u {
        let tile=projected/1.14;
        let border=min(fract(tile),vec2f(1.)-fract(tile));
        let line=smoothstep(0.002,0.024,min(border.x,border.y));
        base*=mix(0.55,0.88+0.12*hash(floor(tile)),line)+0.085*noise(projected*12.);
    }
    var col=base*(ambient+key);
    col+=vec3f(0.16,0.21,0.26)*rim*up*0.41;
    if v.kind==2u {
        let waves=sin(p.z*2.2+p.x*0.3+g.frame.x*1.2)+sin(p.z*4.3-p.x*1.7+g.frame.x);
        let glint=smoothstep(1.55,1.95,waves)*noise(projected*0.15);
        col=mix(base,vec3f(0.25,0.76,0.73),0.34+0.25*noise(p.xz*0.14))+vec3f(0.68,0.81,0.81)*glint;
    }
    if v.kind==3u {col=base*(1.22+0.38*rim);}
    if v.kind==6u {
        let shine=pow(max(dot(normalize(sun-d),n),0.),18.)*shadow;
        col+=vec3f(1.2,0.78,0.3)*shine;
    }
    if v.kind==8u {col+=base*rim*0.48;}
    if v.kind==9u {col=base*(0.92+0.22*n.y);}
    let dist=length(p-g.eye.xyz);
    let fog=max(0.,dist-15.);
    let haze=1.-exp(-fog*(0.0026+0.000092*fog));
    let mist=mix(vec3f(0.431,0.693,0.737),sky(d),smoothstep(56.,162.,dist));
    col=mix(col,mist,haze);
    if g.frame.y==2. {
        let grey=dot(col,vec3f(0.24,0.64,0.12));
        col=mix(col,grey*vec3f(0.62,0.86,1.0),0.7)*0.76;
    }
    return vec4f(col,1.);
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
