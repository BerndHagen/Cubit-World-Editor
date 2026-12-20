// @name Maze
// @about Builds a maze that fills the selection, as high as it is. Every place in it can be reached, by one way only.
// @setting wall blocks "4 stone_bricks, mossy_stone_bricks" Walls
// @setting floor blocks "" Floor (empty: as it is)
// @setting way integer 2 1..8 Width of the ways

const { min, max, size } = selection;
const cell = settings.way + 1;
const wide = Math.floor((size.x - 1) / cell);
const long = Math.floor((size.z - 1) / cell);
if (wide < 2 || long < 2) throw new Error('The selection is too small: make it wider, or the ways narrower.');

const bottom = settings.floor ? min.y + 1 : min.y;
const clear = (x1, z1, x2, z2) => {
  for (let x = x1; x <= x2; x++) for (let z = z1; z <= z2; z++) for (let y = bottom; y <= max.y; y++) world.set(x, y, z, 'air');
};

// Solid first, then the ways are cut into it.
for (let x = 0; x <= wide * cell; x++) {
  for (let z = 0; z <= long * cell; z++) {
    if (settings.floor) world.set(min.x + x, min.y, min.z + z, settings.floor);
    for (let y = bottom; y <= max.y; y++) world.set(min.x + x, y, min.z + z, settings.wall);
  }
}

const seen = new Set(['0,0']);
const path = [[0, 0]];
const open = (a, b) => {
  const at = (i) => [min.x + 1 + i[0] * cell, min.z + 1 + i[1] * cell];
  const [p, q] = [at(a), at(b)];
  clear(Math.min(p[0], q[0]), Math.min(p[1], q[1]), Math.max(p[0], q[0]) + settings.way - 1, Math.max(p[1], q[1]) + settings.way - 1);
};
open([0, 0], [0, 0]);
while (path.length > 0) {
  const here = path.at(-1);
  const next = [[1, 0], [-1, 0], [0, 1], [0, -1]]
    .map(([dx, dz]) => [here[0] + dx, here[1] + dz])
    .filter(([x, z]) => x >= 0 && z >= 0 && x < wide && z < long && !seen.has(`${x},${z}`));
  if (next.length === 0) {
    path.pop();
    continue;
  }
  const to = next[Math.floor(Math.random() * next.length)];
  seen.add(to.join());
  open(here, to);
  path.push(to);
}

// The way in and the way out, at opposite corners.
clear(min.x + 1, min.z, min.x + settings.way, min.z);
const end = [min.x + 1 + (wide - 1) * cell, min.z + long * cell];
clear(end[0], end[1], end[0] + settings.way - 1, end[1]);
print(`A maze of ${wide} x ${long}`);
