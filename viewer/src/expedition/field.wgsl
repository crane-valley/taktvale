
// Keep the four directional coefficients in separate slabs of the same 3D texture.
const CELLS=vec3i(64,16,64);
override CELL:f32=0.625;
const AXES=4;
const DIRECTIONS=64;
const REACH=12;
@group(0) @binding(3) var bounce_map:texture_3d<f32>;
@group(0) @binding(4) var smooth_field:sampler;
struct Face { data:array<f32,30> }
@group(0) @binding(5) var<storage,read> faces:array<Face>;
@group(0) @binding(6) var<storage,read_write> atlas:array<atomic<u32>>;
@group(0) @binding(7) var<storage,read> cells:array<u32>;
@group(0) @binding(8) var<storage,read_write> emitted:array<u32>;
@group(0) @binding(9) var<storage,read> source_light:array<u32>;
@group(0) @binding(10) var output_field:texture_storage_3d<rgba16float,write>;

@group(0) @binding(18) var close_map:texture_3d<f32>;
@group(0) @binding(19) var distant_map:texture_3d<f32>;
@group(0) @binding(20) var<storage,read> outer_cells:array<u32>;
@group(0) @binding(21) var<storage,read> outer_source:array<u32>;

fn origin_of(spacing:f32)->vec3f{
    return g.grid.xyz-vec3f(32.,select(2.5,5.5,spacing<0.5),32.)*spacing;
}
fn grid_cell(p:vec3f,spacing:f32)->vec3f{return (p-origin_of(spacing))/spacing;}
fn cell_origin()->vec3f{return origin_of(CELL);}
fn to_cell(p:vec3f)->vec3f{return (p-cell_origin())/CELL;}
fn cell_index(c:vec3i)->u32{return u32(c.x+CELLS.x*(c.y+CELLS.y*c.z));}
fn within(c:vec3i)->bool{return all(c>=vec3i(0)) && all(c<CELLS);}

fn face_vector(f:u32,offset:u32)->vec3f{
    return vec3f(faces[f].data[offset],faces[f].data[offset+1u],faces[f].data[offset+2u]);
}
fn pack_surface(tint:vec3f,normal:vec3f)->u32{
    let c=vec3u(round(clamp(tint,vec3f(0.),vec3f(1.))*31.));
    let n=vec3u(round(clamp(normal*15.+15.,vec3f(0.),vec3f(30.))));
    return 0x80000000u | (n.y<<25u) | (n.z<<20u) | (n.x<<15u) | (c.r<<10u) | (c.g<<5u) | c.b;
}
fn surface_normal(v:u32)->vec3f{
    let n=vec3f(vec3u(v>>15u,v>>25u,v>>20u)&vec3u(31u))-15.;
    return n*inverseSqrt(max(1.,dot(n,n)));
}
fn surface_colour(v:u32)->vec3f{
    let col=vec3f(vec3u(v>>10u,v>>5u,v)&vec3u(31u))*(1./31.);
    return col*col;
}

