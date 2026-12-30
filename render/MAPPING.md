# What the contract becomes on each API

For every item of the gpu crate: the Direct3D 12, Vulkan 1.1 and Metal calls it
stands for. Vulkan means the limits and features of the Khronos profile
VP_ANDROID_vulkan_profile_2022, revision 3. Revision 2 was called
VP_ANDROID_baseline_2022. The limits used here are the same in it, but it does
not promise shaderDrawParameters and variablePointers.
Metal means shaders translated from DXIL by the Metal shader converter, called
MSC here, with argument buffers of tier 2.

Direct3D 12 and Vulkan have a backend, Metal has none, and its lines are read
from specifications. What a running driver showed and what nobody has seen yet
is listed at the end.

## Device, objects and frames

Device
- D3D12: ID3D12Device, one direct queue, one copy queue for loaders.
- Vulkan: VkDevice, one graphics queue, a transfer queue where the device has
  one. A queue needs external synchronisation, so a loader that shares the
  graphics queue takes a lock around vkQueueSubmit. A family whose copies come
  in tiles (minImageTransferGranularity above 1) is not taken.
- Vulkan: the loader, the instance and its messenger are an object of their own,
  Instance, which outlives devices. A process opens one and keeps it to the end.
  The reason is a crash of a driver, see Verified. A device is opened on it, and
  after a loss the next one is opened on the same.
- Vulkan, which device: the caller names one by a part of its name, and a name
  that fits two is an error. Without a name it is, of the devices that meet the
  profile, the fastest kind (discrete, integrated, virtual, software), then the
  one with the most memory of its own.
- Vulkan, which family draws: one that also presents, where the device has one.
  vkGetPhysicalDeviceWin32PresentationSupportKHR says so without a window. The
  window is asked again when its surface is made.
- Metal: MTLDevice, one MTLCommandQueue for frames and one for loaders.

Handles with generation and device number
- All: an index into tables of the backend. A stale handle is an error and never
  an API object. The device number tells handles of a lost device from handles
  of the next one.

destroy_buffer, destroy_texture, destroy_target, destroy_group
- D3D12: release after the fence passed the last submission. A view goes back to
  its descriptor heap. What came from a loader also waits for the fence of the
  copy queue, because adopt makes only the direct queue wait.
- Vulkan: vkDestroy* after the fence.
- Metal: MSC reaches resources by address, so the backend holds the reference
  until the command buffers completed.

record, wait, done, wait_idle
- D3D12: ID3D12Fence with an event.
- Vulkan: a VkFence for each submission. Timeline semaphores are not in Vulkan
  1.1.
- Metal: MTLSharedEvent, or the completion handler.

commands, finish, submit
- D3D12: one allocator and one ID3D12GraphicsCommandList for each recorder,
  then one ExecuteCommandLists in the given order. An allocator serves one
  recording list at a time.
- Vulkan: one VkCommandPool for each recorder and frame, then one VkSubmitInfo
  with the command buffers in order.
- Metal: one MTLCommandBuffer for each recorder. enqueue fixes the order before
  any of them is committed.

seal, created
- All: counters of the backend. Nothing of the API.

Error::Lost
- D3D12: DXGI_ERROR_DEVICE_REMOVED and GetDeviceRemovedReason. By default a
  process has one ID3D12Device for each adapter, so everything that was made
  from the lost one has to be dropped before the next one is opened.
- Vulkan: VK_ERROR_DEVICE_LOST.
- The window stays, the surface goes with the device.
- Metal: MTLCommandBufferErrorDeviceRemoved. An iOS device does not go away, a
  failed command buffer is reported by its status.

## Resources

BufferDesc
- D3D12: committed or placed buffer. Constant ranges start at multiples of 256.
- Vulkan: VkBuffer with usage bits one for one.
- Metal: MTLBuffer, private storage.

TextureDesc, Shape
- Flat. D3D12: TEXTURE2D with DepthOrArraySize. Vulkan: VK_IMAGE_TYPE_2D.
  Metal: type2D or type2DArray.
- Cube. D3D12: six layers and a TEXTURECUBE view. Vulkan:
  VK_IMAGE_CREATE_CUBE_COMPATIBLE_BIT. Metal: typeCube, typeCubeArray.
- Volume. D3D12: TEXTURE3D. Vulkan: VK_IMAGE_TYPE_3D. Metal: type3D.

Format with block extent and bytes for each block
- D3D12: DXGI_FORMAT. Row pitch in blocks, a multiple of 256 in the staging
  buffer. The backend pads, the caller does not.
- Vulkan: VkFormat. bufferRowLength in texels, a multiple of the block.
- Metal: MTLPixelFormat, bytesPerRow in blocks.
- BC exists on D3D12, on desktop Vulkan and on Apple GPUs of recent families.
  ASTC LDR exists on Vulkan mobile and on Apple GPUs, not on D3D12. Content is
  packed for each platform. A caller asks FormatTable::first.

TextureView with Dimension
- D3D12: a shader resource view. Vulkan: VkImageView. Metal: newTextureViewWithPixelFormat.

TextureUse::STORAGE_WRITE
- D3D12: ALLOW_UNORDERED_ACCESS. Vulkan: VK_IMAGE_USAGE_STORAGE_BIT. Metal:
  MTLTextureUsageShaderWrite.
- Flat textures with layers, cubes as six layers, volumes, and transients. Not a
  surface, not depth, not more than one sample.
- FormatUse::STORAGE and STORAGE_READ. D3D12: TYPED_UNORDERED_ACCESS_VIEW with
  UAV_TYPED_STORE, and UAV_TYPED_LOAD. Vulkan: STORAGE_IMAGE of
  optimalTilingFeatures, read and written alike. Metal: any writable format for
  a write, and what readWriteTextureSupport says for both in one binding. Tier 1
  has the three formats with one channel of 32 bits.
- sRGB, compressed and depth formats never have it. A copy from a
  buffer, Copies::unpack_texture, fills those.

Depth formats
- D16 is always there. Vulkan guarantees one of X8_D24 and D32 as a depth
  attachment and says nothing about which. Support::check asks for one of them
  that can also be sampled, and precise_depth names it. The file of the profile
  lists D32 as sampled only and D24 not at all, because it cannot say "or".
- D3D12: resource R32_TYPELESS with D32_FLOAT and R32_FLOAT views, R16_TYPELESS
  and R24G8_TYPELESS in the same way.
- Metal: depth32Float. D24 is not offered on Apple GPUs.

TargetDesc
- D3D12: an array of RTV handles and one DSV handle. No object.
- Vulkan: VkFramebuffer with VkRenderPass, for a surface one framebuffer for
  each of its images. One render pass is needed for each combination of load and
  store operations. Those with the same formats and samples are compatible, so
  a pipeline and a framebuffer are made with one of them. The operations are
  known when a pass is recorded, so the backend makes the object then and keeps
  it. seal cannot forbid that, and created() does not count it. A real scene needs
  13 objects, 55 microseconds in all on the NVIDIA driver, none of them after
  the first frame.
- The target of a surface ends when the surface gets new images.
  SurfaceInfo::chain counts them, also when the size stayed.
- Metal: MTLRenderPassDescriptor, filled for each pass.

