"""Check the resource links used by the packaged Lootr block models."""

import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[1]


class BlockAssetTests(unittest.TestCase):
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