@compute @workgroup_size(64)
fn voxelize(@builtin(global_invocation_id) id:vec3u){
    let i=id.x;
    if i>=arrayLength(&faces){return;}
    let kind=u32(faces[i].data[9]);
    if kind==27u||kind==20u||kind==2u||kind==3u||kind==4u||kind==5u||kind==11u||kind==13u||kind==15u||kind==17u||kind==32u{return;}
    let a=to_cell(face_vector(i,0u));
    let b=to_cell(face_vector(i,10u));
    let c=to_cell(face_vector(i,20u));
    let lower=max(vec3i(0),vec3i(floor(min(a,min(b,c)))));
    let upper=min(CELLS-1,vec3i(floor(max(a,max(b,c)))));
    if any(lower>upper){return;}
    let cp=cross(b-a,c-a);
    let area=dot(cp,cp);
    if area<1e-13{return;}
    let plane=cp*inverseSqrt(area);
    let edge_a=cross(plane,b-a);
    let edge_b=cross(plane,c-b);
    let edge_c=cross(plane,a-c);
    let da=dot(edge_a,a)-0.44*length(edge_a);
    let db=dot(edge_b,b)-0.44*length(edge_b);
    let dc=dot(edge_c,c)-0.44*length(edge_c);
    let n=face_vector(i,3u)+face_vector(i,13u)+face_vector(i,23u);
    let normal=select(plane,n*inverseSqrt(max(1e-7,dot(n,n))),dot(n,n)>1e-7);
    let rgb=(face_vector(i,6u)+face_vector(i,16u)+face_vector(i,26u))*(1./3.);
    let surface=pack_surface(rgb,normal);
    for(var z=lower.z;z<=upper.z;z++){
        for(var y=lower.y;y<=upper.y;y++){
            for(var x=lower.x;x<=upper.x;x++){
                let cell=vec3i(x,y,z);
                let v=vec3f(cell)+0.5;
                if abs(dot(v-a,plane))<=0.585 && dot(v,edge_a)>=da && dot(v,edge_b)>=db && dot(v,edge_c)>=dc{
                    // A stable packed priority keeps overlapping triangles independent of workgroup order.
                    atomicMax(&atlas[cell_index(cell)],surface);
                }
            }
        }
    }
}

fn lamp_visible(cell:vec3i,toward:vec3f)->bool{
    let ray=toward/CELL;
    let steps=max(max(abs(ray.x),abs(ray.y)),abs(ray.z));
    let delta=ray/max(steps,1.);
    for(var j=1;j<=16;j++){
        if f32(j)>steps-0.85{break;}
        let probe=cell+vec3i(round(delta*f32(j)));
        if !within(probe){break;}
        if cells[cell_index(probe)]!=0u{return false;}
    }
    return true;
}

fn sun_at(p:vec3f,n:vec3f)->f32{
    let q=light_space(p+n*CELL*0.51);
    if abs(q.x)>0.999 || abs(q.y)>0.999 || q.z<0. || q.z>1.{return 1.;}
    let uv=vec2i((q.xy*vec2f(0.5,-0.5)+0.5)*vec2f(textureDimensions(shadows)));
    return select(0.,1.,q.z-0.0003<=textureLoad(shadows,uv,0));
}

@compute @workgroup_size(4,4,4)
fn illuminate(@builtin(global_invocation_id) id:vec3u){
    let c=vec3i(id);
    let i=cell_index(c);
    let v=cells[i];
    if v==0u{emitted[i]=0u;return;}
    let p=cell_origin()+(vec3f(c)+0.5)*CELL;
    let n=surface_normal(v);
    var incident=vec3f(0.);
    if g.right.w<0.5 {
        incident=sunbeam()*max(0.,dot(n,g.sun.xyz))*sun_at(p,n)*skylight_visibility(p);
    }
    for(var k=0u;k<u32(g.style.z);k++){
        let light=g.lamps[k];
        let radius=light.position.w;
        let limit=radius+light.disc.w;
        let centre=light.position.xyz-p;
        if dot(centre,centre)>=limit*limit{continue;}
        let count=source_count(light);
        for(var j=0u;j<count;j++){
            let toward=source_point(light,j)-p;
            let d2=dot(toward,toward);
            let cos_theta=max(0.,dot(n,toward)*inverseSqrt(max(d2,0.0001)));
            if d2<radius*radius && cos_theta>0. && lamp_visible(c,toward){
                let falloff=pow(1.-d2/(radius*radius),2.)/(0.65+d2);
                incident+=light.tint.rgb*light.tint.rgb*(light.tint.w*falloff*cos_theta/f32(count))*(0.85+0.6*dusk()+1.3*night());
            }
        }
    }
    emitted[i]=pack4x8unorm(vec4f(surface_colour(v)*incident*0.25,1.));
}

