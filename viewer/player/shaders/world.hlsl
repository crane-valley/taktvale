#include "taktvale/draw.hlsli"

static const float STONE = 0;
static const float TURF = 1;
static const float WATER = 2;
static const float GLOW = 3;
static const float PLANT = 4;
static const float WIRE = 5;
static const float GOLD = 6;
static const float WOOD = 7;
static const float CLOTH = 8;
static const float RIDGE = 9;
static const float LEAF = 11;
static const float BARK = 12;
static const float PETAL = 15;
static const float POLISHED = 19;
static const float SKY = 20;
static const float LACQUER = 21;
static const float SKIN = 22;
static const float WOVEN = 23;
static const float WORN = 24;
static const float HORIZON = 27;
static const float BANNER = 32;

struct Globals {
    float4 clip[4];
    float4 sun_clip[4];
    float4 eye_seconds;
    float4 sunward_offset;
    float4 sunlight_bias;
    float4 sky;
    float4 ground;
    float4 mist_density;
    float4 size_sun_side;
    float4 air_origin;
    float4 focus_cutaway;
    float4 depth_only;
    float4 lamp_reach;
    float4 lamp_light_texel;
    float4 lamp_falloff_spread;
    float4 feet[4];
    float4 fill_at[4];
    float4 fill_light[4];
};
ConstantBuffer<Globals> globals : register(b0, space0);
Texture3D<float4> air : register(t0, space0);
SamplerState between_cells : register(s0, space0);

Texture2D<float> sun_map : register(t0, space1);
TextureCube<float> lamp_map : register(t1, space1);
SamplerComparisonState nearer : register(s0, space1);

struct Caster {
    float4 clip[4];
    float4 skipped;
};
INLINE_DATA(Caster, caster);

struct Surface {
    float4 clip : SV_Position;
    centroid float3 world : WORLD;
    centroid float3 normal : NORMAL;
    centroid float3 colour : COLOUR;
    nointerpolation float material : MATERIAL;
};

float4 through(float4 rows[4], float3 p) {
    float4 q = float4(p, 1);
    return float4(dot(rows[0], q), dot(rows[1], q), dot(rows[2], q), dot(rows[3], q));
}

float3 unit(float3 v) {
    return v * rsqrt(max(dot(v, v), 1e-8));
}

struct Place {
    float4 at_width : ATTR4;
    float4 turn_height : ATTR5;
};

float3 turned(Place place, float3 v) {
    float2 turn = place.turn_height.xy;
    return float3(v.x * turn.x + v.z * turn.y, v.y, v.z * turn.x - v.x * turn.y);
}

float3 placed(Place place, float3 p) {
    float width = place.at_width.w;
    return place.at_width.xyz + turned(place, p * float3(width, place.turn_height.z, width));
}

float3 blown(float3 p, float root, float material) {
    bool banner = material >= BANNER && material < BANNER + 1;
    if (material != PLANT && material != LEAF && material != PETAL && !banner) return p;
    float3 at = p * 0.8 - globals.air_origin.xyz + 0.5;
    float4 cell = air.SampleLevel(between_cells, at / float3(32, 8, 32), 0);
    float3 v = cell.xyz * 16;
    float pressure = dot(v.xz, v.xz);
    float3 flow = (v + float3(-v.z, 0, v.x) * cell.w * 0.24) * rsqrt(19 + dot(v, v));
    flow.y -= 0.29 * pressure / (36 + pressure);
    if (!banner) return p + flow * (0.074 * clamp(p.y - root, 0, 1.8));
    float u = (material - BANNER) * 2;
    return p + float3(flow.x, abs(flow.y) * 0.81, flow.z) * (u * (0.35 + 0.65 * u) * 1.3);
}

float4 cast(float3 p, float material) {
    if (any(material == caster.skipped)) return float4(0, 0, -1, 1);
    return through(caster.clip, p);
}
float4 sun_vertex(float3 position : ATTR0, float material : ATTR3, Place place) : SV_Position {
    return cast(blown(placed(place, position), place.at_width.y, material), material);
}
float4 lamp_vertex(float3 position : ATTR0, float material : ATTR3, Place place) : SV_Position {
    return cast(placed(place, position), material);
}

