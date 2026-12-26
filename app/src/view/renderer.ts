/**
 * The WebGPU renderer of the world view. Each column's mesh lives in its own
 * storage buffer; per frame the renderer culls columns against the view and
 * draws the opaque lists, then the translucent ones back to front.
 */
import { type Allocation, BufferArena } from './arena';
import { basis, boxVisible, forward, frustumPlanes, multiply, perspective, STILL_MARGIN, stillFraming, view } from './math';
import { cropFraming } from './picture';
import { BufferUsage, ShaderStage, TextureUsage } from './gpu';
import { OUTLINE_SHADER, SHADER } from './shaders';

const MAGIC = 0x4d425543; // "CUBM"
const HEADER_WORDS = 7;
const SLOT_BYTES = 256;
const MAX_COLUMNS = 16384;
/** Column meshes share GPU buffers of this size; see arena.ts. */
const MESH_PAGE_BYTES = 8 * 1024 * 1024;
/** Boxes an outline can have; block models have far fewer elements. */
const MAX_OUTLINE_BOXES = 64;
/** How far the outline stands off the faces, in blocks, so it is not hidden by them. */
const OUTLINE_OFFSET = 0.002;
/** How far a selection's lines are drawn outside the faces they lie on, so they never share the faces' depth. */
export const OUTLINE_PAD = OUTLINE_OFFSET * 2;
/** Dark and see-through like the game's outline; light where the sky is dark. */
const OUTLINE_COLORS = { overworld: [0, 0, 0, 0.55], nether: [1, 1, 1, 0.5], end: [1, 1, 1, 0.5] } as const;
/**
 * Sky and fog colour per dimension, as the game shows them: the plains sky
 * at noon (#78A7FF), the Nether Wastes fog (#330808), and the End's biome
 * fog (#A080A0) scaled by 0.15 as the game's End effects do. The canvas
 * is not sRGB, so these are the stored bytes over 255.
 */
const SKIES = {
  overworld: [0x78, 0xa7, 0xff],
  nether: [0x33, 0x08, 0x08],
  end: [0x18, 0x13, 0x18],
} as const;

/** The outlines the view draws, each with its own lines on the GPU; the type follows the list, so none can be missing. */
const BOX_KINDS = ['selection', 'parts', 'corner', 'paste', 'brush', 'shape', 'reach', 'stroke', 'measure', 'handle', 'placed', 'grid', 'gridRegion', 'gridSection', 'marker', 'playerMarker', 'respawnMarker', 'foundMarker', 'objectBox', 'pickedObject', 'chunkMark', 'pick'] as const;
export type BoxKind = (typeof BOX_KINDS)[number];

interface BoxOutline {
  vertices: GPUBuffer;
  /** Vertices the buffer holds room for, and those drawn. */
  capacity: number;
  count: number;
  /** Visible and hidden strength. */
  uniforms: [GPUBuffer, GPUBuffer];
  bindGroups: [GPUBindGroup, GPUBindGroup];
  visible: boolean;
}

export type Sky = keyof typeof SKIES;

export interface Camera {
  x: number;
  y: number;
  z: number;
  yaw: number;
  pitch: number;
}

export interface FrameStats {
  columns: number;
  visible: number;
  faces: number;
  quads: number;
  bytes: number;
}

interface Column {
  x: number;
  z: number;
  baseY: number;
  counts: [number, number, number, number];
  mesh: Allocation;
  bindGroup: GPUBindGroup;
  slot: number;
}

/** A column mesh read from cubit-mesh bytes, before upload. */
export interface ColumnData {
  x: number;
  z: number;
  baseY: number;
  counts: [number, number, number, number];
  words: Uint32Array;
}

/** Splits a batch from `viewer.mesh` into its columns. */
export function parseBatch(bytes: Uint8Array): ColumnData[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const out: ColumnData[] = [];
  let at = 0;
  while (at + 12 <= bytes.byteLength) {
    const x = view.getInt32(at, true);
    const z = view.getInt32(at + 4, true);
    const len = view.getUint32(at + 8, true);
    at += 12;
    if (len >= HEADER_WORDS * 4 && view.getUint32(at, true) === MAGIC) {
      const counts: [number, number, number, number] = [
        view.getUint32(at + 12, true),
        view.getUint32(at + 16, true),
        view.getUint32(at + 20, true),
        view.getUint32(at + 24, true),
      ];
      const words = new Uint32Array(bytes.slice(at + HEADER_WORDS * 4, at + len).buffer);
      out.push({ x, z, baseY: view.getInt32(at + 8, true), counts, words });
    } else {
      out.push({ x, z, baseY: 0, counts: [0, 0, 0, 0], words: new Uint32Array(0) });
    }
    at += len;
  }
  return out;
}

/**
 * The one GPU device of the app, which every renderer draws with and none
 * gives up.
 *
 * Chromium 152 to 158 (Electron 45's included; fixed in 159) can deadlock
 * the page for good when a device's last reference goes while work is in
 * flight: the GPU's late "work done" reply drops the last reference to the
 * device's queue inside the command buffer's lock, and freeing the queue
 * takes that lock again (https://github.com/shim9610/figgy/issues/322 shows
 * the same stack). Cubit's checks froze so at random, after the library's
 * pictures and previews gave up their devices, and still did with each
 * device destroyed and held until its submitted work was done. A device
 * that lives as long as the app never loses its last reference: each
 * renderer frees its own textures and buffers instead. It is asked for with
 * the adapter's most texture array layers, enough for any version's block
 * textures; one that is lost (the driver reset) is asked for anew by the
 * next renderer.
 */
