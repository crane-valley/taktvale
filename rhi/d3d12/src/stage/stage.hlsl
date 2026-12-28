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
    float4 ground_contacts[16];
};
Texture2D<float> occlusion : register(t0);
TextureCube<float> lamp_depth : register(t1);
Texture3D<float4> village_air : register(t2);
SamplerState wind_sampler : register(s1);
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
    if (vertex.material == 20 || vertex.material == 25 || vertex.material == 27) return float4(0, 0, -1, 1);
    return float4(project_sun(vertex.position), 1);
}

// A fixed ratio keeps the finite perspective depth identical on all faces.
// output_size.w is the lamp radius. The nearest 1/48 is inside the emitter.
float lamp_z(float forward) {
    return (48 * forward - output_size.w) / 47;
}

float4 lamp_vs(Vertex vertex) : SV_Position {
    // Emissive geometry includes the flame and the source inside a lantern.
    if (vertex.material == 3 || vertex.material == 20 || vertex.material == 25 || vertex.material == 27) return float4(0, 0, -1, 1);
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
    // The range follows the view horizontally, never the local chart origin.
    if (vertex.material == 27) {
        p.xyz *= float3(1.38,1.28,1.38);
        p.xz += eye_time.xz;
    }
    Surface surface;
    surface.clip = float4(dot(clip_x,p), dot(clip_y,p), dot(clip_z,p), dot(clip_w,p));
    surface.world = p.xyz;
    if (vertex.material == 20) {
        // Reconstruct a perspective ray from the scaled projection rows.
        surface.clip = float4(p.xy, 1, 1);
        float3 dx = clip_x.xyz / max(1e-6, dot(clip_x.xyz, clip_x.xyz));
        float3 dy = clip_y.xyz / max(1e-6, dot(clip_y.xyz, clip_y.xyz));
        surface.world = clip_w.xyz + p.x * dx + p.y * dy;
    }
    surface.colour = vertex.colour;
    surface.normal = vertex.material == 27 ? vertex.normal / float3(1.38,1.28,1.38) : vertex.normal;
    surface.material = vertex.material;
    return surface;
}

// Use the same signed lattice, texel centres and bend response as the
// character cloth and reference landscape. The sun sees the deformed canopy.
Vertex wind_position(Vertex vertex) {
    float m = vertex.material;
    bool cloth = m >= 32 && m < 33;
    if (m == 4 || m == 11 || m == 15 || cloth) {
        float3 p = vertex.position;
        float3 texel = p * 0.8 - ground_contacts[13].xyz + 0.5;
        float4 air = village_air.SampleLevel(wind_sampler, texel / float3(32,8,32), 0);
        float3 v = air.xyz * 16;
        float pressure = dot(v.xz, v.xz);
        float3 flow = (v + float3(-v.z,0,v.x) * air.w * 0.24) * rsqrt(19 + dot(v,v));
        flow.y -= 0.29 * pressure / (36 + pressure);
        if (cloth) {
            float u = (m - 32) * 2;
            vertex.position += float3(flow.x,abs(flow.y)*0.81,flow.z)*(u*(0.35+0.65*u)*1.3);
        } else {
            vertex.position += flow * (0.074 * clamp(p.y,0,1.8));
        }
    }
    return vertex;
}

float4 settlement_sun_vs(Vertex vertex) : SV_Position {
    return sun_vs(wind_position(vertex));
}