Surface world_vertex(float3 position : ATTR0, float3 normal : ATTR1, float3 colour : ATTR2,
                     float material : ATTR3, Place place, float4 tint : ATTR6) {
    float2 size = float2(place.at_width.w, place.turn_height.z);
    Surface surface;
    surface.normal = turned(place, normal * size.yxy);
    surface.colour = colour * tint.rgb;
    surface.material = material;
    if (material == SKY) {
        float3 x = globals.clip[0].xyz;
        float3 y = globals.clip[1].xyz;
        surface.clip = float4(position.xy, 0, 1);
        surface.world = globals.clip[3].xyz + position.x * x / max(1e-6, dot(x, x))
                      + position.y * y / max(1e-6, dot(y, y));
        return surface;
    }
    surface.world = blown(placed(place, position), place.at_width.y, material);
    if (material == HORIZON) surface.world.xz += globals.focus_cutaway.xz;
    surface.clip = through(globals.clip, surface.world);
    return surface;
}

float sunlit(float3 position, float3 normal) {
    float3 s = through(globals.sun_clip, position + normal * globals.sunward_offset.w).xyz;
    float2 uv = float2(s.x, -s.y) * 0.5 + 0.5;
    if (any(uv < 0) || any(uv > 1) || s.z <= 0 || s.z >= 1) return 1;
    float side = globals.size_sun_side.z;
    float2 p = uv * side - 0.5;
    float2 cell = floor(p);
    float2 f = p - cell;
    float4 across = float4(1 - f.x, 2 - f.x, 1 + f.x, f.x);
    float4 down = float4(1 - f.y, 2 - f.y, 1 + f.y, f.y);
    float depth = s.z + globals.sunlight_bias.w;
    float lit = 0;
    [unroll] for (int y = 0; y < 2; ++y) {
        [unroll] for (int x = 0; x < 2; ++x) {
            float2 corner = (cell + float2(x, y) * 2) / side;
            float4 four = sun_map.GatherCmpRed(nearer, corner, depth);
            float2 u = x == 0 ? across.xy : across.zw;
            float2 v = y == 0 ? down.xy : down.zw;
            lit += dot(four, float4(u.x * v.y, u.y * v.y, u.y * v.x, u.x * v.x));
        }
    }
    float2 fade = saturate(min(uv, 1 - uv) * 28.0);
    return lerp(1.0, lit / 16.0, min(fade.x, fade.y));
}

float lamp_tap(float3 ray, float bias) {
    float3 axis = abs(ray);
    float reach = globals.lamp_reach.w;
    float nearest = reach / 48;
    float forward = max(max(axis.x, axis.y), axis.z);
    if (forward <= nearest) return 1;
    float d = max(forward - bias, nearest);
    return lamp_map.SampleCmpLevelZero(nearer, ray, (reach - d) / (47 * d));
}

float lamplit(float3 to_lamp, float3 normal) {
    static const float2 SPIRAL[12] = {
        float2(0.2041, 0.0000), float2(-0.2607, 0.2388), float2(0.0399, -0.4547),
        float2(0.3286, 0.4286), float2(-0.6030, -0.1067), float2(0.5712, -0.3634),
        float2(-0.1911, 0.7107), float2(-0.3644, -0.7016), float2(0.7906, 0.2887),
        float2(-0.8224, 0.3395), float2(0.3965, -0.8472), float2(0.2930, 0.9341)
    };
    float3 ray = -to_lamp;
    float3 axis = abs(ray);
    float z = max(max(axis.x, axis.y), axis.z);
    if (z <= globals.lamp_reach.w / 48) return 1;
    float width = z * globals.lamp_light_texel.w;
    float3 p = ray + normal * (1.65 * width);
    float3 other = abs(normal.y) > 0.92 ? float3(1, 0, 0) : float3(0, 1, 0);
    float3 u = unit(cross(normal, other))
             * (0.018 * length(ray) + 0.23 * globals.lamp_falloff_spread.y);
    float3 v = cross(normal, u);
    float total = 0;
    [unroll] for (int i = 0; i < 12; ++i) {
        total += lamp_tap(p + SPIRAL[i].x * u + SPIRAL[i].y * v, 0.55 * width);
    }
    return total / 12;
}

