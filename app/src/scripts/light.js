// @name Light every floor
// @about Stands lights on the floors of the selection, caves and rooms included: one in every cube of so many blocks.
// @setting light block torch The light
// @setting apart integer 8 2..32 Side of a cube, in blocks

const taken = new Set();
let placed = 0;

for (const { x, y, z } of selection) {
  // One light for each cube of so many blocks.
  const cube = [x, y, z].map((v) => Math.floor(v / settings.apart)).join();
  if (taken.has(cube)) continue;
  if (!world.is(x, y, z, 'air,cave_air') || !world.is(x, y - 1, z, '#fullcube')) continue;
  // Leaves are no floor, and a place one block high is none to stand in.
  if (world.is(x, y - 1, z, '##leaves') || !world.is(x, y + 1, z, 'air,cave_air')) continue;
  if (world.set(x, y, z, settings.light)) {
    taken.add(cube);
    placed++;
  }
}
print(placed, 'lights placed');
