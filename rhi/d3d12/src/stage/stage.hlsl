// Column vectors are projected by explicit rows, matching the CPU camera.
cbuffer Frame : register(b0) {
    float4 clip_x, clip_y, clip_z, clip_w;
    float4 shadow_x, shadow_y, shadow_z;
    float4 eye_time;
    float4 direction;
    float4 sunlight;
    float4 sky;
    float4 ground;
    float4 mist;
    float4 lamp;
    float4 emission;
    float4 output_size;
};
Texture2D<float> occlusion : register(t0);
TextureCube<float> lamp_depth : register(t1);
SamplerComparisonState depth_filter : register(s0);
cbuffer LampPass : register(b1) { uint face; };

struct Vertex {
    float3 position : POSITION;
    float3 normal : NORMAL;
    float3 colour : COLOR;
    float material : TEXCOORD;
};

struct Surface {
    float4 clip : SV_Position;
    // A thin triangle can cover samples without covering the pixel centre.
    centroid float3 world : TEXCOORD0;
    centroid float3 normal : TEXCOORD1;
    centroid float3 colour : COLOR;
    nointerpolation float material : TEXCOORD2;
};

float3 project_sun(float3 position) {
    float4 p = float4(position, 1);
    return float3(dot(shadow_x,p), dot(shadow_y,p), dot(shadow_z,p));
}

float4 sun_vs(Vertex vertex) : SV_Position {
    return float4(project_sun(vertex.position), 1);
}

// A fixed ratio keeps the finite perspective depth identical on all faces.
// output_size.w is the lamp radius. The nearest 1/48 is inside the emitter.
float lamp_z(float forward) {
    return (48 * forward - output_size.w) / 47;
}

float4 lamp_vs(Vertex vertex) : SV_Position {
    // Emissive geometry includes the flame and the source inside a lantern.
    if (vertex.material == 3) return float4(0, 0, -1, 1);
    float3 p = vertex.position - lamp.xyz;
    float3 q;
    switch (face) {
        case 0: q = float3(-p.z, p.y, p.x); break;
        case 1: q = float3(p.z, p.y, -p.x); break;
        case 2: q = float3(p.x, -p.z, p.y); break;
        case 3: q = float3(p.x, p.z, -p.y); break;
        case 4: q = p; break;
        default: q = float3(-p.x, p.y, -p.z); break;
    }
    return float4(q.xy, lamp_z(q.z), q.z);
}

Surface scene_vs(Vertex vertex) {
    float4 p = float4(vertex.position, 1);
    Surface surface;
    surface.clip = float4(dot(clip_x,p), dot(clip_y,p), dot(clip_z,p), dot(clip_w,p));
    surface.world = vertex.position;
    surface.colour = vertex.colour;
    surface.normal = vertex.normal;
    surface.material = vertex.material;
    return surface;
}

float coverage(float3 position, float3 normal) {
    float3 s = project_sun(position + normal * direction.w);
    float2 uv = float2(s.x, -s.y) * 0.5 + 0.5;
    if (any(uv < 0) || any(uv > 1) || s.z <= 0 || s.z >= 1) return 1;
    // The separable tent sums to four on each axis at every subtexel offset.
    float2 p = uv * output_size.z - 0.5;
    float2 grid = floor(p);
    int2 origin = (int2)grid;
    float visibility = 0;
    [unroll] for (int y = -1; y <= 2; ++y) {
        [unroll] for (int x = -1; x <= 2; ++x) {
            int2 cell = origin + int2(x,y);
            float d = occlusion.Load(int3(clamp(cell, 0, (int)output_size.z - 1), 0));
            float2 weight = max(2.0 - abs(p - (float2)cell), 0.0);
            visibility += weight.x * weight.y * (d + sunlight.w >= s.z ? 1.0 : 0.0);
        }
    }
    float2 fade = saturate(min(uv,1 - uv) * 28.0);
    return lerp(1.0, visibility / 16.0, min(fade.x,fade.y));
}

