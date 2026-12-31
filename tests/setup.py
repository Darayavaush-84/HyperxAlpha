"""Offline installer tests. Run python3 -IB tests/setup.py from the repository root."""

import hashlib
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = (ROOT / "setup.sh").read_text()
PACKAGE = "hyperx-alpha-0.3.2-2-x86_64.pkg.tar.zst"
PAYLOAD = b"test archive"
RECORD = f"{hashlib.sha256(PAYLOAD).hexdigest()}  {PACKAGE}\n"


class SetupTests(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.bin = self.base / "bin"
        self.bin.mkdir()
        for tool in ("cat", "grep", "mktemp", "rm", "sha256sum", "vercmp"):
            (self.bin / tool).symlink_to("/usr/bin/" + tool)
        # Substitute paths only in the test input. Never run real curl, sudo or pacman.
        self.assertIn("export PATH=/usr/bin:/bin", SCRIPT)
        self.script = (
            SCRIPT.replace("export PATH=/usr/bin:/bin", 'export PATH="$BASE/bin"')
            .replace("/etc/os-release", '"$BASE/os-release"')
            .replace("/tmp/hyperx-alpha.", '"$BASE"/hyperx-alpha.')
            .replace("EUID != 0", "TEST_UID != 0")
        )
        (self.base / "os-release").write_text("ID=cachyos\n")
        (self.base / "SHA256SUMS").write_text("0" * 64 + "  PKGBUILD\n" + RECORD)
        (self.base / PACKAGE).write_bytes(PAYLOAD)
        self.fake("uname", 'echo "Linux ${ARCH:-x86_64}"')
        self.fake(
            "curl",
            """
            [[ $1 == -q && $2 == --proto && $3 == =https && $4 == --proto-redir && $5 == =https ]]
            url=${!#}
            dest=${@: -2:1}
            [[ ${@: -3:1} == -o ]]
            case "$url" in
                "$RELEASES/latest/download/SHA256SUMS") [[ $dest == SHA256SUMS ]] ;;
                "$RELEASES/download/0.3.2/$PACKAGE") [[ $dest == "$PACKAGE" ]] ;;
                *) exit 2 ;;
            esac
            [[ $dest != "${FAIL_DOWNLOAD:-}" ]] || exit 22
            cat "$BASE/$dest" > "$dest"
        """,
        )
        self.fake(
            "pacman",
            """
            case "$1" in
                -Q) [[ $2 == hyperx-alpha && -s $BASE/installed ]]
                    echo "hyperx-alpha $(cat "$BASE/installed")" ;;
                -Up) [[ ${!#} == "./$PACKAGE" && -f $PACKAGE ]]
                     echo "${METADATA:-hyperx-alpha 0.3.2-2 x86_64}" ;;
                *) exit 1 ;;
            esac
        """,
        )
        self.fake(
            "pgrep",
            """
            [[ $* == "-x hyperx-alpha" ]] || exit 2
            if [[ -f $BASE/running ]]; then rm "$BASE/running"; exit 0; fi
            exit "${PGREP_EXIT:-1}"
        """,
        )
        self.fake(
            "sudo",
            """
            [[ -t 0 && $# == 4 && $1 == pacman && $2 == -U && $3 == --needed ]]
            [[ $4 == "$PWD/$PACKAGE" && -f $4 ]]
            [[ -z ${CANCEL:-} ]] || exit 1
            echo 0.3.2-2 > "$BASE/installed"
        """,
        )

    def fake(self, name, body):
        path = self.bin / name
        path.write_text(
            '#!/bin/bash\nset -eu\necho "${0##*/} $*" >> "$BASE/log"\n' + body
        )
        path.chmod(0o700)

    def invoke(self, *args, installed="", terminal=False, success=True, **extra):
        (self.base / "installed").write_text(installed)
        log = self.base / "log"
        log.write_text("")
        env = {
            "BASE": str(self.base),
            "PACKAGE": PACKAGE,
            "PATH": str(self.bin),
            "RELEASES": "https://github.com/Darayavaush-84/HyperxAlpha/releases",
            "SHELL": "/bin/bash",
            "TEST_UID": "1000",
            "LC_ALL": "C",
        }
        env.update(extra)
        cmd = ["/bin/bash", "-s", "--", *args]
        data = self.script
        if terminal:
            # Pipe the installer into Bash while a separate terminal handles prompts.
            self.assertFalse(args)
            (self.base / "setup.sh").write_text(data)
            cmd = [
                "/usr/bin/script",
                "-qec",
                'cat "$BASE/setup.sh" | /bin/bash',
                "/dev/null",
            ]
            # Keep the terminal open. After the prompts Bash must exit on pipe EOF.
            with subprocess.Popen(
                cmd,
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                start_new_session=True,
            ) as proc:
                try:
                    proc.stdin.write("\n")
                    proc.stdin.flush()
                    proc.wait(timeout=6)
                finally:
                    if proc.poll() is None:
                        proc.kill()
                output = proc.stdout.read()
                code = proc.returncode
        else:
            result = subprocess.run(
                cmd,
                check=False,
                env=env,
                input=data,
                capture_output=True,
                text=True,
                timeout=6,
                start_new_session=True,
            )
            output, code = result.stdout + result.stderr, result.returncode
        calls = log.read_text()
        self.assertEqual(code == 0, success, output + calls)
        self.assertFalse(list(self.base.glob("hyperx-alpha.??????????")))
        if not terminal or (not success and "CANCEL" not in extra):
            self.assertNotIn("sudo ", calls)
        return calls

    def test_install_from_pipe(self):
        (self.base / "os-release").write_text('ID="arch"\n')
        calls = self.invoke(terminal=True)
        self.assertEqual(calls.count("sudo pacman -U --needed "), 1)

    def test_upgrade_waits_for_quit(self):
        (self.base / "running").touch()
        calls = self.invoke(installed="0.3.2-1", terminal=True)
        self.assertEqual(calls.count("pgrep "), 2)
        self.assertLess(calls.index("pacman -Up"), calls.index("sudo "))

    def test_check_does_not_need_terminal_or_privileges(self):
        (self.bin / "sudo").unlink()
        calls = self.invoke("--check", installed="0.3.2-2")
        self.assertIn("pacman -Up", calls)
        self.assertNotIn("pgrep ", calls)

    def test_current_and_newer_versions_skip_package_download(self):
        self.assertEqual(self.invoke(installed="0.3.2-2").count("curl "), 1)
        self.assertEqual(
            self.invoke(installed="0.4.0-1", success=False).count("curl "), 1
        )

    def test_unsupported_system_or_arguments(self):
        self.assertNotIn("curl ", self.invoke("--force", success=False))
        self.assertNotIn("curl ", self.invoke("--check", "extra", success=False))
        self.assertNotIn("curl ", self.invoke(TEST_UID="0", success=False))
        self.assertNotIn("curl ", self.invoke(ARCH="aarch64", success=False))
        (self.base / "os-release").write_text("ID=other\nID_LIKE=arch\n")
        self.assertNotIn("curl ", self.invoke(success=False))

    def test_bad_manifest(self):
        for text in (
            "",
            RECORD * 2,
            RECORD[1:],
            RECORD.replace("0.3.2", "../0.3.2"),
            RECORD.replace("0.3.2", "0.3.2-rc1"),
            RECORD.replace("x86_64", "arm"),
        ):
            with self.subTest(text=text):
                (self.base / "SHA256SUMS").write_text(text)
                self.assertEqual(self.invoke(success=False).count("curl "), 1)

    def test_network_failure_or_corrupt_archive(self):
        for file in ("SHA256SUMS", PACKAGE):
            self.assertNotIn(
                "pacman -Up", self.invoke(FAIL_DOWNLOAD=file, success=False)
            )
        (self.base / PACKAGE).write_bytes(b"damaged")
        self.assertNotIn("pacman -Up", self.invoke(success=False))

    def test_wrong_package(self):
        for metadata in (
            "other 0.3.2-2 x86_64",
            "hyperx-alpha 0.3.2-1 x86_64",
            "hyperx-alpha 0.3.2-2 aarch64",
        ):
            self.assertIn("pacman -Up", self.invoke(METADATA=metadata, success=False))

    def test_missing_terminal_or_failed_process_check(self):
        self.invoke(success=False)
        self.invoke(terminal=True, PGREP_EXIT="2", success=False)

    def test_cancel_does_not_retry_or_replace_installed_version(self):
        calls = self.invoke(
            installed="0.3.1-1", terminal=True, CANCEL="1", success=False
        )
        self.assertEqual(calls.count("sudo "), 1)
        self.assertEqual((self.base / "installed").read_text(), "0.3.1-1")

    def test_interrupted_script_does_not_start(self):
        self.script = self.script.rstrip().removesuffix("}")
        self.assertEqual(self.invoke(success=False), "")


if __name__ == "__main__":
    unittest.main()