// Each invocation reuses only its own first-pass exitance. Incoming radiance
// comes from the finished, read-only probe field for this frame.
@compute @workgroup_size(4,4,4)
fn second_bounce(@builtin(global_invocation_id) id:vec3u){
    let c=vec3i(id);
    let i=cell_index(c);
    let v=cells[i];
    if v==0u{return;}
    let n=surface_normal(v);
    let step_dir=n/max(0.001,max(abs(n.x),max(abs(n.y),abs(n.z))));
    let q=c+vec3i(round(step_dir));
    if !within(q)||cells[cell_index(q)]!=0u{return;}
    let slab=vec3i(0,CELLS.y,0);
    let a=textureLoad(bounce_map,q,0).rgb;
    let x=textureLoad(bounce_map,q+slab,0).rgb;
    let y=textureLoad(bounce_map,q+2*slab,0).rgb;
    let z=textureLoad(bounce_map,q+3*slab,0).rgb;
    let incoming=max(vec3f(0.),a+1.87*(x*n.x+y*n.y+z*n.z));
    let extra=surface_colour(v)*incoming*0.82;
    let first=unpack4x8unorm(emitted[i]).rgb;
    emitted[i]=pack4x8unorm(vec4f(first+extra*0.25,1.));
}

fn store_coefficients(c:vec3i,a:vec4f,x:vec3f,y:vec3f,z:vec3f){
    let slab=vec3i(0,CELLS.y,0);
    textureStore(output_field,c,a);
    textureStore(output_field,c+slab,vec4f(x,select(0.,1.,cells[cell_index(c)]!=0u)));
    textureStore(output_field,c+2*slab,vec4f(y,0.));
    textureStore(output_field,c+3*slab,vec4f(z,0.));
}
@compute @workgroup_size(4,4,4)
fn gather_light(@builtin(global_invocation_id) id:vec3u){
    let c=vec3i(id);
    if cells[cell_index(c)]!=0u{
        store_coefficients(c,vec4f(0.),vec3f(0.),vec3f(0.),vec3f(0.));
        return;
    }
    var a=vec3f(0.);
    var x=vec3f(0.);
    var y=vec3f(0.);
    var z=vec3f(0.);
    var closed=0.;
    let absolute=c+vec3i(round(g.grid.xyz/CELL));
    let phase=seed(vec2f(absolute.xz)+f32(absolute.y)*vec2f(97.,511.))*6.2831853;
    let spin=vec2f(cos(phase),sin(phase));
    for(var k=0;k<DIRECTIONS;k++){
        let turn=2.39996323*f32(k);
        let h=(f32(k)+0.5)*(2./f32(DIRECTIONS))-1.;
        let r=sqrt(1.-h*h);
        let disk=vec2f(cos(turn),sin(turn))*r;
        let ray=vec3f(dot(disk,spin),h,dot(disk,vec2f(-spin.y,spin.x)));
        let step_vector=ray/max(abs(ray.x),max(abs(ray.y),abs(ray.z)));
        var surface=0u;
        var packed=0u;
        var advance=0.;
        var travel=0.;
        for(var t=1;t<=REACH;t++){
            let at=c+vec3i(round(step_vector*f32(t)));
            if !within(at){break;}
            advance=f32(t);
            let index=cell_index(at);
            surface=cells[index];
            if surface==0u{continue;}
            packed=source_light[index];
            travel=length(vec3f(at-c))*CELL;
            break;
        }
        // Continue an unblocked ray in the next coarser field. Its source
        // buffer contains exitance from the same bounce and frame.
        if surface==0u && (CELL<0.5 || (CELL==0.625 && g.grid.w>2.5)){
            let outer=select(1.25,0.625,CELL<0.5);
            let start=grid_cell(cell_origin()+(vec3f(c)+0.5)*CELL,outer);
            let passed=advance*CELL/outer;
            for(var j=1;j<=REACH;j++){
                let d=passed+f32(j)-0.26;
                let at=vec3i(floor(start+step_vector*d));
                if !within(at){break;}
                let index=cell_index(at);
                surface=outer_cells[index];
                if surface==0u{continue;}
                packed=outer_source[index];
                travel=length(vec3f(at)+0.5-start)*outer;
                break;
            }
        }
        if surface!=0u{
            let cosine=max(0.,dot(surface_normal(surface),-ray));
            let range=max(CELL,0.625);
            let weight=(1.-smoothstep(5.,13.,travel/range))*min(1.,cosine*2.4);
            let col=unpack4x8unorm(packed).xyz*(4.*weight/f32(DIRECTIONS));
            a+=col;
            x+=col*ray.x;
            y+=col*ray.y;
            z+=col*ray.z;
            closed+=1.-smoothstep(0.,5.,travel/CELL);
        }
    }
    store_coefficients(c,vec4f(a,closed/f32(DIRECTIONS)),x,y,z);
}

