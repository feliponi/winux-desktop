# Where the work stands

Paused on 2026-12-22, in Phase 2, on branch `phase-2-shell`. `main` holds Phase 1, finished and
reviewed. The plan being followed is
[Phase 2](superpowers/plans/2026-12-22-phase-2-shell.md) (in Portuguese); the design is in
[the architecture](phase-0-architecture.md).

## Phase 2 steps

| Step | State |
|---|---|
| 1. Taskbar and activation protocols in the compositor | Done, tested |
| 2. Fullscreen, centered dialogs, pointer shapes, click through menus, X11 drags | Done, tested |
| 3. `winux-apps`: `.desktop` files, icons, search, launching | Done, tested |
| 4. `winux-config`: settings file | Done, tested |
| 5. `winux-shell`: wallpaper, animation measurement | Done; its tests passed before step 6 changed the same program |
| 6. Taskbar | **In progress**, see below |
| 7. Start menu | Not started; the button only writes a log line |
| 8. Window switcher | Not started |
| 9. Several monitors (`--outputs 2`) | Not started; the shell already opens one taskbar per screen |
| 10. Crash test, measurements, documentation, independent review | Not started |

### Step 6, the exact point

The taskbar compiles and appears, with icons, the active marker and the clock. Unit tests of
`winux-shell` pass (11). `scripts/check.sh` passes. Session tests in `scripts/smoke.sh`:

all 45 pass on Ubuntu 26.04 under WSL (2026-12-23), including `case_taskbar_click` and
`case_taskbar_menu`, which failed on the MacBook. **They have not been run on the MacBook again.**

The shell learned of open windows late because the wallpaper was drawn on the thread that receives
Wayland events. It now has a thread of its own (`case_taskbar_slow_wallpaper` checks this). With about
a quarter of a processor core, windows are listed after 0.6-1.3 s instead of 1.5-2.5 s. The rest is
probably the start of the GPU renderer. The number of icons made no difference: 150 were as fast as 2.

`menu_ms` in the logs counts from releasing the button, but the taskbar's menus open on pressing it, so
the number means nothing for them.

Next: run the two tests on the MacBook if it is at hand, then go on with step 7.

To try it: `cargo build && target/debug/winux-compositor --command "target/debug/winux-shell & foot"`

## Design for the remaining steps

- **Start key and switcher:** a new crate `winux-ipc` with a Unix socket and JSON lines, as in the
  architecture. The compositor owns the keys (Alt+S for Start, Alt+Q for the switcher while nested) and
  the order of use, so switching works even if the shell is not running. The shell only draws.
- **Start menu:** a layer surface with on-demand keyboard focus. The compositor gives the keyboard to
  such a surface when it appears, and the menu closes when it loses the keyboard. The taskbar never
  takes the keyboard, so its Start button can close the menu.
- **Recent programs:** kept in `$XDG_STATE_HOME/winux/`.
- **Shell crash:** programs run in their own process group and survive. Something has to restart the
  shell; `winux-session` is planned for Phase 5, so for now a loop in a script is enough.

## Decisions made on the way

- **The shell draws with the GPU (Iced with wgpu).** Moving the whole menu at 2560x1600, scale 1.5,
  took 33 ms per frame on the CPU, over the 16 ms limit, and 8 ms on the GPU. It is expected to cost
  about 115 MiB more, by the Phase 1 numbers; confirm the 300 MiB limit in step 10. The architecture
  document still says CPU renderer (section Rendering, risk 2): correct it in step 10.
- **The wallpaper bypasses Iced** and its memory is freed once the compositor has a copy.
- `iced_exwlshell` stays at 0.20.1, with its companion crates, because newer ones need a newer Rust than
  the pinned 1.93.1.
- X11 programs may come to the front if their request names a time of user input. Wayland programs need
  an activation token from an input event no older than the current keyboard focus; it lives 30 s.
- A press outside a menu closes it and still reaches the program below.
- Named pointer shapes are drawn by the host. Real hardware (Phase 1b) needs our own cursor theme.
- `.desktop` files are read by our own small parser: the ready-made crate compiles GNU gettext in C.
- An unknown key in the settings file counts as a mistake, so that typing errors are noticed. Pinning
  never overwrites a file with a mistake.

## Known gaps

- Fast-changing X11 programs slow the session down. No middle-click paste, drag icons or input methods.
- XPM icons (IDLE, Eclipse) cannot be decoded; a letter is shown.
- Single-instance programs such as Nautilus may open in the host desktop if they already run there.
- The CI workflow in `.github/` had never run before this repository was published.

## Rules agreed for this project

- Never replace the existing desktop, bootloader, login manager or session configuration.
- Ask before installing system packages or changing system configuration.
- Phase 1b (real hardware) needs its own approval; it needs `libgbm-dev`.
- Small steps, each with tests and one commit. Ask before merging a phase into `main`.
- Code and documentation in English. No Electron, no Microsoft assets.

## Continuing on Windows 11 with WSL

**Works**, tried on 2026-12-23 with Ubuntu 26.04. Winux needs a Wayland session to open its window in, which WSL 2 provides through
WSLg. Development so far was on Ubuntu 26.04 under GNOME.

1. Clone inside the Linux file system (`~/`), not under `/mnt/c`, which is much slower to build on.
2. Install Rust from [rustup](https://rustup.rs); `rust-toolchain.toml` selects the version. Then:

       sudo apt install pkg-config libwayland-dev libxkbcommon-dev libegl-dev libgles-dev mold xwayland foot \
           alacritty python3-tk

3. Check that a window appears with plain `foot`, then `cargo run -- --command foot`.

Two things keep `scripts/smoke.sh` from passing there as it is. Without `LIBGL_ALWAYS_SOFTWARE=1` an EGL
error is logged, which fails every test. WSLg also mounts `/tmp/.X11-unix` read-only, so Xwayland cannot
start. This gives the tests a private one, without root and without changing the system:

    LIBGL_ALWAYS_SOFTWARE=1 WGPU_BACKEND=gl unshare --user --map-current-user --mount --keep-caps sh -c \
        'mount -t tmpfs -o mode=1777 tmpfs /tmp/.X11-unix && exec scripts/smoke.sh'

What may differ there:

- WSL offers the GPU through its own driver. Shared GPU buffers may be missing; the compositor then
  logs a warning and uses an older protocol version. If drawing fails, try `LIBGL_ALWAYS_SOFTWARE=1`,
  and `WGPU_BACKEND=gl` for the shell.
- Speed and memory measured there cannot be compared with the numbers in these documents.
- Phase 1b and tests with real monitors cannot be done in WSL. They need a Linux computer.