resolves
- D3D12: ENDING_ACCESS_TYPE_RESOLVE, source in RENDER_TARGET and destination in
  RESOLVE_DEST.
- Vulkan: pResolveAttachments of the subpass.
- Metal: resolveTexture with storeAction multisampleResolve, or
  storeAndMultisampleResolve, which needs Apple family 3.

create_transients, with span and on_tile
- D3D12: ID3D12Heap with placed resources, places from GetResourceAllocationInfo.
  Tier 1 heaps keep targets and other textures apart: Footprint::class.
- Vulkan: one VkDeviceMemory for each memory type, vkBindImageMemory at an
  offset. on_tile: LAZILY_ALLOCATED memory with TRANSIENT_ATTACHMENT usage.
- Vulkan: buffers and images of the backend never share a block of memory, so
  bufferImageGranularity, 131072 in the profile, never matters.
- Metal: MTLHeap of placement type. on_tile: storageMode memoryless.
- Only the backend knows sizes and alignments, so it places. Only the graph
  knows the order of uses, so it is told who shares. gpu::place does the
  arithmetic for all backends.

Attachments that are only read
- Vulkan: a store counts as a write even when nothing was drawn into the
  attachment, and no barrier of the contract stands between two reads.
  VK_ATTACHMENT_STORE_OP_NONE writes nothing. It comes with
  VK_KHR_load_store_op_none or the older extension of EXT.
- Vulkan without either: each render pass with a depth or an input waits for the
  attachments and fragments before it, and the fragments after it wait for its
  store. The waits are part of what makes render passes compatible, so passes
  that write depth have them too. No wait helps a pass that samples the depth it
  is tested against, so sampled_depth_attachment is false there.
- Synchronization validation sees these stores only with
  syncval_load_op_after_store_op_validation, and what a shader reads only with
  syncval_shader_accesses_heuristic. Both are off by default, Checks::sync turns
  them on.

## Loader

create_*, write_*, finish, ready, adopt
- D3D12: device calls are free-threaded. Its own allocator, list and staging
  memory on the copy queue. finish signals a fence. adopt lets the direct queue
  wait for it if ready was false. The resources decay to COMMON on the copy
  queue and get their final state in the next submission.
- Vulkan: its own command pool. finish releases ownership to the graphics queue
  family and signals a semaphore. The next submission waits for it at the
  transfer stage, acquires, and moves the image to its layout. With one queue
  family there is no transfer of ownership, only the second barrier.
- A loader takes neither depth nor multisampled textures: a Vulkan queue that
  only copies may refuse them.
- Metal: its own command queue with a blit encoder and an MTLSharedEvent.
- The final access is given at creation because Vulkan needs the new layout in
  both halves of an ownership transfer.

## Bindings

GroupLayoutDesc and SignatureDesc
- D3D12: one root signature. Each group is a descriptor table, samplers are
  static samplers, HLSL space is the group number.
- Vulkan: VkDescriptorSetLayout and VkPipelineLayout. DXC shifts the registers
  of the classes b, t, u and s by 0, 16, 32 and 48: that is why a class has 16.
  Class::shift is the one place that knows these numbers.
- Metal: MSC with the same explicit root signature: one top-level argument
  buffer that holds the address of each table.
- Three groups and the per-draw data make four sets, which is
  maxBoundDescriptorSets of the profile.

Binding::Constant
- D3D12: CBV. Vulkan: UNIFORM_BUFFER. Metal: address in the table.

Binding::Storage, Binding::StorageWrite
- D3D12: structured SRV, structured UAV. Vulkan: STORAGE_BUFFER, the first one
  NonWritable. Metal: address in the table.
- Only the compute stage writes, because vertexPipelineStoresAndAtomics is not
  in the profile.

Binding::TextureWrite
- D3D12: a UAV of one mip in the table. Vulkan: STORAGE_IMAGE in GENERAL.
  Metal: a texture handle in the table, access write or read_write.
- The format is in the layout because SPIR-V writes it into the shader. Without
  that a device needs shaderStorageImageWriteWithoutFormat, which the profile
  does not have. HLSL has the macro TEXTURE_WRITE for it. Direct3D compares only
  the kind of the numbers, so the build finds a wrong format in the SPIR-V form.
- `read` says that the shader also reads it. On D3D12 and Metal fewer formats
  can do that.
- Only the compute stage, as above. A cube is written as D2Array, and so is any
  layer but the first: a D3D12 view for a Texture2D cannot name a layer. With a
  view for an array in its place the pixels were right, but GPU validation
  looked at layer 0. The same holds for a view that is only read, so D2 always
  means the first layer.
- D3D12 needs no `unorm float4` for the unorm formats: float4 did the same, and
  the debug layer and its GPU validation were silent.
- Atomic operations on a texture are refused by the build. Metal has them only
  since version 3.1.

Binding::Sampled
- D3D12: SRV. Vulkan: SAMPLED_IMAGE. Metal: texture handle in the table.
- The sample kind is in the layout because Metal and Vulkan refuse to filter 32
  bit floats, and because a depth texture needs its own view and layout.

Binding::PixelInput
- D3D12: SRV, Load at SV_Position.
- Vulkan: INPUT_ATTACHMENT, subpassLoad. The texture is an attachment of the
  target: that is why TargetDesc and Outputs list the inputs. An input that is
  the depth attachment itself needs the read-only layout in the whole pass, so
  a pass that writes such depth is an error.
- Metal: a texture that is read at the pixel position. Framebuffer fetch is
  possible for colour only, and only for what is attached in the same pass. A
  depth input is always read as a texture.
- HLSL has one macro for it, because only the Vulkan form is another type.

Binding::Sampler
- D3D12: static sampler. Vulkan: immutable sampler. Metal: samplers have to be
  in a table, so the backend adds a table that nobody else sees.

GroupDesc
- D3D12: descriptors in one shader-visible heap, which stays set for the frame.
- Vulkan: VkDescriptorSet, written once with vkUpdateDescriptorSets. Contract
  groups never change, so update-after-bind is not needed.
- Metal: an argument buffer, and a list of what useResource has to name.

DrawData::Inline
- D3D12: root constants. 128 bytes are 32 of the 64 root words, three tables
  take three more.
- Vulkan: push constants, maxPushConstantsSize 128.
- Metal: part of the top-level argument buffer, set with setVertexBytes and
  setFragmentBytes.

DrawData::Range
- D3D12: root CBV. Vulkan: UNIFORM_BUFFER_DYNAMIC in set 3. Metal: an address in
  the top-level argument buffer. The bytes are in the upload ring of the
  recording.

## Pipelines

PipelineDesc
- D3D12: ID3D12PipelineState. Vulkan: VkPipeline. Metal:
  MTLRenderPipelineState and MTLDepthStencilState.
- Viewport and scissor are dynamic on all of them. Everything else is fixed.
- Outputs is what the graph knows about the attachments: colour formats, depth
  format, samples and inputs. The caller passes it on as one value and adds
  blending and the depth state. A tile GPU that merges passes needs to know the
  step of a pipeline inside of the merged pass, and it can come in here.
- create_pipelines takes a list: worker threads on D3D12 and Metal, worker
  threads or one call on Vulkan. The disk cache is a matter of the backend:
  ID3D12PipelineLibrary, VkPipelineCache, MTLBinaryArchive.