// The blend follows the continuous focus. Keep a half anchor step in
// reserve so no lookup reaches a neighbouring coefficient slab.
fn extent_weight(c:vec3f,spacing:f32)->f32{
    let relative=c+(g.grid.xyz-g.focus.xyz)/spacing;
    let edge=min(relative,vec3f(CELLS)-relative);
    let margin=(edge-vec3f(0.5))*spacing-vec3f(0.625);
    return smoothstep(0.,2.60,min(margin.x,margin.z))*smoothstep(0.,0.71,margin.y);
}
fn response(field:texture_3d<f32>,c:vec3f,n:vec3f)->vec4f{
    let coord=c/vec3f(CELLS*vec3i(1,AXES,1));
    let slab=vec3f(0.,1./f32(AXES),0.);
    let a=textureSampleLevel(field,smooth_field,coord,0.);
    let x=textureSampleLevel(field,smooth_field,coord+slab,0.).xyz;
    let y=textureSampleLevel(field,smooth_field,coord+2.*slab,0.).xyz;
    let z=textureSampleLevel(field,smooth_field,coord+3.*slab,0.).xyz;
    let rgb=a.xyz+1.87*(x*n.x+y*n.y+z*n.z);
    return vec4f(max(vec3f(0.),rgb),a.w);
}

// Snap the interpolation fraction in world space before translating
// to the local grid. A cell shift then preserves the fractional bits.
fn receiver_cell(p:vec3f,spacing:f32)->vec3f{
    return round(p*(4096./spacing))*(1./4096.)-origin_of(spacing)/spacing;
}
fn bounce(p:vec3f,n:vec3f)->vec4f{
    let near=receiver_cell(p,0.25)+n*1.05;
    let fine=select(0.,extent_weight(near,0.25),g.grid.w>1.5);
    if fine>=1.{return response(close_map,near,n);}
    let mid=receiver_cell(p,0.625)+n*1.05;
    let coverage=extent_weight(mid,0.625);
    var light=vec4f(0.);
    if g.grid.w>2.5 && coverage<1.{
        let far=receiver_cell(p,1.25)+n*1.05;
        let edge=extent_weight(far,1.25);
        if edge>0.{light=response(distant_map,far,n)*edge;}
    }
    if coverage>0.{light=mix(light,response(bounce_map,mid,n),coverage);}
    if fine>0.{light=mix(light,response(close_map,near,n),fine);}
    return light;
}

@group(0) @binding(11) var raw_probes:texture_3d<f32>;

