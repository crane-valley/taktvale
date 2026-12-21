// The first fields match the common particle camera.
struct Camera{
    eye:vec4f,
    right:vec4f,
    up:vec4f,
    forward:vec4f,
    focus:vec4f,
    sun:vec4f,
    lens:vec4f,
    frame:vec4f,
    light:vec4f,
    fire:vec4f,
    lantern:vec4f,
    water:vec4f,
    sky:vec4f,
    sx:vec4f,
    sy:vec4f,
    regions:array<vec4f,2>,
    irradiance:array<vec4f,9>,
    optics:vec4f,
}
@group(0) @binding(0) var<uniform> g:Camera;
@group(0) @binding(1) var environment:texture_2d<f32>;
@group(0) @binding(2) var tile:sampler;
@group(0) @binding(3) var shadows:texture_depth_2d_array;
@group(0) @binding(4) var compare:sampler_comparison;
@group(0) @binding(5) var foot:texture_2d<f32>;
@group(0) @binding(6) var edge:sampler;

const pi=3.141592654;
fn safe_dir(d:vec3f)->vec3f{return d*inverseSqrt(max(dot(d,d),0.00000001));}
fn luma(c:vec3f)->f32{return dot(c,vec3f(0.2126,0.7152,0.0722));}
fn noise_hash(p:vec2f)->f32{
    let q=bitcast<vec2u>(vec2i(p));
    var v=q.x*1973u+q.y*9277u+0x65fedda5u;
    v=(v^(v>>16u))*0x7feb352du;
    v=(v^(v>>15u))*0x846ca68bu;
    return f32((v^(v>>16u))>>8u)*(1./16777216.);
}
fn noise(p:vec2f)->f32{
    let k=floor(p);
    let u=fract(p);
    let t=u*u*(3.-2.*u);
    return mix(mix(noise_hash(k),noise_hash(k+vec2f(1,0)),t.x),
        mix(noise_hash(k+vec2f(0,1)),noise_hash(k+vec2f(1,1)),t.x),t.y);
}
fn ray(uv:vec2f)->vec3f{
    let screen=(2.*uv-1.)*vec2f(g.lens.y,-1.)/g.lens.x;
    return g.forward.xyz+g.right.xyz*screen.x+g.up.xyz*screen.y;
}
fn turn(dir:vec3f)->vec3f{
    return vec3f(dir.x*g.sky.y-dir.z*g.sky.x,dir.y,dir.x*g.sky.x+dir.z*g.sky.y);
}
fn environment_at(dir:vec3f,mip:f32)->vec3f{
    let q=turn(dir);
    let uv=vec2f(0.5+atan2(q.x,-q.z)/(2.*pi),acos(clamp(q.y,-1.,1.))/pi);
    return textureSampleLevel(environment,edge,uv,mip).rgb*g.light.x;
}
fn sky_diffuse(dir:vec3f)->vec3f{
    let n=turn(dir);
    let sh=g.irradiance;
    let c=0.282095*sh[0]+0.488603*(sh[1]*n.x+sh[2]*n.y+sh[3]*n.z)
        +1.092548*(sh[4]*(n.x*n.y)+sh[5]*(n.y*n.z)+sh[7]*(n.x*n.z))
        +0.315392*sh[6]*(3.*n.y*n.y-1.)+0.546274*sh[8]*(n.x*n.x-n.z*n.z);
    return max(vec3f(0.018),c.rgb)*g.light.x;
}
fn sunlight()->vec3f{
    var tint=vec3f(1.,0.864,0.633);
    if g.sky.z==1.{tint=vec3f(1.,0.56,0.26);}
    if g.sky.z==2.{tint=vec3f(0.38,0.61,1.);}
    return g.sun.w*tint;
}
fn projection(p:vec3f,i:u32)->vec3f{
    let q=g.regions[i];
    return vec3f((vec2f(dot(p,g.sx.xyz),dot(p,g.sy.xyz))-q.xy)/q.z,0.5-dot(p,g.sun.xyz)/174.);
}
fn shadow_tap(q:vec3f,i:u32,delta:vec2f)->f32{
    let uv=q.xy*vec2f(0.5,-0.5)+0.5;
    return textureSampleCompareLevel(shadows,compare,uv+delta,i,q.z);
}
fn shade_region(p:vec3f,n:vec3f,i:u32)->f32{
    let bias=g.regions[i].w;
    let q=projection(p+(n*(0.74*(1.-abs(dot(n,g.sun.xyz))))+g.sun.xyz*0.43)*bias,i);
    if max(abs(q.x),abs(q.y))>=0.997{return 1.;}
    // Pair a separable tent's four discrete weights per axis into two bilinear reads.
    let size=f32(textureDimensions(shadows).x);
    let pixel=(q.xy*vec2f(0.5,-0.5)+0.5)*size-0.5;
    let f=fract(pixel);
    let left=3.-2.*f;
    let right=1.+2.*f;
    let centre=floor(pixel)+0.5;
    let lo=(centre-1.+(2.-f)/left)/size;
    let hi=(centre+1.+f/right)/size;
    let a=textureSampleCompareLevel(shadows,compare,lo,i,q.z);
    let b=textureSampleCompareLevel(shadows,compare,vec2f(hi.x,lo.y),i,q.z);
    let c=textureSampleCompareLevel(shadows,compare,vec2f(lo.x,hi.y),i,q.z);
    let d=textureSampleCompareLevel(shadows,compare,hi,i,q.z);
    return ((a*left.x+b*right.x)*left.y+(c*left.x+d*right.x)*right.y)*0.0625;
}
fn sun_visible(p:vec3f,n:vec3f)->f32{
    let q=abs(projection(p,0u).xy);
    let k=max(q.x,q.y);
    if k>=0.984{return shade_region(p,n,1u);}
    let a=shade_region(p,n,0u);
    if k<0.82{return a;}
    return mix(a,shade_region(p,n,1u),smoothstep(0.82,0.984,k));
}
fn mist(p:vec3f,dir:vec3f)->vec4f{
    let d=distance(p,g.eye.xyz);
    let toward=pow(max(0.,dot(dir,g.sun.xyz)),6.);
    let h=exp(-max(0.,p.y+g.eye.y)*0.034);
    let f=1.-exp(-g.light.y*h*max(0.,d-1.4));
    let tint=vec3f(0.167,0.293,0.384)*g.light.x+sunlight()*(0.007+0.035*toward);
    return vec4f(tint,f);
}