float3 unit(float3 v) {
    return v * rsqrt(max(dot(v,v), 1e-8));
}

// Bound the phase footprint on the flat creek plane. This uses the camera
// rows so it stays stable across material boundaries and MSAA centroids.
float2x2 water_footprint(float3 world) {
    float4 p = float4(world, 1.0);
    float w = dot(clip_w, p);
    float2 ndc = float2(dot(clip_x, p), dot(clip_y, p)) / w;
    float2 x = clip_x.xz - ndc.x * clip_w.xz;
    float2 y = clip_y.xz - ndc.y * clip_w.xz;
    float det = abs(x.x * y.y - x.y * y.x);
    float2 step = (2.0 * w / max(det, 1e-6)) / output_size.xy;
    return float2x2(float2(y.y, -y.x) * step.x, float2(-x.y, x.x) * step.y);
}

float water_phase_span(float2x2 footprint, float2 phase) {
    float2 step = abs(mul(footprint, phase));
    return step.x + step.y;
}

float water_glints(float3 world) {
    // Slow +X drift matches the creek behind the clearing.
    float2 q = world.xz - eye_time.w * float2(0.19, 0.017);
    const float2 ripple = float2(0.58, 9.4);
    const float2 packet = float2(4.9, 2.7);
    const float2 turn = float2(1.54, -1.72);
    const float2 grouping = float2(1.17, -0.88);
    float bend = sin(dot(q, turn));
    float group = sin(dot(q, grouping));
    float crest = cos(dot(q, ripple) + 0.58 * bend);
    float patch = cos(dot(q, packet) + 1.08 * bend + 0.75 * group);
    float stroke = smoothstep(0.82, 0.995, crest) * smoothstep(0.17, 0.9, patch);

    float2x2 footprint = water_footprint(world);
    float turn_span = water_phase_span(footprint, turn);
    float group_span = water_phase_span(footprint, grouping);
    float across = water_phase_span(footprint, ripple) + 0.58 * turn_span;
    float along = water_phase_span(footprint, packet) + 1.08 * turn_span + 0.75 * group_span;
    float fade = 1.0 - smoothstep(0.35, 1.14, max(across, along));
    return stroke * fade * (0.58 + 0.42 * group * group);
}


float lamp_sample(float3 p, float bias) {
    float3 axis = abs(p);
    float forward = max(max(axis.x, axis.y), axis.z);
    // One direction may cross a cube edge. Its depth uses its own major axis.
    if (forward <= output_size.w / 48) return 1;
    float d = max(forward - bias, output_size.w / 48);
    return lamp_depth.SampleCmpLevelZero(depth_filter, p, lamp_z(d) / d);
}

float lamp_visibility(float3 to_lamp, float3 normal) {
    float3 ray = -to_lamp;
    float3 axis = abs(ray);
    float z = max(max(axis.x, axis.y), axis.z);
    if (z <= output_size.w / 48) return 1;
    float width = z * emission.w;
    float3 p = ray + normal * (1.65 * width);
    float bias = 0.55 * width;
    // Sample on the receiver plane so grazing surfaces remain lit. The
    // world-space filter follows the light, independent of the camera.
    float3 other = abs(normal.y) > 0.92 ? float3(1,0,0) : float3(0,1,0);
    float3 u = unit(cross(normal,other)) * (0.018 * length(ray));
    float3 v = cross(normal, u);
    // Equal-area spiral samples avoid repeating the blade silhouettes
    // along two grid axes. Keep the offsets fixed between frames.
    const float2 disk[12] = {
        float2(0.2041, 0.0000), float2(-0.2607, 0.2388), float2(0.0399, -0.4547),
        float2(0.3286, 0.4286), float2(-0.6030, -0.1067), float2(0.5712, -0.3634),
        float2(-0.1911, 0.7107), float2(-0.3644, -0.7016), float2(0.7906, 0.2887),
        float2(-0.8224, 0.3395), float2(0.3965, -0.8472), float2(0.2930, 0.9341)
    };
    float total = 0;
    [unroll] for (int i = 0; i < 12; ++i) {
        total += lamp_sample(p + disk[i].x * u + disk[i].y * v, bias);
    }
    return total / 12;
}

