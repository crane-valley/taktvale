#pragma once

// The per-draw data of a signature with `DrawData::Inline`. Vulkan has a place
// of its own for it.
#ifdef __spirv__
#define INLINE_DATA(type, name) [[vk::push_constant]] ConstantBuffer<type> name : register(b0, space3)
#else
#define INLINE_DATA(type, name) ConstantBuffer<type> name : register(b0, space3)
#endif
