// @name Gradient
// @about Turns what stands in the selection from one block into the next, from the bottom up, with a ragged edge between them.
// @setting blocks blocks "deepslate, cobbled_deepslate, stone, andesite, calcite" Blocks, bottom to top
// @setting ragged number 1 0..3 How ragged, in blocks
// @setting what text #existing Change only (a mask)

const steps = settings.blocks.split(',').map((b) => b.trim()).filter((b) => b);
const { min, size } = selection;

for (const { x, y, z } of selection) {
  if (!world.is(x, y, z, settings.what)) continue;
  // How far up, 0 to 1, pushed up or down a little by chance.
  const push = (Math.random() - 0.5) * 2 * settings.ragged;
  const up = (y - min.y + 0.5 + push) / size.y;
  const step = Math.min(steps.length - 1, Math.max(0, Math.floor(up * steps.length)));
  world.set(x, y, z, steps[step]);
}
