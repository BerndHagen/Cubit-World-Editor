// @name Rolling hills
// @about Raises hills in the selection, from its floor to at most its top: grass over dirt over stone.
// @setting across number 40 4..500 From one hill to the next, in blocks
// @setting rough number 0.35 0..1 How rough, 0 to 1
// @setting seed integer 1 Seed: another makes other hills
// @setting top blocks grass_block On top
// @setting under blocks dirt Under it
// @setting deep blocks "6 stone, andesite" Below that

const { min, size } = selection;

for (const { x, z } of selection.columns) {
  // Each layer of noise finer and lower than the one before.
  let height = 0, most = 0;
  for (let i = 0, part = 1, across = settings.across; i < 4; i++, part *= settings.rough, across /= 2) {
    height += noise(x / across, i * 10, z / across, settings.seed + i) * part;
    most += part;
  }
  const up = Math.max(1, Math.round(((height / most + 1) / 2) * size.y));
  for (let i = 0; i < up; i++) {
    const block = i === up - 1 ? settings.top : i >= up - 4 ? settings.under : settings.deep;
    if (selection.contains(x, min.y + i, z)) world.set(x, min.y + i, z, block);
  }
}
