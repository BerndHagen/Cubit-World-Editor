/**
 * Ranges for column meshes inside a few large GPU buffers.
 *
 * Giving each column its own buffer wastes memory: drivers place buffers on
 * 64 KiB boundaries (D3D12 always), and a column's mesh averages about that
 * size, so a third of the mesh memory went to rounding. Here columns share
 * pages and are placed on the storage binding alignment instead (256 bytes);
 * only the last page is partly empty. Pages are created as needed and
 * destroyed when their last range is freed.
 *
 * `RangeAllocator` is the bookkeeping alone, with no GPU in it, so it can be
 * tested on its own; `BufferArena` puts GPU buffers behind its pages.
 */

/** A range inside a page. */
export interface Range {
  readonly page: number;
  readonly offset: number;
  readonly size: number;
}

interface Page {
  readonly size: number;
  /** Free spans as [offset, size], sorted by offset, never adjacent. */
  free: [number, number][];
}

export class RangeAllocator {
  private readonly pages = new Map<number, Page>();
  private nextPage = 0;
  readonly pageSize: number;
  readonly alignment: number;

  /**
   * @param pageSize bytes of an ordinary page; a range larger than that gets a page of its own size
   * @param alignment every range starts and ends on a multiple of this
   */
  constructor(pageSize: number, alignment: number) {
    if (pageSize % alignment !== 0) throw new Error('the page size must be a multiple of the alignment');
    this.pageSize = pageSize;
    this.alignment = alignment;
  }

  /** Reserves `size` bytes. `created` is set when the range needed a new page, of `pageBytes`. */
  allocate(size: number): { range: Range; created?: { page: number; pageBytes: number } } {
    const aligned = Math.max(this.alignment, Math.ceil(size / this.alignment) * this.alignment);
    // First fit, in page order, so early pages fill up and late ones empty out.
    for (const [id, page] of this.pages) {
      const at = page.free.findIndex(([, length]) => length >= aligned);
      if (at < 0) continue;
      const [offset, length] = page.free[at]!;
      if (length === aligned) page.free.splice(at, 1);
      else page.free[at] = [offset + aligned, length - aligned];
      return { range: { page: id, offset, size: aligned } };
    }
    const id = this.nextPage++;
    const pageBytes = Math.max(this.pageSize, aligned);
    const free: [number, number][] = pageBytes > aligned ? [[aligned, pageBytes - aligned]] : [];
    this.pages.set(id, { size: pageBytes, free });
    return { range: { page: id, offset: 0, size: aligned }, created: { page: id, pageBytes } };
  }

  /** Returns a range. Gives the page's id when that left it empty; the page is then gone. */
  free(range: Range): number | null {
    const page = this.pages.get(range.page);
    if (!page) throw new Error(`page ${range.page} does not exist`);
    const free = page.free;
    let at = free.findIndex(([offset]) => offset > range.offset);
    if (at < 0) at = free.length;
    const before = free[at - 1];
    const after = free[at];
    if ((before && before[0] + before[1] > range.offset) || (after && range.offset + range.size > after[0])) {
      throw new Error(`range ${range.offset}+${range.size} of page ${range.page} is already free`);
    }
    let span: [number, number] = [range.offset, range.size];
    // Merge with the free spans on either side.
    if (after && span[0] + span[1] === after[0]) {
      span = [span[0], span[1] + after[1]];
      free.splice(at, 1);
    }
    if (before && before[0] + before[1] === span[0]) {
      free[at - 1] = [before[0], before[1] + span[1]];
    } else {
      free.splice(at, 0, span);
    }
    if (free.length === 1 && free[0]![0] === 0 && free[0]![1] === page.size) {
      this.pages.delete(range.page);
      return range.page;
    }
    return null;
  }

  /** Bytes in all pages, used or not: what the GPU holds. */
  get pageBytes(): number {
    let total = 0;
    for (const page of this.pages.values()) total += page.size;
    return total;
  }

  get pageCount(): number {
    return this.pages.size;
  }
}

/** A range with the GPU buffer of its page. */
export interface Allocation {
  readonly range: Range;
  readonly buffer: GPUBuffer;
}

/** GPU storage buffers behind a `RangeAllocator`. */
export class BufferArena {
  private readonly allocator: RangeAllocator;
  private readonly buffers = new Map<number, GPUBuffer>();
  private readonly device: GPUDevice;
  private readonly usage: GPUBufferUsageFlags;

  constructor(device: GPUDevice, pageSize: number, usage: GPUBufferUsageFlags) {
    this.device = device;
    this.usage = usage;
    // Storage bindings must start on this boundary; it also keeps ranges apart.
    this.allocator = new RangeAllocator(pageSize, device.limits.minStorageBufferOffsetAlignment);
  }

  allocate(size: number): Allocation {
    const { range, created } = this.allocator.allocate(size);
    if (created) {
      this.buffers.set(created.page, this.device.createBuffer({ size: created.pageBytes, usage: this.usage }));
    }
    return { range, buffer: this.buffers.get(range.page)! };
  }

  free(allocation: Allocation): void {
    const emptied = this.allocator.free(allocation.range);
    if (emptied !== null) {
      this.buffers.get(emptied)?.destroy();
      this.buffers.delete(emptied);
    }
  }

  get pageBytes(): number {
    return this.allocator.pageBytes;
  }

  get pageCount(): number {
    return this.allocator.pageCount;
  }

  destroy(): void {
    for (const buffer of this.buffers.values()) buffer.destroy();
    this.buffers.clear();
  }
}
