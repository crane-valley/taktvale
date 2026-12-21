// The final gather scratch is dead until the next frame. Pack three
// resolutions of premultiplied outgoing light in its first 28 rows.
@group(0) @binding(22) var base_radiance:texture_3d<f32>;
@group(0) @binding(23) var near_radiance:texture_3d<f32>;
@group(0) @binding(24) var far_radiance:texture_3d<f32>;
var<workgroup> fine_block:array<vec4f,64>;
var<workgroup> half_block:array<vec4f,8>;

@compute @workgroup_size(4,4,4)
fn cache_surface(@builtin(global_invocation_id) gid:vec3u,
        @builtin(local_invocation_index) lane:u32,@builtin(workgroup_id) group:vec3u){
    let c=vec3i(gid);
    let i=cell_index(c);
    let v=cells[i];
    var sample=vec4f(0.);
    if v!=0u{
        let radiance=4.*unpack4x8unorm(source_light[i]).rgb;
        let ambient=surface_colour(v)*ambient_light(surface_normal(v));
        sample=vec4f(radiance+ambient,1.);
    }
    textureStore(output_field,c,sample);
    fine_block[lane]=sample;
    workgroupBarrier();
    if lane<8u {
        let local=vec3u(lane&1u,(lane>>1u)&1u,lane>>2u);
        let start=local.x*2u+local.y*8u+local.z*32u;
        var sum=vec4f(0.);
        for(var i=0u;i<8u;i++){
            let offset=(i&1u)+((i&2u)<<1u)+((i&4u)<<2u);
            sum+=fine_block[start+offset];
        }
        half_block[lane]=sum*0.125;
        textureStore(output_field,vec3i(2u*group+local)+vec3i(0,16,0),sum*0.125);
    }
    workgroupBarrier();
    if lane==0u {
        var sum=vec4f(0.);
        for(var j=0u;j<8u;j++){sum+=half_block[j];}
        textureStore(output_field,vec3i(group)+vec3i(0,24,0),sum*0.125);
    }
}

fn filtered_surface(volume:texture_3d<f32>,q:vec3f,factor:f32,row:f32)->vec4f{
    let c=clamp(q/factor,vec3f(0.5),vec3f(CELLS)/factor-0.5);
    let uv=(c+vec3f(0.,row,0.))*(1./64.);
    return textureSampleLevel(volume,smooth_field,uv,0.);
}
fn rough_surface(volume:texture_3d<f32>,q:vec3f,width:f32)->vec4f{
    if width<=1.{return filtered_surface(volume,q,1.,0.);}
    let mid=filtered_surface(volume,q,2.,16.);
    if width<2.{return mix(filtered_surface(volume,q,1.,0.),mid,width-1.);}
    return mix(mid,filtered_surface(volume,q,4.,24.),saturate(width*0.5-1.));
}

fn margin_at(p:vec3f,spacing:f32)->f32{
    let q=grid_cell(p,spacing);
    let edge=min(q,vec3f(CELLS)-q);
    return min(min(edge.x,edge.y),edge.z);
}

// Cone width controls both the filter footprint and the stride. March
// in world space, preserving distance when entering a larger grid.
fn trace_radiance(p:vec3f,n:vec3f,ray:vec3f,angle:f32)->vec4f{
    var result=vec4f(0.);
    // A surface below the grids (for example a lake) can still
    // reflect objects inside. Clip the ray to the outer box first.
    let outer=select(0.625,1.25,g.grid.w>2.5);
    let origin=origin_of(outer);
    let unit_ray=select(vec3f(-1.),vec3f(1.),ray>=vec3f(0.))*max(abs(ray),vec3f(1e-6));
    let lo=(origin+0.55*outer-p)/unit_ray;
    let hi=(origin+(vec3f(CELLS)-0.55)*outer-p)/unit_ray;
    let enter=min(lo,hi);
    let leave=max(lo,hi);
    var distance=max(0.15,max(enter.x,max(enter.y,enter.z)));
    let end=min(leave.x,min(leave.y,leave.z));
    if end<=distance{return result;}
    for(var i=0;i<88;i++){
        let pos=p+ray*distance;
        let diameter=angle*distance;
        var spacing=1.25;
        var margin=margin_at(pos,spacing);
        // Reserve iterations for the outer volume even for a very narrow ray.
        if g.grid.w<2.5 || (diameter<1.6 && distance<14.5) {
            let mid=margin_at(pos,0.625);
            if mid>1.1 || g.grid.w<2.5{
                spacing=0.625;
                margin=mid;
            }
        }
        if g.grid.w>1.5 && diameter<0.72 && distance<6.4{
            let inner=margin_at(pos,0.25);
            if inner>1.1{spacing=0.25;margin=inner;}
        }
        if margin<=0.5{break;}
        let width=clamp(diameter/spacing,1.,4.);
        let advance=spacing*mix(0.89,1.95,(width-1.)/3.);
        let shift=spacing*0.93*(1.-smoothstep(0.,spacing*3.2,distance));
        let q=grid_cell(pos+n*shift,spacing);
        var sample=vec4f(0.);
        if spacing==0.25{sample=rough_surface(near_radiance,q,width);}
        else if spacing==0.625{sample=rough_surface(base_radiance,q,width);}
        else{sample=rough_surface(far_radiance,q,width);}
        let start=smoothstep(0.61,1.47,distance/spacing);
        let weight=start*smoothstep(0.5,1.1,margin)*(1.-result.a);
        // The wider samples represent more travel. Convert their average
        // opacity to the fraction crossed by this step.
        let opacity=1.-pow(max(0.,1.-sample.w),1.45*advance/spacing);
        result+=sample*(weight*opacity/max(sample.a,0.00001));
        distance+=advance;
        if result.a>=0.988 || distance>end{break;}
    }
    return result;
}

fn reflection(p:vec3f,n:vec3f,ray:vec3f,roughness:f32)->vec3f{
    let hit=trace_radiance(p,n,ray,roughness);
    if g.sun.w==2.{return hit.rgb;}
    let horizon_weight=smoothstep(-0.22,0.056,ray.y);
    let air=mix(ambient_light(ray)*0.57,
        mix(sky(ray),horizon(),roughness*0.67),horizon_weight);
    return hit.rgb+air*(1.-hit.w);
}
