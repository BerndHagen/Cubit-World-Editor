/**
 * Draws the library's pictures of worlds: the world around its spawn as a
 * player standing there sees it, looking the way the library's turning
 * preview starts, as a PNG. One renderer of its own on a canvas outside the
 * page; its textures stay on the GPU between worlds of one game version.
 */
import { api } from '../api';
import { parseBatch, WorldRenderer } from './renderer';

/** The size of a picture: 16 by 10, sharp on a card at twice the scale. */
export const WORLD_PICTURE_WIDTH = 640;
export const WORLD_PICTURE_HEIGHT = 400;
/** As the library's preview: the game's field of view, a little below the horizon, facing north-east. */
const FOV = (70 * Math.PI) / 180;
const PITCH = -0.1;
const YAW = -Math.PI / 4;

export class WorldPainter {
  private renderer: WorldRenderer | null = null;
  private key: string | null = null;
  private readonly canvas = document.createElement('canvas');

  constructor() {
    this.canvas.width = WORLD_PICTURE_WIDTH;
    this.canvas.height = WORLD_PICTURE_HEIGHT;
  }

  /** The picture of the world in `folder`, or why there can be none. */
  async paint(folder: string): Promise<{ png: Uint8Array } | { unavailable: string }> {
    const result = await api.world.preview(folder, this.key);
    if ('unavailable' in result) return result;
    const p = result.preview;
    if (!this.renderer || this.key !== p.texturesKey) {
      if (!p.textures) throw new Error('The game files changed while drawing');
      this.renderer?.destroy();
      this.renderer = null;
      const renderer = new WorldRenderer(this.canvas);
      await renderer.init(p.textureSize, p.textureLayers, p.textures);
      renderer.setSky('overworld');
      this.renderer = renderer;
      this.key = p.texturesKey;
    }
    const r = this.renderer;
    r.removeAll();
    for (const column of parseBatch(p.mesh)) r.upload(column);
    r.setViewDistance(p.radius);
    r.render({ x: p.eye[0], y: p.eye[1], z: p.eye[2], yaw: YAW, pitch: PITCH }, FOV);
    // Read in the same task as the draw, before the canvas presents and clears.
    const blob = await new Promise<Blob | null>((resolve) => this.canvas.toBlob(resolve, 'image/png'));
    r.removeAll();
    if (!blob) return { unavailable: 'The picture could not be made' };
    return { png: new Uint8Array(await blob.arrayBuffer()) };
  }

  destroy(): void {
    this.renderer?.destroy();
    this.renderer = null;
    this.key = null;
  }
}
