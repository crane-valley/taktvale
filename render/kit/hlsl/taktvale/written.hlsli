#pragma once

// `kind` is Texture2D, Texture2DArray or Texture3D. The format in the words of
// SPIR-V, "rgba8" for one, belongs to the shader on Vulkan and has to be the
// one of the binding.
#ifdef __spirv__
#define TEXTURE_WRITE(kind, type, name, format, slot, group) \
    [[vk::image_format(format)]] RW##kind<type> name : register(slot, group)
#else
#define TEXTURE_WRITE(kind, type, name, format, slot, group) \
    RW##kind<type> name : register(slot, group)
#endif