Surface settlement_vs(Vertex vertex) {
    return scene_vs(wind_position(vertex));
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

float lamp_visibility(float3 to_lamp, float3 normal, float spread, bool settlement) {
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
    float3 u = unit(cross(normal,other)) * (0.018 * length(ray) + 0.23 * spread);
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
    // Alder's large lit surfaces benefit from issuing the taps together.
    // Keep one comparison in the other pixel shaders to reduce PSO setup.
    const int group = settlement ? 12 : 1;
    [loop] for (int start = 0; start < 12; start += group) {
        [unroll] for (int i = start; i < start + group; ++i) {
            total += lamp_sample(p + disk[i].x * u + disk[i].y * v, bias);
        }
    }
    return total / 12;
}

float grain(float2 p) {
    float3 v = frac(p.xyx * float3(0.1031,0.1030,0.0973));
    v += dot(v, v.yzx + 33.33);
    return frac((v.x + v.y) * v.z);
}

float veil(float2 q) {
    float2 i = floor(q);
    float2 w = frac(q);
    w = w * w * (3.0 - 2.0 * w);
    return lerp(lerp(grain(i), grain(i + float2(1,0)), w.x),
                lerp(grain(i + float2(0,1)), grain(i + 1), w.x), w.y);
}

float3 sunset(float3 d) {
    float h = saturate(d.y);
    float glow = saturate(dot(d, direction.xyz));
    float3 haze = lerp(mist.rgb, float3(1.7, 0.63, 0.24), glow * glow);
    float3 zenith = sky.rgb * float3(0.075, 0.21, 0.73);
    float3 clear = lerp(haze, zenith, smoothstep(-0.02, 0.34, h));
    clear += sunlight.rgb * (0.16 * pow(glow, 9) + 0.34 * pow(glow, 96));
    float2 q = d.xz * float2(1.25, 2.27) / (h + 0.21);
    q += float2(0.012, -0.004) * eye_time.w;
    float2 drift = float2(veil(q), veil(q + 3.15));
    q += drift * 0.42;
    float cloud = 0.53 * veil(q) + 0.27 * veil(q * 2.1 + 9)
                + 0.13 * veil(q * 4.7) + 0.07 * veil(q * 10.4);
    float scatter = smoothstep(0.50,0.68,cloud) * smoothstep(0.01,0.19,h);
    float3 silver = lerp(haze, float3(1,0.86,0.73), 0.52);
    float3 vapor = lerp(silver, sky.rgb * 0.8, smoothstep(0.63,0.89,cloud));
    float disk = smoothstep(0.99980,0.99990,glow);
    return lerp(clear + disk * float3(1.4,1.15,0.85), vapor, scatter * 0.84);
}

float3 develop(float3 c) {
    c = max(c, 0.0);
    return saturate(c*(2.15*c+0.126)/(c*(2.02*c+0.97)+0.206));
}

float3 stone(float3 base, float3 p, float distance) {
    float2 q = (p.xz + p.y * float2(0.61,0.43));
    float2 t = float2(q.x+q.y*0.32,q.y-q.x*0.32);
    float soft = veil(t * float2(0.9,1.5));
    float marble = veil(t * float2(1.5,4.8) + soft);
    float grain = veil(q * 20.4);
    float crack = abs(veil(t * 0.80 + marble * 0.15) - 0.46);
    float veins = 1 - smoothstep(0.001,0.015,crack);
    float detail = 1 - smoothstep(7.0,26.0,distance);
    float pores = (grain-0.5) * 0.34 + (veil(q * 60) - 0.5) * 0.24 - veins*0.25;
    return base * (0.61+0.51*soft+0.21*marble+detail*pores);
}

// The trail uses two material tags. Only this terrain carries the meadow
// and path palette. Keep the variation anchored to the simulation grid.
float3 meadow(float3 dye, float3 p, float range) {
    float2 q = float2(p.x + p.z * 0.31, p.z - p.x * 0.31);
    float drift = veil(q * 0.54);
    float folds = veil(q * float2(2.6, 3.4) + drift * 0.4);
    float tuft = veil(q * float2(8.5, 6.2) + folds);
    float cover = smoothstep(0.31, 0.68, 0.4 * drift + 0.6 * folds);
    float grass = smoothstep(-0.015, 0.083, dye.g - dye.r);
    float3 tint = lerp(float3(1.08, 0.84, 0.70), float3(0.77, 1.08, 0.75), grass);
    float3 blade = lerp(float3(0.71, 0.85, 0.86), float3(1.23, 1.06, 0.84), cover);
    float detail = 1 - smoothstep(6.0, 27.0, range);
    float fleck = veil(q * 28.0 + float2(tuft, folds));
    float soil = 1.06 + 0.22 * folds + detail * (0.40 * (tuft - 0.5) + 0.24 * (fleck - 0.5));
    return dye * tint * soil * lerp(1, blade, 0.28 + 0.72 * grass);
}

float3 river(float3 p, float3 tint, float3 v, float3 light, float3 sun, float range, float glint) {
    float2 q = p.xz - float2(0.36, 0.04) * eye_time.w;
    float swell = veil(q * float2(0.36, 1.3));
    float eddy = veil(q * float2(1.9, 4.4) + 1.1 * swell);
    float wave = sin(q.y * 18.0 + q.x * 2.6 + 7.0 * eddy);
    float detail = 1.0 - smoothstep(10.0, 33.0, range);
    float3 n = unit(float3(0.07 * (eddy - 0.5), 1, 0.2 * (swell - 0.5) + 0.06 * wave * detail));
    float glancing = 1.0 - saturate(dot(n, v));
    float3 wet = lerp(float3(0.012, 0.24, 0.25), tint, 0.44 + 0.32 * eddy);
    float3 mirror = lerp(sky.rgb, mist.rgb, saturate(glancing + 0.3 * (eddy - 0.5)));
    float3 water = wet * (0.60 * sky.rgb + 0.52 * sun * saturate(dot(n, light)));
    float3 colour = lerp(water, mirror, 0.032 + 0.37 * pow(glancing, 4.0));
    float streak = smoothstep(0.85, 1.0, wave) * smoothstep(0.58, 0.83, eddy) * detail;
    float sparkle = pow(saturate(dot(n,unit(v + light))), 142.0);
    return colour + (0.21 * glint + 0.32 * streak + 0.52 * sparkle) * sun;
}

float3 valley_point(float3 p) {
    // Fold the metre chart across matching boundaries of the 1024 m tile.
    p.xz = abs(frac((p.xz + float2(sky.w,ground.w)) / 1024.0 + 0.25) * 1024.0 - 512.0);
    return p;
}

float3 weathered(float3 p, float3 n, float3 mortar) {
    float2 q = p.xz + float2(0.73,0.53) * p.y;
    float cloud = veil(q * 1.8);
    float lichen = saturate(0.61 * cloud + 0.39 * veil(q * 14.6 + cloud) + n.y * 0.14
        + 0.22 * (1 - smoothstep(0.12,1.05,p.y)));
    float3 moss = float3(0.098,0.155,0.037) * (0.3 + veil(q * 33.4) + 0.4 * cloud);
    return lerp(mortar,moss,smoothstep(0.62,0.79,lichen));
}

float3 creek(float3 p, float3 dye, float3 v, float3 light, float3 sun, float dist, float glint) {
    float2 q = p.xz - float2(0.44,0.05) * eye_time.w;
    float swell = veil(q * float2(1.1,2.85));
    float wave = veil(q * float2(5.7,14.7) + 1.9 * swell);
    float ripple = sin(49 * q.y + wave * 4 + 15 * swell);
    float detail = 1 - smoothstep(7.0,34.0,dist);
    float3 n = unit(float3(0.088*(swell-0.5),1,0.17*(wave-0.5)+0.032*ripple*detail));
    float3 ray = reflect(-v,n);
    float glare = saturate(dot(ray,light));
    float3 hills = sky.rgb * lerp(float3(0.064,0.14,0.18),float3(0.33,0.38,0.47),swell);
    float3 air = mist.rgb * 0.33 + sunlight.rgb * 0.14 * pow(glare, 11);
    float horizon = smoothstep(0.05,0.30,ray.y + 0.13*(swell-0.5));
    float3 reflection = lerp(hills,air,horizon);
    float3 water = dye * (sky.rgb + 0.55*sun) * float3(0.32,0.37,0.32);
    water *= 0.73 + 0.33*wave + 0.18*swell;
    float fresnel = 1 - saturate(dot(n,v));
    float3 colour = lerp(water, reflection,0.196 + 0.61*pow(fresnel,2));
    float sparkle = 0.18 * pow(glare,276) + 1.80 * pow(glare,1210);
    return colour + sun * (sparkle + 0.038 * glint);
}

float ground_light(float3 p) {
    float occlusion = 0;
    [loop] for (int i=0; i<16; ++i) {
        float4 foot = ground_contacts[i];
        if (foot.w == 0) break;
        float3 delta = (p - foot.xyz) * float3(1,2.5,1);
        float amount = saturate(1 - dot(delta,delta)*foot.w);
        occlusion = max(occlusion,amount*amount);
    }
    return 1 - 0.69*occlusion;
}

float3 valley_air(float3 c, float3 ray, float dist, float2 xy) {
    float sunward = saturate(dot(ray,direction.xyz));
    float scatter = pow(sunward,8);
    float3 amber = sunlight.rgb * scatter;
    float haze = max(0,dist-3.7);
    float fog = 1 - exp2(-mist.w * (haze * haze + 11.7*haze));
    float3 air = mist.rgb + 0.35 * amber;
    float3 tint = lerp(c,air,fog * 0.926);
    tint += amber * (0.026 + 0.104 * smoothstep(7.5,51.0,dist)) + sunlight.rgb * 0.22 * pow(sunward,56);
    float2 edge = xy / output_size.xy - 0.5;
    return tint * (1.025 - 0.89 * dot(edge,edge));
}

// These switches are fixed per entry point. Keep the complete materials
// for callers that can change the visible set over the stage lifetime.
static const uint SKY_TRIANGLE = 1;
static const uint TRAIL = 2;
static const uint LAMP_SHADOW = 4;
static const uint COMPLETE = SKY_TRIANGLE | TRAIL | LAMP_SHADOW;

float4 illuminate(Surface surface, bool painted, bool valley, bool settlement, uint features) {
    if ((features & SKY_TRIANGLE) && surface.material == 20) {
        float3 ray = unit(surface.world);
        float3 background = sunset(ray);
        if (valley) {
            background = valley_air(background,ray,0,surface.clip.xy);
        }
        return float4(painted ? develop(background) : background, 1);
    }
    float3 view = eye_time.xyz - surface.world;
    float3 v = unit(view);
    float3 n = unit(surface.normal);
    float3 light = direction.xyz;
    float facing = dot(n,light);
    float m = surface.material;
    // Keep this projection separate to preserve Ridgewater's distant colours.
    if (valley && m == 27) {
        float3 tint = surface.colour * surface.colour;
        float high = smoothstep(-5.0,36.0,surface.world.y);
        float3 air = lerp(mist.rgb, mist.rgb * float3(0.71,0.77,0.92), high);
        float sunward = saturate(dot(-v,light));
        air += sunlight.rgb * pow(sunward,6) * 0.24;
        float3 q = surface.world;
        q.xz -= eye_time.xz;
        float3 shell = stone(tint, q * 0.135, 0);
        float3 cliff = shell * (sky.rgb + sunlight.rgb * saturate(0.19 + facing) * 0.69);
        float3 peaks = lerp(cliff,air,0.81 - 0.43*high);
        return float4(develop(valley_air(peaks,-v,0,surface.clip.xy)),1);
    }
    bool path = painted && (features & TRAIL) && m == 40;
    bool stream = painted && (features & TRAIL) && m == 41;
    // Both sides cast depth, so offset a thin leaf toward its sunlit side.
    float shadow = coverage(surface.world, m == 4 && facing < 0 ? -n : n);
    float hemi = saturate(n.y * 0.5 + 0.5);
    float3 indirect = lerp(ground.rgb, sky.rgb, hemi);
    float3 sun = sunlight.rgb * shadow;
    float3 to_lamp = lamp.xyz - surface.world;
    float range = saturate(1.0 - dot(to_lamp,to_lamp) * lamp.w);
    float3 nearby = emission.rgb * range * range * saturate(dot(unit(to_lamp),n) * 0.8 + 0.2);
    if ((features & LAMP_SHADOW) && emission.w > 0 && range > 0 && m != 3) {
        // Thin blades still receive wrapped light at grazing angles. Offset
        // toward the light on either side of their two-sided caster.
        float3 bias_normal = m == 4 && dot(to_lamp, n) < 0 ? -n : n;
        float spread = settlement ? ground_contacts[13].w : 0;
        float visible = lamp_visibility(to_lamp, bias_normal, spread, settlement);
        nearby *= settlement ? lerp(0.075,1.0,visible) : visible;
    }
    if (settlement) {
        [unroll] for (int i=5; i<13; i+=2) {
            float4 fill = ground_contacts[i];
            float3 delta = fill.xyz - surface.world;
            float envelope = saturate(1 - dot(delta,delta)*fill.w);
            nearby += ground_contacts[i+1].rgb * envelope * envelope * saturate(0.22 + 0.78*dot(unit(delta),n));
        }
    }
    float3 base = surface.colour;
    float dist = length(view);
    float3 texture_pos = valley ? valley_point(surface.world) : surface.world;
    if (painted) {
        if ((valley || settlement) && m < 19 && m != 6 && m != 8) base *= base;
        if (settlement && m == 1) {
            float2 earth = texture_pos.xz;
            float patches = veil(earth*1.82) - 0.5;
            float detail = veil(earth*38) - 0.5;
            base *= 1.0 + 0.34*patches + 0.22*detail*(1 - smoothstep(3,14,dist));
        }
        if (m == 6 || m == 8 || m >= 19) base *= base;
        if (m == 0 || path || (valley && m == 14)) {
            float3 tint = path ? base * float3(1.02, 1.12, 1.36) : base;
            if (valley && m == 14) tint *= float3(0.69, 0.64, 0.70);
            float3 rock = stone(tint, texture_pos, dist);
            if (path) {
                float slope = 1.0 - smoothstep(0.48, 0.82, n.y);
                base = lerp(meadow(base, texture_pos, dist), rock, slope);
            } else if (valley && m == 14) {
                base = weathered(texture_pos, n, rock);
            } else {
                base = rock;
            }
        }
    }
    float rim = 1 - saturate(dot(n,v));
    float spec = saturate(dot(n,unit(v + light)));
    float3 colour = base * (indirect + sun * saturate(facing) + nearby);
    float3 highlight = sun * saturate(facing);
    float shine = 0;
    if (m == 2 || stream) shine = water_glints(valley && stream ? texture_pos : surface.world);
    if (m == 4) {
        colour += sun * base * float3(0.85,1,0.46) * saturate(-facing) * 0.63;
    } else if (m == 6) {
        colour += highlight * (0.53 * pow(spec,31.0) + 0.1 * rim * rim) * base;
    } else if (painted && (m == 19 || m == 21 || m == 22 || m == 23 || m == 24 || m == 8)) {
        float lacquer = m == 21 ? 1.0 : m == 19 ? 0.44 : 0.0;
        float gloss = m == 22 ? 0.14 : 0.06 + lacquer;
        float sheen = pow(spec, 28.0 + 96.0 * lacquer);
        float3 reflection = reflect(-v,n);
        float3 environment = lerp(ground.rgb,sky.rgb,smoothstep(-0.12,0.10,reflection.y));
        colour += highlight * (gloss * sheen);
        colour += environment * (0.04 + 0.14 * lacquer) * (0.2 + rim * rim);
        colour += indirect * base * rim * rim * ((m == 23 || m == 8) ? 0.95 : 0.20);
    } else if (stream) {
        colour = valley ? creek(texture_pos, base, v, light, sun, dist, shine)
                        : river(surface.world, base, v, light, sun, dist, shine);
    } else if (m == 2) {
        colour = lerp(colour, sky.rgb, 0.18 + 0.32 * rim);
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
    if (painted) {
        if (m == 3) colour = base * (1.75 + rim);
        if (m == 25) colour = 6.2 * base;
        if (m == 5) colour = 1.65 * base * base;
        if (m == 6) colour += sun * shadow * pow(spec,56.0) * lerp(base,1,0.55);
        // These mutually exclusive finishes only differ in coordinates and tint.
        if (m == 0 || m == 7 || (settlement && m == 12)) {
            float2 grain_uv = float2(texture_pos.x + texture_pos.z, texture_pos.y);
            float2 scale = m == 7 ? float2(15,1.25) : float2(23,1.24);
            float detail = veil(m == 0 ? texture_pos.xz * 0.49 : grain_uv * scale);
            if (m == 0) {
                float patina = 0.019 + 0.074 * detail;
                colour += highlight * patina * pow(spec,32.0);
            } else {
                colour *= m == 7 ? 0.80 + 0.31 * detail : 0.79 + 0.38 * detail;
            }
        }
        if (valley) {
            float back = saturate(dot(light,-v));
            float edge = rim * rim * saturate(0.46 + facing);
            if (m == 22 || m == 23) {
                float3 scatter = base + float3(0.74,0.45,0.26);
                colour += (0.036 * back + 0.82 * edge * back * back) * sun * scatter;
            }
            if (m == 4 || m == 11 || m == 42) {
                float scatter = 0.018 + saturate(-facing) * 0.19 + 0.78 * pow(back,6);
                colour += base * sun * scatter * float3(0.88,0.68,0.53);
                if (m == 42) colour += (0.26 * sky.rgb + 0.094) * base;
            }
            if (m == 18) colour = 5.8 * base;
            if (m == 40 || m == 41 || m == 4 || m == 42 || m == 0)
                colour *= ground_light(surface.world);
            return float4(develop(valley_air(colour,-v,dist,surface.clip.xy)),1);
        }
        if (settlement) {
            if (m == 1 || m == 0 || m == 4) colour *= ground_light(surface.world);
            if (m == 9) {
                float high = smoothstep(2,32,surface.world.y);
                float3 air = lerp(mist.rgb, mist.rgb * float3(0.52,0.59,0.83),high);
                float3 cliff = base * (0.68 * sky.rgb + sunlight.rgb * saturate(facing + 0.18));
                return float4(develop(lerp(cliff,air,0.86 - 0.46*high)),1);
            }
            if (m >= 19 && m <= 24) {
                float3 source = unit(to_lamp);
                float sheen = pow(saturate(dot(n,unit(v+source))),26.0);
                colour += nearby * (0.034*rim*rim + sheen*(m == 21 ? 0.3 : 0.066));
            }
            if (m == 3) colour = base * (2.34 + rim);
            if (m == 11 || m == 4 || m == 15) {
                float back = saturate(dot(light,-v));
                colour += base * sun * (0.44 * saturate(-facing) + 0.72 * pow(back,6)) * float3(1,0.78,0.5);
            }
        }
        float haze = max(0, dist-12.0);
        float fog = 1.0 - exp2(-mist.w * haze * haze);
        float lobe = saturate(dot(-v,light));
        float3 haze_tint = lerp(mist.rgb, float3(1.2,0.62,0.28), lobe*lobe);
        colour = lerp(colour,haze_tint,fog);
        float2 edge = surface.clip.xy/output_size.xy - 0.5;
        colour *= 1.05 - 0.70 * dot(edge,edge);
        return float4(develop(colour),1);
    }
    colour = lerp(colour, mist.rgb, 1 - exp2(-mist.w * dot(view, view)));
    return float4(saturate(colour), 1);
}

Texture2D<float4> base_colour : register(t3);
SamplerState linear_repeat : register(s2);
cbuffer Material : register(b2) { float4 tint_sided; };

// Keep UVs at full precision in the same stream used by both shadow passes.
float4 textured_ps(Surface surface, bool front : SV_IsFrontFace) : SV_Target {
    float3 texel = base_colour.Sample(linear_repeat, surface.colour.xy).rgb;
    if (!front && tint_sided.w == 0) discard;
    surface.normal = front ? surface.normal : -surface.normal;
    surface.colour = texel * tint_sided.rgb;
    return illuminate(surface, false, false, false, LAMP_SHADOW);
}

float4 scene_ps(Surface surface) : SV_Target {
    return illuminate(surface, false, false, false, COMPLETE);
}

float4 linear_ground_ps(Surface surface) : SV_Target {
    return illuminate(surface, false, false, false, LAMP_SHADOW);
}

float4 linear_plain_ps(Surface surface) : SV_Target {
    return illuminate(surface, false, false, false, 0);
}

float4 painted_ps(Surface surface) : SV_Target {
    return illuminate(surface, true, false, false, COMPLETE);
}

float4 painted_trail_ps(Surface surface) : SV_Target {
    return illuminate(surface, true, false, false, SKY_TRIANGLE | TRAIL);
}

float4 painted_court_ps(Surface surface) : SV_Target {
    return illuminate(surface, true, false, false, SKY_TRIANGLE);
}

float4 settlement_view(Surface surface, uint features) {
    // Measure forward distance in metres, including for centroid samples at edges.
    float depth = surface.material == 20 ? 32 : max(0, dot(clip_w, float4(surface.world,1)));
    if (ground_contacts[14].x > 0) {
        float t = saturate(depth/32);
        float3 c = lerp(float3(0.006,0.025,0.09),float3(0.026,0.64,0.69),smoothstep(0,0.68,t));
        c = lerp(c,float3(1,0.93,0.59),smoothstep(0.60,1,t));
        return float4(c*(0.86+0.14*smoothstep(0,0.06,frac(depth))),1);
    }
    float4 focus = ground_contacts[15];
    if (focus.w > 0 && surface.material != 20 && surface.material != 5) {
        float3 ray = focus.xyz - eye_time.xyz;
        float span = length(ray);
        float t = depth/max(0.01,span);
        float gap = span-depth;
        float offset = length(surface.world - (eye_time.xyz + t*ray));
        float radius = 0.36+0.29*t;
        float mask = 1 - smoothstep(radius*0.69,radius*1.35,offset);
        float fade = max(mask,1 - smoothstep(0.38,1.1,depth))*smoothstep(0.53,0.82,gap);
        float threshold = frac(52.982*frac(dot(floor(surface.clip.xy),float2(0.06711,0.00584))));
        if (fade > threshold) discard;
    }
    return illuminate(surface, true, false, true, features);
}

float4 settlement_ps(Surface surface) : SV_Target {
    return settlement_view(surface, COMPLETE);
}

float4 settlement_local_ps(Surface surface) : SV_Target {
    return settlement_view(surface, SKY_TRIANGLE | LAMP_SHADOW);
}

float4 valley_ps(Surface surface) : SV_Target {
    return illuminate(surface, true, true, false, COMPLETE);
}

float4 valley_trail_ps(Surface surface) : SV_Target {
    return illuminate(surface, true, true, false, SKY_TRIANGLE | TRAIL);
}

// Normal.xy holds the signed quad coordinates. The third component is a
// per-puff noise phase so the grain follows the moving particle.
float4 particle_ps(Surface surface) : SV_Target {
    float2 p = surface.normal.xy;
    float2 q = p * 2.7 + surface.normal.z;
    float grain = veil(q) * 0.65 + veil(q * 2.3) * 0.35;
    float radial = saturate(1.0 - dot(p,p));
    float alpha = radial * smoothstep(0.0, 0.62, radial + (grain - 0.5) * 0.75);
    float shade = coverage(surface.world, float3(0,1,0));
    float3 light = sky.rgb * 0.76 + ground.rgb * 0.44 + sunlight.rgb * (0.16 + 0.32 * shade);
    float3 tint = surface.colour * light * (0.81 + 0.18 * p.y + 0.26 * grain);
    return float4(develop(tint), saturate(surface.material) * alpha);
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

// Each group writes up to 128 triangle-list vertices of one rigid part.
// Addresses in the character book and the four-word header count u32s.
ByteAddressBuffer book : register(t0, space1);
ByteAddressBuffer joints : register(t1, space1);
ByteAddressBuffer tiles : register(t2, space1);
RWByteAddressBuffer posed : register(u0, space1);

float3 rgb_bytes(uint v) {
    return float3(v & 255, (v >> 8) & 255, (v >> 16) & 255) / 255.0;
}

[numthreads(128, 1, 1)]
void articulate(uint3 block : SV_GroupID, uint lane : SV_GroupIndex) {
    uint joint = tiles.Load(block.x * 4) * 112;
    uint4 span = joints.Load4(joint);
    uint i = (block.x - span.w) * 128 + lane;
    if (i >= span.z) return;
    uint address = book.Load(4 * (span.x + i));
    uint4 packed = book.Load4(address * 4);
    int3 local = int3(asint(packed.x << 16), asint(packed.x), asint(packed.y << 16)) >> 16;
    float3 coord = float3(local) / 8192.0;
    int3 sn = int3(asint(packed.z << 24), asint(packed.z << 16), asint(packed.z << 8)) >> 24;
    float3 normal = max(float3(sn) / 127.0, -1.0);
    float weight = float(packed.z >> 24) / 255.0;
    uint palette = joints.Load(joint + 96 + (packed.y >> 24) * 4);
    float3 rgb = rgb_bytes(packed.w) * rgb_bytes(palette).zyx;
    float4 origin = asfloat(joints.Load4(joint + 16));
    float4 x = asfloat(joints.Load4(joint + 32));
    float4 y = asfloat(joints.Load4(joint + 48));
    float4 z = asfloat(joints.Load4(joint + 64));
    float4 bend = asfloat(joints.Load4(joint + 80));
    float3 at = origin.xyz + (x.xyz * coord.x + y.xyz * coord.y + z.xyz * coord.z) + bend.xyz * weight;
    float3 n = normal * float3(x.w, y.w, z.w);
    n = x.xyz * n.x + y.xyz * n.y + z.xyz * n.z;
    // Compress the folds continuously near the floor. A hard clamp puts
    // every layer of embroidery on the same depth plane.
    if (origin.w > 0.0 && at.y < bend.w + 0.04) {
        float scale = 0.04 / (0.08 + bend.w - at.y);
        at.y = bend.w + 0.04 * scale;
        n.xz *= scale * scale;
    }
    n = normalize(n);
    uint dst = (span.y + i) * 40;
    posed.Store3(dst, asuint(at));
    posed.Store3(dst + 12, asuint(n));
    posed.Store3(dst + 24, asuint(rgb));
    posed.Store(dst + 36, asuint(float((packed.y >> 16) & 255)));
}
