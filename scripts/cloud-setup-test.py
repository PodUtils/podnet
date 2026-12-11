"""Run the cloud setup entry point with local tools and an offline Cargo stub."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class CloudSetupTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.bin = self.root / "cargo/bin"
        self.bin.mkdir(parents=True)
        for tool in "dirname sed mkdir flock timeout uname grep df".split():
            (self.bin / tool).symlink_to(shutil.which(tool))
        for tool in "cc curl git python3 sha256sum id groff mandoc shellcheck musl-gcc".split():
            self.stub(tool, "exit 0")
        self.stub("rustc", 'echo "release: $RUSTUP_TOOLCHAIN"; echo "host: native"')
        self.stub("rustup", 'if [ "$1 $2" = "target list" ]; then echo "$(uname -m)-unknown-linux-musl"; fi')
        self.stub("cargo", 'if [ "$1" = fetch ]; then echo "$*" >> "$CARGO_HOME/fetch"; fi')
        self.env = dict(os.environ, PATH=str(self.bin), CARGO_HOME=str(self.bin.parent),
                        RUSTUP_HOME=str(self.root / "rustup"))

    def stub(self, name, body):
        path = self.bin / name
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)

    def setup_result(self, *args):
        return subprocess.run(["/bin/sh", "scripts/cloud-setup.sh", *args],
                              cwd=Path(__file__).resolve().parents[1], env=self.env,
                              capture_output=True, text=True, timeout=10)

    def test_profiles(self):
        result = self.setup_result("--dev-tools")
        self.assertEqual(result.returncode, 0, result.stderr)
        (self.bin / "musl-gcc").unlink()
        result = self.setup_result()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.bin.parent / "fetch").read_text().splitlines(),
                         ["fetch --locked --offline --target native"] * 2)

    def test_missing_tools(self):
        for name in ("musl-gcc", "groff", "mandoc", "shellcheck"):
            with self.subTest(tool=name):
                (self.bin / name).unlink()
                result = self.setup_result("--dev-tools")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("requires " + name, result.stderr)
                self.stub(name, "exit 0")
        self.assertFalse((self.bin.parent / "fetch").exists())

    def test_no_privilege(self):
        self.stub("apt-get", "exit 99")
        self.stub("id", "echo 1000")
        (self.bin / "groff").unlink()
        result = self.setup_result("--dev-tools")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("requires groff", result.stderr)

    def test_install_failure(self):
        self.stub("apt-get", "exit 42")
        self.stub("id", "echo 0")
        (self.bin / "musl-gcc").unlink()
        result = self.setup_result("--dev-tools")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.bin.parent / "fetch").exists())

    def test_wrong_toolchain(self):
        self.stub("rustc", 'echo "release: 1.0.0"')
        result = self.setup_result()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("expected rustc", result.stderr)

    def test_missing_component_after_install(self):
        for component in ("fmt", "clippy"):
            with self.subTest(component=component):
                self.stub("cargo", f'test "$1" != "{component}"')
                result = self.setup_result()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("missing cargo " + component, result.stderr)

    def test_missing_target_after_add(self):
        self.stub("rustup", "exit 0")
        result = self.setup_result("--dev-tools")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing Rust target", result.stderr)


if __name__ == "__main__":
    unittest.main()
