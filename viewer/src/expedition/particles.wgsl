struct ParticleJob{
    source:vec4f,
    normal:vec4f,
    hot:vec4f,
    cool:vec4f,
    forces:vec4f,
    launch:vec4f,
    shape:vec4f,
    clock:vec4u,
    span:vec4u,
}
struct Sprite{
    location:vec4f,
    velocity:vec4f,
    colour:vec4f,
    profile:vec4f,
}
@group(0) @binding(27) var<storage,read> particle_jobs:array<ParticleJob>;
@group(0) @binding(28) var<storage,read_write> live_particles:array<Sprite>;
@group(0) @binding(29) var<storage,read> sparks:array<Sprite>;

fn particle_hash(x:u32)->u32{
    var u=x;
    u=(u^(u>>16u))*0x7feb352du;
    u=(u^(u>>15u))*0x846ca68bu;
    return u^(u>>16u);
}
fn particle_random(key:u32,i:u32)->f32{
    return f32(particle_hash(key+0x9e3779b9u*i)>>8u)*(1./16777216.);
}
fn evolve(job:ParticleJob,lane:u32)->Sprite{
    let burst=lane<job.span.z;
    let index=lane-min(lane,job.span.z);
    let id=select(job.span.x+index,0x80000000u+lane,burst);
    let seed=particle_hash(job.clock.z^particle_hash(id));
    let lo=job.clock.w&65535u;
    let life=lo+particle_hash(seed+83u)%((job.clock.w>>16u)+1u-lo);
    let age=select(job.shape.w-f32(index)*(60./max(1.,f32(job.clock.y))),f32(job.clock.x)+0.5,burst);
    if age>f32(life)||age<=0.{
        return Sprite(vec4f(0.),vec4f(0.),vec4f(0.),vec4f(0.));
    }
    let t=age/60.;
    let ratio=clamp(age/f32(life),0.,1.);
    let axis=job.normal.xyz;
    let a=normalize(cross(axis,select(vec3f(0.,1.,0.),vec3f(0.,0.,1.),abs(axis.y)>0.82)));
    let b=cross(axis,a);
    let angle=particle_random(seed,0u)*6.2831853;
    let ring=a*cos(angle)+b*sin(angle);
    let elevation=mix(job.normal.w,1.,particle_random(seed,1u));
    let radial=sqrt(max(0.,1.-elevation*elevation));
    let initial=(axis*elevation+ring*radial)*mix(job.launch.x,job.launch.y,particle_random(seed,2u));
    let radius=job.forces.x*sqrt(particle_random(seed,3u));
    let offset=ring*radius;
    let scale=job.source.w;
    let source=job.source.xyz+scale*offset;
    // Integrate linear drag analytically. Reconstruct a frame from its wind sample and birth number.
    let wind=air_at(source,g.focus.xyz);
    let air=wind.xyz*job.forces.w;
    let drag=job.forces.z;
    let k=exp(-t*drag);
    let factor=select((1.-k)/max(drag,0.001),t*(1.-0.5*drag*t),drag*t<0.01);
    let accel=select((t-factor)/max(drag,0.001),0.5*t*t,drag*t<0.01);
    let lift=vec3f(0.,job.forces.y,0.);
    let theta=angle+t*(5.6+particle_random(seed,4u)*4.3)+0.49*wind.w*job.forces.w;
    let twist=(a*sin(theta)+b*cos(theta))*job.launch.z*min(1.,t*3.);
    let velocity=(initial*k+lift*factor)*scale+air*(1.-k);
    let p=source+(initial*factor+lift*accel+twist)*scale+air*(t-factor);
    let size=mix(job.shape.x,job.shape.y,ratio)*scale*mix(0.7,1.26,particle_random(seed,5u));
    let tint=mix(job.hot.rgb,job.cool.rgb,smoothstep(0.,0.93,ratio));
    let opacity=job.cool.w*(1.-smoothstep(0.58,1.,ratio));
    let phase=particle_random(seed,6u)*6.2831853;
    return Sprite(vec4f(p,size),vec4f(velocity,job.launch.w),
        vec4f(tint*tint*job.hot.w,opacity),vec4f(job.shape.z,ratio,phase,t));
}
@compute @workgroup_size(64)
fn simulate_effects(@builtin(workgroup_id) id:vec3u,@builtin(local_invocation_index) i:u32){
    let job=particle_jobs[id.x];
    for(var lane=i;lane<job.span.y+job.span.z;lane+=64u){
        live_particles[job.span.w+lane]=evolve(job,lane);
    }
}