let sharedDevice: Promise<GPUDevice> | null = null;
/** The renderers drawing with the shared device, told when it is lost or has an error no setup caught. */
const liveRenderers = new Set<WorldRenderer>();
/** Setups take turns: the error scopes they watch belong to the shared device. */
let setupTurn: Promise<unknown> = Promise.resolve();

function deviceForAll(): Promise<GPUDevice> {
  sharedDevice ??= (async () => {
    if (!navigator.gpu) throw new Error('This computer does not support WebGPU, which the 3D view needs.');
    const adapter = await navigator.gpu.requestAdapter({ powerPreference: 'high-performance' });
    if (!adapter) throw new Error('No graphics adapter supports WebGPU.');
    // WebGPU grants 256 texture array layers unless asked; the game's block
    // textures need more, which desktop adapters (D3D12, Vulkan, Metal) offer.
    const device = await adapter.requestDevice({ requiredLimits: { maxTextureArrayLayers: adapter.limits.maxTextureArrayLayers } });
    void device.lost.then((info) => {
      sharedDevice = null;
      for (const r of liveRenderers) r.deviceLost(info);
    });
    device.addEventListener('uncapturederror', (event) => {
      const message = (event as GPUUncapturedErrorEvent).error.message;
      console.error('WebGPU:', message);
      // Not to be told apart by renderer: each that draws is told, once.
      for (const r of liveRenderers) r.gpuError(message);
    });
    return device;
  })().catch((e: unknown) => {
    sharedDevice = null;
    throw e;
  });
  return sharedDevice;
}

export class WorldRenderer {
  private device!: GPUDevice;
  /** The block textures, this renderer's own. */
  private blockTexture: GPUTexture | null = null;
  private reported = false;
  private context!: GPUCanvasContext;
  private format!: GPUTextureFormat;
  private depth: GPUTexture | null = null;
  private cameraBuffer!: GPUBuffer;
  private columnUniforms!: GPUBuffer;
  private globals!: GPUBindGroup;
  private columnLayout!: GPUBindGroupLayout;
  private pipelines: GPURenderPipeline[] = [];
  /** A paste preview: its own columns, placed by `ghostOrigin`, drawn see-through. */
  private ghost = new Map<string, Column>();
  private ghostOrigin: [number, number, number] = [0, 0, 0];
  private ghostHidden: GPURenderPipeline[] = [];
  private ghostDepth: GPURenderPipeline[] = [];
  private ghostColor: GPURenderPipeline[] = [];
  private outlinePipeline!: GPURenderPipeline;
  private outlineVertices!: GPUBuffer;
  private outlineUniform!: GPUBuffer;
  private outlineBindGroup!: GPUBindGroup;
  private outlineCount = 0;
  /** Box outlines (the selection, a paste's target): drawn where visible, and faintly through what hides them. */
  private selectionPipeline!: GPURenderPipeline;
  private selectionHiddenPipeline!: GPURenderPipeline;
  private boxes = new Map<BoxKind, BoxOutline>();
  private outlineColor: readonly number[] = OUTLINE_COLORS.overworld;
  private columns = new Map<string, Column>();
  private freeSlots: number[] = [];
  private meshes!: BufferArena;
  /** Fog starts and ends at these distances in blocks. */
  private fog: [number, number] = [200, 256];
  private sky: number[] = SKIES.overworld.map((c) => c / 255);
  /** Blocks above this height are not drawn; null draws every block. */
  private cut: number | null = null;
  private mapDepth: GPUTexture | null = null;
  private stillDepth: GPUTexture | null = null;

