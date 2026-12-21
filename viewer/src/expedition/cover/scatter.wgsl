struct Face {
    a:vec3f, key:u32,
    b:vec3f, soil:u32,
    c:vec3f, flags:u32,
}
struct Rule {
    rate:vec4f,
    growth:vec4f,
    low:vec4f,
    high:vec4f,
    cell:vec2i,
    phase:vec2f,
}
struct Settings {
    count:u32,
    capacity:u32,
    vertices:u32,
    seed:u32,
    layers:array<Rule,2>,
}
struct Mark { mask:u32, start:u32 }
struct Sprout {
    at:vec3f, size:f32,
    direction:u32, tint:u32, spin:vec2f,
}
struct Counts {
    draw:vec4u,
    total:u32,
}
@group(0) @binding(0) var<uniform> cfg:Settings;
@group(0) @binding(1) var<storage,read> surface:array<Face>;
@group(0) @binding(2) var<storage,read_write> marks:array<Mark>;
@group(0) @binding(3) var<storage,read_write> output:array<Sprout>;
@group(0) @binding(4) var<storage,read_write> counts:Counts;

fn scramble(i:u32)->u32{
    var h=(i^(i>>16u))*0x7feb352du;
    h=(h^(h>>15u))*0x846ca68bu;
    return h^(h>>16u);
}
fn random(i:u32)->f32{
    return f32(scramble(i)>>8u)*(1./16777216.);
}
fn field(p:vec3f,base:vec2i,seed:u32)->f32{
    let grid=vec3i(floor(p))+vec3i(base.x,0,base.y);
    let q=fract(p);
    let f=q*q*(3.-2.*q);
    let x=0x8da6b343u;
    let y=0xd8163841u;
    let z=0xcb1ab31fu;
    let k=seed+u32(grid.x)*x+u32(grid.y)*y+u32(grid.z)*z;
    let u=mix(vec4f(random(k),random(k+y),random(k+z),random(k+y+z)),
              vec4f(random(k+x),random(k+x+y),random(k+x+z),random(k+x+y+z)),vec4f(f.x));
    let v=mix(u.xz,u.yw,vec2f(f.y));
    return mix(v.x,v.y,f.z);
}
fn pattern(p:vec3f,rule:Rule,seed:u32)->f32{
    let v=(p+vec3f(rule.phase.x,0.,rule.phase.y))*rule.low.w;
    return 0.71*field(v,rule.cell,seed)+0.29*field(v*4.,rule.cell*4,seed^0xcfe127u);
}
fn candidate(t:Face,b:u32)->u32{
    let lane=(t.flags>>1u)*16u+(b&15u);
    return scramble(t.key^cfg.seed^((b>>4u)*0x249bfc21u)^(lane*0x9e3779b9u));
}
fn position(t:Face,k:u32)->vec3f{
    let r=sqrt(random(k));
    let s=random(k+1u);
    return t.a+(t.b-t.a)*(r*(1.-s))+(t.c-t.a)*(r*s);
}
@compute @workgroup_size(64)
fn choose(@builtin(global_invocation_id) id:vec3u){
    let i=id.x;
    if i>=cfg.count {return;}
    let face=surface[i];
    let n=cross(face.b-face.a,face.c-face.a);
    let area=0.5*length(n);
    let up=n.y/(2.*area);
    let access=f32(face.soil&255u)/255.;
    let wet=f32((face.soil>>8u)&255u)/255.;
    let mesh=face.flags&1u;
    var mask=0u;
    for(var layer=0u;layer<2u;layer++){
        let rule=cfg.layers[layer];
        let desired=area*rule.rate[mesh]-f32(face.flags>>1u)*16.;
        if up<rule.rate.w||desired<=0. {continue;}
        let count=u32(ceil(min(16.,desired)));
        for(var j=0u;j<count;j++){
            let bit=16u*layer+j;
            let k=candidate(face,bit);
            let p=position(face,k);
            if p.y<0.025 {continue;}
            let noise=pattern(p,rule,cfg.seed^(0xc08d53u*layer));
            let value=noise+rule.growth.z*(wet-0.35);
            let coverage=smoothstep(rule.rate.z-0.11,rule.rate.z+0.16,value);
            let probability=min(1.,desired-f32(j))*access*coverage;
            if random(k+2u)<probability {mask|=1u<<bit;}
        }
    }
    marks[i]=Mark(mask,0u);
}

// One group owns the exclusive offsets. The order is independent of wave scheduling.
var<workgroup> totals:array<u32,128>;
@compute @workgroup_size(128)
fn offsets(@builtin(local_invocation_index) lane:u32){
    let span=(cfg.count+127u)/128u;
    let first=lane*span;
    let end=min(first+span,cfg.count);
    var sum=0u;
    for(var i=first;i<end;i++){
        marks[i].start=sum;
        sum+=countOneBits(marks[i].mask);
    }
    totals[lane]=sum;
    workgroupBarrier();
    for(var step=1u;step<128u;step*=2u){
        var add=0u;
        if lane>=step {add=totals[lane-step];}
        workgroupBarrier();
        totals[lane]+=add;
        workgroupBarrier();
    }
    let start=totals[lane]-sum;
    for(var i=first;i<end;i++){marks[i].start+=start;}
    if lane==127u{
        let total=totals[lane];
        counts.total=total;
        counts.draw=vec4u(cfg.vertices,min(total,cfg.capacity),0u,0u);
    }
}
@compute @workgroup_size(64)
fn plant(@builtin(global_invocation_id) id:vec3u){
    let i=id.x;
    if i>=cfg.count {return;}
    var bits=marks[i].mask;
    if bits==0u {return;}
    let face=surface[i];
    let n=normalize(cross(face.b-face.a,face.c-face.a));
    let normal=pack4x8snorm(vec4f(n,f32(face.flags&1u)));
    let total=counts.total;
    var rank=marks[i].start;
    while bits!=0u{
        let b=firstTrailingBit(bits);
        bits&=bits-1u;
        let index=rank;
        rank++;
        var dst=index;
        if total>cfg.capacity{
            dst=(index*cfg.capacity)/total;
            if index>0u && ((index-1u)*cfg.capacity)/total==dst {continue;}
        }
        let rule=cfg.layers[b>>4u];
        let k=candidate(face,b);
        let p=position(face,k);
        let yaw=random(k+3u)*6.283185307;
        let size=mix(rule.growth.x,rule.growth.y,random(k+4u))*select(1.,-1.,b>=16u);
        let c=mix(rule.low.xyz,rule.high.xyz,random(k+5u));
        let tint=pack4x8unorm(vec4f(c,rule.growth.w));
        output[dst]=Sprout(p,size,normal,tint,vec2f(cos(yaw),sin(yaw)));
    }
}