float grain(float2 p) {
    float3 v = frac(p.xyx * float3(0.1031, 0.1030, 0.0973));
    v += dot(v, v.yzx + 33.33);
    return frac((v.x + v.y) * v.z);
}

float veil(float2 q) {
    float2 i = floor(q);
    float2 w = frac(q);
    w = w * w * (3.0 - 2.0 * w);
    return lerp(lerp(grain(i), grain(i + float2(1, 0)), w.x),
                lerp(grain(i + float2(0, 1)), grain(i + 1), w.x), w.y);
}

float2x2 water_footprint(float3 world) {
    float4 p = float4(world, 1);
    float w = dot(globals.clip[3], p);
    float2 ndc = float2(dot(globals.clip[0], p), dot(globals.clip[1], p)) / w;
    float2 x = globals.clip[0].xz - ndc.x * globals.clip[3].xz;
    float2 y = globals.clip[1].xz - ndc.y * globals.clip[3].xz;
    float det = abs(x.x * y.y - x.y * y.x);
    float2 pixel = (2.0 * w / max(det, 1e-6)) / globals.size_sun_side.xy;
    return float2x2(float2(y.y, -y.x) * pixel.x, float2(-x.y, x.x) * pixel.y);
}

float phase_span(float2x2 footprint, float2 phase) {
    float2 span = abs(mul(footprint, phase));
    return span.x + span.y;
}

float glints(float3 world) {
    const float2 ripple = float2(0.58, 9.4);
    const float2 packet = float2(4.9, 2.7);
    const float2 turn = float2(1.54, -1.72);
    const float2 grouping = float2(1.17, -0.88);
    float2 q = world.xz - globals.eye_seconds.w * float2(0.19, 0.017);
    float bend = sin(dot(q, turn));
    float group = sin(dot(q, grouping));
    float crest = cos(dot(q, ripple) + 0.58 * bend);
    float patch = cos(dot(q, packet) + 1.08 * bend + 0.75 * group);
    float stroke = smoothstep(0.82, 0.995, crest) * smoothstep(0.17, 0.9, patch);

    float2x2 footprint = water_footprint(world);
    float turned = phase_span(footprint, turn);
    float across = phase_span(footprint, ripple) + 0.58 * turned;
    float along = phase_span(footprint, packet) + 1.08 * turned
                + 0.75 * phase_span(footprint, grouping);
    float fade = 1.0 - smoothstep(0.35, 1.14, max(across, along));
    return stroke * fade * (0.58 + 0.42 * group * group);
}

float3 sunset(float3 ray) {
    float3 mist = globals.mist_density.rgb;
    float height = saturate(ray.y);
    float glow = saturate(dot(ray, globals.sunward_offset.xyz));
    float3 haze = lerp(mist, float3(1.7, 0.63, 0.24), glow * glow);
    float3 zenith = globals.sky.rgb * float3(0.075, 0.21, 0.73);
    float3 clear = lerp(haze, zenith, smoothstep(-0.02, 0.34, height));
    clear += globals.sunlight_bias.rgb * (0.16 * pow(glow, 9) + 0.34 * pow(glow, 96));
    float2 q = ray.xz * float2(1.25, 2.27) / (height + 0.21);
    q += float2(0.012, -0.004) * globals.eye_seconds.w;
    q += float2(veil(q), veil(q + 3.15)) * 0.42;
    float cloud = 0.53 * veil(q) + 0.27 * veil(q * 2.1 + 9)
                + 0.13 * veil(q * 4.7) + 0.07 * veil(q * 10.4);
    float scatter = smoothstep(0.50, 0.68, cloud) * smoothstep(0.01, 0.19, height);
    float3 silver = lerp(haze, float3(1, 0.86, 0.73), 0.52);
    float3 vapor = lerp(silver, globals.sky.rgb * 0.8, smoothstep(0.63, 0.89, cloud));
    float disk = smoothstep(0.99980, 0.99990, glow);
    return lerp(clear + disk * float3(1.4, 1.15, 0.85), vapor, scatter * 0.84);
}

