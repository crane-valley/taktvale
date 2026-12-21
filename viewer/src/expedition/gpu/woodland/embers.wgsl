// The shared particle kernel also exposes a display-referred sprite pass.
fn tone(c:vec3f)->vec3f{return response(c);}
fn turbulent(q:vec2f)->f32{
    let rot=mat2x2f(0.72,0.694,-0.694,0.72);
    let large=noise(q);
    let p=rot*q*2.16;
    let mid=noise(p+large);
    let k=rot*p*2.19;
    let small=noise(k+mid);
    return large*0.48+mid*0.29+small*0.15+noise(rot*k*2.14)*0.08;
}
@fragment fn embers(v:ParticleImage)->@location(0) vec4f{
    let p=v.uv;
    let r=v.profile;
    let kind=u32(r.x);
    let age=r.y;
    let seed=r.z;
    let t=r.w;
    let z=textureLoad(depth,vec2i(v.pos.xy),0);
    let behind=g.lens.z*g.lens.w/(g.lens.w-z*(g.lens.w-g.lens.z));
    let width_m=select(0.074,0.33,kind==1u);
    let feather=smoothstep(0.,width_m,behind-1./v.pos.w);
    let opacity=v.colour.a*feather;
    let rgb=v.colour.rgb;
    let d=dot(p,p);
    if d>1.{discard;}
    if kind==0u{
        let h=0.5*p.y+0.5;
        let coords=vec2f(p.x*1.4-t+seed,p.y-t*5.7+seed);
        let whorl=turbulent(coords);
        let detail=turbulent(coords*3.1+whorl);
        let width=(p.x+(whorl-0.5)*1.58+(detail-0.5)*0.55)*(1.+2.32*h*h);
        let field=0.64-0.83*width*width-0.97*p.y*p.y+0.67*(whorl-0.55)+0.85*(detail-0.52);
        let body=smoothstep(0.01,0.89,field);
        let rim=smoothstep(-0.12,0.29,field)*(1.-smoothstep(0.69,1.,d));
        let blue=pow(1.-h,6.)*(1.-age)*0.14;
        let energy=rgb*vec3f(1.9,0.98,0.42)*mix(vec3f(0.59,0.23,0.021),vec3f(1.21,1.32,1.),body);
        let tint=mix(energy,vec3f(0.21,0.39,1.5),blue);
        let alpha=opacity*rim*(0.26+0.65*body);
        return vec4f(tint*alpha,alpha*0.46);
    }
    if kind==1u{
        let a=seed+t*0.47;
        let q=mat2x2f(cos(a),sin(a),-sin(a),cos(a))*p;
        let f=turbulent(q*2.2+vec2f(seed,1.3*t));
        let curl=turbulent(q*6.42+vec2f(2.3*seed,t*1.43)+f*1.35);
        let profile=(1.-smoothstep(0.075,0.93,d))*smoothstep(0.23,0.8,f*0.62+curl*0.38);
        let alpha=opacity*profile*smoothstep(0.02,0.21,age)*0.68;
        let tint=rgb*(g.light.x+g.sun.w*0.084)+vec3f(0.54,0.14,0.025)*g.fire.w*pow(1.-age,6.);
        return vec4f(tint*alpha,alpha);
    }
    if kind==2u{
        let line=exp(-17.*p.x*p.x-3.1*p.y*p.y);
        return vec4f(rgb*3.8*line*opacity,0.);
    }
    return vec4f(rgb*pow(max(0.,1.-d),3.)*opacity,0.);
}
