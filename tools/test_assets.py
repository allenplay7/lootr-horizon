"""Check the resource links used by the packaged Lootr block models."""

import json
from pathlib import Path
import struct
import unittest
import zipfile


ROOT = Path(__file__).resolve().parents[1]


class BlockAssetTests(unittest.TestCase):
    def test_separate_pack_matches_the_bundled_treasurework_assets(self):
        source_root = ROOT / "assets/lootr"
        textures = source_root / "textures/block/horizon_treasure"
        models = source_root / "models/block"
        holders = ("barrel", "chest", "shulker", "trapped_chest")
        appearances = ("claimed", "unclaimed")
        faces = ("back", "bottom", "front", "left", "right", "top")
        expected = {"README.md", "pack.mcmeta", "pack.png"}
        texture_paths = [textures / f"{holder}_{appearance}_{face}.png"
                         for holder in holders for appearance in appearances for face in faces]
        model_paths = [models / f"lootr_{holder}{suffix}.json"
                       for holder in holders for suffix in ("", "_claimed", "_unclaimed")]
        pack = ROOT / "resourcepacks/Lootr-Treasurework-Horizon-26.3.zip"
        with zipfile.ZipFile(pack) as archive:
            names = archive.namelist()
            self.assertEqual(len(names), len({name.casefold() for name in names}))
            for path in texture_paths + model_paths:
                name = path.relative_to(ROOT).as_posix()
                expected.add(name)
                with self.subTest(asset=name):
                    self.assertEqual(archive.read(name), path.read_bytes())
            self.assertEqual(set(names), expected)
            fmt = json.loads(archive.read("pack.mcmeta"))["pack"]
            self.assertEqual(fmt["min_format"], [97, 1])
            self.assertEqual(fmt["max_format"], [97, 1])
        for path in texture_paths:
            with self.subTest(texture=path.name):
                head = path.read_bytes()[:24]
                self.assertEqual(head[:16], b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
                self.assertEqual(struct.unpack(">II", head[16:24]), (16, 16))
        for holder in holders:
            default = json.loads((models / f"lootr_{holder}.json").read_text())
            self.assertEqual(default, {"parent": f"lootr:block/lootr_{holder}_unclaimed"})

    def test_each_public_barrel_open_variant_keeps_facing_and_inherits_the_custom_model(self):
        assets = ROOT / "assets/lootr"
        variants = json.loads((assets / "blockstates/lootr_barrel.json").read_text())["variants"]
        facings = ("up", "down", "north", "south", "east", "west")
        self.assertEqual(set(variants), {f"facing={facing},open={opened}"
                                        for facing in facings for opened in ("false", "true")})
        for facing in facings:
            closed = variants[f"facing={facing},open=false"].copy()
            opened = variants[f"facing={facing},open=true"].copy()
            self.assertEqual(closed.pop("model"), "lootr:block/lootr_barrel")
            self.assertEqual(opened.pop("model"), "lootr:block/lootr_barrel_open")
            self.assertEqual(closed, opened, facing)
        opened = json.loads((assets / "models/block/lootr_barrel_open.json").read_text())
        self.assertEqual(opened, {"parent": "lootr:block/lootr_barrel",
                                  "textures": {"front": "minecraft:block/barrel_top_open"}})

    def test_blockstates_models_and_textures_resolve_with_exact_case(self):
        files = {path.relative_to(ROOT / "assets").as_posix(): path
                 for path in (ROOT / "assets").rglob("*") if path.is_file()}
        self.assertEqual(len(files), len({name.casefold() for name in files}),
                         "Resource names must remain distinct on Windows")

        def local_resource(identifier, kind, suffix):
            namespace, separator, name = identifier.partition(":")
            if not separator:
                namespace, name = "minecraft", namespace
            if namespace == "minecraft":
                return None
            self.assertEqual(namespace, "lootr", identifier)
            relative = f"{namespace}/{kind}/{name}{suffix}"
            self.assertIn(relative, files, identifier)
            return relative

        def model(identifier, visiting=()):
            path = local_resource(identifier, "models", ".json")
            if path is None:
                return {}, []
            self.assertNotIn(path, visiting, "Model parent cycle")
            content = json.loads(files[path].read_text(encoding="utf-8"))
            textures, elements = model(content["parent"], (*visiting, path)) if "parent" in content else ({}, [])
            textures = {**textures, **content.get("textures", {})}
            return textures, content.get("elements", elements)

        models = [path for name, path in files.items() if name.startswith("lootr/models/")]
        self.assertTrue(models)
        for path in models:
            identifier = "lootr:" + path.relative_to(ROOT / "assets/lootr/models").with_suffix("").as_posix()
            with self.subTest(model=identifier):
                textures, elements = model(identifier)
                for value in textures.values():
                    if not value.startswith("#"):
                        local_resource(value, "textures", ".png")
                for element in elements:
                    for face in element["faces"].values():
                        texture = face["texture"]
                        seen = set()
                        while texture.startswith("#"):
                            self.assertNotIn(texture, seen, "Texture alias cycle")
                            seen.add(texture)
                            self.assertIn(texture[1:], textures)
                            texture = textures[texture[1:]]
                        local_resource(texture, "textures", ".png")

        for path in (ROOT / "assets/lootr/blockstates").glob("*.json"):
            content = json.loads(path.read_text(encoding="utf-8"))
            for variant in content["variants"].values():
                for value in variant if isinstance(variant, list) else [variant]:
                    with self.subTest(blockstate=path.name, model=value["model"]):
                        model(value["model"])


if __name__ == "__main__":
    unittest.main()
