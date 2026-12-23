struct Placement {
    span:vec4u,
    origin:vec4f,
    x:vec4f,
    y:vec4f,
    z:vec4f,
    bend:vec4f,
    palette:vec4u,
}
@group(0) @binding(0) var<storage,read> book:array<u32>;
@group(0) @binding(1) var<storage,read> placements:array<Placement>;
@group(0) @binding(2) var<storage,read> tiles:array<u32>;
@group(0) @binding(3) var<storage,read_write> posed:array<f32>;

fn write3(index:u32,p:vec3f){
    posed[index]=p.x;
    posed[index+1]=p.y;
    posed[index+2]=p.z;
}

@compute @workgroup_size(128)
fn articulate(@builtin(workgroup_id) block:vec3u,@builtin(local_invocation_index) thread:u32){
    let part=placements[tiles[block.x]];
    let i=(block.x-part.span.w)*128u+thread;
    if i>=part.span.z{return;}
    let address=book[part.span.x+i];
    let xy=book[address];
    let zk=book[address+1];
    let ns=book[address+2];
    let xyz=vec3f(vec3i(bitcast<i32>(xy<<16u),bitcast<i32>(xy),bitcast<i32>(zk<<16u))>>vec3u(16u))/8192.;
    let surface=(zk>>16u)&255u;
    let palette=part.palette[zk>>24u];
    let tint=unpack4x8unorm(palette).zyx;
    let rgb=unpack4x8unorm(book[address+3]).xyz*tint;
    let weight=f32(ns>>24u)/255.;
    let axes=mat3x3f(part.x.xyz,part.y.xyz,part.z.xyz);
    var world=part.origin.xyz+axes*xyz+part.bend.xyz*weight;
    let n=unpack4x8snorm(ns).xyz;
    var slope=axes*(n*vec3f(part.x.w,part.y.w,part.z.w));
    if part.origin.w>0. && world.y<part.bend.w+0.04 {
        let scale=0.04/(0.08+part.bend.w-world.y);
        world.y=part.bend.w+0.04*scale;
        slope*=vec3f(scale*scale,1.,scale*scale);
    }
    let normal=normalize(slope);
    let out=(part.span.y+i)*10u;
    write3(out,world);
    write3(out+3u,normal);
    write3(out+6u,rgb);
    posed[out+9u]=f32(surface);
}
