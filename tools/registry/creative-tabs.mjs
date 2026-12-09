// Writes the blocks of the creative inventory's tabs, in the order the game
// shows them, for one game version, into
// crates/cubit-registry/data/<data version>.creative-tabs.txt.
//
//   node tools/registry/creative-tabs.mjs <version>...
//
// Which tab holds which item, and in what order, is decided by the game's
// code (CreativeModeTabs since 1.19.3, each item's tab before), not by any
// file or data report. So this runs that code: java/cubit/tools/CreativeTabs.java, compiled
// with a JDK, calls it by reflection on the version's client jar, with the
// libraries of the version's corpus server. Obfuscated versions (before
// 26.1) are called through Mojang's official client mappings, downloaded
// and checked against the version's manifest. Mappings exist from 1.14.4;
// 1.13.2 has none, so a world of 1.13 uses the 1.14.4 table.
//
// The version's client jar and corpus server must exist
// (tools/corpus/build.mjs). Since 1.19.3 every feature flag is on and the
// operator tab is included, so experimental and operator blocks have a tab.
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jarEntry, jdk, repo, runGameTool } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: creative-tabs.mjs <version>...');

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'creative-tabs');
try {
  for (const version of versions) {
    const { stdout, client } = await runGameTool(classes, version, 'CreativeTabs');

    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const lines = stdout.split(/\r?\n/).filter(Boolean);
    const tabs = lines.filter((l) => l.startsWith('tab ')).length;
    const blocks = lines.length - tabs;
    if (tabs < 5 || blocks < 400) throw new Error(`${version}: only ${tabs} tabs and ${blocks} blocks`);
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.creative-tabs.txt`);
    writeFileSync(
      out,
      [
        `# The creative inventory's tabs in ${version} (data version ${dataVersion}) and the blocks`,
        '# their items place, in the order the game shows them, as its own code',
        '# fills them: tools/registry/creative-tabs.mjs. "tab <id> <name>", then',
        '# one block id per line.',
        ...lines,
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${tabs} tabs, ${blocks} blocks -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
