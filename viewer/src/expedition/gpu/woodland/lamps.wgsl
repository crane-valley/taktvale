@group(0) @binding(7) var camp_depth:texture_depth_2d_array;
fn point_face(p:vec3f)->u32{
    let size=abs(p);
    var axis=0u;
    if size.y>size.x{axis=1u;}
    if size.z>size[axis]{axis=2u;}
    return 2u*axis+select(0u,1u,p[axis]<0.);
}
fn point_clip(d:vec3f,face:u32)->vec4f{
    let axis=face/2u;
    let z=d[axis]*select(1.,-1.,(face&1u)==1u);
    let near=0.027;
    let far=6.;
    return vec4f(d[(axis+1u)%3u],d[(axis+2u)%3u],(z-near)*far/(far-near),z);
}
fn point_shadow(direction:vec3f,n:vec3f,slot:u32)->f32{
    let p=direction+0.009*n;
    let face=point_face(p);
    let clip=point_clip(p,face);
    if clip.w<=0.06||clip.w>5.7{return 1.;}
    let uv=0.5+vec2f(0.5,-0.5)*clip.xy/clip.w;
    let layer=i32(slot*6u+face);
    let base_depth=clip.z/clip.w;
    let near=0.027;
    let scale=6./(6.-near);
    let face_size=vec2i(textureDimensions(camp_depth));
    let texel=1./f32(face_size.x);
    let emitter=select(0.176,0.049,slot>0u);
    let search=min(0.048,0.28*emitter/clip.w);
    var blocker=0.;
    var hits=0.;
    var axis=vec2f(1.,0.);
    let golden=mat2x2f(-0.73737,0.67549,-0.67549,-0.73737);
    let bias=0.000263/max(0.14,clip.w);
    for(var i=0u;i<7u;i++){
        let at=clamp(uv+axis*search*f32(i)/7.,vec2f(0.),vec2f(0.99999));
        let z=textureLoad(camp_depth,vec2i(at*vec2f(face_size)),layer,0);
        let d=near*scale/max(0.00001,scale-z);
        if d<clip.w-0.053{
            blocker+=d;
            hits+=1.;
        }
        axis=golden*axis;
    }
    let average=blocker/max(1.,hits);
    let spread=0.5*emitter*max(0.,clip.w-average)/(clip.w*max(average,0.135));
    let width=clamp(spread,texel,0.072);
    if hits<1.{
        return 0.26+0.74*textureSampleCompareLevel(camp_depth,compare,uv,layer,base_depth-bias);
    }
    let n_samples=select(20u,8u,g.right.w>0.);
    var sum=0.;
    let k=face/2u;
    let gradient=vec2f(n[(k+1u)%3u],-n[(k+2u)%3u])*2.*clip.w;
    let denom=dot(n,p);
    for(var i=0u;i<n_samples;i++){
        let radial=sqrt((f32(i)+0.42)/f32(n_samples));
        let dv=axis*radial*width;
        let frac=dot(gradient,dv)/min(-0.015,denom);
        let z=base_depth+min(0.,-frac*near*scale/clip.w)-bias;
        sum+=textureSampleCompareLevel(camp_depth,compare,uv+dv,layer,z);
        axis=golden*axis;
    }
    return 0.24+0.76*sum/f32(n_samples);
}