  /** `onError` hears the first GPU error after setup, and the device's loss. */
  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly onError: (message: string) => void = () => {},
  ) {}

  /** Sets up the GPU; the texture levels come from `viewer.textures`. */
  async init(textureSize: number, layers: number, levels: Uint8Array[]): Promise<void> {
    this.device = await deviceForAll();
    const maxLayers = this.device.limits.maxTextureArrayLayers;
    if (layers > maxLayers) {
      throw new Error(`The game's ${layers} block textures need a graphics adapter with ${layers} texture layers; this one has ${maxLayers}.`);
    }
    // A GPU error while setting up makes init throw with that error's own
    // message; later errors go to onError. One setup at a time watches the device's errors.
    const turn = setupTurn.then(async () => {
      this.device.pushErrorScope('out-of-memory');
      this.device.pushErrorScope('validation');
      const setup = await this.setup(textureSize, layers, levels).then(() => null, (e: unknown) => e);
      const gpuError = (await this.device.popErrorScope()) ?? (await this.device.popErrorScope());
      if (gpuError) throw new Error(gpuError.message);
      if (setup) throw setup;
    });
    setupTurn = turn.catch(() => {});
    await turn;
    liveRenderers.add(this);
  }

  /** The shared device is gone (the driver reset): this renderer cannot draw any more. */
  deviceLost(info: GPUDeviceLostInfo): void {
    liveRenderers.delete(this);
    this.onError(`the graphics device was lost (${info.message || 'no reason given'})`);
  }

  /** A GPU error after setup; the first is the cause, the ones after it mostly follow from it. */
  gpuError(message: string): void {
    if (!this.reported) this.onError(message);
    this.reported = true;
  }

  private async setup(textureSize: number, layers: number, levels: Uint8Array[]): Promise<void> {
    this.context = this.canvas.getContext('webgpu') as GPUCanvasContext;
    this.format = navigator.gpu.getPreferredCanvasFormat();
    this.context.configure({ device: this.device, format: this.format, alphaMode: 'opaque' });

    const texture = this.device.createTexture({
      label: 'block textures',
      size: [textureSize, textureSize, layers],
      format: 'rgba8unorm',
      mipLevelCount: levels.length,
      usage: TextureUsage.TEXTURE_BINDING | TextureUsage.COPY_DST,
    });
    this.blockTexture = texture;
    levels.forEach((data, level) => {
      const size = Math.max(1, textureSize >> level);
      this.device.queue.writeTexture(
        { texture, mipLevel: level },
        data,
        { bytesPerRow: size * 4, rowsPerImage: size },
        [size, size, layers],
      );
    });
    // Nearest texels like the game, blended between mip levels to calm distant terrain.
    const sampler = this.device.createSampler({
      magFilter: 'nearest',
      minFilter: 'nearest',
      mipmapFilter: 'linear',
      addressModeU: 'clamp-to-edge',
      addressModeV: 'clamp-to-edge',
    });

    this.cameraBuffer = this.device.createBuffer({ size: 128, usage: BufferUsage.UNIFORM | BufferUsage.COPY_DST });
    this.columnUniforms = this.device.createBuffer({
      size: SLOT_BYTES * MAX_COLUMNS,
      usage: BufferUsage.UNIFORM | BufferUsage.COPY_DST,
    });
    this.freeSlots = Array.from({ length: MAX_COLUMNS }, (_, i) => MAX_COLUMNS - 1 - i);
    this.meshes = new BufferArena(this.device, MESH_PAGE_BYTES, BufferUsage.STORAGE | BufferUsage.COPY_DST);

    const globalLayout = this.device.createBindGroupLayout({
      entries: [
        { binding: 0, visibility: ShaderStage.VERTEX | ShaderStage.FRAGMENT, buffer: { type: 'uniform' } },
        { binding: 1, visibility: ShaderStage.FRAGMENT, texture: { viewDimension: '2d-array' } },
        { binding: 2, visibility: ShaderStage.FRAGMENT, sampler: {} },
      ],
    });
    this.columnLayout = this.device.createBindGroupLayout({
      entries: [
        { binding: 0, visibility: ShaderStage.VERTEX, buffer: { type: 'uniform', hasDynamicOffset: true, minBindingSize: 32 } },
        { binding: 1, visibility: ShaderStage.VERTEX, buffer: { type: 'read-only-storage' } },
      ],
    });
    this.globals = this.device.createBindGroup({
      layout: globalLayout,
      entries: [
        { binding: 0, resource: { buffer: this.cameraBuffer } },
        { binding: 1, resource: texture.createView({ dimension: '2d-array' }) },
        { binding: 2, resource: sampler },
      ],
    });
    const module = this.device.createShaderModule({ code: SHADER });
    const info = await module.getCompilationInfo();
    const errors = info.messages.filter((m) => m.type === 'error');
    if (errors.length > 0) throw new Error(`Shader: ${errors.map((e) => `${e.lineNum}:${e.linePos} ${e.message}`).join('; ')}`);
    const layout = this.device.createPipelineLayout({ bindGroupLayouts: [globalLayout, this.columnLayout] });

    // Lists 0-3: opaque faces, opaque quads, translucent faces, translucent quads.
    this.pipelines = [0, 1, 2, 3].map((list) => {
      const translucent = list >= 2;
      return this.device.createRenderPipeline({
        layout,
        vertex: { module, entryPoint: list % 2 === 0 ? 'face_vs' : 'quad_vs', constants: { LIST: list } },
        fragment: {
          module,
          entryPoint: 'fs',
          constants: { TRANSLUCENT: translucent ? 1 : 0 },
          targets: [
            {
              format: this.format,
              ...(translucent && {
                blend: {
                  color: { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha', operation: 'add' },
                  alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
                },
              }),
            },
          ],
        },
        primitive: { topology: 'triangle-list', cullMode: translucent ? 'none' : 'back', frontFace: 'ccw' },
        depthStencil: { format: 'depth32float', depthWriteEnabled: !translucent, depthCompare: 'greater' },
      });
    });

    // The paste preview, over the world: its parts inside terrain faintly
    // (behind the world's depth), then its nearest surface only (depth
    // first, colour where equal) at GHOST_ALPHA, then its translucent blocks.
    const ghostPipeline = (list: number, kind: 'hidden' | 'depth' | 'color') => {
      const translucent = list >= 2;
      const blend: GPUBlendState = {
        color: { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha', operation: 'add' },
        alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
      };
      const alpha = kind === 'hidden' ? 0.16 : translucent ? 0.45 : 0.6;
      return this.device.createRenderPipeline({
        layout,
        vertex: { module, entryPoint: list % 2 === 0 ? 'face_vs' : 'quad_vs', constants: { LIST: list } },
        fragment: {
          module,
          entryPoint: 'ghost_fs',
          constants: { TRANSLUCENT: translucent ? 1 : 0, GHOST_ALPHA: alpha },
          targets: [kind === 'depth' ? { format: this.format, writeMask: 0 } : { format: this.format, blend }],
        },
        primitive: { topology: 'triangle-list', cullMode: translucent ? 'none' : 'back', frontFace: 'ccw' },
        depthStencil: {
          format: 'depth32float',
          depthWriteEnabled: kind === 'depth',
          // Reversed depth: greater is nearer.
          depthCompare: kind === 'hidden' ? 'less' : kind === 'depth' ? 'greater' : translucent ? 'greater' : 'equal',
        },
      });
    };
    this.ghostHidden = [0, 1].map((l) => ghostPipeline(l, 'hidden'));
    this.ghostDepth = [0, 1].map((l) => ghostPipeline(l, 'depth'));
    this.ghostColor = [0, 1, 2, 3].map((l) => ghostPipeline(l, 'color'));

    const outlineLayout = this.device.createBindGroupLayout({
      entries: [{ binding: 0, visibility: ShaderStage.VERTEX | ShaderStage.FRAGMENT, buffer: { type: 'uniform' } }],
    });
    this.outlineUniform = this.device.createBuffer({ size: 32, usage: BufferUsage.UNIFORM | BufferUsage.COPY_DST });
    this.outlineVertices = this.device.createBuffer({
      size: MAX_OUTLINE_BOXES * 24 * 12,
      usage: BufferUsage.VERTEX | BufferUsage.COPY_DST,
    });
    this.outlineBindGroup = this.device.createBindGroup({
      layout: outlineLayout,
      entries: [{ binding: 0, resource: { buffer: this.outlineUniform } }],
    });
    const outlineModule = this.device.createShaderModule({ code: OUTLINE_SHADER });
    const linePipeline = (depthCompare: GPUCompareFunction) =>
      this.device.createRenderPipeline({
        layout: this.device.createPipelineLayout({ bindGroupLayouts: [globalLayout, outlineLayout] }),
        vertex: {
          module: outlineModule,
          entryPoint: 'outline_vs',
          buffers: [{ arrayStride: 12, attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x3' }] }],
        },
        fragment: {
          module: outlineModule,
          entryPoint: 'outline_fs',
          targets: [
            {
              format: this.format,
              blend: {
                color: { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha', operation: 'add' },
                alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
              },
            },
          ],
        },
        primitive: { topology: 'line-list' },
        depthStencil: { format: 'depth32float', depthWriteEnabled: false, depthCompare },
      });
    this.outlinePipeline = linePipeline('greater-equal');
    this.selectionPipeline = this.outlinePipeline;
    this.selectionHiddenPipeline = linePipeline('less');
    const uniform = () => this.device.createBuffer({ size: 32, usage: BufferUsage.UNIFORM | BufferUsage.COPY_DST });
    for (const kind of BOX_KINDS) {
      const uniforms: [GPUBuffer, GPUBuffer] = [uniform(), uniform()];
      this.boxes.set(kind, {
        vertices: this.device.createBuffer({ size: 24 * 12, usage: BufferUsage.VERTEX | BufferUsage.COPY_DST }),
        capacity: 24,
        count: 24,
        uniforms,
        bindGroups: uniforms.map((buffer) => this.device.createBindGroup({ layout: outlineLayout, entries: [{ binding: 0, resource: { buffer } }] })) as [GPUBindGroup, GPUBindGroup],
        visible: false,
      });
    }
  }

  /**
   * Shows a selection box from `min` to `max`, both blocks included, in
   * `color` (RGBA, 0 to 1); null hides it.
   */
  setSelection(selection: { min: readonly [number, number, number]; max: readonly [number, number, number] } | null, color: readonly number[]): void {
    this.setBox('selection', selection, color);
  }

  /** Shows a box outline of this kind from `min` to `max`, both blocks included, in `color`; null hides it. */
  setBox(kind: BoxKind, selection: { min: readonly [number, number, number]; max: readonly [number, number, number] } | null, color: readonly number[]): void {
    if (!selection) {
      this.setLines(kind, null, [0, 0, 0], new Float32Array(0), color);
      return;
    }
    const size = [0, 1, 2].map((i) => selection.max[i]! - selection.min[i]! + 1);
    const pad = OUTLINE_PAD;
    const corner = (c: number) => [0, 1, 2].map((i) => (c & (1 << i) ? size[i]! + pad : -pad));
    const lines = new Float32Array(24 * 3);
    let at = 0;
    for (let c = 0; c < 8; c++) {
      for (const bit of [1, 2, 4]) {
        if (c & bit) continue;
        lines.set(corner(c), at);
        lines.set(corner(c | bit), at + 3);
        at += 6;
      }
    }
    this.setLines(kind, true, selection.min, lines, color);
  }

  /**
   * Shows line segments of this kind: pairs of points, x y z each,
   * relative to `origin` (whole blocks), in `color`; null hides them.
   */
  setLines(kind: BoxKind, show: true | null, origin: readonly [number, number, number], lines: Float32Array, color: readonly number[]): void {
    const box = this.boxes.get(kind)!;
    box.visible = show !== null && lines.length > 0;
    if (!box.visible) return;
    const count = lines.length / 3;
    if (count > box.capacity) {
      box.vertices.destroy();
      box.capacity = Math.max(count, box.capacity * 2);
      box.vertices = this.device.createBuffer({ size: box.capacity * 12, usage: BufferUsage.VERTEX | BufferUsage.COPY_DST });
    }
    box.count = count;
    this.device.queue.writeBuffer(box.vertices, 0, lines);
    [1, 0.35].forEach((strength, i) => {
      const data = new ArrayBuffer(32);
      new Int32Array(data, 0, 4).set([origin[0], origin[1], origin[2], 0]);
      new Float32Array(data, 16, 4).set([color[0]!, color[1]!, color[2]!, (color[3] ?? 1) * strength]);
      this.device.queue.writeBuffer(box.uniforms[i]!, 0, data);
    });
  }

  /**
   * Outlines a block: `boxes` relative to it, six numbers each (min x y z,
   * max x y z), as `viewer.pick` returns them. Null removes the outline.
   */
  setOutline(outline: { block: readonly [number, number, number]; boxes: readonly number[] } | null): void {
    const count = outline ? Math.min(MAX_OUTLINE_BOXES, Math.floor(outline.boxes.length / 6)) : 0;
    this.outlineCount = count;
    if (!outline || count === 0) return;
    const lines = new Float32Array(count * 24 * 3);
    let at = 0;
    for (let i = 0; i < count; i++) {
      const b = outline.boxes.slice(i * 6, i * 6 + 6);
      const lo = [b[0]! - OUTLINE_OFFSET, b[1]! - OUTLINE_OFFSET, b[2]! - OUTLINE_OFFSET];
      const hi = [b[3]! + OUTLINE_OFFSET, b[4]! + OUTLINE_OFFSET, b[5]! + OUTLINE_OFFSET];
      const corner = (c: number) => [c & 1 ? hi[0]! : lo[0]!, c & 2 ? hi[1]! : lo[1]!, c & 4 ? hi[2]! : lo[2]!];
      // The twelve edges join corners that differ in one axis.
      for (let c = 0; c < 8; c++) {
        for (const bit of [1, 2, 4]) {
          if (c & bit) continue;
          lines.set(corner(c), at);
          lines.set(corner(c | bit), at + 3);
          at += 6;
        }
      }
    }
    this.device.queue.writeBuffer(this.outlineVertices, 0, lines);
    const uniform = new ArrayBuffer(32);
    new Int32Array(uniform, 0, 4).set([...outline.block, 0]);
    new Float32Array(uniform, 16, 4).set(this.outlineColor);
    this.device.queue.writeBuffer(this.outlineUniform, 0, uniform);
  }

  setSky(sky: Sky): void {
    this.sky = SKIES[sky].map((c) => c / 255);
    this.outlineColor = OUTLINE_COLORS[sky];
  }

  /** Leaves out every block above height `y`, to see inside; null draws them all. */
  setCut(y: number | null): void {
    this.cut = y;
  }

  /** The cut height in the camera's uniform: high enough to draw everything without one. */
  private cutValue(cut: number | null): number {
    return cut ?? 1e9;
  }

  /**
   * Draws the loaded columns from straight above onto `target` (a canvas's
   * WebGPU context, set up with `mapContext`): `across` blocks wide around
   * `centre` (x, z), north up, blocks above `cut` left out. Returns how
   * many columns it drew.
   */
  renderMap(target: GPUCanvasContext, width: number, height: number, centre: readonly [number, number], across: number, cut: number | null): number {
    if (!this.device) return 0;
    if (!this.mapDepth || this.mapDepth.width !== width || this.mapDepth.height !== height) {
      this.mapDepth?.destroy();
      this.mapDepth = this.device.createTexture({ size: [width, height], format: 'depth32float', usage: TextureUsage.RENDER_ATTACHMENT });
    }
    let top = -64;
    for (const c of this.columns.values()) top = Math.max(top, c.baseY + 400);
    const eye = [Math.floor(centre[0]), top, Math.floor(centre[1])];
    const halfX = across / 2;
    const halfZ = (across / 2) * (height / width);
    const range = top + 2100;
    // Straight down, north up, reversed depth: the highest blocks nearest.
    // prettier-ignore
    const proj = new Float32Array([
      1 / halfX, 0, 0, 0,
      0, 0, 1 / range, 0,
      0, -1 / halfZ, 0, 0,
      0, 0, 1, 1,
    ]);
    const data = new ArrayBuffer(128);
    new Float32Array(data, 0, 16).set(proj);
    new Int32Array(data, 64, 4).set([eye[0]!, eye[1]!, eye[2]!, 0]);
    // No fog on a map.
    new Float32Array(data, 80, 12).set([centre[0] - eye[0]!, 0, centre[1] - eye[2]!, 0, 1e9, 2e9, this.cutValue(cut), 0, ...this.sky, 1]);
    this.device.queue.writeBuffer(this.cameraBuffer, 0, data);
    const inside = [...this.columns.values()].filter(
      (c) => c.x * 16 + 16 >= centre[0] - halfX && c.x * 16 <= centre[0] + halfX && c.z * 16 + 16 >= centre[1] - halfZ && c.z * 16 <= centre[1] + halfZ,
    );
    const encoder = this.device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{ view: target.getCurrentTexture().createView(), clearValue: { r: 0.082, g: 0.09, b: 0.098, a: 1 }, loadOp: 'clear', storeOp: 'store' }],
      depthStencilAttachment: { view: this.mapDepth.createView(), depthClearValue: 0, depthLoadOp: 'clear', depthStoreOp: 'discard' },
    });
    pass.setBindGroup(0, this.globals);
    for (const list of [0, 1, 2, 3]) {
      pass.setPipeline(this.pipelines[list]!);
      for (const c of inside) {
        const n = c.counts[list]!;
        if (n === 0) continue;
        pass.setBindGroup(1, c.bindGroup, [c.slot * SLOT_BYTES]);
        pass.draw(6, n);
      }
    }
    pass.end();
    this.device.queue.submit([encoder.finish()]);
    return inside.length;
  }

  /**
   * Draws `columns`, meshed in a frame of their own (lowest corner at 0, 0,
   * 0), as a picture: seen from the south-east and above at the isometric
   * angle, the box from `min` to `max` fitted to the frame, on `background`
   * (RGB, 0 to 1). `crop` (left, bottom, right, top in the device
   * coordinates of that framing) narrows it to what an earlier draw showed.
   * For a canvas set up with `mapContext`. The columns stay on the GPU only
   * for this one draw.
   */
  renderStill(
    target: GPUCanvasContext,
    width: number,
    height: number,
    columns: readonly ColumnData[],
    min: readonly [number, number, number],
    max: readonly [number, number, number],
    background: readonly [number, number, number],
    crop: readonly [number, number, number, number] | null = null,
  ): void {
    if (!this.device) return;
    if (!this.stillDepth || this.stillDepth.width !== width || this.stillDepth.height !== height) {
      this.stillDepth?.destroy();
      this.stillDepth = this.device.createTexture({ size: [width, height], format: 'depth32float', usage: TextureUsage.RENDER_ATTACHMENT });
    }
    const framing = stillFraming(min, max, width / height);
    const { yaw, pitch, radius } = framing;
    let { halfWidth, halfHeight, centre } = framing;
    if (crop) {
      const c = cropFraming(crop, halfWidth, halfHeight, STILL_MARGIN);
      const { right, up } = basis(yaw, pitch);
      centre = [0, 1, 2].map((i) => centre[i]! + right[i]! * c.right + up[i]! * c.up) as [number, number, number];
      ({ halfWidth, halfHeight } = c);
    }
    const f = forward(yaw, pitch);
    // The camera stands outside the box, looking at its centre.
    const camera = [0, 1, 2].map((i) => centre[i]! - f[i]! * (radius + 2)) as [number, number, number];
    const eye = camera.map(Math.floor) as [number, number, number];
    const range = 2 * radius + 4;
    // Orthographic with reversed depth: depth 1 at the camera, 0 at `range`.
    // prettier-ignore
    const ortho = new Float32Array([
      1 / halfWidth, 0, 0, 0,
      0, 1 / halfHeight, 0, 0,
      0, 0, 1 / range, 0,
      0, 0, 1, 1,
    ]);
    const data = new ArrayBuffer(128);
    new Float32Array(data, 0, 16).set(multiply(ortho, view(yaw, pitch)));
    new Int32Array(data, 64, 4).set([eye[0], eye[1], eye[2], 0]);
    // No fog and no cut on a picture.
    new Float32Array(data, 80, 12).set([camera[0] - eye[0], camera[1] - eye[1], camera[2] - eye[2], 0, 1e9, 2e9, this.cutValue(null), 0, ...this.sky, 1]);
    this.device.queue.writeBuffer(this.cameraBuffer, 0, data);

    const placed = columns.map((c) => this.place(c, [c.x * 16, c.baseY, c.z * 16])).filter((c): c is Column => c !== null);
    // Translucent faces draw far to near along the view.
    const depth = (c: Column) => (c.x * 16 + 8) * f[0] + (c.z * 16 + 8) * f[2];
    const nearToFar = [...placed].sort((a, b) => depth(a) - depth(b));
    const farToNear = [...nearToFar].reverse();
    const encoder = this.device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{ view: target.getCurrentTexture().createView(), clearValue: { r: background[0], g: background[1], b: background[2], a: 1 }, loadOp: 'clear', storeOp: 'store' }],
      depthStencilAttachment: { view: this.stillDepth.createView(), depthClearValue: 0, depthLoadOp: 'clear', depthStoreOp: 'discard' },
    });
    pass.setBindGroup(0, this.globals);
    for (const list of [0, 1, 2, 3]) {
      pass.setPipeline(this.pipelines[list]!);
      for (const c of list < 2 ? nearToFar : farToNear) {
        const n = c.counts[list]!;
        if (n === 0) continue;
        pass.setBindGroup(1, c.bindGroup, [c.slot * SLOT_BYTES]);
        pass.draw(6, n);
      }
    }
    pass.end();
    this.device.queue.submit([encoder.finish()]);
    // Later writes to the freed ranges queue behind this draw.
    for (const c of placed) {
      this.meshes.free(c.mesh);
      this.freeSlots.push(c.slot);
    }
  }

  /** Sets up a canvas to draw maps on, with this renderer's device. */
  mapContext(canvas: HTMLCanvasElement): GPUCanvasContext | null {
    if (!this.device) return null;
    const context = canvas.getContext('webgpu') as GPUCanvasContext | null;
    context?.configure({ device: this.device, format: this.format, alphaMode: 'opaque' });
    return context;
  }

  setViewDistance(chunks: number): void {
    this.fog = [Math.max(16, (chunks - 3) * 16), chunks * 16];
  }

  has(x: number, z: number): boolean {
    return this.columns.has(`${x},${z}`);
  }

  /** Uploads a column, replacing an earlier mesh of it. Empty columns take no GPU memory. */
  upload(c: ColumnData): void {
    this.remove(c.x, c.z);
    const column = this.place(c, [c.x * 16, c.baseY, c.z * 16]);
    if (column) this.columns.set(`${c.x},${c.z}`, column);
  }

  /** Shows a paste preview: columns meshed in a frame of their own, from 0, 0, placed at `origin`. */
  setGhost(columns: readonly ColumnData[], origin: readonly [number, number, number]): void {
    this.clearGhost();
    this.ghostOrigin = [...origin];
    for (const c of columns) {
      const column = this.place(c, this.ghostPosition(c));
      if (column) this.ghost.set(`${c.x},${c.z}`, column);
    }
  }

  /** Moves the paste preview: its columns keep their meshes. */
  moveGhost(origin: readonly [number, number, number]): void {
    this.ghostOrigin = [...origin];
    for (const c of this.ghost.values()) this.writeUniform(c, this.ghostPosition(c));
  }

  clearGhost(): void {
    for (const c of this.ghost.values()) {
      this.meshes.free(c.mesh);
      this.freeSlots.push(c.slot);
    }
    this.ghost.clear();
  }

  private ghostPosition(c: { x: number; z: number; baseY: number }): [number, number, number] {
    return [this.ghostOrigin[0] + c.x * 16, this.ghostOrigin[1] + c.baseY, this.ghostOrigin[2] + c.z * 16];
  }

  /** Writes a column's origin and list offsets into its uniform slot. */
  private writeUniform(c: { slot: number; counts: readonly number[] }, origin: readonly [number, number, number]): void {
    const [of, oq, tf] = c.counts as [number, number, number, number];
    const uniform = new Int32Array(8);
    uniform.set([origin[0], origin[1], origin[2], 0]);
    const offsets = new Uint32Array(uniform.buffer, 16, 4);
    offsets.set([0, of * 2, of * 2 + oq * 14, of * 2 + oq * 14 + tf * 2]);
    this.device.queue.writeBuffer(this.columnUniforms, c.slot * SLOT_BYTES, uniform);
  }

  /** Puts a column's mesh on the GPU with its origin; null for an empty one or when no slot is free. */
  private place(c: ColumnData, origin: readonly [number, number, number]): Column | null {
    if (c.words.length === 0 || this.freeSlots.length === 0) return null;
    const mesh = this.meshes.allocate(c.words.byteLength);
    this.device.queue.writeBuffer(mesh.buffer, mesh.range.offset, c.words);
    const slot = this.freeSlots.pop()!;
    this.writeUniform({ slot, counts: c.counts }, origin);
    const bindGroup = this.device.createBindGroup({
      layout: this.columnLayout,
      entries: [
        { binding: 0, resource: { buffer: this.columnUniforms, offset: 0, size: 32 } },
        // The column's own words only, so the shader indexes from 0 as before.
        { binding: 1, resource: { buffer: mesh.buffer, offset: mesh.range.offset, size: c.words.byteLength } },
      ],
    });
    return { x: c.x, z: c.z, baseY: c.baseY, counts: c.counts, mesh, bindGroup, slot };
  }

  remove(x: number, z: number): void {
    const key = `${x},${z}`;
    const c = this.columns.get(key);
    if (!c) return;
    this.meshes.free(c.mesh);
    this.freeSlots.push(c.slot);
    this.columns.delete(key);
  }

  /** Removes every column. */
  removeAll(): void {
    for (const c of [...this.columns.values()]) this.remove(c.x, c.z);
  }

  /** Columns currently on the GPU. */
  keys(): IterableIterator<Column> {
    return this.columns.values();
  }

  private ensureDepth(width: number, height: number): GPUTexture {
    if (!this.depth || this.depth.width !== width || this.depth.height !== height) {
      this.depth?.destroy();
      this.depth = this.device.createTexture({ size: [width, height], format: 'depth32float', usage: TextureUsage.RENDER_ATTACHMENT });
    }
    return this.depth;
  }

  render(camera: Camera, fovY: number): FrameStats {
    const width = Math.max(1, this.canvas.width);
    const height = Math.max(1, this.canvas.height);
    const viewProj = multiply(perspective(fovY, width / height, 0.05), view(camera.yaw, camera.pitch));
    const eye = [Math.floor(camera.x), Math.floor(camera.y), Math.floor(camera.z)];
    const data = new ArrayBuffer(128);
    new Float32Array(data, 0, 16).set(viewProj);
    new Int32Array(data, 64, 4).set([eye[0]!, eye[1]!, eye[2]!, 0]);
    new Float32Array(data, 80, 12).set([camera.x - eye[0]!, camera.y - eye[1]!, camera.z - eye[2]!, 0, this.fog[0], this.fog[1], this.cutValue(this.cut), 0, ...this.sky, 1]);
    this.device.queue.writeBuffer(this.cameraBuffer, 0, data);

    const planes = frustumPlanes(viewProj);
    const visible: Column[] = [];
    // What the meshes hold on the GPU: whole pages, used or not.
    const bytes = this.meshes.pageBytes;
    for (const c of this.columns.values()) {
      const x0 = c.x * 16 - camera.x;
      const z0 = c.z * 16 - camera.z;
      if (boxVisible(planes, [x0, c.baseY - camera.y, z0], [x0 + 16, c.baseY + 400 - camera.y, z0 + 16])) visible.push(c);
    }
    // Translucent columns draw far to near.
    const distance = (c: Column) => (c.x * 16 + 8 - camera.x) ** 2 + (c.z * 16 + 8 - camera.z) ** 2;
    visible.sort((a, b) => distance(a) - distance(b));

    const encoder = this.device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: this.context.getCurrentTexture().createView(),
          clearValue: { r: this.sky[0]!, g: this.sky[1]!, b: this.sky[2]!, a: 1 },
          loadOp: 'clear',
          storeOp: 'store',
        },
      ],
      depthStencilAttachment: { view: this.ensureDepth(width, height).createView(), depthClearValue: 0, depthLoadOp: 'clear', depthStoreOp: 'discard' },
    });
    pass.setBindGroup(0, this.globals);
    let faces = 0;
    let quads = 0;
    const draw = (list: number, order: Column[]) => {
      pass.setPipeline(this.pipelines[list]!);
      for (const c of order) {
        const n = c.counts[list]!;
        if (n === 0) continue;
        pass.setBindGroup(1, c.bindGroup, [c.slot * SLOT_BYTES]);
        pass.draw(6, n);
        if (list % 2 === 0) faces += n;
        else quads += n;
      }
    };
    draw(0, visible);
    draw(1, visible);
    const backToFront = [...visible].reverse();
    draw(2, backToFront);
    draw(3, backToFront);
    if (this.ghost.size > 0) {
      const ghosts = [...this.ghost.values()];
      const each = (pipeline: GPURenderPipeline, list: number) => {
        pass.setPipeline(pipeline);
        for (const c of ghosts) {
          const n = c.counts[list]!;
          if (n === 0) continue;
          pass.setBindGroup(1, c.bindGroup, [c.slot * SLOT_BYTES]);
          pass.draw(6, n);
        }
      };
      each(this.ghostHidden[0]!, 0);
      each(this.ghostHidden[1]!, 1);
      each(this.ghostDepth[0]!, 0);
      each(this.ghostDepth[1]!, 1);
      for (const list of [0, 1, 2, 3]) each(this.ghostColor[list]!, list);
    }
    for (const box of this.boxes.values()) {
      if (!box.visible) continue;
      pass.setVertexBuffer(0, box.vertices);
      pass.setPipeline(this.selectionHiddenPipeline);
      pass.setBindGroup(1, box.bindGroups[1]);
      pass.draw(box.count);
      pass.setPipeline(this.selectionPipeline);
      pass.setBindGroup(1, box.bindGroups[0]);
      pass.draw(box.count);
    }
    if (this.outlineCount > 0) {
      pass.setPipeline(this.outlinePipeline);
      pass.setBindGroup(1, this.outlineBindGroup);
      pass.setVertexBuffer(0, this.outlineVertices);
      pass.draw(this.outlineCount * 24);
    }
    pass.end();
    this.device.queue.submit([encoder.finish()]);
    return { columns: this.columns.size, visible: visible.length, faces, quads, bytes };
  }

  /** Frees what this renderer holds on the GPU; the shared device stays. */
  destroy(): void {
    liveRenderers.delete(this);
    this.meshes?.destroy();
    this.columns.clear();
    this.ghost.clear();
    this.depth?.destroy();
    this.mapDepth?.destroy();
    this.stillDepth?.destroy();
    this.blockTexture?.destroy();
    for (const buffer of [this.cameraBuffer, this.columnUniforms, this.outlineUniform, this.outlineVertices]) buffer?.destroy();
    for (const box of this.boxes.values()) {
      box.vertices.destroy();
      for (const u of box.uniforms) u.destroy();
    }
    this.boxes.clear();
    this.context?.unconfigure();
  }
}

