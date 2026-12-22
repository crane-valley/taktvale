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
        float2 p = surface.world.xz;
        float t = eye_time.w;
        float wave = 0.5 + 0.5 * sin(dot(p, float2(5,17)) + t * 2.7 + sin(p.y * 11 - t * 3));
        colour = lerp(colour, sky.rgb, 0.18 + 0.32 * rim);
        colour += highlight * (0.28 * pow(wave, 21.0) + 0.7 * pow(spec,60.0));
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