@compute @workgroup_size(4,4,4)
fn smooth_probes(@builtin(global_invocation_id) id:vec3u){
    let c=vec3i(id);
    if cells[cell_index(c)]!=0u {
        store_coefficients(c,vec4f(0.),vec3f(0.),vec3f(0.),vec3f(0.));
        return;
    }
    let slab=vec3i(0,CELLS.y,0);
    var a=vec4f(0.);
    var x=vec3f(0.);
    var y=vec3f(0.);
    var z=vec3f(0.);
    var total=0.;
    for(var j=0;j<27;j++){
        let d=vec3i(j%3,(j/3)%3,j/9)-1;
        let q=c+d;
        if !within(q) || cells[cell_index(q)]!=0u{continue;}
        let distance=abs(d.x)+abs(d.y)+abs(d.z);
        if distance>=3{continue;}
        // Both routes across a corner must be free. A filter must not reconnect separated rooms.
        if distance==2 && (cells[cell_index(c+vec3i(d.x,0,0))]!=0u||
            cells[cell_index(c+vec3i(0,d.y,0))]!=0u || cells[cell_index(c+vec3i(0,0,d.z))]!=0u){continue;}
        let weight=select(select(1.,2.,distance==1),4.,distance==0);
        a+=textureLoad(raw_probes,q,0)*weight;
        x+=textureLoad(raw_probes,q+slab,0).rgb*weight;
        y+=textureLoad(raw_probes,q+2*slab,0).rgb*weight;
        z+=textureLoad(raw_probes,q+3*slab,0).rgb*weight;
        total+=weight;
    }
    let scale=1./max(total,1.);
    store_coefficients(c,a*scale,x*scale,y*scale,z*scale);
}
// March the filtered occupancy channel from the receiver toward a nearby lamp.
fn grid_visibility(field:texture_3d<f32>,spacing:f32,p:vec3f,n:vec3f,delta:vec3f)->f32{
    let distance=length(delta)/spacing;
    if distance<0.58{return 1.;}
    let start=grid_cell(p,spacing)+n*0.71;
    let toward=grid_cell(p+delta,spacing)-start;
    let path=length(toward);
    let step=max(0.60,path/20.);
    let axis=toward/max(path,0.001);
    let source=start+toward;
    var peak=0.;
    for(var i=1;i<=20;i++){
        let t=f32(i)*step;
        let remaining=path-t;
        if remaining<0.36{break;}
        let q=source-axis*t;
        let bounds=min(q,vec3f(CELLS)-q);
        let margin=min(bounds.x,min(bounds.y,bounds.z));
        if margin<0.5{continue;}
        let uv=(q+vec3f(0.,f32(CELLS.y),0.))/vec3f(CELLS*vec3i(1,AXES,1));
        // March from the emitter so a post beside a lamp keeps the same
        // sample phase across the floor. Fade both endpoints in cell units.
        let weight=smoothstep(0.36,1.,remaining)*smoothstep(0.5,1.62,margin)
            *smoothstep(0.65,1.65,t);
        peak=max(peak,textureSampleLevel(field,smooth_field,uv,0.).w*weight);
    }
    return 1.-smoothstep(0.58,1.56,distance)*smoothstep(0.346,0.73,peak);
}
fn confidence(p:vec3f,delta:vec3f,spacing:f32)->f32{
    let a=grid_cell(p,spacing)+(g.grid.xyz-g.focus.xyz)/spacing;
    let b=a+delta/spacing;
    let edge=min(min(a,b),vec3f(CELLS)-max(a,b));
    let margin=(edge-vec3f(0.5))*spacing-vec3f(0.625);
    return smoothstep(0.,2.6,min(margin.x,margin.z))*smoothstep(0.,0.5,margin.y);
}
fn local_visibility(p:vec3f,n:vec3f,delta:vec3f)->f32{
    if g.eye.w==0.{return 1.;}
    let fine=select(0.,confidence(p,delta,0.25),g.grid.w>1.5);
    if fine>=1.{return grid_visibility(close_map,0.25,p,n,delta);}
    let weight=confidence(p,delta,0.625);
    var light=1.;
    if g.grid.w>2.5 && weight<1.{
        let outer=confidence(p,delta,1.25);
        if outer>0.{light=mix(1.,grid_visibility(distant_map,1.25,p,n,delta),outer);}
    }
    if weight>0.{light=mix(light,grid_visibility(bounce_map,0.625,p,n,delta),weight);}
    if fine>0.{light=mix(light,grid_visibility(close_map,0.25,p,n,delta),fine);}
    return light;
}
