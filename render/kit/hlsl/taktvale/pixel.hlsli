#pragma once

// A read of the pixel that is being written. On an API with input attachments
// this is the only place that changes.
#ifdef __spirv__
#define PIXEL_INPUT(type, name, input, slot, group) \
    [[vk::input_attachment_index(input)]] SubpassInput<type> name : register(slot, group)
#define AT_PIXEL(name, position) name.SubpassLoad()
#else
#define PIXEL_INPUT(type, name, input, slot, group) Texture2D<type> name : register(slot, group)
#define AT_PIXEL(name, position) name.Load(int3(int2((position).xy), 0))
#endif