float3 develop(float3 c) {
    c = max(c, 0.0);
    return saturate(c * (2.15 * c + 0.126) / (c * (2.02 * c + 0.97) + 0.206));
}

float3 stone(float3 base, float3 p, float distance) {
    float2 q = p.xz + p.y * float2(0.61, 0.43);
    float2 t = float2(q.x + q.y * 0.32, q.y - q.x * 0.32);
    float soft = veil(t * float2(0.9, 1.5));
    float marble = veil(t * float2(1.5, 4.8) + soft);
    float crack = abs(veil(t * 0.80 + marble * 0.15) - 0.46);
    float veins = 1 - smoothstep(0.001, 0.015, crack);
    float detail = 1 - smoothstep(7.0, 26.0, distance);
    float pores = (veil(q * 20.4) - 0.5) * 0.34 + (veil(q * 60) - 0.5) * 0.24 - veins * 0.25;
    return base * (0.61 + 0.51 * soft + 0.21 * marble + detail * pores);
}

float3 turf(float3 base, float3 p, float distance) {
    float patches = veil(p.xz * 1.82) - 0.5;
    float detail = veil(p.xz * 38) - 0.5;
    return base * (1.0 + 0.34 * patches + 0.22 * detail * (1 - smoothstep(3, 14, distance)));
}

float footing(float3 p) {
    float shade = 0;
    [loop] for (int i = 0; i < 4; ++i) {
        float4 foot = globals.feet[i];
        if (foot.w == 0) break;
        float3 delta = (p - foot.xyz) * float3(1, 2.5, 1);
        float amount = saturate(1 - dot(delta, delta) * foot.w);
        shade = max(shade, amount * amount);
    }
    return 1 - 0.69 * shade;
}

float3 lamps(float3 world, float3 n, float material, float3 to_lamp) {
    float range = saturate(1.0 - dot(to_lamp, to_lamp) * globals.lamp_falloff_spread.x);
    float3 light = globals.lamp_light_texel.rgb * range * range
                 * saturate(dot(unit(to_lamp), n) * 0.8 + 0.2);
    if (globals.lamp_light_texel.w > 0 && range > 0) {
        float3 toward = material == PLANT && dot(to_lamp, n) < 0 ? -n : n;
        light *= lerp(0.075, 1.0, lamplit(to_lamp, toward));
    }
    [unroll] for (int i = 0; i < 4; ++i) {
        float3 delta = globals.fill_at[i].xyz - world;
        float envelope = saturate(1 - dot(delta, delta) * globals.fill_at[i].w);
        light += globals.fill_light[i].rgb * envelope * envelope
               * saturate(0.22 + 0.78 * dot(unit(delta), n));
    }
    return light;
}

