// @name What the chests hold
// @about Counts the items in every chest, barrel and other container of the selection and lists them, the most first. Changes nothing.
// @setting places yesno no List the containers too

const items = new Map();
let containers = 0;

for (const { x, y, z } of selection) {
  if (world.is(x, y, z, 'air')) continue;
  const held = world.data(x, y, z)?.Items;
  if (!Array.isArray(held)) continue;
  containers++;
  let here = 0;
  for (const stack of held) {
    // Java and Bedrock, and older and newer versions, name these differently.
    const id = (stack.id ?? stack.Name ?? '').replace('minecraft:', '');
    const count = stack.count ?? stack.Count ?? 0;
    if (!id || !count) continue;
    items.set(id, (items.get(id) ?? 0) + count);
    here += count;
  }
  if (settings.places) print(`${world.name(x, y, z)} at ${x} ${y} ${z}: ${here} items`);
}

print(`${containers} ${containers === 1 ? 'container' : 'containers'}`);
for (const [id, count] of [...items].sort((a, b) => b[1] - a[1])) print(`${count} ${id}`);
