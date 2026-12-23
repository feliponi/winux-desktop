# Phase 2 results

Measured on 2026-12-23 under WSL 2 (WSLg) on Windows 11, Ubuntu 26.04.1, 12 processor threads, NVIDIA
RTX 3060. **These numbers cannot be compared with those of Phase 1**, which come from a MacBook Air.

**Exit test: open.** It asks for Firefox, Chrome, LibreOffice, VS Code, GIMP and an X11 program to be
started from the menu and controlled from the taskbar. The first five are not installed in WSL, so this
has to be done on the MacBook. foot and Alacritty, and an X11 test program for the taskbar, work.

## Limits

One screen of 1280x800, scale 1, one terminal, no Xwayland, release builds, one run each. Memory is PSS;
graphics memory is not included.

| | Limit | Software rendering | GPU (D3D12) |
|---|---|---|---|
| Compositor and interface, menu closed | 300 MiB | 149 MiB | 130 MiB |
| Compositor and interface, Start open | 300 MiB | 191 MiB | 137 MiB |
| CPU, idle | 0.5% | 0.1% | 0.4% |
| CPU, Start open (blinking cursor) | | 7.0% | 2.0% |
| Start menu opening | 100 ms | 40 ms | 48 ms |

With the Start menu open, each blink of the cursor redraws the menu. That is noticeable only with
software rendering, and only while the menu is open.

## If the interface crashes

`scripts/run-shell.sh` starts it again, and gives up after five quick crashes in a row. Programs stay
open and Alt+Q keeps working meanwhile (`case_shell_crash`).

    target/debug/winux-compositor --command "scripts/run-shell.sh & foot"

## Independent review

A reviewer who had not taken part read the whole change. All six findings were real and are fixed:

- A NUL byte in the title or class of an X11 window ended the compositor, and with it every program.
- An X11 title above 4 KiB disconnected the interface, also after a restart.
- Pinning replaced the user's list if the settings had a mistake elsewhere, and dropped programs that
  were not installed at that moment.
- Alt+S over a fullscreen window opened Start behind it, where it took the keyboard unseen.
- Shortcuts left an open program menu holding the keyboard.
- Connections to the interface's socket piled up, and could have kept the compositor busy without end.

Also fixed, from its list of suspicions: absurd panel sizes stopped development builds, going fullscreen
during a drag lost the window's size, and a menu could stay open on a screen that was removed. These
three have no test of their own.

## Still to do on the MacBook

1. The exit test above.
2. All of `scripts/smoke.sh`, above all `case_taskbar_click` and `case_taskbar_menu`, which failed there
   before the wallpaper got its own thread.
3. The table above, at 2560x1600 with scale 1.5. The interface draws with the GPU now, so expect more
   memory than in Phase 1.
