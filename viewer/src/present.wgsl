struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) id: u32) -> Vertex {
    let uv = vec2<f32>(f32((id << 1u) & 2u), f32(id & 2u));
    return Vertex(vec4<f32>(uv * vec2(2., -2.) + vec2(-1., 1.), 0., 1.), uv);
}

@group(0) @binding(0) var canvas: texture_2d<f32>;

@fragment
fn fragment(v: Vertex) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(canvas));
    return textureLoad(canvas, vec2<i32>(v.uv * size), 0);
}
