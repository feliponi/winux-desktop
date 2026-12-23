"""Measures what a loaded model does to the computer: memory, unloading, reasoning text, frames of Winux.

Usage: /usr/bin/python3 load.py <llama-server> <model.gguf>, from this folder, after `cargo build --release`.
"""

import os
import re
import subprocess
import sys
import tempfile
import threading
import time

from evaluate import call, memory

COMPOSITOR = "../../target/release/winux-compositor"
CLIENT = "foot sh -c 'while :; do echo $RANDOM; sleep 0.015; done'"


def start(folder, *options, before=()):
    path = f"{folder}/model.sock"
    server = subprocess.Popen(
        [*before, sys.argv[1], "-m", sys.argv[2], "--host", path, "-np", "1", "-cram", "0", "--offline",
         "-ngl", "0", "--load-mode", "none", *options], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(600):
        try:
            call(path, "GET", "/health")
            return path, server
        except OSError:
            time.sleep(0.1)
    sys.exit("the server did not start")


def ask(path, text, tokens):
    body = {"messages": [{"role": "user", "content": text}], "max_tokens": tokens, "temperature": 0}
    return call(path, "POST", "/v1/chat/completions", body)["choices"][0]["message"]


def frames(seconds=5):
    run = subprocess.run([COMPOSITOR, "--no-xwayland", "--exit-after", str(seconds), "--command", CLIENT],
                         capture_output=True, text=True, env={**os.environ, "WAYLAND_DISPLAY": "winux-ai-test"})
    return int(re.search(r"frames=(\d+)", run.stdout + run.stderr)[1])


def with_model(*options, before=()):
    with tempfile.TemporaryDirectory() as folder:
        path, server = start(folder, "-c", "2048", *options, before=before)
        busy = True

        def work():
            while busy:
                ask(path, "Write a long story about a lighthouse.", 40)

        thread = threading.Thread(target=work)
        thread.start()
        time.sleep(1)
        count = frames()
        busy = False
        thread.join()
        server.terminate()
        server.wait()
        return count


def smoothness():
    """In a host without a screen: GNOME draws covered windows less often, which spoils the count."""
    host = subprocess.Popen(["weston", "--backend=headless", "--renderer=gl", "--socket=winux-ai-test",
                             "--idle-time=0"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(2)
    idle = ("chrt", "-i", "0")
    cases = {"no model": frames, "4 threads": lambda: with_model("-t", "4"),
             "4 threads, idle priority": lambda: with_model("-t", "4", before=idle),
             "2 threads, idle priority": lambda: with_model("-t", "2", before=idle)}
    counts = {name: [] for name in cases}
    for _ in range(3):
        for name, case in cases.items():
            counts[name].append(case())
    print("frames in 5 s:", counts)
    host.terminate()
    host.wait()


with tempfile.TemporaryDirectory() as folder:
    path, server = start(folder, "-c", "2048", "--sleep-idle-seconds", "3")
    print(f"loaded, context 2048: {memory(server.pid):.0f} MiB")
    print("reasoning auto:", ask(path, "What is the capital of Portugal?", 60))
    print(f"after an answer: {memory(server.pid):.0f} MiB")
    time.sleep(6)
    print(f"asleep: {memory(server.pid):.0f} MiB")
    begin = time.monotonic()
    ask(path, "Hello", 1)
    print(f"awake again after {time.monotonic() - begin:.1f} s")
    server.terminate()
    server.wait()
with tempfile.TemporaryDirectory() as folder:
    path, server = start(folder, "-c", "2048", "--reasoning", "off")
    print("reasoning off:", ask(path, "What is the capital of Portugal?", 60))
    server.terminate()
    server.wait()
smoothness()