VertexStream and Attribute
- D3D12: D3D12_INPUT_ELEMENT_DESC with the semantic ATTRIBUTE and the location.
  Vulkan: binding and location descriptions. Metal: MSC with a vertex
  descriptor, buffers after those that MSC uses.

Topology, Cull
- One for one. Counterclockwise is the front on screen with y up. Vulkan uses a
  viewport of negative height, which is core in 1.1, and no shader changes.
- Metal always restarts an indexed strip at the largest index. No caller may use
  that index in a strip.

BlendOp, DepthState with bias
- One for one on all three. Independent blending is in the profile.

samples
- D3D12: SampleDesc.Count. Vulkan: rasterizationSamples. Metal:
  rasterSampleCount.

Shader::needs, ShaderFeatures, Caps::shaders
- A shader declares features and not a shader model, because only Direct3D has
  those. The build takes the lowest model that has them, 6.0, and 6.2 for SHORT.
  It refuses code that needs what was not declared, and a declaration that
  nothing needs. A pipeline whose shader needs more than Caps::shaders is
  Error::Unsupported.
- SUBGROUPS, compute only. D3D12: WaveOps, with WaveLaneCountMin and Max.
  Vulkan: BASIC, VOTE, ARITHMETIC and BALLOT in the compute stage, with one
  subgroupSize. Metal: SIMD-scoped functions, reductions since Apple family 7.
- SHORT. D3D12: Native16BitShaderOpsSupported and shader model 6.2. Vulkan:
  shaderFloat16 of VK_KHR_shader_float16_int8, shaderInt16 and
  storageBuffer16BitAccess. Metal: half and short everywhere.
- LONG. D3D12: Int64ShaderOps. Vulkan: shaderInt64. Metal: long.
- The profile promises shaderInt16 and storageBuffer16BitAccess, but no
  shaderFloat16, no shaderInt64 and no stage or operation of subgroups. The
  portable set is empty. A device that Support::both has cut does not get the
  features switched on.

ComputePipelineDesc with group_size
- D3D12 and Vulkan have the size in the shader. Metal wants it with every
  dispatch: that is why the description repeats it.

## Commands

Barrier::Buffer, Barrier::Texture
- D3D12: ResourceBarrier with states, or Barrier with sync, access and layout.
  STORAGE_WRITE to STORAGE_WRITE is a UAV barrier in the older form.
- Vulkan: vkCmdPipelineBarrier. Access gives stages, access masks and layout.
  Barriers of one call with different stages stay apart, or an upload for the
  vertex stage would make it wait for the last pass.
- Metal: tracked resources need nothing. Untracked ones an MTLFence for each
  stop of the frame.
- COLOR to COLOR and DEPTH_WRITE to DEPTH_WRITE need nothing on D3D12 in the
  older form, whose states do not change, nor between two render passes in a
  row with enhanced barriers. The contract asks for them because Vulkan does.
- D3D12 older form: the same Barrier values are enough. A buffer falls back to
  COMMON after every ExecuteCommandLists, so the backend puts what the first
  use of a submission needs in front of it. For a texture whose before is NONE
  it keeps the last state. A read by any shader becomes PIXEL and NON_PIXEL
  together, because a descriptor table is visible to more stages than one
  barrier names, and the debug layer asks for all of them.
- DEPTH_READ with SAMPLED is DIRECT_QUEUE_GENERIC_READ, or DEPTH_READ with both
  shader states. The render pass needs BIND_READ_ONLY_DEPTH, and
  BIND_READ_ONLY_STENCIL for a format with stencil.
- NONE to RESOLVE on D3D12 goes through a render target that is discarded. A
  resolve does not count as the first write of a placed texture.
- STORAGE_WRITE of a texture. D3D12: UNORDERED_ACCESS as layout and as state.
  Vulkan: GENERAL. Barriers name mips and layers, so a pass may sample one mip
  and write the next.
- EXTERNAL stands alone, like a write. D3D12: layout and state COMMON, sync ALL.
  Vulkan: GENERAL, all commands, all of memory read and written. Metal: nothing.
- Reads combine, except COPY_SOURCE of a texture, which has a layout of its own
  on Vulkan.
- PIXEL_INPUT and DEPTH_READ combine with each other and with SAMPLED_FRAGMENT
  and with nothing else. Vulkan 1.1 has only STORE and DONT_CARE for the end of
  a pass, and its reference calls both a write, also of an attachment that was
  only read. The render pass lets the fragments of the next pass wait for that
  by a dependency of its own. Vertex and compute stages need the barrier.

Barrier::Begin
- D3D12: aliasing barrier with a null resource before, then the new state, then
  DiscardResource. With enhanced barriers a barrier from UNDEFINED with the
  DISCARD flag does both.
- Vulkan: the barrier of the image from UNDEFINED, with the stages of `before`
  and `others` before it, and a memory barrier beside it, because what used the
  memory before is another image, which an image barrier does not name.
- A transient may begin with a dispatch. On D3D12 a texture that can also be an
  attachment has to be discarded as one: after a discard as UNORDERED_ACCESS the
  debug layer still calls it uninitialized. The backend takes it through COLOR
  or DEPTH_WRITE in both barrier forms, and to EXTERNAL in the same way.
- Metal: an MTLFence between the last user and the first.

raster, ColorOps, DepthOps
- D3D12: ID3D12GraphicsCommandList4::BeginRenderPass with PRESERVE, CLEAR,
  DISCARD for loading and PRESERVE, DISCARD, RESOLVE for storing.
- Vulkan: vkCmdBeginRenderPass. LOAD, CLEAR, DONT_CARE and STORE, DONT_CARE.
- Metal: MTLLoadAction and MTLStoreAction.
- read_only depth. D3D12: a DSV with READ_ONLY_DEPTH. Vulkan:
  DEPTH_STENCIL_READ_ONLY_OPTIMAL. Metal: depth writes off. Sampling it in the
  same pass is Caps::sampled_depth_attachment.

area
- D3D12: a scissor. Vulkan: renderArea and a scissor. Metal: a scissor.
- It needs Load::Keep. Metal has no clear of a part, Vulkan loads only inside
  the area and D3D12 loads everything. A caller that wants a part cleared draws
  a triangle first.

pipeline, group, data, vertices, indices, viewport, scissor
- D3D12: SetPipelineState with SetGraphicsRootSignature where it changes,
  SetGraphicsRootDescriptorTable, SetGraphicsRoot32BitConstants,
  IASetVertexBuffers, IASetIndexBuffer, RSSetViewports, RSSetScissorRects.
- Vulkan: vkCmdBindPipeline, vkCmdBindDescriptorSets, vkCmdPushConstants,
  vkCmdBindVertexBuffers, vkCmdBindIndexBuffer, vkCmdSetViewport,
  vkCmdSetScissor.
- Metal: setRenderPipelineState, setVertexBuffer, setViewport, setScissorRect.
- Another signature forgets groups and data. D3D12 does this for every new root
  signature, Vulkan only for incompatible layouts. The stricter rule holds.

draw, draw_indexed
- D3D12: DrawInstanced, DrawIndexedInstanced. Vulkan: vkCmdDraw,
  vkCmdDrawIndexed. Metal: IRRuntimeDrawPrimitives and its indexed form.
