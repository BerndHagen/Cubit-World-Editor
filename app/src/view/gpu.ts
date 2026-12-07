/**
 * WebGPU's flag values (https://www.w3.org/TR/webgpu/), which TypeScript's
 * DOM library declares only as interfaces. Browsers define the same values
 * on GPUBufferUsage, GPUTextureUsage and GPUShaderStage.
 */
export const BufferUsage = { COPY_DST: 0x8, VERTEX: 0x20, UNIFORM: 0x40, STORAGE: 0x80 } as const;
export const TextureUsage = { COPY_DST: 0x2, TEXTURE_BINDING: 0x4, RENDER_ATTACHMENT: 0x10 } as const;
export const ShaderStage = { VERTEX: 0x1, FRAGMENT: 0x2 } as const;
