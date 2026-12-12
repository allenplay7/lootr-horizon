# Read-only preflight for Java Lootr worlds

This tool checks a **stopped copy** of a Java Minecraft 1.21.1 world against the
Lootr save layout at upstream revision `fef3d548482ce08ba43fa9acaeaac71bc842e9ed`.
It never edits either input save, loads a world, or generates loot. The
default invocation is read-only. Explicit modes can write a new staging
bundle, a directory of replacement regions, or a new disposable fixture save.
Keep the original untouched. Do not open the Java source in Horizon
as a migration test.

From this repository with the pinned Rust toolchain and Python 3.12:

```powershell
python tools/sdk.py
cargo run --locked --manifest-path tools/save-preflight/Cargo.toml -- "C:\Path\To\Stopped Java World Copy"
```

The final argument is the folder containing `level.dat`, the Anvil `region`
directory, and `data/lootr` if Lootr has saved any data. The report shows
dimension, position, table,
signed seed, proposed Horizon block state, and aggregate claim, empty-claim,
and stack counts. It also reports any matched refresh and decay timers as
remaining ticks from `level.dat`'s Overworld `Time` (not `DayTime`). A value of
zero means the timer is already due. The report does not print player UUIDs or
inventory contents.

- `MATCH` means the Java saved-data record agrees with the block entity at
  its saved location on type, Lootr UUID, loot table, and seed, and the
  section palette selects the same kind of Lootr block at that exact
  position. A private inventory with no remaining stacks still counts as
  an existing claim.
- The saved claim wrapper and container metadata must match the pinned Java
  format. Unrecognized fields at either level are refused. Optional legacy
  type markers must agree with the modern block kind. The audit checks the
  shape of the visual opener list, display-name field, and opened flag
  without displaying their contents. Visual openers are not first-open
  history, and the verified block entity remains the source of a custom title.
- The owner record itself must use upstream Lootr's `uuid` and `chest`
  fields only. An extension beside those fields is refused before any
  staging or overlay write. The report does not print the field or its value.
- `BLOCKED` means the input is missing, malformed, already has a Horizon
  Lootr payload, or uses an unsupported format. Do not discard such a
  container or re-create its loot from the table.
- Exit 0 means at least one metadata match and no detected refusal in the
  inspected records. Exit 1 means no matches or a refusal, including
  unreadable region records, unmatched Lootr block entities, malformed timer
  buckets, populated legacy timer files, and active timers without a
  matched container. Cleared `-1` entries are ignored. Exit 2 means an
  invalid invocation or unreadable/unsupported world. None of these exits
  writes a world or certifies that every block or entity was inspected.

Use the original Java filename casing for timer buckets and legacy timer
files. A case alias such as `ticking/refresh/f0.DAT` or
`lootr-refreshdata.dat` can be active on Windows and must not be treated as
an absent timer. Preflight refuses those paths, as well as unrecognized
`Lootr-*.dat` metadata, instead of exporting without them. The exact
deprecated `Lootr-AdvancementData.dat` file is still reported as other
metadata and is not converted.

The timer audit also refuses fields outside the pinned Java timer envelope,
bucket data, or deadline row. It does not silently copy only the recognized
deadline when the rest of its saved record has unknown semantics. The
report names the refused record layer without printing the field or value.

## Stage a small fixture for the future writer

Use this only on a stopped disposable world with Java team loot known to be
disabled. The saved keys do not distinguish individual player UUIDs from
team-derived UUIDs and are not verified against Horizon identities.

```powershell
cargo run --locked --manifest-path tools/save-preflight/Cargo.toml -- --stage-player-claims "C:\Path\To\Stopped Java World Copy" "C:\Path\To\Private Fixtures\test.lootr-stage"
```

The tool runs both directions of the audit before it writes anything. It
refuses an existing output or an output inside the source world. The new
binary NBT bundle contains **private claim items and owner keys**. Keep it
in a private directory and do not attach it to an issue or put it in a
game save. It has no importer. The CLI report remains redacted.

Each staged record contains the verified source UUID, dimension, position
and proposed block state, along with a Horizon-shaped `lootr:personal_loot`
block-entity payload. Depleted claims remain empty saved compounds rather
than being dropped. Table IDs and signed seeds are preserved, and timer
values remain offsets until a writer can rebase them on destination time.
Java's saved actual opener UUIDs are retained as first-open history, even
when a refresh removed their private inventories. The advancement-enabled
Horizon candidate treats these players as already counted, without creating
an empty claim or preventing a normal new roll. Java's separate visual
openers are not proof of an actual open. Malformed or duplicate actual
opener records block export. As with claim UUIDs, this does not resolve
team identities into individual accounts.

Staging accepts supported plain items from the 1.21.1 `simple_dungeon`,
`abandoned_mineshaft`, `desert_pyramid`, `buried_treasure`,
`shipwreck_supply`, `shipwreck_map`, `underwater_ruin_big`, `underwater_ruin_small`,
`village/village_weaponsmith`, `village/village_fisher`, `village/village_snowy_house`,
`village/village_shepherd`,
`village/village_mason`, `village/village_butcher`,
`pillager_outpost`, `nether_bridge`,
`stronghold_library`, `stronghold_corridor`, `trial_chambers/entrance`,
`trial_chambers/corridor`, `trial_chambers/intersection`,
`trial_chambers/intersection_barrel`, and the checked
`woodland_mansion`, `ancient_city`, `end_city_treasure`, `jungle_temple`, `ruined_portal`,
`bastion_other`, `bastion_treasure`, and `bastion_hoglin_stable`
subsets, the standard Water Breathing potion from
buried treasure, single-effect shipwreck stew, standard enchanted books, plain emeralds
and diamonds, and iron and diamond pickaxes with optional damage and vanilla
enchantments. Item-specific stack limits must agree with the Java 1.21.1 and
26.3 defaults. Out-of-range
counts, unsupported custom block payloads, other items, and unsupported component
patches are refused even if the read-only audit can count them. Any refusal
blocks the entire output. For a standard enchanted book, the tool verifies
built-in enchantment IDs and level limits, converts Java's nested `levels`
map to the 26.3 format, and preserves a hidden enchantment tooltip through
the 26.3 tooltip component. It refuses other book components,
custom enchantments, or out-of-range levels. For iron and diamond pickaxes
it keeps damage below each tool’s durability (250 and 1561), checks
enchantment IDs and levels against the two vanilla registries, and preserves
hidden applied enchantments separately from a book's stored enchantments. It refuses fortune with silk touch and additional
pickaxe components such as repair cost. The trial corridor stone tools keep in-range damage only. Its iron axe can also keep
one compatible built-in loot enchantment, including whether its enchantment tooltip was hidden.
The buried treasure fixture carries one vanilla Water Breathing potion.
Drinkable, splash and lingering bottles and tipped arrows preserve the
46 explicitly shared vanilla potion IDs. Unknown IDs, custom colors or
effects and unsupported stack patches still refuse the entire export.
The Ancient City subset adds plain amethyst shards, candles, Disc Fragment
5, echo shards, leads, sculk, catalysts, sensors, soul torches, and the
Silence and Ward templates. It preserves the standard Strong Regeneration
potion with a count of one and no custom effects. The fixture also checks
a real Swift Sneak III book and its hidden stored-enchantment tooltip.
Diamond hoes and diamond leggings keep in-range damage, the compatible
built-in loot enchantments for each item, and their applied-enchantment
tooltip visibility. The two vanilla registries agree on the 1,561 and
495 durability limits. Fortune with Silk Touch, multiple protection
variants on leggings, unsupported enchantments or levels, repair cost,
and arbitrary component patches are refused rather than stripped.
Swift Sneak on leggings is outside the verified loot set, even though
the separate Swift Sneak book is supported. Custom potion contents and
a multi-potion stack still refuse the whole export.

The End City subset preserves the built-in loot enchantments, their
tooltip visibility and in-range wear on iron and diamond swords,
pickaxes, shovels and all four armor pieces. The allowed levels and
compatible item groups are shared by both vanilla registries. Mutually
exclusive damage, protection, mining, and boot movement enchantments
are refused rather than silently changed. Plain Spire smithing templates
and horse armor keep their original IDs and counts. An existing trim on
the supported iron, diamond, golden, or chainmail armor preserves its material and pattern when
both are named vanilla IDs shared by Java 1.21.1 and the pinned Horizon
26.3 host. Trim and enchantment tooltip visibility are preserved separately.
Custom or inline trim definitions, later materials such as Resin, trims on
other gear, and otherwise unsupported patches still block the whole copy.
This does not apply a new trim or migrate a resource pack.

Shipwreck stew must contain exactly one of the six vanilla supply-table
effects with a duration the table can roll. Non-instant effects keep their
20-tick steps, saturation keeps its original 7–10 ticks, and an omitted
duration retains the vanilla 160-tick default where applicable. Unknown
effects, extra effect fields, and stacks of stew still refuse the export.
Leather armor may carry ordinary wear, a 24-bit RGB dye and one compatible
vanilla `on_random_loot` enchantment at a valid level. The exporter preserves
the dye and enchantment tooltip settings independently. It refuses broken
or stacked armor, malformed dyes, multiple enchantments, trims and
unsupported patches instead of discarding them. Undamaged fishing rods
can likewise preserve one compatible vanilla
`on_random_loot` enchantment with its tooltip visibility. Unknown or
multiple enchantments and other custom rod components are refused.

A goat horn may be plain or carry exactly one explicit built-in instrument
reference. All eight vanilla 1.21.1 horn IDs are also present in 26.3.
The tool preserves the reference instead of substituting the default
Ponder. It refuses inline instruments, custom references, component
removals, and other unsupported components. A crossbow may carry damage
below 465 and one compatible built-in Bastion loot enchantment. Its level
and tooltip visibility are preserved. The loaded variant accepts one
plain arrow without Multishot, or the vanilla Survival Multishot volley of
one plain arrow followed by two copies marked as not recoverable in
Survival. The exporter refuses a different count or order, missing or
unrecognized pickup markers, other ammunition, and other nested item
patches. Horns and crossbows must have a count of one.

