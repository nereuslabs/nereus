#!/usr/bin/env python3
"""Verify the actual offline cockpit command on a Linux pseudo-terminal."""

import errno
import fcntl
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


ENTER_SCREEN = b"\x1b[?1049h"
LEAVE_SCREEN = b"\x1b[?1049l"
SHOW_CURSOR = b"\x1b[?25h"
SOURCE_CONTROL = b"\x1b]999;NEREUS_TEST_CONTROL\x07"


def verify_pty(command, width, exit_key, expected):
    master, slave = pty.openpty()
    initial_mode = termios.tcgetattr(slave)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 28, width, 0, 0))
    process = subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave)
    transcript = bytearray()
    deadline = time.monotonic() + 8

    def wait_until(predicate):
        while not predicate():
            remaining = deadline - time.monotonic()
            assert remaining > 0, bytes(transcript[-512:])
            if not select.select([master], [], [], min(remaining, 0.1))[0]:
                continue
            try:
                transcript.extend(os.read(master, 8192))
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                break
        assert predicate(), bytes(transcript[-512:])

    try:
        if expected is not None:
            wait_until(lambda: all(marker in transcript for marker in (ENTER_SCREEN, *expected)))
            assert not termios.tcgetattr(slave)[3] & termios.ICANON
            if width < 80:
                assert b"Source Preview" not in transcript
                os.write(master, b"\t")
                wait_until(lambda: b"Source Preview" in transcript and "café".encode() in transcript)
                assert b"SOURCE_SCROLL_SENTINEL" not in transcript
                os.write(master, b"\x1b[B")
                wait_until(lambda: b"SOURCE_SCROLL_SENTINEL" in transcript)
            os.write(master, exit_key)
            wait_until(lambda: LEAVE_SCREEN in transcript and SHOW_CURSOR in transcript)
            assert process.wait(timeout=2) == 0
            assert SOURCE_CONTROL not in transcript
        else:
            wait_until(lambda: b"cockpit source must be a regular file" in transcript)
            assert process.wait(timeout=2) != 0
            assert ENTER_SCREEN not in transcript
        assert termios.tcgetattr(slave) == initial_mode
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=2)
        os.close(master)
        os.close(slave)


def main(binary):
    with tempfile.TemporaryDirectory(prefix="nereus-cockpit-pty-") as temporary:
        directory = Path(temporary)
        source = directory / "source.rs"
        database = directory / "unexpected" / "state.sqlite"
        source.write_bytes(
            "// café ".encode() + SOURCE_CONTROL + b"\n"
            b"fn copy(value: String) -> String { value.clone() }\n"
            + b"// padding\n" * 23 + b"// SOURCE_SCROLL_SENTINEL\n"
        )
        command = [str(Path(binary).resolve()), "--db", str(database), "cockpit", "--source"]
        verify_pty(
            [*command, str(source)],
            120,
            b"q",
            (b"Offline Socratic Guidance", b"ownership", "café".encode()),
        )
        verify_pty(
            [*command, str(source)],
            50,
            b"\x03",
            (b"Offline Socratic Guidance", b"Explicit", b".clone()"),
        )
        fifo = directory / "source.fifo"
        os.mkfifo(fifo)
        verify_pty([*command, str(fifo)], 120, b"", None)

        non_tty = subprocess.run(
            [*command, str(source)], input=b"", capture_output=True, timeout=3
        )
        assert non_tty.returncode != 0
        assert not non_tty.stdout
        assert b"requires a terminal on stdin and stdout" in non_tty.stderr
        assert not database.parent.exists()
        print("PASS PTY: static hints, sanitized UTF-8, pane focus, scrolling, and terminal restoration")
        print("PASS rejected FIFO and non-terminal invocation; no SQLite state")


if __name__ == "__main__":
    main(sys.argv[1])
