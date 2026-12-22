"""Runs in a Wayland terminal. Copies text at start; on each `v` key prints the clipboard to a file.

Uses the OSC 52 escape sequence, which foot answers with the clipboard contents."""

import base64
import sys
import termios
import tty

out = open(sys.argv[1], "w")
tty.setraw(0, termios.TCSANOW)


def write(text):
    sys.stdout.write(text)
    sys.stdout.flush()


while True:
    key = sys.stdin.buffer.raw.read(1)
    if key == b"c":
        write("\x1b]52;c;" + base64.b64encode(b"wayland-text").decode() + "\x07")
    elif key == b"v":
        write("\x1b]52;c;?\x07")
        answer = b""
        while not answer.endswith((b"\x07", b"\x1b\\")):
            answer += sys.stdin.buffer.raw.read(1)
        data = answer.split(b";")[2].rstrip(b"\x07\x1b\\")
        print("terminal: clipboard", base64.b64decode(data).decode(), file=out, flush=True)