struct ParticleImage{
    @builtin(position) pos:vec4f,
    @location(0) uv:vec2f,
    @location(1) @interpolate(flat) colour:vec4f,
    @location(2) @interpolate(flat) profile:vec4f,
}
@vertex fn sprite_vertex(@builtin(vertex_index) corner:u32,@builtin(instance_index) index:u32)->ParticleImage{
    let s=sparks[index];
    let d=s.location.xyz-g.eye.xyz;
    let z=dot(d,g.forward.xyz);
    let r=s.location.w;
    if r<=0.||z<=g.lens.z{
        return ParticleImage(vec4f(2.,2.,2.,1.),vec2f(0.),vec4f(0.),vec4f(0.));
    }
    let point=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),vec2f(-1.,-1.),vec2f(1.,1.),vec2f(-1.,1.))[corner];
    let v=vec2f(dot(s.velocity.xyz,g.right.xyz),dot(s.velocity.xyz,g.up.xyz));
    let speed=length(v);
    let up=select(vec2f(0.,1.),v/max(0.001,speed),speed>0.001);
    let length_m=r*select(1.,1.39,s.profile.x==0.)+min(2.,speed*s.velocity.w);
    let p=vec2f(dot(d,g.right.xyz),dot(d,g.up.xyz))+point.x*r*vec2f(up.y,-up.x)+point.y*length_m*up;
    let clip=vec4f(p.x*g.lens.x/g.lens.y,p.y*g.lens.x,(z-g.lens.z)*g.lens.w/(g.lens.w-g.lens.z),z);
    let fade=smoothstep(g.lens.z,0.66,z)*(1.-smoothstep(60.,80.,z));
    return ParticleImage(clip,point,vec4f(s.colour.rgb,s.colour.a*fade),s.profile);
}
@fragment fn sprite_colour(v:ParticleImage)->@location(0) vec4f{
    let uv=v.uv;
    let phase=v.profile.z;
    let t=v.profile.w;
    let kind=u32(v.profile.x);
    let age=v.profile.y;
    let d=dot(uv,uv);
    var intensity=0.;
    var cover=0.;
    var c=v.colour.rgb;
    if kind==0u{
        let h=uv.y*0.5+0.5;
        let sway=(sin(h*6.4+phase-t*11.)*0.31+0.073*sin(h*15.-t*8.))*h;
        let q=vec2f((uv.x-sway)*(0.97+2.86*h*h),uv.y);
        let r=dot(q,q)+0.062*sin(uv.x*9.+h*14.+phase-t*27.)*h;
        let core=1.-smoothstep(0.02,0.49,r);
        intensity=(1.-smoothstep(0.48,0.88,r))*(0.84+0.39*core);
        cover=min(1.,intensity*0.84);
        c*=vec3f(1.14,0.49+0.85*core,0.38+core)*(1.-age*0.19);
    }else if kind==1u{
        let a=phase+t*0.89;
        let q=mat2x2f(cos(a),sin(a),-sin(a),cos(a))*uv;
        let billow=0.12*sin(q.x*7.+t)*cos(q.y*6.-t)+0.055*sin(q.y*13.+q.x*5.+a);
        intensity=(1.-smoothstep(0.025,0.91,d+billow))*smoothstep(0.,0.22,age);
        cover=intensity;
    }else if kind==2u{
        let core=abs(uv.x)*(1.39-uv.y*0.42)+abs(uv.y)*0.87;
        intensity=1.-smoothstep(0.10,1.,core);
    }else{
        intensity=pow(max(0.,1.-d),3.);
    }
    if g.up.w==0.{c=tone(c);}
    return vec4f(c*(intensity*v.colour.a),cover*v.colour.a);
}
