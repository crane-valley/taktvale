@group(2) @binding(0) var bounce_map:texture_2d<f32>;

fn unpack_height(terrain:vec4f)->f32{
    return dot(terrain.ba,vec2f(256.,1.))*(255./2048.)-2.;
}
fn elevation(uv:vec2f)->f32{
    return unpack_height(textureSampleLevel(foot,edge,uv,0.));
}
@fragment fn bounce_source(v:Screen)->@location(0) vec4f{
    let uv=v.uv;
    let texel=textureSampleLevel(foot,edge,uv,0.);
    let p=vec3f((uv.x-0.5)*51.2,unpack_height(texel),(uv.y-0.5)*51.2);
    let dx=vec2f(0.00390625,0.);
    let n=normalize(vec3f(elevation(uv-dx)-elevation(uv+dx),0.4,elevation(uv-dx.yx)-elevation(uv+dx.yx)));
    let incoming=sun_visible(p+n*0.063,n)*sunlight()*max(0.,dot(n,g.sun.xyz))/pi;
    let camp=lamp(p,n,g.fire,vec3f(1.68,0.44,0.063),0u)+lamp(p,n,g.lantern,vec3f(0.51,0.216,0.056),1u);
    let albedo=textureSampleLevel(base_map,tile,p.xz*0.475,1,7.).rgb;
    let bank=mix(vec3f(0.31,0.5,0.47),vec3f(0.72,0.96,0.51),smoothstep(-0.1,0.27,p.y));
    let diffuse=(incoming+camp+sky_diffuse(n)*texel.r)*texel.g*albedo*bank;
    return vec4f(diffuse,p.y);
}
fn indirect_tile(uv:vec2f)->vec4f{
    return textureSampleLevel(bounce_map,edge,uv,0.);
}
fn radiance_disk(uv:vec2f,radius:f32,y:f32)->vec3f{
    var sum=vec3f(0.);
    for(var i=0u;i<8u;i++){
        let a=f32(i)*pi*0.25+1.37*radius;
        let offset=vec2f(cos(a),sin(a))*(radius/51.2);
        let other=indirect_tile(uv+offset);
        let height=abs(y-other.a)/radius;
        sum+=other.rgb/(1.+2.5*height*height);
    }
    return sum*0.125;
}
@fragment fn gather(v:Screen)->@location(0) vec4f{
    let centre=indirect_tile(v.uv);
    var colour=0.2*centre.rgb+0.36*radiance_disk(v.uv,0.46,centre.a);
    if g.focus.w>1.{colour+=0.28*radiance_disk(v.uv,1.13,centre.a);}
    if g.focus.w>2.{colour+=0.16*radiance_disk(v.uv,2.6,centre.a);}
    return vec4f(colour,centre.a);
}
@fragment fn return_light(v:Screen)->@location(0) vec4f{
    let first=indirect_tile(v.uv);
    let canopy=1.-textureSampleLevel(foot,edge,v.uv,0.).r;
    let returned=radiance_disk(v.uv,1.6,first.a)*vec3f(0.13,0.23,0.1)*canopy;
    return vec4f(first.rgb+returned,first.a);
}
fn floor_light(p:vec3f,n:vec3f,uv:vec2f)->vec3f{
    let value=indirect_tile(uv);
    let h=max(0.,p.y-value.a);
    let area=0.37+0.64*min(h,1.);
    return value.rgb*area*(0.65-0.51*n.y)/(1.+h*h*0.064);
}