float4 scene_ps(Surface surface) : SV_Target {
    float3 view = eye_time.xyz - surface.world;
    float3 v = unit(view);
    float3 n = unit(surface.normal);
    float3 light = direction.xyz;
    float facing = dot(n,light);
    float m = surface.material;
    // Both sides cast depth, so offset a thin leaf toward its sunlit side.
    float shadow = coverage(surface.world, m == 4 && facing < 0 ? -n : n);
    float hemi = saturate(n.y * 0.5 + 0.5);
    float3 indirect = lerp(ground.rgb, sky.rgb, hemi);
    float3 sun = sunlight.rgb * shadow;
    float3 to_lamp = lamp.xyz - surface.world;
    float range = saturate(1.0 - dot(to_lamp,to_lamp) * lamp.w);
    float3 nearby = emission.rgb * range * range * saturate(dot(unit(to_lamp),n) * 0.8 + 0.2);
    if (emission.w > 0 && range > 0 && m != 3) {
        // Thin blades still receive wrapped light at grazing angles. Offset
        // toward the light on either side of their two-sided caster.
        float3 bias_normal = m == 4 && dot(to_lamp, n) < 0 ? -n : n;
        nearby *= lamp_visibility(to_lamp, bias_normal);
    }
    float3 base = surface.colour;
    float rim = 1 - saturate(dot(n,v));
    float spec = saturate(dot(n,unit(v + light)));
    float3 colour = base * (indirect + sun * saturate(facing) + nearby);
    float3 highlight = sun * saturate(facing);
    if (m == 4) {
        colour += sun * base * float3(0.85,1,0.46) * saturate(-facing) * 0.63;
    } else if (m == 6) {
        colour += highlight * (0.53 * pow(spec,31.0) + 0.1 * rim * rim) * base;
    } else if (m == 2) {
        colour = lerp(colour, sky.rgb, 0.18 + 0.32 * rim);
        float shine = water_glints(surface.world);
        float spec8 = spec * spec;
        spec8 *= spec8;
        spec8 *= spec8;
        colour += highlight * (0.13 * spec8 * spec8 * spec8);
        colour += shine * (0.174 * highlight + 0.051 * min(sky.rgb, 1.0));
    } else if (m == 3) {
        colour = base;
    } else {
        colour += sky.rgb * rim * rim * 0.045;
    }
    colour = lerp(colour, mist.rgb, 1 - exp2(-mist.w * dot(view, view)));
    return float4(saturate(colour), 1);
}

struct Overlay {
    float4 clip : SV_Position;
    centroid float4 colour : COLOR;
};

Overlay hud_vs(Vertex vertex) {
    Overlay hud;
    float2 clip = vertex.position.xy * float2(2, -2) / output_size.xy + float2(-1,1);
    hud.clip = float4(clip, 0, 1);
    hud.colour = float4(vertex.colour, saturate(vertex.material));
    return hud;
}

float4 hud_ps(Overlay hud) : SV_Target {
    return hud.colour;
}

// The scene and resolve entry points bind different views to t0.
// Texture loads decode sRGB before averaging. The destination sRGB view
// encodes once, on both the RGBA capture and BGRA presentation paths.
Texture2DMS<float4, 4> samples : register(t0);

float4 resolve_vs(uint vertex : SV_VertexID) : SV_Position {
    float2 corner = float2((vertex << 1) & 2, vertex & 2);
    return float4(corner * float2(2, -2) + float2(-1, 1), 0, 1);
}

float4 resolve_ps(float4 position : SV_Position) : SV_Target {
    int2 p = int2(position.xy);
    float3 sum = samples.Load(p, 0).rgb + samples.Load(p, 1).rgb
               + samples.Load(p, 2).rgb + samples.Load(p, 3).rgb;
    return float4(sum * 0.25, 1);
}
