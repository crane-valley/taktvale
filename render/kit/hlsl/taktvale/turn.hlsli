#pragma once

// `turn` is what `taktvale_kit::turn::of` gives.
float4 to_surface(float4 position, float2 turn) {
    float2 p = position.xy;
    position.xy = float2(p.x * turn.x + p.y * turn.y, p.y * turn.x - p.x * turn.y);
    return position;
}