- SV_InstanceID starts at 0 in every draw. DXC subtracts the base on Vulkan
  with -fvk-support-nonzero-base-instance, which uses shaderDrawParameters of
  the profile. SV_VertexID contains the
  first vertex on Vulkan and Metal and not on D3D12, so a pipeline without
  streams draws from vertex 0.

draw_indirect, draw_indexed_indirect
- D3D12: ExecuteIndirect with a command signature of one draw argument.
- Vulkan: vkCmdDrawIndirect. maxDrawIndirectCount is 1 in the profile, there it
  becomes a loop.
- Metal: a loop of indirect draws.
- A first instance other than 0 is Caps::indirect_first_instance:
  drawIndirectFirstInstance is not in the profile.

compute, dispatch, dispatch_indirect
- D3D12: Dispatch, ExecuteIndirect. Vulkan: vkCmdDispatch, vkCmdDispatchIndirect.
  Metal: a compute encoder of its own, dispatchThreadgroups.
- Dispatches of one pass do not wait for each other. That is a concurrent
  encoder on Metal and no barrier on the others.

copies, write_buffer, write_texture, copy_texture
- D3D12: CopyBufferRegion, CopyTextureRegion with a placed footprint.
- Vulkan: vkCmdCopyBuffer, vkCmdCopyBufferToImage, vkCmdCopyImage. The copies of
  one pass have no order, so no two of them write the same place.
- Block compressed mips whose size ends inside of a block, such as 10x6, are
  copied as whole blocks. D3D12 wants that in the box, Vulkan in the extent.
- Metal: a blit encoder.
- Bytes go through the upload ring of the recording, whose size is
  Limits::upload_bytes. This number is ours, no API has one.
- Copies are a pass of their own because D3D12, Vulkan and Metal all refuse them
  inside a render pass.

read_texture, read_buffer, Device::read
- D3D12: a READBACK heap. Vulkan: host-visible, cached memory. Metal: shared
  storage. Rows are unpadded in read.

timer, Device::timings
- D3D12: EndQuery before and after, ResolveQueryData, GetTimestampFrequency.
- Vulkan: vkCmdWriteTimestamp where timestampValidBits is not 0. The profile
  does not promise it: Caps::timing.
- Metal: MTLCounterSampleBuffer at the stage boundaries of the encoder. This is
  why a timer belongs to a pass and not to a point between two draws.
- Passes that the graph runs as one, which it does with tile memory, have one
  timer. Their time belongs to the section of the first, and the other sections
  show none. To end the pass for a timer would cost the load and store that
  joining saves, and would measure a frame that nobody plays.

## Rules for a caller

What the signatures of gpu, frame and kit do not show. The null device refuses
a frame that breaks most of them.

Device and loader
- Objects come and go only between two recordings. Other threads may meanwhile
  use the Commands of the open recording and any Loader.
- A destroyed object lives until the last submission that used it is done. Its
  handle is stale at once. destroy_surface returns when neither the GPU nor the
  display uses the window.
- After seal, creating a pipeline is an error in a debug build and counted in a
  release build.
- A loader waits for staging memory, so it has no upload limit. It writes a mip
  whole or not at all. One that it left out is undefined, and its first barrier
  comes from Access::NONE. What a dropped loader or batch made is destroyed.
- ready says that the next submission will not wait for the copies on the GPU.
  adopt never waits on the CPU and gives handles in the order of creation.

Recording
- A recording that is dropped never happened. submit takes the commands in the
  order it is given, whichever was finished first. Calls that return nothing
  keep their first mistake until then.
- acquire once for each submission, in the commands of the first pass that
  writes the surface and right before it. After anything but Ready nothing was
  acquired, and the rest of the frame is recorded all the same. After Skip, wait
  a little before the next frame. After Resize, call resize_surface. Not every
  driver tells, so hand on each new size of the window as well.
- resize_surface with [0, 0] hides the surface: acquire says Skip and the
  targets stay valid.
- Rows of blocks lie row_bytes apart in the bytes that a call takes.

Barriers and content
- before is what the last barrier said, or NONE for a part that nothing used. To
  throw content away, name its last access and use Load::Undefined, or Begin for
  a transient. others in Begin is the last use of all that shares its memory.
- Every use after a pass that wrote needs a barrier, with the same access too.
  From a read to the same read, or for a surface, one is a mistake.
- Load::Undefined promises that the pass writes every pixel that is read later.
- The writes of one copy pass have no order, so no two of them reach the same
  bytes or texels. The dispatches of one pass have none either, so none touches
  what another one writes. What needs such a result belongs into the next pass.

Bindings and draws
- A group names every slot of its layout but the samplers. A storage range
  starts at a multiple of its stride and of Limits::storage_align.
- pipeline comes before the groups and the data. They stay bound across
  pipelines of one signature, and another signature forgets them.
- In every pass the viewport starts as the whole target. The scissor starts as
  the area of the pass and never leaves it.
- The layers of a cube are +x, -x, +y, -y, +z, -z. A positive depth bias moves
  toward the near plane.

Graph
- Passes run in the order of declaration wherever their uses allow it.
- An optional pass may be left out of a frame. Its results stay as they were,
  and a pass that always runs cannot depend on content that only optional ones
  write.
- kept takes a texture of the caller. first fills the parts that are read before
  anything was drawn into them.
- write_texture loses the texels that a pass leaves alone, and what the same
  binding would read, unless the pass keeps them.
- Passes that share their attachments share the numbers of their pixel inputs.
- parts moves a cut behind passes that run as one, and behind all passes that
  draw into the surface. It gives one part more than there are cuts, and a part
  may be empty. submit takes the parts in any order.

Kit
- Moving::follow takes the meshes sorted. An instance keeps its motion only
  while its mesh has as many instances as in the frame before. Keep their order
  within the mesh, or one takes the motion of another.

Shell
- After Gone, whatever draws into the window lets go of it before the next call
  of next, which answers the event.

## Below the contract

A client that names its backend may use the API itself. The gpu crate has no
type for that but Native, a trait with one function, so that code for any Device
can be handed such calls. The rest are methods of the backends.

What a backend hands out
- D3D12, on Direct3d12: device, adapter, queue, texture with its three formats,
  buffer, swap_chain, and the functions layout and states from an Access.
- Vulkan, on Vulkan: instance, physical_device, device, family, image, buffer,
  swap_chain, render_pass for an Outputs, and the function layout. queue takes a
  closure, because nobody else may submit meanwhile.
- Metal would give the MTLDevice, the MTLCommandQueue, MTLTexture, MTLBuffer and
  the CAMetalLayer.
- All of it is borrowed. The backend destroys it, not the client.

Commands::native, between two passes
- D3D12: ID3D12GraphicsCommandList4. Vulkan: VkCommandBuffer. Metal:
  MTLCommandBuffer, so that the calls open encoders of their own.
- The calls find every resource in the access that the last barrier gave it and
  leave it there. The older barriers of D3D12 are allowed inside, also when the
  backend uses enhanced ones, if the resource comes in EXTERNAL: COMMON is the
  one layout that both forms know.
- Afterwards D3D12 sets the heap of the backend again. Vulkan keeps nothing
  between passes.