float3 lit(Surface surface, float3 v, float distance) {
    float m = surface.material;
    float3 world = surface.world;
    float3 n = unit(surface.normal);
    float3 base = surface.colour * surface.colour;
    float rim = 1 - saturate(dot(n, v));
    if (m == GLOW) return base * (2.34 + rim);
    if (m == WIRE) return 1.65 * base * base;
    if (m == TURF) base = turf(base, world, distance);
    if (m == STONE) base = stone(base, world, distance);

    float3 sky = globals.sky.rgb;
    float3 light = globals.sunward_offset.xyz;
    float facing = dot(n, light);
    float shadow = sunlit(world, m == PLANT && facing < 0 ? -n : n);
    float3 sun = globals.sunlight_bias.rgb * shadow;
    float3 direct = sun * saturate(facing);
    float3 indirect = lerp(globals.ground.rgb, sky, saturate(n.y * 0.5 + 0.5));
    float3 to_lamp = globals.lamp_reach.xyz - world;
    float3 nearby = lamps(world, n, m, to_lamp);
    float spec = saturate(dot(n, unit(v + light)));
    float3 colour = base * (indirect + direct + nearby);

    bool worn = m == POLISHED || m == LACQUER || m == SKIN || m == WOVEN || m == WORN;
    if (m == PLANT) {
        colour += sun * base * float3(0.85, 1, 0.46) * saturate(-facing) * 0.63;
    } else if (m == GOLD) {
        colour += direct * (0.53 * pow(spec, 31.0) + 0.1 * rim * rim) * base;
        colour += sun * shadow * pow(spec, 56.0) * lerp(base, 1, 0.55);
    } else if (worn || m == CLOTH) {
        float lacquer = m == LACQUER ? 1.0 : m == POLISHED ? 0.44 : 0.0;
        float gloss = m == SKIN ? 0.14 : 0.06 + lacquer;
        float mirrored = reflect(-v, n).y;
        float3 around = lerp(globals.ground.rgb, sky, smoothstep(-0.12, 0.10, mirrored));
        colour += direct * (gloss * pow(spec, 28.0 + 96.0 * lacquer));
        colour += around * (0.04 + 0.14 * lacquer) * (0.2 + rim * rim);
        colour += indirect * base * rim * rim * (m == WOVEN || m == CLOTH ? 0.95 : 0.20);
    } else if (m == WATER) {
        colour = lerp(colour, sky, 0.18 + 0.32 * rim);
        colour += direct * (0.13 * pow(spec, 24.0));
        colour += glints(world) * (0.174 * direct + 0.051 * min(sky, 1.0));
    } else {
        colour += sky * rim * rim * 0.045;
    }

    float2 bark = float2(world.x + world.z, world.y);
    if (m == STONE) {
        colour += direct * (0.019 + 0.074 * veil(world.xz * 0.49)) * pow(spec, 32.0);
    } else if (m == WOOD) {
        colour *= 0.80 + 0.31 * veil(bark * float2(15, 1.25));
    } else if (m == BARK) {
        colour *= 0.79 + 0.38 * veil(bark * float2(23, 1.24));
    }
    if (m == TURF || m == STONE || m == PLANT) colour *= footing(world);
    if (worn) {
        float sheen = pow(saturate(dot(n, unit(v + unit(to_lamp)))), 26.0);
        colour += nearby * (0.034 * rim * rim + sheen * (m == LACQUER ? 0.3 : 0.066));
    }
    if (m == LEAF || m == PLANT || m == PETAL) {
        float glow = 0.44 * saturate(-facing) + 0.72 * pow(saturate(dot(light, -v)), 6);
        colour += base * sun * glow * float3(1, 0.78, 0.5);
    }
    return colour;
}

float3 ridge(Surface surface) {
    float3 mist = globals.mist_density.rgb;
    float3 base = surface.colour * surface.colour;
    float facing = dot(unit(surface.normal), globals.sunward_offset.xyz);
    float high = smoothstep(2, 32, surface.world.y);
    float3 far = lerp(mist, mist * float3(0.52, 0.59, 0.83), high);
    float3 cliff = base * (0.68 * globals.sky.rgb
                 + globals.sunlight_bias.rgb * saturate(facing + 0.18));
    return lerp(cliff, far, 0.86 - 0.46 * high);
}

float3 depth_colour(float depth) {
    float t = saturate(depth / 32);
    float3 c = lerp(float3(0.006, 0.025, 0.09), float3(0.026, 0.64, 0.69),
                    smoothstep(0, 0.68, t));
    c = lerp(c, float3(1, 0.93, 0.59), smoothstep(0.60, 1, t));
    return c * (0.86 + 0.14 * smoothstep(0, 0.06, frac(depth)));
}