Inert staging still refuses filled maps because it does not bind world data.
The region overlay described below supports one map per stack. A plain
filled map may have only a real map ID and an optional literal name.
The standard 1.21.1 buried-treasure map may additionally have its exact
translated item name and one vanilla Red X. The overlay preserves the map
ID and marker and binds them to the original zoom-1 Overworld pixels and
allocator. It converts the item to `minecraft:buried_treasure_map`, whose
built-in name replaces the legacy translation. Other exploration maps,
custom decorations or styled names, banner or frame markers, and unsupported
map fields still refuse the entire export. They are not reduced to blank
maps or dropped from a claim.

Supported stacks can also keep a plain anvil name in the Java
`minecraft:custom_name` component. The same literal-only validation as the
container title applies. Styled or translated names and unknown components
still block the whole export instead of being stripped.
The offline item test checks the allowed plain items and visible and hidden
books and both pickaxe types against the pinned DataFixer, including renamed
books, pickaxes, and stackable items. A diamond pickaxe
with Sharpness is a negative control. The DataFixer translates its fields,
but the migration still refuses it. The 26.3-only Bounce disc is not part of the Java 1.21.1 allowlist.

A Java container's plain literal `CustomName` can be kept as the Horizon
private-menu title. The Java field must be a valid JSON string or an object
with only one string `text` field. Translation keys, styling, extra
components, duplicate fields, nontext values, control characters and
names over 256 UTF-16 units are refused. For the container title, the upgraded copy must still
carry the same literal title. An absent, changed or unsupported title
does not silently fall back, and the diagnostic report never prints the
title value.

## Build replacement regions for a controlled fixture

The experimental overlay writer accepts the stopped disposable Java source
and a **separate copy of that same fixture** upgraded offline to the pinned
Horizon 26.3 DataVersion 5023. It does not perform the offline upgrade.
The destination must still have the original Lootr block entities with
their Java UUID, table and seed, plus explicit upgraded block-state
properties. The world generator seed, which is separate from the Lootr seed,
must match the Java world's signed seed in `level.dat`. The structure
generation switch must match too. The pinned Horizon DataFixer renames
`generate_features` to `generate_structures` when moving the settings to
`data/minecraft/world_gen_settings.dat`. The writer refuses a same-seed
destination with a different switch or a malformed saved switch. Its Java `data/lootr`
files must also match the source byte for byte,
including their relative paths. A world played after copying can have
different private claims or timers even though the blocks still look the
same. The writer refuses that copy. Do not play the destination before
building or applying the overlay. If an upgrade removes the Java holder,
leaves an ambiguous state, or only changes the version number, stop. The
writer will not guess from coordinates or overwrite a vanilla container.

```powershell
cargo run --locked --manifest-path tools/save-preflight/Cargo.toml -- --build-region-overlay "C:\Fixtures\JavaWorld" "C:\Fixtures\OfflineUpgrade" "C:\Fixtures\NewOverlay"
```

This regenerates the narrow staged records directly from the original
fixture instead of trusting an edited staging file. It revalidates the
destination holder and state and builds only copies of touched Anvil
regions in a new directory outside all saves. The copied region bytes are
both the input to chunk decoding and the source of the base fingerprint.
Likewise, the destination clock and its fingerprint come from the same
`level.dat` bytes. Before publishing the manifest, the writer rechecks
the touched input regions, `level.dat`, the upgraded generator file, and both Java Lootr sidecar trees
and refuses if they changed.

For supported filled maps it also verifies the referenced 128×128 pixel data,
map centers, scale and supported flags against both stopped inputs. It
requires the same allocation counter in both, covering every referenced
ID. It does not allocate IDs or remap a map onto another world's pixels.
Missing files, changed pixels, malformed data, marks beyond the supported
shape, or more than 64 distinct referenced IDs refuse the entire overlay.

This check does not replace stopping the worlds. Output preserves
Horizon 26.3's `dimensions/minecraft/<dimension>/region` layout, not
Java 1.21.1's region paths. Supported targets are
single chests, trapped chests, barrels, and shulkers. On a verified
barrel, the writer removes the Java-only `open` property from that
cell and keeps its facing. It can expand a shared palette without
rewriting any neighboring block states. The destination's
stopped `Time` gives each remaining timer its new absolute deadline.
An already-overlaid target, a wrong UUID or state, a non-full chunk, an
unsupported region, or an existing output is a refusal. Each touched
destination chunk must also have no additional Lootr block entities or
occupied Lootr palette cells outside the verified targets. That includes a
previously converted neighbor and a Lootr block state missing its entity.
The check also reads retained terrain in the upgraded base. Extra Lootr
block entities, already-ported claims, and orphaned Lootr blocks in
unselected chunks or regions block the export, including terrain from
other dimensions. It also checks the upgraded entity regions and any
legacy inline entity lists that Horizon can load from terrain. An
unsupported Lootr entity, including a passenger of an ordinary entity,
refuses the overlay. Ordinary entities stay in place. This is not proof
that arbitrary destinations match the source. Use the offline upgrade
of the same stopped fixture.

The overlay is not an installable save. It contains private claims. To check
an unchanged stopped base without copying anything:

```powershell
cargo run --locked --manifest-path tools/save-preflight/Cargo.toml -- --verify-overlay-base "C:\Fixtures\FreshStoppedClone" "C:\Fixtures\NewOverlay"
```

The read-only check compares SHA-256 fingerprints of the clone's `level.dat`,
upgraded generator file, Java Lootr sidecar tree, each affected original
region, and each replacement region against `OVERLAY.txt`. It refuses incomplete manifests, extra or
missing overlay files, and regions that already contain the replacement.
This fingerprint-only command does not rescan retained terrain or entities.
It is not a signature or a live save lock. Rebuild older overlays with a
v1 or missing manifest. Version 3 also binds the referenced Horizon map files
and allocation counter, when present. Version 4 additionally binds the exact
26.3 generator file. Versions 2 and 3 remain readable for fingerprint checks
using the fields they recorded, but must be rebuilt before materialization.
Materialization checks the copied generator and map data before exposing a
usable `level.dat`. A shared seed is not proof the worlds were copied from
the same save. Use a stopped offline upgrade of the original fixture.

For a **live disposable fixture only**, materialize the overlay and the same
stopped upgrade in one new directory. Do not point this command at a real save.

```powershell
cargo run --locked --manifest-path tools/save-preflight/Cargo.toml -- --materialize-fixture "C:\Fixtures\OfflineUpgrade" "C:\Fixtures\NewOverlay" "C:\Fixtures\DisposableHorizonWorld"
```

This runs the fingerprint check, then writes independent files into a new
directory outside both inputs. It copies vanilla and other unrelated files,
uses only the verified region replacements, and omits the old Java
`data/lootr` files, the `level.dat_old` fallback, and `session.lock` from the
disposable result. The root level and lock names are reserved
case-insensitively so an alias copied from Linux cannot become an active
backup or lock on Windows. It checks the actual copied retained terrain
again, including unselected slots in listed regions, so an unexpected holder
in a region that was added after overlay publication cannot become a second
container. It also checks the copied entity regions and legacy inline
lists, including lists retained by older overlays. An unreadable retained
region also refuses publication. For each replaced region, the materializer
checks that original sectors and timestamps are unchanged and only existing
chunk slots point to appended replacements. In each patched chunk, it
compares ordinary block entities and all other terrain and metadata to the
stopped base. Only converted Lootr holder records and their known barrel
palette normalization may differ. A matching manifest hash alone does not
validate those changes. It checks the copied level and
replacements again, then publishes `level.dat` last so an interrupted
copy has no level to open.
The audit, fingerprint check and materializer refuse case variants of
`data/lootr` and names with trailing periods or spaces that could resolve
to it on Windows. A second, aliased directory beside the genuine sidecars
cannot be copied into the disposable world.
Neither input is written or deleted. An existing output, a mismatched base,
or an already-patched base is refused. Keep all inputs stopped throughout.
Stage, overlay and materialized-world outputs must also be outside any
other world directory. A world with only `level.dat_old` still counts
because Horizon lists it as recoverable.
Install the pinned Lootr package before opening the generated world. Compare
the owners' inventories, normal storage, timers, and restart behavior.
If the required offline upgrade cannot preserve the source holders,
the actual migration path remains blocked.

## Scope and remaining migration work

Supported diagnostic inputs are modern `newType` Java chest, trapped chest,
barrel, and shulker records with 27 slots, in the three vanilla dimensions.
The tool checks DataVersion 3955 on the world and relevant records and
checks the Lootr key/bucket layout. A Minecraft DataVersion does not
uniquely identify an installed Lootr release. The command follows claim
files to their recorded locations, then walks saved Anvil chunks in the
Overworld, Nether and End looking for Lootr block entity records without a
verified match at their exact location. An unclaimed block with no file
is reported for review, not assumed empty, since an orphaned or copied
block can look similar. The three vanilla dimensions' separate entity regions
are checked too. A saved Lootr minecart or item frame refuses the whole
export even if it has no claim file or is a passenger of another entity.
Ordinary vanilla entities do not block the audit. The entity report counts
unsupported holders without printing their saved data. Preflight also walks
Java's nested `dimensions/<namespace>/<path>/region` and `entities` directories.
Any Lootr block entity or entity in a custom dimension blocks the whole export,
even without a sidecar or if it shares coordinates and UUID with a verified
Overworld chest. Ordinary custom-dimension storage is not itself a refusal.
This is an audit, not permission to migrate custom-dimension claims. Linked
custom-dimension directories are refused. In every audited dimension, packed
section cells that contain a Lootr block must also have a Lootr block entity
at that exact position. A used Lootr state without a matching record blocks
both exports, while an unused palette entry does not place a block and does
not cause refusal. Preflight prints the first orphaned position in an affected
chunk, without printing claim IDs or items. Inline
gzip, zlib, and uncompressed chunks are supported. A different chunk version,
external chunk, unsupported compression, or broken sector map blocks the
audit instead of letting it silently skip that region. The command does not
classify team-owned UUIDs or establish that the destination can load
every component or table. Block-state planning
preserves facing and chest waterlogging. It refuses joined chest halves
and leaves out the Java barrel's transient `open` value. On candidates
with a public barrel-open animation, the installed host uses the closed
default until a live viewer opens it. No block changes are applied by the
preflight.

