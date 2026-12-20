// @name Age a building
// @about Cracks and grows moss on the stone bricks, cobblestone and deepslate of the selection, in patches, stairs, slabs and walls included.
// @setting share number 35 0..100 Share aged, in percent
// @setting patch number 5 1..32 Size of the patches, in blocks

// What each becomes; stairs, slabs and walls follow with their shape kept.
const older = [
  ['stone_brick', ['mossy_stone_brick', 'cracked_stone_brick']],
  ['cobblestone', ['mossy_cobblestone']],
  ['deepslate_brick', ['cracked_deepslate_brick']],
  ['deepslate_tile', ['cracked_deepslate_tile']],
  ['nether_brick', ['cracked_nether_brick']],
  ['polished_blackstone_brick', ['cracked_polished_blackstone_brick']],
];

for (const { x, y, z } of selection) {
  const block = world.get(x, y, z);
  const rule = block && older.find(([name]) => block.startsWith(name));
  if (!rule) continue;
  // Smooth chance, so that aged blocks lie together.
  const chance = (noise(x / settings.patch, y / settings.patch, z / settings.patch) + 1) / 2 + (Math.random() - 0.5) * 0.3;
  if (chance > settings.share / 100) continue;
  const into = rule[1][Math.floor(Math.random() * rule[1].length)];
  try {
    world.set(x, y, z, block.replace(rule[0], into));
  } catch (e) {
    // The world's version has no cracked stairs, say: it stays as it is.
  }
}