bool hides_focus(Surface surface, float depth) {
    float3 eye = globals.eye_seconds.xyz;
    float3 ray = globals.focus_cutaway.xyz - eye;
    float span = length(ray);
    float t = depth / max(0.01, span);
    float offset = length(surface.world - (eye + t * ray));
    float scale = globals.focus_cutaway.w;
    float radius = (0.36 + 0.29 * t) * scale;
    float mask = 1 - smoothstep(radius * 0.69, radius * 1.35, offset);
    float fade = max(mask, 1 - smoothstep(0.38, 1.1, depth))
               * smoothstep(0.53 * scale, 0.82 * scale, span - depth);
    float2 pixel = floor(surface.clip.xy);
    return fade > frac(52.982 * frac(dot(pixel, float2(0.06711, 0.00584))));
}

float3 hazed(float3 colour, float3 v, float distance) {
    float focus = length(globals.focus_cutaway.xyz - globals.eye_seconds.xyz);
    float haze = max(0, distance - max(12.0, focus));
    float fog = 1.0 - exp2(-globals.mist_density.w * haze * haze);
    float lobe = saturate(dot(-v, globals.sunward_offset.xyz));
    float3 tint = lerp(globals.mist_density.rgb, float3(1.2, 0.62, 0.28), lobe * lobe);
    return lerp(colour, tint, fog);
}

float4 world_fragment(Surface surface) : SV_Target {
    float m = surface.material;
    float depth = m == SKY ? 32
                : max(0, dot(globals.clip[3], float4(surface.world, 1)));
    if (globals.depth_only.x > 0) return float4(depth_colour(depth), 1);
    if (m == SKY) return float4(develop(sunset(unit(surface.world))), 1);
    bool ground = m == TURF || m == WATER;
    if (globals.focus_cutaway.w > 0 && m != WIRE && !ground && hides_focus(surface, depth)) discard;
    if (m == RIDGE || m == HORIZON) return float4(develop(ridge(surface)), 1);

    float3 view = globals.eye_seconds.xyz - surface.world;
    float3 v = unit(view);
    float distance = length(view);
    float3 colour = lit(surface, v, distance);
    colour = hazed(colour, v, distance);
    float2 edge = surface.clip.xy / globals.size_sun_side.xy - 0.5;
    colour *= 1.05 - 0.70 * dot(edge, edge);
    return float4(develop(colour), 1);
}

struct Puff {
    float4 clip : SV_Position;
    float3 world : WORLD;
    float3 corner_phase : CORNER;
    nointerpolation float4 dye : DYE;
};

Puff puff_vertex(float3 position : ATTR0, float3 corner_phase : ATTR1, float3 colour : ATTR2,
                 float opacity : ATTR3) {
    Puff puff;
    puff.clip = through(globals.clip, position);
    puff.world = position;
    puff.corner_phase = corner_phase;
    puff.dye = float4(colour * colour, opacity);
    return puff;
}

float4 puff_fragment(Puff puff) : SV_Target {
    float2 q = puff.corner_phase.xy;
    float edge = 1 - dot(q, q);
    if (edge <= 0 || globals.depth_only.x > 0) discard;
    float phase = puff.corner_phase.z;
    float curl = veil(q * 1.9 + phase * float2(3.7, -2.3))
               + 0.5 * veil(q * 4.3 - phase * float2(1.9, 5.1));
    float body = edge * smoothstep(0.12, 0.95, curl * 0.72 + edge * 0.5);
    float3 around = 0.5 * (globals.sky.rgb + globals.ground.rgb);
    float3 light = around + globals.sunlight_bias.rgb * (0.3 + 0.12 * q.y);
    float3 view = globals.eye_seconds.xyz - puff.world;
    float3 colour = hazed(puff.dye.rgb * light, unit(view), length(view));
    return float4(develop(colour), puff.dye.a * body);
}
