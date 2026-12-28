"""Offline Bundle manifest, footer and extracted-payload regression fixtures."""
import copy
import hashlib
import json
from pathlib import Path
import struct
import tempfile
import tomllib
import unittest

import build_bundle as pack


class BundleTests(unittest.TestCase):
    def setUp(self):
        self.expected = tomllib.loads((Path(__file__).parent / "bundle.toml").read_text())

    def test_exact_minimal_manifest(self):
        expected = self.expected
        self.assertEqual(expected["permission"], {
            "required": {"wayland": True, "network": True},
            "optional": {"documents": True, "document-folders": True, "device": {"dri": True}},
        })
        self.assertEqual(expected["entrypoint"], "usr/bin/conclave")
        self.assertEqual(expected["home_layout"], "xdg-v1")
        self.assertEqual(expected["document_recipient"], "profile-v2")
        observed = copy.deepcopy(expected)
        observed["permission"]["required"].update({"device": {}, "audio": False, "documents": False})
        pack.verify_manifest(observed, expected)
        for group, scope, grant in [
            ("required", "audio", True), ("required", "x11", True),
            ("optional", "documents-write", True), ("optional", "device", {"dri": True, "serial": True}),
        ]:
            bad = copy.deepcopy(observed)
            bad["permission"][group][scope] = grant
            with self.assertRaises(ValueError):
                pack.verify_manifest(bad, expected)
        for field, value in [("argv", ["--cli"]), ("environment", {"APP_SECRET": "bad"}),
                             ("managed_launch_actions", "permission-v1"), ("local_profile", "native-v1")]:
            bad = copy.deepcopy(observed)
            bad[field] = value
            with self.assertRaises(ValueError):
                pack.verify_manifest(bad, expected)

    def test_exact_footer_runtime_and_geometry(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            runtime = root / "runtime"
            runtime.write_bytes(b"synthetic-runtime")
            image = bytes(4096)
            encoded = json.dumps(self.expected).encode()
            # Pure synthetic footer fixture; never execute an ELF or claim
            # official CLI verification for these dummy bytes.
            def artifact(version=1, arch=62, filesystem=1, prefix=runtime.read_bytes(), declared=len(image)):
                data = prefix + image + encoded + struct.pack(
                    "<8sHHHHIQ4s", b"BUNDLE01", version, arch, filesystem, 0, len(encoded), declared, bytes(4))
                return data + hashlib.sha256(data).digest()
            package = root / "fixture.bundle"
            output = root / "image.erofs"
            package.write_bytes(artifact())
            manifest, internal = pack.extract_verified_image(package, runtime, output)
            self.assertEqual(manifest, self.expected)
            self.assertEqual(output.read_bytes(), image)
            self.assertEqual(internal, package.read_bytes()[-32:].hex())
            for bad in [artifact(version=2), artifact(arch=183), artifact(filesystem=2),
                        artifact(prefix=b"X" * runtime.stat().st_size), artifact(declared=4097)]:
                output.unlink(missing_ok=True)
                package.write_bytes(bad)
                with self.assertRaises(ValueError):
                    pack.extract_verified_image(package, runtime, output)

    def test_exact_extracted_tree(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            a, b = root / "source", root / "extracted"
            for path in (a, b):
                path.mkdir()
                (path / "bin").mkdir()
                (path / "bin/app").write_bytes(b"fixture")
                (path / "bin/app").chmod(0o755)
                (path / ".DirIcon").symlink_to("bin/app")
            pack.verify_tree(a, b)
            (b / "bin/app").chmod(0o644)
            with self.assertRaises(ValueError):
                pack.verify_tree(a, b)
            (b / "bin/app").chmod(0o755)
            (b / "bin/app").write_bytes(b"changed")
            with self.assertRaises(ValueError):
                pack.verify_tree(a, b)
            (b / "bin/app").write_bytes(b"fixture")
            (b / ".DirIcon").unlink()
            (b / ".DirIcon").symlink_to("/outside")
            with self.assertRaises(ValueError):
                pack.verify_tree(a, b)
            (b / ".DirIcon").unlink()
            (b / ".DirIcon").symlink_to("bin/app")
            (b / "extra").write_bytes(b"unexpected")
            with self.assertRaises(ValueError):
                pack.verify_tree(a, b)


if __name__ == "__main__":
    unittest.main()
