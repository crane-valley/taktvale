struct Panel {
    @builtin(position) position:vec4f,
    @location(0) uv:vec2f,
    @location(1) colour:vec4f,
}
@group(0) @binding(0) var atlas:texture_2d<f32>;
@group(0) @binding(1) var scene:texture_2d<f32>;
@group(0) @binding(2) var linear_sampler:sampler;
@vertex fn ui_vertex(@location(0) xy:vec2f, @location(1) uv:vec2f, @location(2) colour:vec4f)->Panel{
    return Panel(vec4f(xy,0.,1.),uv,colour);
}
@fragment fn ui_fragment(p:Panel)->@location(0) vec4f{
    if p.uv.x<0.{
        return textureSampleLevel(scene,linear_sampler,vec2f(-1.-p.uv.x,p.uv.y),0.);
    }
    let alpha=textureSampleLevel(atlas,linear_sampler,p.uv,0.).r;
    return vec4f(p.colour.rgb,p.colour.a*alpha);
}
