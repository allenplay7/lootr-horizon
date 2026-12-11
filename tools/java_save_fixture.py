"""Write a disposable GameTest world using pinned upstream Java Lootr binaries."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
from zipfile import ZipFile
from uuid import UUID

from sdk import ROOT


LAUNCHER = "fabric-server.jar"
GAME = "server.jar"
LOOTR = "lootr-fabric-1.21.1-1.11.38.127.jar"
GAMETEST = "fabric-gametest-api-v1-2.0.5+1bb677a619.jar"
OFFLINE_NAMES = ("LootrFixtureA", "LootrFixtureB")
OPENER_NAMES = ("LootrHistory", "LootrVisual")
FIXTURE_DIMENSIONS = {"overworld": "minecraft:overworld", "nether": "minecraft:the_nether",
                      "end": "minecraft:the_end"}
INPUTS = {
    LAUNCHER: "305d89e545878953a425e998fd02712531f4694a5cff3651bd37d6d76a4f84b7",
    GAME: "e3bc55693e93cda0188f2e60aea28113fc647c5e85a15fa3d1b347349231b4bb",
    LOOTR: "2b33fa73a28c14f0983459c165e8c7b491cd1d798c947b967207f66194fb531d",
    GAMETEST: "416d7155c27c907ed14a7a44795c7313ec8b28194517b67e26af7859a40f9fd2",
    "cloth-config-15.0.140-fabric.jar": "33894e95da3af59014b39d126586d5241e07ea39f8618763e30dab637405f95f",
    "fabric-api-0.116.18+1.21.1.jar": "1cb46442dda6d3be9979a2619610eb1c1f6641cd7ed7cb3eec058589ce9eed46",
}


def offline_uuid(name):
    if not (1 <= len(name) <= 16 and all(32 < ord(c) < 127 for c in name)):
        raise ValueError("Fixture profile must be a Horizon login name (1–16 printable ASCII characters)")
    # Matches Horizon's UUID.nameUUIDFromBytes("OfflinePlayer:" + name).
    return UUID(bytes=hashlib.md5(f"OfflinePlayer:{name}".encode(),
                                 usedforsecurity=False).digest(), version=3)


def default_owners():
    return tuple(map(offline_uuid, OFFLINE_NAMES))


def opener_controls(owners):
    controls = {name: offline_uuid(name) for name in OPENER_NAMES}
    if len(set(controls.values())) != 2 or set(controls.values()).intersection(owners):
        raise ValueError("The fixture's history and visual profiles must be distinct from the saved owners")
    return controls


def provision(inputs, root):
    for name, expected in INPUTS.items():
        with (inputs / name).open("rb") as artifact:
            if hashlib.file_digest(artifact, "sha256").hexdigest() != expected:
                raise SystemExit(f"Java fixture checksum mismatch: {name}")
    root.mkdir()
    (root / "mods").mkdir()
    server = root / ".fabric/server"
    server.mkdir(parents=True)
    shutil.copyfile(inputs / GAME, server / "1.21.1-server.jar")
    shutil.copyfile(inputs / LAUNCHER, root / LAUNCHER)
    for name in INPUTS.keys() - {GAME, LAUNCHER}:
        shutil.copyfile(inputs / name, root / "mods" / name)


def fixture_receipt(output, expected_dimension):
    positions = re.findall(r"^LOOTR_FIXTURE_POS=(-?\d+,-?\d+,-?\d+)$", output, re.MULTILINE)
    domains = re.findall(r"^LOOTR_FIXTURE_DIMENSION=([a-z_:]+)$", output, re.MULTILINE)
    if len(positions) != 1 or domains != [FIXTURE_DIMENSIONS[expected_dimension]]:
        raise ValueError("Java fixture did not identify the expected position and dimension")
    return positions[0], domains[0]


def generate(inputs, root, owners, with_timers=False, container="chest", table="simple_dungeon",
             *, dimension="overworld", with_unclaimed_entity=False, with_filled_map=False,
             with_treasure_map=False, with_reference_inventory=False, with_armor_trims=False,
             with_loaded_crossbow=False, with_multishot_crossbow=False, with_lodestone_compass=False,
             with_packed_shulker=False, with_signed_book=False,
             with_patterned_banner=False, with_firework_rocket=False, with_firework_star=False,
             with_patterned_shield=False, with_dyed_shulker=False, with_dyed_leather=False, with_throwable_potions=False, with_drink_and_arrows=False):
    historic, visual = opener_controls(owners).values()
    provision(inputs, root)
    fixtures = ROOT / "tools/save-preflight/fixtures"
    java = ["java", "-Xmx2G"]
    # Initialize the local Fabric cache without opening a world. Fabric resolves
    # its bootstrap dependencies if this is the first run in this directory.
    subprocess.run([*java, "-jar", LAUNCHER, "--initSettings", "nogui"],
                   cwd=root, check=True, timeout=240)
    remapped = list((root / ".fabric/remappedJars").glob("*/server-intermediary.jar"))
    if len(remapped) != 1:
        raise SystemExit("Expected one remapped Java 1.21.1 Fabric server")
    libraries = sorted((root / "libraries").rglob("*.jar"))
    classpath = os.pathsep.join(map(str, [*remapped, root / "mods" / GAMETEST,
                                         root / "mods" / LOOTR, *libraries]))
    classes = root / "classes"
    classes.mkdir()
    subprocess.run([*java, "-m", "jdk.compiler/com.sun.tools.javac.Main", "-proc:none",
                    "-cp", classpath, "-d", str(classes), str(fixtures / "JavaLootrFixture.java")],
                   cwd=root, check=True, timeout=60)
    with ZipFile(root / "mods/lootr-migration-fixture.jar", "x") as bundle:
        bundle.write(fixtures / "fixture.fabric.mod.json", "fabric.mod.json")
        for clazz in classes.rglob("*.class"):
            bundle.write(clazz, clazz.relative_to(classes))
    world = root / "lootr-generated"
    result = subprocess.run(
        [*java, "-Dfabric-api.gametest=true", f"-Dlootr.fixture.empty={owners[0]}",
         f"-Dlootr.fixture.stocked={owners[1]}", f"-Dlootr.fixture.timers={str(with_timers).lower()}",
         f"-Dlootr.fixture.historic={historic}", f"-Dlootr.fixture.visual={visual}",
         f"-Dlootr.fixture.container={container}",
         f"-Dlootr.fixture.table={table}", f"-Dlootr.fixture.dimension={dimension}",
         f"-Dlootr.fixture.filled_map={str(with_filled_map).lower()}",
         f"-Dlootr.fixture.treasure_map={str(with_treasure_map).lower()}",
         f"-Dlootr.fixture.unclaimed_entity={str(with_unclaimed_entity).lower()}",
         f"-Dlootr.fixture.reference_inventory={str(with_reference_inventory).lower()}",
         f"-Dlootr.fixture.armor_trims={str(with_armor_trims).lower()}",
         f"-Dlootr.fixture.loaded_crossbow={str(with_loaded_crossbow).lower()}",
         f"-Dlootr.fixture.multishot_crossbow={str(with_multishot_crossbow).lower()}",
         f"-Dlootr.fixture.lodestone_compass={str(with_lodestone_compass).lower()}",
         f"-Dlootr.fixture.packed_shulker={str(with_packed_shulker).lower()}",
         f"-Dlootr.fixture.dyed_shulker={str(with_dyed_shulker).lower()}",
         f"-Dlootr.fixture.dyed_leather={str(with_dyed_leather).lower()}",
         f"-Dlootr.fixture.throwable_potions={str(with_throwable_potions).lower()}",
         f"-Dlootr.fixture.drink_and_arrows={str(with_drink_and_arrows).lower()}",
         f"-Dlootr.fixture.signed_book={str(with_signed_book).lower()}",
         f"-Dlootr.fixture.patterned_banner={str(with_patterned_banner).lower()}",
         f"-Dlootr.fixture.firework_star={str(with_firework_star).lower()}",
         f"-Dlootr.fixture.firework_rocket={str(with_firework_rocket).lower()}",
         f"-Dlootr.fixture.patterned_shield={str(with_patterned_shield).lower()}",
         "-jar", LAUNCHER, "--world", world.name, "nogui"],
        cwd=root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        encoding="utf-8", errors="replace", timeout=180,
    )
    try:
        position, domain = fixture_receipt(result.stdout, dimension)
        if result.returncode or not (world / "level.dat").is_file():
            raise ValueError("Java fixture did not finish and save")
    except ValueError as err:
        print(result.stdout)
        raise SystemExit("Java Lootr GameTest did not generate the expected stopped fixture") from err
    print(f"Java Lootr 1.11.38.127 generated and stopped the fixture at {position} in {domain}", flush=True)
    return world, position