Raster::native, inside of a pass
- D3D12 and Vulkan: the same list. Metal: MTLRenderCommandEncoder.
- Vulkan: a pipeline for it is made with render_pass, whose objects are
  compatible with every pass that has equal Outputs.
- Afterwards viewport and scissor are what they were, and pipeline, groups, data
  and streams are gone. A draw without a new pipeline is an error of submit.

Config::extensions and Config::features, Vulkan only
- Extensions and feature bits that these calls need beside those of the backend.
  A device that lacks one is not taken, and the error names it. Structures of a
  whole version, such as VkPhysicalDeviceVulkan12Features, are refused, because
  Vulkan forbids them beside the ones that they repeat.
- D3D12 and Metal switch nothing on.

Graph::external, hand_over, hand_over_buffer, Scope::External
- A pass of the graph whose calls it does not see. It may sample, write textures
  and storage, read buffers, and take a resource in EXTERNAL. It gets the
  Commands and never the surface.
- hand_over names the uses that a texture of the plan has to be made with, since
  the graph cannot see them.

null
- native on commands and on a raster pass stand for such calls and do nothing.
  What was handed over counts as written, the bindings of a pass are forgotten.

Not there yet
- A swap chain made through somebody else, which frame generation needs before
  the first frame.
- Textures and buffers made outside and brought in as handles.
- A second queue for compute.

## Windows

create_surface, set_window
- Not part of the contract, because they take a handle of the OS. SurfaceDesc
  is a part of it.
- D3D12: CreateSwapChainForHwnd with FLIP_DISCARD, three buffers, SCALING_NONE,
  ALPHA_MODE_IGNORE. DXGI leaves Alt+Enter alone. A flip swap chain takes no
  sRGB format, so the buffer is the plain one and the view is sRGB. There is no
  set_window: Windows does not take a window away while the program keeps it.
  Another window is another surface.
- Vulkan: VkSurfaceKHR and VkSwapchainKHR. Size, transform and alpha come from
  the capabilities of the surface. The transform becomes SurfaceInfo::turn, and
  the images have the size in memory, so a quarter turn swaps the sides.
- Vulkan on Android: VK_KHR_android_surface, where every family that draws also
  presents. The system takes the window away whenever the app leaves the screen,
  and the device stays: set_window with None, and with the next window later.
  The surface, its images and the targets that hold them are made again,
  nothing else: Plan::renew_surface does the last part and keeps the history.
- Metal: CAMetalLayer.

SurfaceInfo::turn
- D3D12 and Metal: always None.
- Vulkan: preTransform is what the display has now, and the pass that writes the
  surface turns its clip space. kit has to_surface for the shader and turn::of
  for its numbers. Without it the display controller or another pass of the GPU
  turns every picture.

acquire, present inside submit
- D3D12: the size of the client area is compared with the images, then
  GetCurrentBackBufferIndex. Present comes before the fence of the submission is
  signalled, so waiting for the fence covers presenting. A window without an
  area, or one that DXGI calls occluded, is Skip.
- Vulkan: vkAcquireNextImageKHR with a semaphore and a limit of 100 ms, then
  vkQueuePresentKHR. OUT_OF_DATE is Resize. SUBOPTIMAL is Ready, and the next
  acquire says Resize. A time out is Skip.
- Vulkan: an acquired image cannot be given back, so a recording that is dropped
  keeps it for the next one, with its semaphore.
- Vulkan: one semaphore for the end of drawing for each image, not for each
  frame. Only an image that comes back tells that the display is done with it.
- Vulkan: SURFACE_LOST is Resize while there is a window. resize_surface makes
  the VkSurfaceKHR again from the handle of the window, by the function that
  set_window uses, and then the swap chain. An error comes only if that fails.
  Without a window it is Skip.
- Not every driver tells that a window grew or was minimised, so the host hands
  every new size to resize_surface. acquire is the second line.
- Android says SUBOPTIMAL when the display turned, and that is the only sign of
  half a turn, because the size stays. It never says that a window has another
  size. The turn may be new a moment before the size is. The images made in
  between have the wrong shape until the host hands on the new size.
- Metal: nextDrawable, which may give nothing: Skip. presentDrawable.
- acquire is late because Metal has few drawables and holds them until present.

resize_surface, destroy_surface
- D3D12: wait for the last fence, release every buffer, ResizeBuffers.
- Vulkan: wait for the last fence, consume the semaphore of an image that was
  acquired and not drawn, then vkQueueWaitIdle, then destroy the swap chain,
  then make the new one. It gets no oldSwapchain, because of a fault of the
  NVIDIA driver, see Verified. Presenting signals no fence in 1.1, and
  VK_EXT_swapchain_maintenance1 is not required. The queue is the nearest thing
  that can be waited for.
- The size is a wish. On both the window decides.

Pace
- Display. D3D12: Present with interval 1. Vulkan: FIFO, which is always there.
  Metal: displaySyncEnabled.
- Free. D3D12: interval 0 with ALLOW_TEARING. Vulkan: IMMEDIATE, or MAILBOX.
- When to start a frame is not part of the contract, because the APIs have no
  common form for it. D3D12 gives the host a handle, frame_ready, from
  GetFrameLatencyWaitableObject with a latency of 2. The host waits for it
  together with its messages and reads input after it. Vulkan 1.1 has no such
  object. There the wait is the one for a free frame slot inside of record, and
  input that was read before it is older by that wait.
- The settings of a driver can overrule both: see Verified.

shell::Key, shell::Pointer
- Not part of the contract. The shell hands them on as plain values, so far only
  on Windows. Android sends none yet.
- A Key is a place on the keyboard, named after what a US layout prints there.
  Windows: the scan code with the extended bit, never the virtual key. Keys
  without a name are not sent, and neither are keys that a program injects
  without a scan code.
- again is the repeat of the system.
- Windows sends no release of the first Shift while the second is held, and with
  AltGr on some layouts it sends a ControlLeft that nobody pressed. Both come
  through as they are.
- A host forgets every held key and button on Active(false). Their releases may
  go to another window, and the shell does not invent any. The menu of the
  window and a move or resize take them too, so the game is not active meanwhile.
- Moved counts pixels of the window from its upper left corner. While a button is
  held it goes on outside of the window, so it may be negative or beyond the
  size. Only the last one waits for the host, but it never passes another event.
- Wheel counts notches, right and up are positive. Touchpads send fractions, and
  the host adds them up.
- F10 and a single Alt are keys like any other and open no menu. Alt+F4 sends
  Stop, Alt+Space opens the menu of the window.
- The window has no input context, so an IME takes no keys. Text needs a way of
  its own.

## Limits and where they come from

Entries of VP_ANDROID_vulkan_profile_2022.json, all under capabilities.baseline,
properties.VkPhysicalDeviceProperties.limits:

- texture_side 4096: maxImageDimension2D, maxImageDimensionCube and
  maxFramebufferWidth
- texture_depth 512: maxImageDimension3D
- texture_layers 256: maxImageArrayLayers
- sample_counts 1 and 4: framebufferColorSampleCounts,
  framebufferDepthSampleCounts
