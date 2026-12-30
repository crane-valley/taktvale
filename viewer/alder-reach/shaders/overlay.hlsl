#include "taktvale/draw.hlsli"
#include "taktvale/screen.hlsli"

struct Extent {
    float4 size;
};
INLINE_DATA(Extent, extent);

struct Mark {
    float4 clip : SV_Position;
    centroid float4 colour : COLOUR;
};

Mark overlay_vertex(float2 at : ATTR0, float4 colour : ATTR1) {
    Mark mark;
    mark.clip = float4(at * float2(2, -2) / extent.size.xy + float2(-1, 1), 0, 1);
    mark.colour = colour;
    return mark;
}
float4 overlay_fragment(Mark mark) : SV_Target {
    return mark.colour;
}

Texture2D<float4> scene : register(t0);

float4 shown_vertex(uint corner : SV_VertexID) : SV_Position {
    return screen_triangle(corner).position;
}
float4 shown_fragment(float4 at : SV_Position) : SV_Target {
    return scene.Load(int3(at.xy, 0));
}
