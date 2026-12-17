# Contributing to Cubit

Thank you for helping. Cubit writes into people's worlds, so every change is held to one rule first: it must never damage a world. Bug reports, worlds that Cubit reads wrongly, and pull requests are all welcome.

## Reporting a problem

Open an issue with the bug report form. The most useful reports name:

- Cubit's version (the status bar of the library shows it; click it for the About window),
- the world's edition and game version,
- what you did, what you expected and what happened,
- the log file, which the About window shows and opens (`%APPDATA%\Cubit\logs\cubit.log`).

If a world reads or saves wrongly, say so before anything else, and keep a copy of the world as it was: Cubit's backups are in `%LOCALAPPDATA%\Cubit\backups`.

## Building and testing

The [README](README.md#building) describes building the core and the app. Before a pull request:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace          # in debug, as CI runs it
cd app
npm run typecheck
npm test
```

Changes to how worlds are read or written come with a test in the crate and, where the game decides what is right, a gate in `tools/gate` that has the game's own server judge the result. Changes to the app come with a check in `app/scripts` that drives the built app; checks work on copies of worlds named by `CUBIT_SAVES` and never on the real saves folder.

Never test on a world you care about: copy it first.

## Licence

Cubit's app and command line are licensed under the GNU General Public License, version 3 or later; the format crates (`cubit-nbt`, `cubit-anvil`, `cubit-chunk` and the others the [README](README.md#layout) lists) under MIT or Apache-2.0. By contributing you agree that your contribution is licensed the same way as the part of Cubit it changes.

A new dependency must be under a licence the GPL can take; `node tools/notices/make-notices.mjs` refuses to write the release's notices otherwise.