Java can leave a zero-byte entity region behind when no entities were saved
there. Preflight treats that file as empty, but refuses nonempty files with
an incomplete header or invalid chunk records.

The fixture writer does not resolve the proposed state or items in a live
registry. Full Java item upgrades, unsupported containers and owner keys,
and verification outside the bounded fixtures remain outstanding.
[#4](https://github.com/allenplay7/lootr-horizon/issues/4) tracks general
migration.

## Disposable verification fixture

The automated Rust test generates compressed Java-layout NBT and a small
Anvil region, with two owners, a depleted claim, a damaged item, a negative
seed, coordinates in a negative chunk, a future refresh, and an overdue
decay. Additional tests check Java's padded palette packing, refusal of
ordinary block states under stale Lootr records, invalid or unmatched
timers, and a copied UUID in a separate dimension. Additional cases
cover missing claim files, already-ported blocks, overlapping sectors,
and unsupported chunks. The overlay fixture rereads the replacement
region, checks due and future deadlines, and verifies both input
worlds, the adjacent vanilla chest, and unrelated region bytes are
unchanged. A barrel fixture also checks a two-owner region round-trip
and covers growth from 16 to 17 palette entries without changing a
neighbor that originally shared the target's state. These are
synthetic saves, not a world exported by an actual Java game.

To also run the **pinned Horizon source DataFixer** on a generated fixture,
point the harness at a clean checkout of the Horizon revision in `tools/sdk.py`.
The harness builds a temporary executable with the host's locked dependencies.
It does not accept a save as input. The test checks a copied Java 3955 world
after it is fixed to 5023, then builds the overlay and verifies an empty claim,
a separate owner's damaged item, and an unchanged neighboring vanilla block.
The original fixture and the upgraded region both remain unchanged by the
overlay writer.

```powershell
python tools/check_pinned_upgrade.py "C:\Path\To\Pinned Horizon Source"
```

The offline executable reports whether Horizon's resource tables were
available. Set `HORIZON_RESOURCES` to the pinned prepared resources directory,
including `datafix-tables.json`, to repeat with Horizon's exported tables.
These offline tests do not resolve all item types or load a world in the host.

Current `main` defaults to the December Horizon revision
`11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`. To repeat a historical November
result, explicitly pass `--horizon-revision 0b14f8acfd97fa2c750e42795249dcc981178ca4`
and use the matching clean checkout and prepared resources. The selector
chooses the exact DataFixer and its locked dependencies. It does not retarget
the migration tool's source SDK. The export records the selected revision
and is not proof of compatibility with another host.

### Reproduce with an upstream Java save

The opt-in GameTest generates a world with the published Java Lootr Fabric
`1.11.38.127` build on Minecraft Java 1.21.1. This is a compatibility sample,
not a build of the reference source revision `1.11.38.128` documented above.
It uses Lootr's private-inventory API to create a depleted claim and a
second claim with a damaged Efficiency IV pickaxe, a full 16-bucket stack,
and an Efficiency III book. Both enchantment tooltips are hidden. An ordinary
chest beside it holds two iron ingots. Java and Lootr write the save normally and stop before the
Horizon DataFixer copies and upgrades it. The Rust test checks the signed
seed, the exact private stacks, unchanged vanilla storage, and byte-for-byte
preservation of both overlay inputs. It does not simulate real players
opening menus or load the result into Horizon.

Use a Java 21 JDK and a folder containing just these six fixture JARs.
The harness checks their SHA-256 values before loading them. The Fabric
bootstrap may fetch its loader dependencies on first use.

| File | Source |
| --- | --- |
| `server.jar` | [Minecraft Java 1.21.1 server](https://piston-data.mojang.com/v1/objects/59353fb40c36d304f2035d51e7d6e6baa98dc05c/server.jar) |
| `fabric-server.jar` | [Fabric loader 0.17.0 installer 1.1.0 launcher](https://meta.fabricmc.net/v2/versions/loader/1.21.1/0.17.0/1.1.0/server/jar), saved under this filename |
| `lootr-fabric-1.21.1-1.11.38.127.jar` | [Published Lootr mod](https://modrinth.com/mod/lootr/version/nar56EsW) |
| `cloth-config-15.0.140-fabric.jar` | [Cloth Config API](https://modrinth.com/mod/cloth-config/version/HpMb5wGb) |
| `fabric-api-0.116.18+1.21.1.jar` | [Fabric API Maven artifact](https://maven.fabricmc.net/net/fabricmc/fabric-api/fabric-api/0.116.18%2B1.21.1/fabric-api-0.116.18%2B1.21.1.jar) |
| `fabric-gametest-api-v1-2.0.5+1bb677a619.jar` | [Fabric GameTest API Maven artifact](https://maven.fabricmc.net/net/fabricmc/fabric-api/fabric-gametest-api-v1/2.0.5%2B1bb677a619/fabric-gametest-api-v1-2.0.5%2B1bb677a619.jar) |

```powershell
python tools/check_pinned_upgrade.py "C:\Path\To\Pinned Horizon Source" --java-fixture-inputs "C:\Fixtures\Java Fixture Jars"
```

The harness takes binaries and pinned source, not a save. It cleans up the
generated world and its copies when it exits unless asked to retain the
checked Horizon copy.

The default GameTest writes a single Lootr chest. Run it again with
`--fixture-container trapped-chest`, `--fixture-container barrel`, or
`--fixture-container shulker` to exercise each of the other supported holders
with the same two claims and neighboring vanilla chest. Each invocation
generates one disposable world. The Rust check confirms that facing survives
the upgrade, that the trapped chest stays waterlogged and single, and that the
barrel keeps its facing without the Java-only `open` property. It also checks
that the neighboring vanilla chest's state and contents are unchanged.

Add `--fixture-table abandoned_mineshaft` to save a mineshaft table ID and
eight more plain stacks through Java Lootr's inventory API. That case checks
the source registry's default stack limits, and the overlay must preserve the
following exact stacks in addition to the default three. The destination
registry agrees on these limits. This tests saved items, not randomly rolled
mineshaft loot or minecart conversion. This fixture also writes the plain
Java title `Supply cache — Δ` through the real Lootr block entity. The
overlay must preserve it exactly, including both non-ASCII characters.

| Slot | Item | Count |
| --- | --- | --- |
| 10 | Activator rail | 64 |
| 11 | Detector rail | 64 |
| 12 | Glow berries | 64 |
| 13 | Iron pickaxe named “Rail survey — Δ”, at damage 249 with Efficiency II and its enchantment tooltip hidden | 1 |
| 14 | Lapis lazuli | 64 |
| 15 | Powered rail | 64 |
| 16 | Rail | 64 |
| 17 | Torch | 64 |

Use `--fixture-table desert_pyramid` to check the Dune armor trim smithing
template, sand, and spider eye. Java Lootr saves 64 of each in slots 10–12
of the stocked owner's inventory. The overlay must preserve those exact
slots, the independent empty claim, the signed seed, and the two ingots
in the ordinary chest. The fixture uses Java's private inventory API
and checks the source stack limits. It does not generate a pyramid or
test live loot rolls. Unsupported component patches and over-limit
counts still refuse the entire export.

Use `--fixture-table village/village_weaponsmith` for the supported plain
weaponsmith stacks. The GameTest uses Java Lootr's private inventory API
to save apples in slot 10, the four undamaged iron armor pieces in slots
11–14 (boots, chestplate, helmet, leggings), oak saplings in slot 15,
and obsidian in slot 16. Each armor stack contains one item. The other
stacks contain 64 each. Apply the two-player withdrawal and restart
checks below to all seven slots. The fixture does not generate a village
or test loot rolls. Iron armor with supported wear and enchantments uses
the same rules as the End City subset. Other armor components are refused.

Use `--fixture-table pillager_outpost --fixture-container barrel` to save
arrows, a plain crossbow, dark oak logs, experience bottles, a plain goat
horn, a Sentry armor trim smithing template, and tripwire hooks in slots
10–16 (in that order). Slot 24 contains a second horn made using Java's
vanilla instrument registry, explicitly set to Seek. Each horn and the
crossbow contain one item. Each other slot contains 64. The offline
check compares the exact slots, counts, and Seek reference. This does
not generate an outpost or play a horn.

Use `--fixture-dimension nether --fixture-table nether_bridge` for the
Nether fortress table. The Java fixture saves one plain flint and steel,
one undamaged golden chestplate and one undamaged golden sword in slots
10–12. Slots 13 and 14 hold 64 Nether wart and 64 Rib armor trim
smithing templates. The harness checks both owner claims and the
adjacent ordinary chest in the Nether. It does not generate a fortress
or test loot rolls. The golden sword and chestplate use the same verified
wear, enchantment and supported trim rules as ruined portal loot.
Flint-and-steel component patches still refuse the export.

Use `--fixture-table stronghold_library` to check books, paper, empty maps,
ordinary compasses, and Eye armor trim smithing templates in slots 10–14
respectively, with 64 in each slot. Empty maps do not bind or allocate world
map data. Use `--fixture-table stronghold_corridor --fixture-container trapped-chest`
to check 16 ender pearls in slot 10 and 64 Eye templates in slot 11.
The Java fixture checks the registry's stack limits. The offline overlay
checks both owners, the exact slot counts, the signed seed, and the ordinary
chest. This saves a sample through Java Lootr rather than generating a
stronghold or rolling its tables. A map ID on an empty map and stored
enchantments on a plain book remain unsupported.

Add `--fixture-lodestone-compass --fixture-container barrel` to the
Overworld stronghold-library command to seed a single bound compass.
Java writes the tracker and a separate vanilla lodestone in the same
saved chunk. The exporter accepts a single tracked compass with a
canonical integer position in a vanilla dimension. It preserves the
exact reference without creating or rebinding a lodestone. Custom
dimensions, targetless or untracked components, and stacks of multiple
bound compasses remain outside this verified profile.

Open the disposable copy with both owners, withdraw the compass only
as the stocked player, and restart. Verify the original lodestone and
target survive. Then remove only that lodestone. The carried compass
should lose its target and keep its item count. Restart again and check
that the compass stays unbound, neither private claim pays again, and
the separate ordinary chest still holds both iron ingots.

#### Check a packed shulker box

Add `--fixture-packed-shulker --fixture-container barrel` to the
stronghold-library fixture command. The stocked claim includes one
undyed vanilla shulker box with 13 emeralds in slot 0, 16 ender pearls
in slot 8, and one apple in slot 26. The exporter preserves the exact
slots and counts for supported plain item types. It refuses nested
containers, item patches inside the box, unresolved IDs, invalid counts,
and repeated or out-of-range slots.

Withdraw the box only as its stocked owner and restart. Before placing
it, verify the other player cannot take either the box or its contents
from the original Lootr claim. Place the saved item on a clear floor.
One item must leave the owner's inventory and become an ordinary
shulker block with the same three loaded slots. Open that ordinary box
as the other player, take its contents once, and reopen it with both
players. After a full restart, the shared box and both original Lootr
claims must remain empty, and the neighboring ordinary chest must
still hold both iron ingots.

#### Check a standard drink and tipped arrows

Use `--fixture-table stronghold_corridor --fixture-container barrel --fixture-drink-and-arrows`.
Java Lootr writes one extended Water Breathing potion in slot 17 and
three extended Weakness arrows in slot 18. All four potion item forms use
the same 46 named vanilla potion IDs. Bottles are limited to one item per
stack and tipped arrows to 64. Custom effects, colors, potion names and
duration overrides still refuse export.

Withdraw the stocked claim and restart. In Survival, drinking the potion
should grant the full extended effect and return one glass bottle. Use an
ordinary bow to hit the second fixture player with one of the Weakness
arrows. Verify the shorter arrow effect on the recipient, two arrows
remaining with the original potion ID, and no refill or other changes to
either private claim or the neighboring ordinary chest after restart.

#### Check standard throwable potions

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-throwable-potions`.
Java Lootr saves one extended Splash Potion of Weakness in slot 17 and one
Lingering Potion of Slow Falling in slot 18. Both preserve their item form
and exact named vanilla potion from the 46 shared Java 1.21.1 and pinned
Horizon 26.3 registrations. Each item must be a single bottle. Custom
effects, custom potion colors or names, altered duration scales and
unrecognized IDs refuse export. Drinkable potions and tipped arrows use
the same named-potion profile.

Only the stocked owner should be able to withdraw either potion. Restart
and throw the splash potion at a clear floor in Survival with the other
player nearby. It should consume one bottle and affect both players. Move
the other player away before throwing the lingering potion. Its cloud
should apply Slow Falling to the player within range only. After restart,
check the active effects, both empty claims, no second bottle or drops, and
the unchanged neighboring vanilla chest.

#### Check dyed and worn leather armor

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-dyed-leather`.
Java Lootr saves one leather chestplate in the stocked owner's slot 19
with RGB `#336699`, damage 37, and Protection II. Both the dye and
enchantment tooltips are hidden. The pinned upgrade converts the dye to an
RGB integer and retains both independent visibility flags.

Withdraw the chestplate only with its stocked owner, restart, and equip it
normally in Survival. Apply the same controlled eight-point hit to both
players and verify that only the player wearing the dyed chestplate gets
armor and enchantment protection. After restart, check for one equipped
chestplate with the expected wear, original dye and tooltip settings, no
payout from either spent claim, and an unchanged ordinary chest.

#### Check a dyed packed shulker box

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-dyed-shulker`
for the separate dyed fixture. Java Lootr writes a light blue box in slot 20
with the same three sparse contents. The exporter preserves the exact
item ID and contents for all 16 named vanilla dyes and the undyed box,
with the same one-item limit and leaf-only inventory rules.

After withdrawing the box as the stocked owner and restarting, place it
in Survival. The block should stay light blue, and the other player
should be able to withdraw the now-shared contents exactly once. Restart
before mining the empty box and check that it returns exactly one empty
light blue box. After a final restart, neither private claim should refill
and the adjacent ordinary chest should still hold its two iron ingots.

#### Check a plain signed book

Add `--fixture-signed-book --fixture-container barrel` to the
stronghold-library fixture. It saves an already-resolved signed book
with a title, author, copy generation and two plain pages, including
Unicode, quotes and a line break. The exporter upgrades raw literal
page text without changing those values. It refuses styled or dynamic
pages, filtered variants, malformed metadata and unresolved books
instead of flattening or resolving them.

Only the stocked owner should be able to withdraw the book. Restart,
then place it on an empty vanilla lectern in Survival. The item should
leave the owner's inventory once. The other player should be able to
open the lectern and go to page two. Restart again and verify the same
book, page number and exhausted private claims. The neighboring
ordinary chest should still hold both iron ingots.

#### Check a decorated shield

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-patterned-shield`.
The Java Lootr fixture saves one shield with wear 37, a blue base and three
ordered vanilla banner layers in the stocked owner's slot 21. The exporter
keeps unmodified or dyed shields, with ordinary wear below 336 and at most
six verified vanilla layers. Patterns require a known base dye. Stacked
shields, custom layers, unsupported enchantments and unverified patches
refuse export.

After only the stocked owner withdraws the shield, restart the disposable
world and raise it while facing a controlled frontal hit in Survival.
Compare health with the unshielded control and check the shield took normal
vanilla wear while the base dye and layers remained unchanged. Restart again
and confirm that only one shield exists in the owner's inventory, neither
claim refills, and the adjacent vanilla chest still holds two iron ingots.

#### Check ordinary Trial Chambers entrance loot

Use the pinned Java Lootr fixture inputs and export to a new directory.
Java Lootr writes one trial key, five sticks, one undamaged wooden axe, eight
honeycomb and ten arrows in the stocked owner's claim. The second owner has
an exhausted claim. The three added item types are supported only as plain
stacks. This does not migrate trial spawners, vaults or their unlock state.

```sh
HORIZON_RESOURCES=/path/to/prepared/26.3 \
  python tools/check_pinned_upgrade.py /path/to/pinned/horizon/source \
    --java-fixture-inputs /path/to/checked/java/artifacts \
    --fixture-table trial_chambers/entrance --fixture-container barrel \
    --export-fixture /path/to/new/trial-entrance-export
```

Use [the pinned Linux runtime and package inputs](QA-LINUX.md) to check the
export in a disposable copy with two headless clients. For a Wasm package:

```sh
python tools/check_linux_java_migration.py \
  --fixture /path/to/trial-entrance-export \
  --runtime-dir /path/to/pinned-horizon-runtimes \
  --resources /path/to/prepared/26.3 \
  --rust-lib "$(rustc +1.99.1 --print target-libdir)" \
  --candidate /path/to/lootr-wasm.hmod
```

For a native-source package use `--native-sdk-dir` instead of
`--runtime-dir` and pass the native archive. The runner checks exact item
totals for each player after withdrawing and after reopening both spent
claims following a full host restart. It also checks the signed seed, two
iron ingots in the ordinary chest, and absence of loose items. This tests a
Java-generated save upgrade and offline multiplayer isolation, not Windows,
authenticated LAN, or Trial Chambers world generation in Horizon.

#### Check the Trial Chambers intersection chest

Use the same export and replay commands with
`--fixture-table trial_chambers/intersection --fixture-container chest`.
The actual Java Lootr chest contains each of the eight ordinary table
item types, including four separate cakes, plain diamond and emerald
blocks, and worn diamond tools. The chest and barrel use distinct tables.

The exporter checks cake's one-item limit and refuses unverified cake
block-state patches. The Linux replay verifies all four cakes remain
individual stacks and both worn tools keep their exact damage. The
migrated chest and neighboring vanilla chest stay separate single
containers through restart. No placement or eating check is implied.

#### Check Trial Chambers intersection barrel gear

Use the same export and replay commands with
`--fixture-table trial_chambers/intersection_barrel` and a new output directory.
The Java fixture writes each of the nine vanilla table items into the stocked
claim. It includes one Sharpness V diamond axe with 1,000 damage, a worn
diamond pickaxe, and worn golden axe and pickaxe. The normal compass has no
world reference. This is a controlled Java Lootr save, not a check that
Horizon generates or rolls the same structure.

The converter checks the diamond axe's one-item limit and damage below
1,561. It preserves compatible vanilla mining and damage enchantments, and
refuses unsupported levels, item patches or conflicting enchantments.
The Linux runner checks that the migrated axe has the exact saved damage
and enchantment before withdrawal, after withdrawal, and after reopening
both spent claims following a full restart. The second player, neighboring
ordinary chest and retained input are independent controls.

#### Check Woodland Mansion chainmail and the Vex template

Use the same export and replay commands with `--fixture-table woodland_mansion`.
The fixture saves one chainmail chestplate at 97 damage with Protection IV and
a named copper Vex trim, alongside a separate Vex smithing template and other
ordinary table items. The fixture applies the trim deliberately to check saved
gear. It does not imply that the mansion table generates pretrimmed armor.

Chainmail chestplates are unstackable. The migrator checks damage against the
vanilla durability of 240 and accepts only compatible vanilla chestplate
enchantments and known trim references. Overstacked items, invalid damage and
unknown or incompatible components still refuse the export. The Linux replay
checks the armor's exact properties, separate template, single private payout
and unchanged ordinary chest across restart.

#### Check ordinary village fisher loot

Use the same export and replay commands with `--fixture-table village/village_fisher`
and a new output directory. Java Lootr writes the seven types from the Java 1.21.1
vanilla table into the stocked owner's claim. The fixture uses three units for
the counted entries, one emerald, and three **separate** water buckets because
each bucket's maximum stack size is one.

Plain raw cod, raw salmon, empty barrel items, water buckets and wheat seeds
are portable. A barrel item with stored contents is not accepted, and neither
is an overstacked bucket. Empty barrel items are distinct from barrel block
entities, whose claims are migrated separately. The Linux replay checks exact
counts and the three individual bucket stacks, private claims, the adjacent
ordinary chest and no duplicate payout after restart. This verifies the saved
item payload, not village generation or fishing behavior.

#### Check snowy-village loot and beetroot soup

Use the same export and replay commands with
`--fixture-table village/village_snowy_house`. Java Lootr writes all ten ordinary
table items into the stocked owner's claim. One beetroot soup, a plain furnace,
blue ice, one snow block and seven snowballs exercise the added item types.
Soup has a stack limit of one, snowballs have a limit of 16, and furnace item
patches with block-entity data are refused rather than discarded.

After withdrawal, the stocked Survival client consumes the soup. The Linux
replay verifies the vanilla six food points and exactly one returned bowl,
then reopens both spent claims following a full restart. The bowl, remaining
private payout, neighboring ordinary chest and signed seed are checked again.

#### Check village shepherd wool and working shears

Use the same export and replay commands with
`--fixture-table village/village_shepherd`. Java Lootr saves the five wool
colors, an emerald, wheat, and one pair of shears. The fixture sets the
shears to 97 damage to check used gear. Shears stay unstackable and
must have damage below 238. The converter refuses enchantment or other
unverified patches on shears.

The stocked Survival client uses its migrated shears on an ordinary
pumpkin. The replay checks the carved block, one point of wear and four
vanilla pumpkin seeds. It then checks the saved pumpkin, wear and seed
count after restart and reopens both exhausted claims.

#### Check village mason and butcher loot

Use the same export and replay commands with `--fixture-table village/village_mason`
or `--fixture-table village/village_butcher`. Use a new output directory for
each. The mason fixture saves all eight table items, including the empty
flower pot, clay, stone, stone bricks, smooth stone and yellow dye. The
butcher fixture saves all six table items, including three each of raw
beef, mutton and porkchops. Each added plain item stacks up to 64.

The replays check that only the stocked owner receives the exact saved
items, that neither claim refills after restart, and that the ordinary
neighboring chest is unchanged. They verify saved item stacks, not flower
pot placement or cooking. Unknown food, block-state and block-entity
patches are refused rather than discarded.

#### Check Bastion treasure and hoglin-stable supplies in the Nether

Use the same export and replay commands with `--fixture-table bastion_treasure`
or `--fixture-table bastion_hoglin_stable`, plus
`--fixture-container barrel --fixture-dimension nether`. Use distinct output
directories. These controlled saves carry bounded samples of each vanilla
table. The treasure sample includes a netherite ingot, Snout and Netherite
Upgrade smithing templates, quartz and a Sharpness IV diamond sword with
125 damage. The stable sample includes crimson plants, glowstone, soul sand,
leather, both templates and an Efficiency IV golden axe.

The replay requires a Nether export for these profiles and checks both
clients actually reach the saved dimension. Only the stocked owner may
withdraw the exact items. The signed seed and nearby ordinary chest are
checked in the Nether, and neither claim pays out after restart. This does
not test natural Bastion generation, crafting or smithing.

#### Check a vanilla ominous bottle

The bounded Java 1.21.1 profile accepts ordinary ominous bottles with no
override (Bad Omen I) or the canonical integer amplifier 0 through 4.
The stack limit is 64. Non-integer and out-of-range values or unrelated
component patches fail closed. This does not migrate vaults or trial spawners.

Run the pinned offline DataFixer as above and capture its output:

```sh
HORIZON_RESOURCES=/path/to/prepared/26.3 \
  python tools/check_pinned_upgrade.py /path/to/pinned/horizon/source > ominous-datafix.log
```

It checks every vanilla amplifier against the pinned DataFixer, then reads
three level-IV bottles back from a private claim in a synthetic migrated
region. The separate [Linux gameplay fixture](QA-LINUX.md) can load that
exact recorded stack into a disposable claim in the pinned runtime. Use
`tools/check_linux_ominous_migration.py` with the normal candidate,
resources and Rust library arguments, either `--native-sdk-dir` or
`--runtime-dir`, and `--datafix-log ominous-datafix.log`. It checks the
staged stack across restart, allows only the stocked owner to withdraw it,
checks Survival drinking and the remaining count, and reopens both spent
claims after a full restart. The ordinary barrel and both inventories are
checked independently. This is a synthetic Java-to-Horizon migration plus
live item check, not a Java-generated trial vault fixture.

#### Check a crafted firework rocket

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-firework-rocket`.
Java Lootr saves two identical Flight 2 firework rockets in the stocked
owner's slot 22. The first star has two colors, a fade and a trail. The
second is a different shape and color with twinkle. Migration preserves the
duration, counts, and exact order of both stars and their colors. This
profile is limited to ordinary rocket stacks of up to 64, Flight 1–3,
named vanilla shapes and crafting-grid bounds for stars and colors. It
refuses custom patches and command-only rocket shapes or durations outside
the profile.

Open the migrated barrel as both fixture owners. After only the stocked
owner withdraws the rockets, restart and launch one from a clear vanilla
block in Survival. The launch should consume one rocket. Check the launched
entity's `FireworksItem` while it is in flight, and verify one rocket with
the original stars remains in the owner's saved inventory after a restart.
Neither private claim should pay again. The neighboring ordinary chest
should still hold both iron ingots.

#### Check a standalone firework star

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-firework-star`.
Upstream Java Lootr saves two identical stars in the stocked owner's slot 5.
The pinned DataFixer comparison checks exact counts, the star shape, ordered
red and green colors, the white fade color, and both trail and twinkle flags.
The exporter accepts up to 64 stars with one vanilla explosion component
within the same color and shape bounds as a rocket's stars. It refuses bare
stars, unknown components, non-vanilla shapes, and invalid color or flag
encodings instead of stripping them.

In a disposable exported world, withdraw the two stars with the stocked
owner and check the depleted owner gets none. Restart the host process and
open the barrel again as both owners. Verify that the stocked owner still
has exactly two stars with unchanged components, neither claim refills,
there are no dropped items, and the neighboring vanilla chest keeps its two
iron ingots. This checks saved items and migration, not firework crafting.

#### Check an ordinary patterned banner

Use `--fixture-table stronghold_library --fixture-container barrel --fixture-patterned-banner`.
Java Lootr saves one blue banner in the stocked owner's slot 23 with a white
middle stripe, red Guster, and blue middle stripe in that order. Migration
preserves the base dye, layer order and repeated patterns. The profile
accepts ordinary vanilla colored banners up to their 16-item stack limit
and up to six named vanilla layers. It refuses shields, special ominous
banner metadata, inline or custom patterns, unknown dyes and other
unverified components rather than dropping layers.

Open the migrated barrel as both fixture owners. Only the stocked owner
should receive the banner. Restart, then place it in Survival on a clear
floor away from the fixture chests. Exactly one item should leave the
inventory. Check for the three ordered layers with
`data get block <x> <y> <z> patterns`. After another restart, verify the
banner still has those layers, both claims stay exhausted, and the
neighboring ordinary chest still contains its two iron ingots.

Use `--fixture-table trial_chambers/corridor --fixture-container barrel` for the
ten corridor stacks. The stocked owner has a damage-124 iron axe with hidden
Sharpness IV, damage-88 and damage-109 stone tools, both 16-stack supplies
(ender pearls and bamboo hanging signs), and the remaining plain materials.
The pinned DataFixer check compares the converted tool components, and the
overlay fixture checks the two claims, signed seed, and ordinary chest.
In an installed disposable export, the depleted player must see none of these
items. Withdraw the tools with the stocked player and check their exact damage
and enchantment, then restart and check they are in that player's inventory
once, with empty private slots and the ordinary chest unchanged. This is
saved data from a corridor loot table, not a trial chamber generation or
vault loot fixture.

Use `--fixture-table trial_chambers/supply --fixture-container barrel` for the
separate trial supply sample. In addition to the default three saved stacks,
the stocked owner has eight Poison arrows and eight Slowness arrows in slots
11–12, one Regeneration potion and one Strength potion in slots 20–21, a
damage-77 stone pickaxe in slot 22, and one milk bucket in slot 23. The other
sample slots contain the ordinary arrows, food, and building supplies from
the Java table. The harness compares the exact stack types, counts and
components against the offline upgraded source and checks both owner claims,
the signed seed, and the ordinary chest. It does not test combat or vaults.

For installed checks, withdraw the supplies only with the stocked owner.
Verify the two arrow potion IDs remain separate, check the potion IDs and
pickaxe damage in that player's inventory, then stop and restart. Neither
owner should get the same claim again. An overstack, unknown potion or
custom effect, color or other unrecognized patch still refuses the export.
Do not split, reroll or flatten these saved stacks at migration time.

Use `--fixture-table buried_treasure` to write the newly supported plain
treasure stacks and the standard potion through the Lootr API. The fixture
checks the same signed seed, isolated stocked and depleted claims, unchanged
ordinary chest, and unchanged input saves. This checks saved data, not
generation of a buried treasure chest or drinking a potion on Horizon.

| Slot | Item | Count |
| --- | --- | --- |
| 10 | Cooked cod | 64 |
| 11 | Cooked salmon | 64 |
| 12 | Heart of the Sea | 64 |
| 13 | Plain iron sword | 1 |
| 14 | Plain leather chestplate | 1 |
| 15 | Standard Potion of Water Breathing | 1 |
| 16 | Prismarine crystals | 64 |
| 17 | TNT | 64 |

Use `--fixture-table shipwreck_supply --fixture-container barrel` to save
eight ordinary supply stacks, one suspicious stew, and four enchanted
leather pieces through upstream Java Lootr's inventory API. The stocked
claim has the following additional slots. The separate depleted claim,
signed seed, barrel facing and
ordinary chest's two iron ingots must also survive. This fixture does not
generate a shipwreck or migrate an exploration map.

| Slot | Item | Count |
| --- | --- | --- |
| 10 | Bamboo | 64 |
| 11 | Carrot | 64 |
| 12 | Coast armor trim smithing template | 64 |
| 13 | Moss block | 64 |
| 14 | Paper | 64 |
| 15 | Poisonous potato | 64 |
| 16 | Potato | 64 |
| 17 | Pumpkin | 64 |
| 18 | Suspicious stew with Poison for 240 ticks | 1 |
| 19 | Leather helmet with Aqua Affinity I | 1 |
| 20 | Leather chestplate with Thorns III and its enchantments hidden | 1 |
| 21 | Leather leggings with Projectile Protection IV | 1 |
| 22 | Leather boots with Feather Falling IV | 1 |

Use `--fixture-table underwater_ruin_big` or
`--fixture-table underwater_ruin_small` to write these extra stacks via
Java Lootr's private inventory API. This tests the saved table ID and item
components, not structure generation or fishing behavior.

| Slot | Large ruin | Small ruin |
| --- | --- | --- |
| 10 | 64 gold nuggets | One plain stone axe |
| 11 | One plain golden helmet | One plain golden helmet |
| 12 | One fishing rod with Luck of the Sea III, enchantment tooltip hidden | One fishing rod with Lure II, enchantment tooltip visible |

Add `--fixture-filled-map` to create one plain filled map with the Java
server's real map allocation and persistence API. Lootr stores it in slot
26 of the stocked owner's private claim. The fixture writes one known
test pixel and requires the pinned upgrade and overlay to keep its ID,
pixel data and last-allocated ID. The optional `filled_map_slot` manifest
field identifies the seeded slot. Use `--fixture-treasure-map` instead to include the Red X and translated
buried-treasure name that Java adds to a shipwreck or ocean-ruin map. The
Java fixture saves the decoration through the vanilla map API. The pinned
offline tests require both the new item ID and the original target and
pixels. This is not the Java `custom-map` operator job or a test of
structure location and generation.

Use `--fixture-table shipwreck_map --fixture-treasure-map` to check a
shipwreck map chest. It keeps its own signed loot-table seed, the ordinary
compass, empty map, clock, paper, feather, book and Coast trim stacks, and
the separate bound treasure map. The empty map does not allocate an ID or
depend on the world map store. Clock and feather accept the same literal
name handling as other plain stacks. Counts outside the vanilla stack
limit and arbitrary components, including a map ID attached to any of
the ordinary stacks, still refuse the export. The GameTest uses the real
Java Lootr save API and vanilla map API. It does not generate a shipwreck
or locate a buried-treasure structure.

### Generate an Ancient City claim fixture

Use `--fixture-table ancient_city --fixture-container barrel` with the
pinned Java GameTest and a new `--export-fixture` directory. This saves a
Lootr barrel using the real Ancient City loot-table ID and explicitly
seeds representative stacks in the stocked owner's private inventory.
It does not try to generate a city or claim that the items are one
random roll. Leave `--fixture-timers` off.

Use the two fixture owners to open the copied world on the pinned host.
Before either owner takes anything, the depleted claim must stay empty
and the stocked claim must retain all 17 stacks. Stop and restart.
Withdraw each owner's items, verify both exact inventories, then stop
and restart again. The stocked owner must retain the Strong Regeneration
potion and the hidden Swift Sneak III book exactly as exported. Their
diamond hoe keeps 241 damage and hidden Efficiency V and Fortune III.
Their diamond leggings keep visible Protection IV and Unbreaking III
with no added wear. Neither
owner should receive any new items, the neighboring vanilla chest must
keep both iron ingots, and the stopped input export must remain unchanged.

### Generate an End City claim fixture

Pass `--fixture-table end_city_treasure --fixture-container barrel
--fixture-dimension end` to the pinned Java GameTest with a new
`--export-fixture` directory. Java places a barrel with the real End City
loot-table ID in the End and saves the two owners' claims and a separate
vanilla chest. It deliberately seeds representative gear through the Lootr
save API, so this procedure does not reproduce generation of an End City
or a random loot roll.

Open the disposable copy with each owner, targeting the saved End
coordinates in `fixture.json`. Reload it and withdraw all 20 stocked
stacks, then restart and attempt withdrawal again. Verify the original
wear and enchantment levels of all 12 sword, shovel and armor stacks.
The six diamond stacks hide applied enchantments and the six iron stacks
show them. The depleted owner's inventory must stay empty, the other
owner must get each exported stack exactly once, and the neighboring
vanilla chest must still contain its two iron ingots. The source export
must not be opened or changed by either client.

#### Check trimmed armor in the same fixture

Add `--fixture-armor-trims` to the End City command. The pinned Java game
writes four real trim components with all four combinations of trim and
enchantment tooltip visibility. The fixture checks their exact components
after applying the overlay rather than merely checking the item IDs.

| Item | Material | Pattern | Hidden tooltip entries |
| --- | --- | --- | --- |
| Diamond helmet | Quartz | Spire | Enchantments |
| Diamond chestplate | Diamond | Ward | Enchantments and trim |
| Iron helmet | Gold | Coast | Trim |
| Iron chestplate | Emerald | Silence | None |

Repeat the two-player withdrawal and restart check above. The stacks in the
stocked player's saved inventory must retain those components and occur
exactly once. Both barrel claims must remain empty after the withdrawal.
This checks saved components, not client render parity or smithing.

#### Replay the End City fixture with two Linux clients

Generate the End-dimension barrel export above, with or without
`--fixture-armor-trims`. The headless check accepts only the generated
offline identities and verifies the actual dimension on both Survival
clients. For a pinned Wasm package, run:

```sh
python3 tools/check_linux_java_migration.py \
  --fixture /path/to/end-city-export --candidate /path/to/lootr-wasm.hmod \
  --runtime-dir /path/to/pinned-runtime --resources /path/to/prepared-resources \
  --rust-lib "$(rustc +1.99.1 --print target-libdir)"
```

For a native-source package, pass its archive to `--candidate` and use
`--native-sdk-dir /path/to/pinned-sdk` in place of `--runtime-dir`.
The driver copies the export into a disposable world. Both owners first
open without taking anything. After a full stop and restart only the
stocked owner can take the 20 stacks, and after another restart neither
owner can take any more. Each client must see exactly its own stacks in
the container menu before withdrawal. The check compares all twelve exact gear patches,
including the four trims and their independent tooltip flags when selected.
It also checks the signed seed, exact table ID, neighboring ordinary chest,
absence of loose items, and the stopped export's file hashes. The receipt
identifies the local archive and loading mode. This is not a Windows or
authenticated multiplayer result.

### Generate a Jungle Temple claim fixture

Use `--fixture-table jungle_temple --fixture-container chest` with the
pinned Java GameTest and a new `--export-fixture` directory. The fixture
writes a stocked and a depleted claim with the Java 1.21.1 Jungle Temple
table ID and signed seed. It includes two Wild armor trim smithing
templates, bamboo, metals, a saddle, and the three original horse armor
types. It does not generate a temple or reproduce a random roll. The
exporter refuses oversized or edited Wild templates and newer copper
horse armor in this Java 1.21.1 profile.

Run the [same two-client Linux replay](#replay-the-end-city-fixture-with-two-linux-clients)
with this export. The replay places hoppers below the migrated chest
and the neighboring ordinary chest, plus a hopper pointing into the
private chest from above. The ordinary hopper takes both iron ingots.
The private extraction hopper must stay empty and the insertion hopper
must retain its lapis marker. Only the stocked owner sees and takes the
14 saved stacks. After a full restart the ordinary chest is still
vanilla, the hoppers keep those exact contents, neither menu pays again,
and the stopped fixture remains untouched.

### Generate a ruined portal claim fixture

Pass `--fixture-table ruined_portal --fixture-container barrel
--fixture-dimension nether` to the pinned Java GameTest with a new
`--export-fixture` directory. It saves claims with the real ruined portal
table ID and signed seed through Java Lootr's inventory API. The fixture
does not generate a portal or reproduce random loot rolls.

The stocked owner has five golden tools (including the sword and axe),
four golden armor pieces, eight plain portal items, and three common
fixture stacks. The exporter keeps bounded damage, the compatible
vanilla enchantment IDs and levels, and hidden applied-enchantment
tooltips. It still refuses unknown patches, impossible counts, invalid
durability, incompatible enchantments, and unsupported trims. The
filled-map fixture cannot run alongside this fixture because both need
slot 26.

Use a new copy of the exported save to check both owners in Horizon.
Open the stocked and spent claims without withdrawing, then restart
and check both again. Withdraw every stocked stack once and restart
again. The stocked owner should receive exactly 20 stacks with their
original counts, wear, enchantments and visibility. The other inventory
stays empty. Neither owner should receive anything on the final reopen.
The separate ordinary chest must retain both iron ingots, and the stopped
input export must remain byte-identical.

This sequence passed on the pinned `11cd443` Horizon 26.3 Linux dedicated
host with the checked v0.4.5 Wasm package and two loopback clients. The
DataFixer converted the Java 1.21.1 save and the staged claims retained
the two distinct owners, the signed seed, all nine gear component
patches, and exact item counts. The stocked owner withdrew all 20 stacks
on the second launch. Neither owner got more on the third, and the
ordinary chest and all 31 stopped export files stayed unchanged. The
spent owner's inventory stayed empty and no loose items appeared. This
is a disposable fixture result, not a general migration guarantee.

### Generate a Bastion claim fixture

Pass `--fixture-table bastion_other --fixture-container barrel
--fixture-dimension nether` to the pinned Java GameTest with a new
`--export-fixture` directory. Upstream Java Lootr saves a stocked and a
spent claim beneath the real Bastion table ID. This seeds a representative
inventory and does not generate a Bastion or test random rolls.

The stocked claim has an uncharged crossbow at slot 10 with 173 damage
and hidden Piercing IV. The banner pattern and Pigstep in slots 14 and
15 each have a count of one. The other sample stacks contain 64 items,
including a Java chain stack at slot 21. Horizon's pinned DataFixer
renames `minecraft:chain` to `minecraft:iron_chain`. The export makes the
same change in the Lootr claim while preserving the slot and count. It
does not accept the new ID as if it came from Java 1.21.1.

Open the disposable copy with both owners, restart, and take all 16
stocked stacks. Restart again and try both claims. The stocked player
should have exactly one worn crossbow with the original enchantment and
tooltip, 64 iron chains, and the other saved stacks without duplication.
The spent owner should receive nothing, and the signed seed and neighboring
ordinary chest should remain unchanged.

#### Check a loaded crossbow

Add `--fixture-loaded-crossbow` to the Bastion command and choose a new
export directory. Java Lootr saves the same crossbow with a single loaded
plain arrow. Verify that only the stocked player receives it, the arrow
stays loaded through a full stop and restart, and the spent claim pays
nothing. On the disposable host, select the withdrawn crossbow and aim
at a clear backstop. One Survival shot must create exactly one arrow
entity, raise damage from 173 to 174, and remove the loaded ammunition.
After saving and restarting, the crossbow must still be discharged and
neither claim can provide a replacement stack.

#### Check Survival Multishot pickup

Use `--fixture-multishot-crossbow` instead of `--fixture-loaded-crossbow`
with a new Bastion fixture export. This writes Multishot I with one plain
arrow and two copies bearing vanilla's intangible marker. Fire from
Survival after withdrawing and restarting. The server must show exactly
three arrow entities, only one with pickup enabled for Survival. Attempt
to collect the two copies first, then collect the paid arrow. Only one
arrow should enter the player's inventory. Damage should go from 173 to
176. Restart again and verify the discharged crossbow, the one recovered
arrow, both exhausted claims, and the ordinary neighboring chest.

### Generate a Nether or End fixture

Add `--fixture-dimension nether` or `--fixture-dimension end` to the
Java GameTest command. Java places the Lootr container and the ordinary
chest in that dimension at negative-X, positive-Z coordinates, and writes
the two owner records through the same Lootr API. The harness checks the
dimension recorded by Java itself and the original `DIM-1/region` or
`DIM1/region` address before verifying the rewritten 26.3 region. Other
dimension files must remain intact. `--fixture-timers` works in these
variants because Horizon's pinned host uses the shared world game time
for every dimension. The filled-map and entity-refusal fixtures still
require the Overworld.

### Hand the checked fixture to two Horizon players

Use `--export-fixture` with a **new** directory to retain the checked
`test-world` and its `fixture.json` manifest. This is a third copy: it is not
the Java source, not the offline upgrade input, and has never been opened
in Horizon. The harness refuses to reuse an existing export directory.
The export omits the stale Java `level.dat_old`, its session lock, and the
old Java claim files under `data/lootr`. The checked region contains the
Horizon claims. The harness does not remove anything from either input.

### Replay a checked export on Flowberry Windows

Use the [Flowberry Windows fixture setup](QA-FLOWBERRY-WINDOWS.md) and a
generated export whose `fixture.json` names the pinned Horizon host, tested
loot table and offline identities. Pass the export directory, not a player
save or the raw Java source. The fixture opens a separate temporary copy
and verifies that the retained manifest and world files did not change.

```powershell
python tools/check_windows_gameplay.py --native --candidate $package --java-migration-fixture $export --resources $resources --output-dir $env:RUNNER_TEMP
```

Use the compiled WebAssembly archive and omit `--native` for a separate
Wasm replay. The Jungle Temple exports exercise both private menus and
ordinary versus private hoppers. The End City exports check the two
inventories and exact equipment stacks, including supported armor trims,
after a read-only open, withdrawal and full process restarts. This runs
with two offline loopback clients. It does not cover general save import
or authenticated LAN.

The [Flowberry verification](https://github.com/allenplay7/lootr-horizon/actions/runs/48936597536)
replays separate Jungle Temple and trimmed End City exports generated by
Minecraft Java 1.21.1 with Lootr Fabric 1.11.38.127, with both published
v0.4.6 package variants. The receipts report the installed package digest,
exact stocked inventory, and whether the retained export was unchanged.

```powershell
python tools/check_pinned_upgrade.py "C:\Path\To\Pinned Horizon Source" --java-fixture-inputs "C:\Fixtures\Java Fixture Jars" --export-fixture "C:\Fixtures\Lootr Migration LAN"
```

By default the two seeded claims use the offline UUIDs of `LootrFixtureA`
(depleted) and `LootrFixtureB` (pickaxe). These names only match when the
test server assigns offline identities. For an authenticated or LAN run,
append `--fixture-owners <depleted-uuid> <pickaxe-uuid>` with the two UUIDs
that the test host actually assigns. The GameTest writes those identities
through upstream Lootr; the exporter does not reassign claims after the
save. Use a local isolated test instance for offline play.

Use a fresh Horizon instance and install Lootr before importing a copy of
`test-world`. Match the host to `horizon_revision` from `fixture.json`.
For the November revision use the gameplay format in
[Lootr v0.4.3](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.3).
For the pinned December revision use the matching
[Lootr v0.4.6 prerelease](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.6).
Do not use the old native package on the December host. Start with refresh
and decay disabled. Read
`dimension`, `lootr_container`, `lootr_kind`, `loot_table`, `vanilla_chest`,
and the assigned owners from `fixture.json`. Bring both players to the
recorded dimension before teleporting nearby. In the Nether or End, use
a disposable creative profile to make a safe standing area without
changing the two fixture blocks, then run the withdrawal checks in
Survival. Older exports without a dimension field were Overworld
fixtures. The steps below use the default chest. For a different kind, repeat
the same menu and restart checks on a fresh export of that container. If
`loot_table` is `minecraft:chests/abandoned_mineshaft`, apply each stocked
inventory check to the eight extra slots above as well. Check the iron
pickaxe’s exact name, damage, Efficiency II and hidden enchantment tooltip both in
the private menu and in its owner’s inventory after withdrawal and restart.
Check the exact `Supply cache — Δ` menu title for both owners before and
after restarting, including when their private menus are empty.

1. Open the migrated chest as each owner. The depleted owner sees an empty
   menu. The other owner sees one diamond pickaxe with damage 37 and
   Efficiency IV in slot 7, 16 empty buckets in slot 8, and one Efficiency
   III book in slot 9. Both enchantment tooltips are hidden. Leave all the
   private stacks in place for the first restart. The ordinary chest is
   shared and contains two iron ingots in slot 3.
2. Save and restart. Reopen both menus with the same identities and check
   that the empty menu and the stocked menu remain separate. Move all private
   stacks into their owner's inventory and check that the other player's menu stays
   empty. Move one iron ingot as one player and verify that the other sees
   the remaining shared ingot.
3. Save and restart again. Both Lootr menus stay empty even after reopening.
   The stocked player's inventory has one diamond pickaxe, 16 buckets, and one
   enchanted book, plus the exact extra stacks for the chosen fixture table.
   The ordinary chest still contains its one remaining iron ingot.

For the shipwreck supply variant, check all four armor enchantments,
including the chestplate's hidden tooltip, before and after restarting.
After both players' private menus have been checked empty, have the
stocked owner equip each piece once and check that the owner has exactly
one of each and that none appears in the other player's inventory.
Check the exact stew component
`minecraft:suspicious_stew_effects` on the private slot before and after the
first restart, then in the stocked player's inventory after the second
restart. Its entry is `id:"minecraft:poison",duration:240`. After both private
menus have been checked empty, consume the stew once in Survival. It must
apply Poison only to the eater and leave exactly one bowl in their
inventory. The other player's inventory, the barrel's claims and the
ordinary chest must not change. Reopen as both players and count any loose
items to rule out a refill or spill.

For an ocean ruin variant, check that only the stocked owner sees the three
extra slots. Read the exact enchantment level and tooltip setting on the
private slot before and after the first restart and on the owner's
withdrawn rod after the second restart. Both players' menus must stay empty
after withdrawal and neither player should pick up an extra loose item or
rod. The other player must still see the same one remaining shared ingot
in the ordinary chest.

For a Nether fortress export, check that the stocked owner alone sees
the five extra slots before and after restart. After withdrawal and a
second restart, require exactly one of each piece of gear and exactly
64 of each stackable item in that player's inventory. Both claims
must stay empty on reopen, with no loose items or change to the
neighboring ordinary chest beyond the intentional shared withdrawal.

For a stronghold export, repeat the same withdrawal and restart checks for
each extra slot. The empty map must remain a `minecraft:map`, not a filled
map, and the compass must remain unbound. Do not use either item or throw a
pearl during the inventory-count check. The other owner must never see the
extra slots. Record counts before and after the second restart, and verify
that neither private claim refills and no loose item appears.

For a pillager outpost export, check that the stocked owner alone sees
slots 10–16 and 24. Confirm slot 14 has no instrument override and slot
24 has `minecraft:seek_goat_horn` before and after the first restart.
After withdrawal and the second restart, the stocked owner should have
exactly two horns, one plain crossbow, and the five specified 64-item
stacks. In Survival, play the two horns and confirm they produce the
default Ponder and the distinct Seek sound. Count loose items and
check that the depleted claim and ordinary chest remain unchanged.

For a filled-map export, also check slot 26 on the stocked owner's menu
before and after the first restart. The depleted owner must never see it. For the
treasure variant also check the built-in buried-treasure name and that the
whole Red X renders at the expected position before and after each restart.
Have the stocked owner take and hold the map, compare its ID and saved
pixels, and repeat after the second restart. Both private menus must stay
empty after withdrawal and no loose map should appear. In a separate
disposable copy, create one ordinary new map after the restart. Its ID
must differ and the migrated map must still show its original data.

The export and these expected results do not substitute for running those
checks on two installed Horizon clients.

### December Linux server verification of the barrel export

For the run on December 8, 2026, combine the December revision selector
with `--fixture-container barrel --fixture-table abandoned_mineshaft` and
`--export-fixture`. The exact Horizon DataFixer reported 3955 → 5023 with
prepared resource tables. The disposable world came from the published
Java Lootr 1.11.38.127 GameTest, not a handcrafted region or a real save.

The signed December Linux dedicated server and two real headless Horizon
clients loaded the same unpublished v0.4.4 WebAssembly package from
[draft #44](https://github.com/allenplay7/lootr-horizon/pull/44) at
`b2241e0aee48c8055cfe3e019aa447e054228d43`. Its SHA-256 was
`cf30a70d5b350e8e431ec590919439a1f95b3276ea6be7a1ab707aed66851dfe`.
The two offline client UUIDs matched the exported owners. Both opened the
migrated barrel before and after a real server restart on the same copy.
The barrel started closed, opened with viewers, and closed again on both
processes. Stopped region inspection found the empty claim and all 11
stocked slots unchanged, including the damage and hidden enchantments.
The signed seed, literal title, and adjacent ordinary chest with two
ingots were unchanged. Neither owner gained a pickaxe or buckets from
reopening, and no nearby loose item entities were saved.

This checks live registry decoding, two-owner separation at the server,
barrel state, and restart. The headless clients did not verify rendered
slots, tooltips, or private withdrawals. The Windows native run, full
withdrawal and second restart, and other world variants remain separate
checks.

The first-open history statistic below was checked only on the earlier
candidate that included that statistic. Current `main` instead awards
the per-type criterion when the owner's private menu opens. It does not
offer the older candidate's first-open statistic, so this is historical
evidence for the saved history flags, not a current statistics claim.

To repeat the historical statistic check with that earlier candidate,
create a separate untimed export. Its manifest names two controls. Java
Lootr recorded a prior open for `LootrHistory` and refreshed the claim
before saving. That profile should get a normal private roll without
first-open statistic credit. Java recorded `LootrVisual` only in the
visual-openers list, so the candidate should give that profile first-open
statistic credit once. Neither should get the other owner's stock. Repeat
on the same copy after fully restarting the host.

This server-side portion also passed on a separate untimed December
barrel export. Use `--fixture-container barrel` with
`--fixture-table abandoned_mineshaft` and omit `--fixture-timers` for
this variant. On the signed Linux host, both profiles generated different
seven-slot mineshaft rolls in their own records. Both records were
identical on the second boot after reopening. After each clean stop, the
players' `players/stats/<uuid>.json` files showed `lootr:looted_stat`
absent for `LootrHistory` and `1` for `LootrVisual` under
`stats.minecraft:custom`. Neither profile gained an inventory item on
open. The two originally migrated claims and the ordinary chest stayed
unchanged, and neither boot produced a nearby item entity. This checks
the first-open statistic and saved claims, not toasts or withdrawals.

Regenerate a history fixture if its manifest names `LootrFixtureHistory`
or `LootrFixtureVisual`. Those names exceed Horizon's 16-character login
limit. Renaming the old clients would produce the wrong offline UUIDs.

### Verify refusal of a real Java reference inventory

Run the pinned harness with `--fixture-reference-refusal` and no
`--export-fixture`:

```powershell
python tools/check_pinned_upgrade.py "C:\Fixtures\Pinned Horizon Source" --java-fixture-inputs "C:\Fixtures\Java Fixture Jars" --fixture-reference-refusal
```

The Java GameTest calls upstream's actual `custom-chest` implementation
against a stocked vanilla chest beside a supported table-backed Lootr
holder. The custom chest retains its two ingots as a **reference
template**, not as a pending table or a shared inventory. The test also
saves a spent owner's claim separately. Its sidecar still says
`newType: "lootr:chest"`, so the type ID alone cannot distinguish it from
a normal claim. Either reference marker is enough to refuse a mixed or
partial record. The pinned DataFixer must retain
that holder and the matched Java sidecar on a disposable clone. The Rust
audit diagnoses the reference type, without printing template contents,
and both staging and region-overlay generation refuse the whole mixed
export. Both inputs remain unchanged. There is nothing to install or
play in this negative case.

A complete custom-holder importer must represent the template separately
from saved owner records. Stripping the reference, importing it as shared
items, or substituting a loot table can delete the template or incorrectly
pay a spent owner. The live Java conversion commands are a separate path
tracked by [#17](https://github.com/allenplay7/lootr-horizon/issues/17).

### Verify refusal of a real unclaimed Lootr entity

Run the Java fixture command with `--fixture-entity-refusal` in place of
`--export-fixture`. The pinned Java Lootr mod saves a real Lootr chest minecart
alongside the normally migratable chest, without ever creating a minecart
claim. The expected result is one matched chest and one unsupported entity.
The harness checks that neither a staging bundle nor an overlay was written
and that the Java fixture is byte-for-byte unchanged. It then moves the saved
entity region and copies the saved block region into nested custom-dimension
locations in a scratch copy. Neither holder may bypass either export there.
The test uses actual Java-written Anvil bytes, without asserting that Horizon
can open or migrate that custom dimension. It also upgrades two temporary
copies of the Java data, one with just the ordinary chest minecart and one
with both minecarts. The ordinary cart and its two iron ingots are copied
unchanged. After replacing only the upgraded entity region with the mixed
copy, the original overlay checksums still match, but both the overlay
writer and fixture materializer refuse the retained Lootr cart. This
mode does not migrate minecarts or item frames, which remain tracked
in [#2](https://github.com/allenplay7/lootr-horizon/issues/2) and
[#13](https://github.com/allenplay7/lootr-horizon/issues/13).

In the normal migration test, the supported export is also used as a control
for missing block entities. In a separate scratch copy the test writes one
extra nested region containing the original Java chunk's packed states but
omits its block-entity list. The otherwise identical copy must refuse both
outputs even though the real Overworld claim still matches. The test checks
the exact orphaned location and that no input bytes changed.

The normal GameTest also checks a separate copy of the authentic two-owner
sidecar with one unsupported owner field added, then repeats with an
extension at the container’s claim metadata level instead. Both the Java
and upgraded copies carry identical sidecars, so the schema check must
refuse before either export. The unmodified fixture still migrates, and none
of the input copies is changed by either test.

### Optional upstream timer fixture

Add `--fixture-timers` to the GameTest command to have upstream Java Lootr
write a refresh 1,200 ticks in the future and a decay due at its current
Overworld game time. The default fixture still has no timers. The Rust check
reads the actual Java bucket files, confirms the records match the holder,
then checks the exact remaining refresh ticks and due decay against the
stopped Horizon clock. It still verifies both private inventories and the
ordinary chest. A timed export records `destination_game_time`, `refresh_at`
and `decay_at` in the `timers` field of `fixture.json`. These are absolute
ticks checked from the final materialized region and its `level.dat`, not
estimates from a live client. An untimed export has `timers: null`.

To check the deadlines in an installed host, start from two separate copies
of the **stopped** timed export, with the same two fixture identities. Set
the world-specific Lootr settings before either copy is opened. Use
`/time query gametime` and compare the refresh copy's
`/data get block <pos> lootr_refresh_at` with the recorded deadline before
any open. Do not schedule a replacement timer. Generate the Overworld
barrel fixture with the default `simple_dungeon` table and both test
identities. Copy [the deterministic timer data pack](../tests/fixtures/migrated-timer-pack)
into `datapacks` on each disposable Horizon copy. It replaces only the
fixture's table with one amethyst shard, distinct from the original
saved inventory. It is not part of the mod. Disable normal conversion
for both copies and keep the stocked vanilla control next to the barrel.

1. With `refresh_ticks = 12000` and `decay_ticks = 0`, record the migrated
   refresh deadline. Before it is due, the depleted claim stays empty
   and the other owner still sees their saved items. Close both menus,
   save, and stop the host before the deadline. Restart and verify the
   same absolute deadline and unmodified claims before it comes due.
   Wait for that deadline with the barrel loaded and both menus closed.
   Both old claims must be removed without paying either player or
   dropping a stack. Both owners can then take their own single amethyst
   shard. The other owner must not get a claim or any items when only the
   first owner takes theirs. Save and restart again, before the **new**
   deadline. Each spent claim remains empty and reopening cannot pay
   another shard. The signed seed and ordinary chest remain unchanged.
2. In the other copy, use `refresh_ticks = 0` and `decay_ticks = 12000`.
   Load the barrel's chunk without opening the barrel. The saved decay
   is already due, so the barrel should disappear without spilling
   either player's items. Save and restart. The barrel stays absent,
   both inventories stay empty, and the vanilla chest still contains
   its two iron ingots.

The Rust exporter also checks that an absolute deadline which would
overflow refuses the entire overlay without mutating or publishing any
regions. Record the actual host tick, both distinct owners' inventories,
and the state of the ordinary storage before and after restarting.

On the pinned Horizon 26.3 Linux host, the Java 1.21.1 barrel fixture
exported at game time 55 with refresh due at 1255 and decay already due
at 55. The two private records matched before the first stop and again
at tick 639 after restart. By tick 1258, with both menus closed, refresh
had removed both prior claims. One owner taking a shard left the other
claim absent until that owner opened it. Both players retained exactly
one shard and both spent records survived a second restart. In the
separate decay copy, the barrel was gone by the first inspection at
tick 348 and remained gone at tick 563 after restart. The neighboring
vanilla chest still held two ingots in both copies. No private loot
dropped and all 31 input export files stayed byte-identical. This
was a loopback two-client Wasm run, not Windows native validation.

### Remaining live validation

For live validation, create a fresh 1.21.1 world with upstream Lootr at the
reference revision. Open a table-backed Lootr chest with two distinct players,
deplete one claim and leave a distinguishable stack in the other, then
save and stop. Run the preflight against a separate closed copy and compare
the count summary, seed and remaining timer ticks to the original. Compute a
future deadline relative to the stopped world's Overworld game time, and
confirm that an overdue timer is reported as zero. Include an ordinary chest,
an unopened Lootr chest without a claim file and a custom
reference-inventory chest to exercise the scope boundaries.
After verifying that a stopped offline upgrade preserves those actual Java
holders, apply the region overlay only to its disposable clone. Check
both players' inventories, ordinary vanilla behavior, restart persistence
and no new item on reopening a depleted claim.