- groups 4: maxBoundDescriptorSets
- constant_range 16384: maxUniformBufferRange
- storage_range 134217728: maxStorageBufferRange
- inline_bytes 128: maxPushConstantsSize
- constant_align, storage_align 256: minUniformBufferOffsetAlignment,
  minStorageBufferOffsetAlignment
- stage_samplers 16, stage_constants 12, stage_storage 4, stage_sampled 16,
  stage_pixel_inputs 4: maxPerStageDescriptorSamplers, UniformBuffers,
  StorageBuffers, SampledImages, InputAttachments
- stage_storage_textures 4: maxPerStageDescriptorStorageImages. They count in
  stage_resources too.
- stage_resources 44: maxPerStageResources
- color_attachments 4: maxColorAttachments
- fragment_outputs 8: maxFragmentCombinedOutputResources
- vertex_buffers 16, vertex_attributes 16, vertex_stride 2048, vertex_offset
  2047: maxVertexInputBindings, Attributes, BindingStride, AttributeOffset
- compute_group_size 128 128 64, compute_threads 128, compute_groups 65535:
  maxComputeWorkGroupSize, Invocations, Count

Not from this file:

- color_bytes 32: the implicit imageblock of Apple families 2 and 3. No limit of
  Vulkan says how much a tile holds, so the backend answers 32 where memory of a
  tile exists and 128 elsewhere.
- upload_bytes 32 MiB: ours
- the format table: optimalTilingFeatures of the same profile. RGBA16, RG16 and
  R16 unorm and snorm have no colour attachment feature in it. D32 is listed as
  sampled only, D24 is not listed.
- FormatUse::STORAGE: the profile lists 16 formats with STORAGE_IMAGE. The
  portable table has 13 of them. RG32 uint, sint and float need the capability
  StorageImageExtendedFormats in SPIR-V, whose feature
  shaderStorageImageExtendedFormats the profile does not promise.
- FormatUse::STORAGE_READ: R32 uint, sint and float, which is what D3D12 and
  Metal give without an option
- stage_storage_textures on D3D12: 64, the unordered access views that all
  stages have together on resource binding tier 2
- precise depth: the note on X8_D24 and D32 in the Vulkan formats chapter

Capabilities, absent from the profile: samplerAnisotropy, timestamps,
drawIndirectFirstInstance. tile_memory and sampled_depth_attachment are facts
about a GPU and an API that the profile does not speak of.

Support::beyond says what the device could do and the contract has no call for.
Whoever wants it goes below the contract, and on Vulkan names it in the Config.

- MESH_SHADING. D3D12: MeshShaderTier 1 and shader model 6.5. Vulkan: meshShader
  of VK_EXT_mesh_shader. Metal: Apple family 7.
- RAY_QUERY. D3D12: RaytracingTier 1.1 and shader model 6.5. Vulkan: rayQuery of
  VK_KHR_ray_query. Metal: intersection_query.
- RAY_PIPELINES. D3D12: RaytracingTier 1.0 and shader model 6.3. Vulkan:
  rayTracingPipeline of VK_KHR_ray_tracing_pipeline. Metal: tables of
  intersection functions, no pipeline of its own.
- SHADING_RATE_DRAW, SHADING_RATE_IMAGE. D3D12: VariableShadingRateTier 1 and 2.
  Vulkan: pipelineFragmentShadingRate and attachmentFragmentShadingRate of
  VK_KHR_fragment_shading_rate. Metal: a rate map of the whole target only.
- UNBOUNDED_TEXTURES. D3D12: ResourceBindingTier 2. Vulkan:
  runtimeDescriptorArray and descriptorBindingPartiallyBound of
  VK_EXT_descriptor_indexing. Metal: argument buffers of tier 2.

## What the native stage uses

rhi/d3d12/src/stage.rs and stage/:

- one sample or 4x MSAA, colour and depth: TextureDesc::samples,
  PipelineDesc::samples, Limits::sample_counts
- resolve by a shader that reads Texture2DMS and averages in linear light:
  TargetDesc::resolves gives the average. Whether every device averages sRGB in
  linear light is not verified. Reading single samples is missing. It would be a
  flag on Binding::Sampled: TEXTURE2DMS on D3D12, no other view on Vulkan,
  type2DMultisample on Metal. Until then an external pass can do it.
- textured actors, 128 images of RGBA8 sRGB with one mip and at most 4096
  texels a side: TextureDesc::flat, Rgba8Srgb, Limits::texture_side
- their upload, 128 MiB at once: Loader, whose bytes do not count in
  Limits::upload_bytes. Copies::write_texture of one frame has 32 MiB of it on
  the portable profile, and one image alone may have 64 MiB.
- a sampler that repeats and blends mips, one that compares, one that clamps:
  SamplerDesc with Address, mips and compare
- another image for each draw, through a table: one group for each image
- colour factor and sides of a material, four floats: DrawData::Inline
- both sides of a triangle with one pipeline: Cull::None, SV_IsFrontFace
- vertices that the processor poses anew in every frame, up to 32 MiB, read from
  upload memory by the draw: Copies::write_buffer into a buffer with VERTEX, one
  copy more. A stream straight from upload memory is missing. It would be a
  method of Raster beside vertices that takes bytes, like DrawData::Range.
- the sun's depth read by texel and not through a sampler: Binding::Sampled with
  Sample::Depth, Load
- alpha of the target left alone while colour is blended: Blend::alpha with
  Factor::Zero and One. A mask for single channels is missing and not needed.
- pipelines made on two threads while the window opens, only those that a set of
  materials needs: create_pipelines takes a list, and the client chooses it
- the device opened before there is a window: a backend opens without one, and
  create_surface comes later
- cube shadow map with a TEXTURECUBE view: Shape::Cube, Dimension::Cube
- a cached cube copied into a live one: copy_texture for each layer,
  Graph::copy_from and copy_into for all of them
- a wind field in a 3D texture, RGBA8 snorm: Shape::Volume, Rgba8Snorm
- skinning in a compute shader whose output is a vertex buffer: compute pass,
  Binding::StorageWrite, then Access::VERTEX
- 3 root SRVs and 1 root UAV of raw buffers: Binding::Storage with a stride of 4
- constants of the frame beside those of a draw: Binding::Constant and
  DrawData::Inline. A draw has only one block of its own.
- reading the pose back: read_buffer
- one root constant for the cube face: DrawData::Inline
- sRGB view of the back buffer: SurfaceDesc::formats, chosen when the surface is
  made, and SurfaceInfo::format
- timestamps: timer
- upload workers: Loader
- pipeline library on disk: inside the backend

## Capabilities that would come later

Mesh shading
- D3D12: DispatchMesh, a pipeline from a stream with AS and MS. Vulkan:
  VK_EXT_mesh_shader. Metal: drawMeshThreadgroups, Metal 3.
- Today: Raster::native where Beyond::MESH_SHADING is there.
- It adds a MeshPipelineDesc, a stage bit for mesh and one for task, and
  Raster::draw_mesh. Bindings, targets, barriers and passes stay as they are.
  The fallback is draw_indexed_indirect after a compute pass that culls.

Unbounded indexing
- D3D12: descriptor ranges without end, or ResourceDescriptorHeap in shader
  model 6.6. Vulkan: descriptorIndexing with update-after-bind. Metal: argument
  buffers of tier 2.
