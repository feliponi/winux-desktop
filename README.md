# Winux Desktop

A lightweight, Windows 11-inspired desktop environment for Linux, written in Rust. It is not a
distribution: the goal is to install it next to GNOME or KDE and pick it at login.

**Status: proof of concept.** There is a window manager that runs inside a window of your current
desktop, with a wallpaper, a taskbar and a Start menu. There is no login session yet.
[Where the work stands](docs/STATUS.md) says how to continue. See
[the architecture and roadmap](docs/phase-0-architecture.md) and
[the Phase 1 results](docs/phase-1-results.md).

## Build

On Ubuntu 26.04, with Rust from [rustup](https://rustup.rs):

    sudo apt install pkg-config libwayland-dev libxkbcommon-dev libegl-dev libgles-dev mold xwayland foot
    cargo build --release

The first build takes several minutes, mostly for Smithay.

## Run

    cargo run --release -- --command foot

This opens a window with the Winux session in it. Nothing outside that window is changed.

| Option | Meaning |
|---|---|
| `--command <command>` | Shell command to start, for example `foot` or `foot & firefox` |
| `--scale <factor>` | Display scale, for example `1.5` |
| `--no-xwayland` | Wayland applications only |
| `--exit-after <seconds>` | Stop by itself |

Set `RUST_LOG=debug` for more output.

## Keys

| Keys | Action |
|---|---|
| Alt+S | Open or close the Start menu |
| Alt + left drag | Move the window |
| Alt + right drag | Resize from the nearest corner |
| Alt+Shift+M | Maximize or restore |
| Alt+Shift+N / U | Minimize / bring back the last minimized window |
| Alt+Shift+J | Focus the next window |
| Alt+Shift+Q | Close the window |
| Alt+Shift+E | Quit Winux |

These are temporary. The host desktop keeps the Super key for itself while Winux runs in a window.

## Develop

| Command | What it does |
|---|---|
| `scripts/check.sh` | Formatting, lints and unit tests |
| `scripts/smoke.sh [case...]` | Runs real applications with scripted input; needs a graphical session, `foot`, `alacritty`, `xwayland` and `python3-tk` |
| `scripts/measure.sh <pid>...` | Memory and CPU use of running processes |

`crates/winux-wm` holds the window rules without any display code. `crates/winux-compositor` draws,
talks to applications and applies those rules. `spikes/` holds throwaway experiments.

## License

GPL-3.0-or-later. Parts derive from Smithay's MIT-licensed examples; see [NOTICE](NOTICE).
