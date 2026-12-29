"""Exercise the checked-out installer against the published v0.3.0 release."""

import os
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
import unittest

INSTALLER = Path(__file__).with_name("install.sh")


class ModifiedArchive(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"These are not the published archive bytes.\n")

    def log_message(self, format, *args):
        pass


class ShellInstallerTest(unittest.TestCase):
    def setUp(self):
        self.temp_dir = TemporaryDirectory(prefix="nereus-shell-check-")
        self.addCleanup(self.temp_dir.cleanup)
        self.root = Path(self.temp_dir.name)
        self.dest = self.root / "installed"
        self.env = os.environ.copy()
        for key in ("NEREUS_LOCAL_BIN", "NEREUS_DOWNLOAD_URL"):
            self.env.pop(key, None)
        self.env.update(
            NEREUS_VERSION="v0.3.0",
            NEREUS_INSTALL_DIR=str(self.dest),
            TMPDIR=str(self.root),
        )

    def install(self, **overrides):
        return subprocess.run(
            ["sh", str(INSTALLER)],
            cwd=self.root,
            env={**self.env, **overrides},
            capture_output=True,
            text=True,
            timeout=90,
        )

    def test_installs_the_official_release(self):
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Release SHA-256 verified.", result.stdout)
        self.assertIn(f"Run {self.dest / 'nereus'} directly", result.stdout)
        version = subprocess.run(
            [str(self.dest / "nereus"), "--version"],
            cwd=self.root,
            check=True,
            capture_output=True,
            text=True,
            timeout=10,
        )
        self.assertEqual(version.stdout.strip(), "nereus 0.3.0")
        print(version.stdout.strip(), flush=True)

    def test_rejects_modified_mirror_bytes_before_extraction(self):
        self.dest.mkdir()
        target = self.dest / "nereus"
        target.write_bytes(b"Existing destination file.\n")

        with HTTPServer(("127.0.0.1", 0), ModifiedArchive) as server:
            worker = Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                url = f"http://127.0.0.1:{server.server_port}/modified.tar.gz"
                result = self.install(NEREUS_DOWNLOAD_URL=url)
            finally:
                server.shutdown()
                worker.join()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Release archive SHA-256 does not match", result.stderr)
        self.assertNotIn("Extracting", result.stdout)
        self.assertEqual(target.read_bytes(), b"Existing destination file.\n")

    def test_rejects_a_non_segment_release_tag(self):
        result = self.install(NEREUS_VERSION="v0.3.0/extra")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Invalid release tag", result.stderr)
        self.assertFalse(self.dest.exists())


if __name__ == "__main__":
    unittest.main()