- Today: Raster::native with a heap or a set of its own, where
  Beyond::UNBOUNDED_TEXTURES is there.
- It adds a group kind with one array of many textures whose entries can be
  replaced at a frame boundary, bound in the place of a group. Signatures and
  handles stay as they are. The fallback is a texture array.

## What the mapping changed in the contract

- A partial clear was dropped. area needs Load::Keep.
- The same-pixel read became a binding kind with inputs in targets and
  pipelines. As a hint on a sampled texture it had no Vulkan form.
- Samplers went into the layout. As free objects they had no static form on
  D3D12.
- A timer belongs to a pass, because Metal cannot sample between draws.
- Transient memory is placed by the backend and reported to the graph.
- A combination of reads that contains the source of a texture copy is refused.
- The depth rule became a check of the device and a function, because a table
  for each format cannot say "one of these two".
- A resolve is an operation of the target, not a command.
- group_size is in ComputePipelineDesc.
- Groups and data are forgotten with the signature.
- The scissor never leaves the area of the pass.

## What the Direct3D 12 driver changed in the contract

- Copies::unpack_texture with Limits::copy_offset_align and copy_row_align. The
  compute pass that fills mips writes to a buffer, because no compute shader can
  write an sRGB format, on any device. For other formats Binding::TextureWrite
  is the shorter way now, one mip after the other.
- A loader may leave out whole mips. Their first barrier comes from NONE.
- An offset into a storage buffer is a multiple of its stride, because D3D12
  counts it in elements.
- Timings has the whole submission beside its passes, whose sum leaves out the
  barriers between them.
- Support::both and FormatTable::both cut a device to what another could do. A
  test or a player's settings use the portable profile through it.
- Shader code belongs to the content that a renderer gets, not to the recipe.
- Layouts carry the names of the shader's fields, for the check of the build.
- The graph tells passes apart by number. Two of them may have one name.

## What the Vulkan driver changed in the contract

- PipelineDesc takes Outputs from the graph instead of single fields. blends
  has one entry for each colour, depth has the state alone, and depth None
  neither tests nor writes the depth that the pass may have.
- Access::is_valid keeps attachments that are only read apart from reads of the
  vertex and compute stages. The reason is above, under Barrier.
- TextureDesc::check_loaded: what a loader may create.
- The target of a surface ends when the surface is resized. A framebuffer holds
  the views of the old images. D3D12 did not need the rule and now checks it.
- before NONE is only for a part that nothing ever used. A barrier from NONE
  waits for nothing, which D3D12 with states forgave.
- The writes of one copy pass have no order. Synchronization validation found
  the first version of the shared test breaking this. null checks it.
- Class::shift: the shader tool and the backend share the numbers.
- What a dropped recording read back is stale, and a list that belongs to
  another recording is refused. Both backends and null answer alike.

What did not need a change, though it was suspected: render pass objects
against seal, the final access of loaders with a change of the queue family,
SV_InstanceID, SV_Position.w (-fvk-use-dx-position-w), front faces under a
viewport of negative height, the alignments of copies.

One fault of the D3D12 backend came out of the shared test: copies of block
compressed mips that end inside of a block failed.

## What the window changed in the contract

- Device::surface gives one SurfaceInfo with format, size, turn and chain.
  Format and size alone did not tell that the images were new.
- resize_surface takes zero for a hidden window. The targets stay valid then.
- destroy_surface is in the trait: a window may go only after it.
- A recording that is dropped after acquire keeps the image.
- acquire may say Skip on every backend, not only on Metal.

## What writes of textures and the way below changed in the contract

- FormatUse has 16 bits, for STORAGE and STORAGE_READ.
- A volume may be written by compute. The rule that a volume is only sampled
  became: one layer and no attachment.
- Graph::sample_mips and Graph::write_texture name mips and layers, and a pass
  conflicts with itself only where the parts meet.
- Shader has the field needs, and Support has beyond. Caps lost no field.
- A draw without a pipeline is an error on both backends. It was skipped in
  silence, which hid the usual mistake after Raster::native.

## Rules for shaders that the pictures showed

- A pattern made from SV_Position lies in the memory of the surface and turns
  with the display. The pass that writes the surface counts it from the upright
  corner: floor(uv * size) + 0.5.
- ddx and ddy are always written with _fine or _coarse. The plain form is
  coarse on D3D12 and was fine on the OpenGL driver. The fine form needs the
  capability DerivativeControl in SPIR-V.
- No hash from the sine of a large number. Two compilers give two patterns.
- A texel that is read by position between two texels is chosen by the shader,
  not by rounding in the sampler.
- Every literal has the suffix f where a conditional could make it a double.
  Metal has no doubles.

What SPIR-V added, all checked by the build:

- Vertex inputs get their location by the order of declaration, not by the
  number of the semantic. Semantics are therefore numbered in that order.
- One file declares one block of inline data at most. DXC refuses a second one,
  even for another entry point.
- The entry point in the module is called main.
- A vertex stage gives only what the fragment stage takes, and a pipeline has
  only streams that its shader reads. No API demands this: Vulkan allows both,
  and the layer only warns. The reason is cost: a tile GPU writes every output
  of every vertex to memory between the stages, read or not.
- A read behind the end of a buffer gives zero on D3D12. On Vulkan it is
  undefined, because robustBufferAccess is off.

## Verified

Direct3D 12 on a GeForce RTX 4070 Ti, driver 621.47, Windows build 26300, with
enhanced barriers and with states, by a scene of a game and by
tools/conformance under the debug layer:

- SV_InstanceID leaves out StartInstanceLocation, while streams of instances
  start there. It holds for the direct and the indirect draw.
- A transient starts its life through DISCARD of the barrier or DiscardResource.
- Two render passes in a row draw into one target without a barrier between.
- DEPTH_READ and SAMPLED together, with the flag of the render pass.
- A resolve at the end of a render pass, stored samples discarded.
- Textures that compute writes: one mip of three, layers of an array and of a
  cube, a volume, 8 bit, half and 32 bit integer formats. One mip sampled while
  the next is written, one binding that reads and writes, a transient in used
  memory that begins with a dispatch, and COLOR, compute, COLOR.
- Calls of its own between two passes, with a signature, a pipeline and a heap
  that the backend does not know: with STORAGE_WRITE, and with EXTERNAL and
  older barriers inside while the backend uses enhanced ones.
- A mesh shader inside of a pass, and a draw of the contract with a group after
  it, with viewport and scissor as they were.
- SUBGROUPS, SHORT and LONG against results that the processor knows.
- All of this also with GPU-based validation, in both barrier forms.

One test for every backend: tools/conformance plays the same cases on a Device
and compares bytes and pixels. rhi/d3d12/tests and rhi/vulkan/tests run it. A
Metal backend has to pass it too.

Vulkan on the same GPU and driver, Vulkan 1.4.357, by that test and by the
same scene, with core and synchronization validation, the scene also with
GPU-assisted validation, all from the SDK 1.4.370:

- One queue for copies beside the one that draws, ownership goes over between
  the families.
- Core Vulkan 1.1, no extension but VK_EXT_memory_budget where it exists.
- The limits, formats and features of the profile, simulated by the profiles
  layer below the validation layer.
