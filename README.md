# Lootr for Horizon

An unofficial native Rust port of Lootr's personal structure loot for Horizon's Minecraft 26.3 build. Each player gets their own copy of a converted container's loot, and a world restart preserves what each player left behind. [Lootr upstream](https://github.com/LootrMinecraft/Lootr)

## Install and play

Download the `.hmod` from Releases, add it to a Horizon instance, and build its native mods. Use Horizon revision `0b14f8acfd97fa2c750e42795249dcc981178ca4` and mod API 0.2. Multiplayer clients and servers need the same mod and Horizon build. Back up an existing world before enabling the mod because converted containers use this mod's block and block-entity IDs. [Horizon mod guide](https://playhorizon.dev/docs/make-a-mod) · [Pinned SDK inputs](reference/horizon-sdk/README.md)

Open an untouched, unlocked single chest, trapped chest, or barrel with a pending loot table. It converts at that position on first use. Each player rolls the same table separately when they first open that container. Click an item to move its stack to your inventory. Right-click takes one item. When a personal inventory is empty, reopening it stays empty. Items cannot be deposited into the loot menu. Breaking a converted block drops the ordinary empty container and destroys its unclaimed loot.

Ordinary storage and containers whose loot has already generated keep their vanilla behavior. Double and waterlogged chests, brushable blocks, shulker boxes and chest vehicles are outside this release. The Java mod's commands, configuration, decay, refresh, custom inventories, redstone behavior, integrations and save migration are also outside this release. Horizon rolls the active data-pack loot table through its host API, which uses the world's random stream and does not expose the original container seed or the opener's luck for this call.

## Build locally

Install Rust through rustup and Python 3.12 or newer. Run the commands from the repository root. The bootstrap verifies the included SDK archive against the original SDK index.

```sh
python tools/sdk.py
cargo fmt -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo install --locked --debug --git https://github.com/Cha0sCollective/Horizon --rev 0b14f8acfd97fa2c750e42795249dcc981178ca4 cargo-horizon-mod
python tools/package.py
```

The package command writes `dist/lootr-0.1.0.hmod` and its SHA-256. Pass `--cli PATH` to use an existing build of the pinned CLI. The script validates the actual archive and checks the extracted source for native and WebAssembly builds. [License and notices](NOTICE.md)