struct Screen{
    @builtin(position) pos:vec4f,
    @location(0) uv:vec2f,
}
fn screen_vertex(i:u32)->Screen{
    let p=array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.))[i];
    return Screen(vec4f(p,1.,1.),p*vec2f(0.5,-0.5)+0.5);
}
@vertex fn fullscreen(@builtin(vertex_index)i:u32)->Screen{return screen_vertex(i);}
@vertex fn sky_vertex(@builtin(vertex_index)i:u32)->Screen{return screen_vertex(i);}
@fragment fn sky_colour(v:Screen)->@location(0) vec4f{
    if g.frame.w==2. || (g.sy.w==2. && g.forward.w==0.){return vec4f(0.,0.,0.,1.);}
    let dir=normalize(ray(v.uv));
    let horizon=smoothstep(0.11,0.76,dir.y);
    let hdri=environment_at(dir,1.);
    let sky_tint=vec3f(0.39,0.53,0.71)*g.light.x;
    let env=mix(hdri,sky_tint,0.31+0.5*horizon)*select(vec3f(1.),vec3f(0.24,0.5,1.),g.sky.z==2.);
    let dot_sun=max(0.,dot(dir,g.sun.xyz));
    let glow=sunlight()*(0.074*pow(dot_sun,38.)+0.84*pow(dot_sun,960.)+5.*smoothstep(0.99995,0.99999,dot_sun));
    let fog=mist(g.eye.xyz+dir*88.,dir);
    let sky=mix(env,fog.rgb,fog.a*0.59);
    return vec4f(sky+glow,1.);
}