- Reads of one attachment as depth test, as sampled texture and as pixel input
  in one pass. A sampled depth attachment is therefore always there on Vulkan.
- SV_InstanceID, SV_Position.w, front faces, depth bias, blending, resolves.
- The same writes of textures, calls below the contract, mesh shader and shader
  features as above. Extensions and features of the test come through Config.
  GPU-assisted validation found nothing in the shared test either.
- On the simulated profile the writes of textures and the calls between passes
  run, and the pipelines with shader features are refused by name.

In a window, both on the GeForce, under the same layers:

- tools/conformance has nine cases for a real window: what is seen, formats and
  pace, a dropped recording after acquire, a resize to the same size, another
  size that nobody announced, hidden and minimised, a window taken away and
  given back, destroy, and 200 resizes of which most meet a frame in flight.
- A scene as it stands on the screen, read by PrintWindow, equals the offscreen
  picture of the same frame and size in every pixel, on both.
- A device that ID3D12Device5::RemoveDevice removed, and a Vulkan device that
  was closed and opened on the same Instance, continue in the same window. The
  pictures after it equal those of a run that starts at that frame.
- Pace::Display follows the display: over 870 frames at 240 Hz the mean is 4.17
  ms on both, with Pace::Free 0.1 to 0.3 ms. A busy processor makes single
  frames late, and the queue of images makes up for it.
- The driver may overrule it. With vertical sync forced off in the NVIDIA
  settings neither Present with interval 1 nor FIFO held a frame back, while
  WARP still did.
- Presenting tells nobody when the picture stands on the display. The tests look
  again for up to two seconds.

lavapipe presents through GDI. It never says OUT_OF_DATE, and it answers Ready
for a minimised window. That is why the host has to hand on every new size.

Vulkan on the Android emulator 36.6.11, API 36, x86_64, Vulkan 1.3 of gfxstream
over the same GeForce, with core and synchronization validation:

- The shared test as a plain program, 43 of 43 cases without ASTC, and its nine
  cases for a window on the window of an AImageReader. Two parts are left out
  there: minimising, and a new size that acquire notices by itself.
- An app on NativeActivity: the screen equals the offscreen picture of the same
  frame and size at 0, 90, 180 and 270 degrees. Up to 14 pixels differ by one
  step when turned, because uv rounds along the other axis.
- Half a turn in the middle of a run: one target is made, and a later frame
  still equals the one of a run without a turn.
- 50 times away from the screen and back: one target each time, no other object
  of the contract, and the memory of the process stays level.
- Two activities in one process, each with a device, on one Instance.
- Against Windows on the same GPU, geometry is equal in every texel, and the
  SPIR-V is the same bytes. A long lighting shader differs in 0.15 to 0.33
  percent of its texels, with a median of 6e-5. Features, limits, robust access
  and the name of the process are not the cause. The cause is not known.

Its driver has two faults that this backend goes around or avoids:

- vkSetDebugUtilsObjectNameEXT crashes in vulkan.ranchu for every kind of object
  that was tried. Objects have no names on Android.
- An ASTC texture written on the queue that only copies stops the emulator. On
  the queue that draws the same copy works.

The arm64 library runs there under translation and draws the same picture. With
the validation layer the translation ends the process in vkCreateInstance.

Vulkan on lavapipe, llvmpipe (LLVM 21.1.2), Mesa 25.2.4, Vulkan 1.4.318, by the
same test and by a few small frames of the scene: one queue family, so loaders
share the queue that draws, and one memory type.

SwiftShader of the Android emulator (LLVM 10.0.0, Vulkan 1.2) is refused. It
has neither shaderDrawParameters nor variablePointers, which the profile
promises, and SV_InstanceID needs the first one.

The NVIDIA driver 621.47 crashes in one of its own threads when a process
destroys its last VkInstance and later makes another one, with a device that has
a graphics queue and a transfer queue. Bare calls without this backend show it:
45 crashes in 2132 rounds on a busy processor, none in 760 rounds while a second
instance stayed open, none in 260 rounds with one queue. A process therefore
keeps one instance until it ends. Instance is the form for that.

The same driver can stop showing new pictures in a window that is resized while
frames are in flight, if the old swap chain is handed over as oldSwapchain. The
window keeps an older picture, and every later present still says VK_SUCCESS.
The driver presents through one DXGI swap chain for each window and keeps it for
the next chain, and the one token of its frame latency object can get lost on
the way. Bare calls without this backend show it, in 20 of 195 rounds of 60
chains, and once in 15 with a wait for the present fence of
VK_EXT_swapchain_maintenance1. A new VkSurfaceKHR heals it. resize_surface
therefore destroys the old chain first, and the driver starts a new DXGI chain:
none in 168 rounds. It costs 1 to 3 ms for each resize. Direct3D 12 never showed
the fault.

About the profile: its file names D16 as the only depth attachment. The
simulation therefore uses two copies of it, one with D32 and one with D24 as a
sampled depth attachment. The layer cannot give what the GPU lacks: ASTC and
ETC2, which are left out of the simulation because the driver ends the process
when it is asked for one, the extensions of Android, and some features of
linear images. GPU-assisted validation switches itself off on the simulated
profile, because it needs vertexPipelineStoresAndAtomics.

Mip choice: with one shader, one sampler and equal mip bytes, both NVIDIA drivers
and lavapipe blend two mips evenly, while the texture filtering quality of the
NVIDIA settings is Quality. At High performance they did not, and not in the
same way: for level 1.25 Vulkan gave 1.44 and D3D12 gave 1.08. Pictures of two
backends or two PCs are compared with that setting written down.

## Not verified

- D3D12: the drivers of other vendors, tile memory and render pass tiers above 0.
  This device reports tier 0.
- D3D12: a Windows without enhanced barriers. The older form ran on a device
  that has both.
- D3D12: the read-only flags of a render pass on a runtime from before 2022. The
  specification has them since its version 1.11.
- Metal: that a depth attachment without writes can be sampled in its pass.
- Metal: that instance_id is without its base after MSC.
- Metal: imageblock sizes of families other than 2 and 3.
- Vulkan: whether every device with D24 and without D32 can sample D24. The
  specification does not promise it, and Support::check refuses such a device.
- Vulkan: that `others` of Begin is needed. Without it neither the layers, which
  do not follow memory from one image to another, nor the pixels show a fault on
  NVIDIA and lavapipe. The rule is read from the specification. null demands
  `others`, and a unit test of the backend looks at the barrier.
- Vulkan: a GPU with tile memory, LAZILY_ALLOCATED memory, any driver of a
  phone, ASTC and ETC2.
- Vulkan: a surface that is lost. No driver here loses one, so the way into it
  is not verified, only the function that it shares with set_window.
- Vulkan: VK_ERROR_DEVICE_LOST from a driver. Closing the device and opening it
  again is tested, and the translation of the error code.
- Vulkan: a surface that leaves the size to the swap chain.
- Beyond: only MESH_SHADING was used. The other flags are read from the device
  and nothing was drawn with them.
- Below the contract: adapter, queue and swap_chain are handed out, and no test
  calls anything on them.
- Vulkan on Android: calls below the contract. The test compiles their shaders
  while it runs, and the compiler is on Windows only.
- Metal: the shaders, because MSC was not at hand, and everything else.
