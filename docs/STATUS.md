# Where the work stands

Last worked on: 2026-12-23. Phase 3, part A, is complete under WSL, on branch `phase-3-system`; steps 1 to 5
are merged into `main`. The checks on the MacBook are done in part, see below. **Now: Phase 1b**,
Winux without a desktop around it. Steps 1 and 2 of the window frames, the weather and the transparency are merged. The plan followed for Phase 3 is
[Phase 3, part A](superpowers/plans/2026-12-23-phase-3-system.md) (in Portuguese); the design is in
[the architecture](phase-0-architecture.md).

## Phase 2 steps

| Step | State |
|---|---|
| 1. Taskbar and activation protocols in the compositor | Done, tested |
| 2. Fullscreen, centered dialogs, pointer shapes, click through menus, X11 drags | Done, tested |
| 3. `winux-apps`: `.desktop` files, icons, search, launching | Done, tested |
| 4. `winux-config`: settings file | Done, tested |
| 5. `winux-shell`: wallpaper, animation measurement | Done; its tests passed before step 6 changed the same program |
| 6. Taskbar | Done, tested; two tests still to be repeated on the MacBook, see below |
| 7. Start menu | Done, tested |
| 8. Window switcher | Done, tested |
| 9. Several monitors (`--outputs 2`) | Done, tested with simulated screens only |
| 10. Crash test, measurements, documentation, independent review | Done under WSL; the exit test and the measurements on the MacBook are open, see [the results](phase-2-results.md) |

### Session tests

Nothing appears on the screen while they run: each case gets a host without one (`weston`, headless, with the real GPU).
`VISIBLE=1` shows the windows in the session of the user instead. Two run at a time (`JOBS`), and what fails is repeated once alone,
which the result says. On the MacBook all 84 passed this way on 2026-12-23, one of them only alone, in 6 minutes.

Earlier runs, in windows on the screen:

All 68 cases of `scripts/smoke.sh` passed on Ubuntu 26.04 under WSL (2026-12-23). On the MacBook, 54
passed in one run and the other 14 when repeated, some only with fewer at once (`JOBS=1`): with four at
once the computer is too slow for their timing. `case_snap_bus` was added since, and nine cases for
title bars. With those, all 78 passed on the MacBook, 7 of them only when repeated one at a time.

The shell learned of open windows late because the wallpaper was drawn on the thread that receives
Wayland events. It now has a thread of its own (`case_taskbar_slow_wallpaper` checks this). With about
a quarter of a processor core, windows are listed after 0.6-1.3 s instead of 1.5-2.5 s. The rest is
probably the start of the GPU renderer. The number of icons made no difference: 150 were as fast as 2.

The Start menu opens in about 40 ms under WSL (`menu_ms` in the logs), software rendering included.

## What comes next

Agreed on 2026-12-23: step 2 (done) of the [plan for window frames](superpowers/plans/2026-12-23-window-frames.md) (in
Portuguese), then stage AI-01 of [Winux AI](winux-ai.md#9-stages), then the other steps:

| Step | State |
|---|---|
| 1. Title bars for programs that leave them to us (`xdg-decoration`, KDE's protocol) | Done, tested |
| 2. X11 programs, unless their hints (`_MOTIF_WM_HINTS`) or kind of window forbid it | Done, tested |
| 3. Theme for GTK and libadwaita | Open |
| 4. Rounded frame and shadow | Open |
| 5. Firefox and Chrome | Open |
| 6. Closing: measurements, review | Open |

**The order was changed on 2026-12-23:** first a Winux that runs on its own, and Winux AI at the end.

1. **Phase 1b, now**, on branch `real-hardware`: Winux on its own, started from a text console, without a desktop around it. See
   [the plan](superpowers/plans/2026-12-23-real-hardware.md) (in Portuguese) and [how to run it](#on-the-computers-own-screen). Steps 1 to 3 of 6 are
   done: what the screens are drawn on is separate (`backend.rs`), Winux draws on the MacBook's own screen, and pointer, touchpad and
   keyboard layout work. Step 4, the external screens, is written and
   ran for a minute on the MacBook with two DisplayLink monitors; **next:** plug them in and out, then the display settings (4b).
2. An entry "Winux" on the login screen, as one more choice beside GNOME. It replaces nothing.
3. Phase 3, part B: lock screen, idle, power, polkit, portals. Needs a plan.
4. Window frames, steps 3 to 6.
5. Phase 4, with a few widgets, then Phase 5, packages.
6. [Winux AI](winux-ai.md). Its first stage, AI-01, has begun, see [its results](winux-ai-results.md). A first small part exists, without any
   model: the [weather forecast](#weather-forecast). It stays as it is until then.

**Required before Winux AI is continued** (decided on 2026-12-23): Winux can be the everyday desktop of one computer. That means:

- [ ] External screens, also through DisplayLink, plugged in and out while it runs (step 4 of Phase 1b)
- [ ] Display settings, as in Windows 11: arrange the screens by dragging, resolution, refresh rate, scale, main screen.
      A change that is not confirmed is undone by itself (step 4b of Phase 1b)
- [ ] Closing the lid, sleeping and waking up (step 5 of Phase 1b)
- [ ] An hour of everyday use without a fault (step 6 of Phase 1b)
- [ ] An entry on the login screen
- [ ] A lock screen, also after sleep and when nobody is there (Phase 3, part B)
- [ ] Asking for the password when a program needs permission (polkit; Phase 3, part B)
- [ ] Sharing the screen in meetings, and the file dialogs of programs (portals; Phase 3, part B)

What is left of the checks on the MacBook Air, in [the Phase 3 results](phase-3-results.md#to-check-on-the-macbook), fits in between.

A few [widgets for the desktop](phase-0-architecture.md#5-roadmap) were requested on 2026-12-23, for Phase 4.

To try it: `scripts/run.sh`, which also takes the options of `winux-compositor` and works under WSL.

## Weather forecast

The [plan](superpowers/plans/2026-12-23-weather.md) (in Portuguese) was approved on 2026-12-23. Write "weather
for the weekend" or "previsão do tempo em Lisboa" in Start and press Enter.

- `winux-assistant` recognizes the request with fixed rules, in English and Portuguese. Every word has to make
  sense in it; anything else stays a search for programs.
- Nothing is sent while typing. Enter starts `winux-ai`, which asks Open-Meteo, prints the answer and ends, after
  10 seconds at most. The interface itself has no code for the network. Escape ends the search.
- The name of the city goes to Open-Meteo, and nothing else that we know of the user; as any server, it sees the
  internet address. The location is never guessed. The city is in the settings (`weather.city`), and Start
  asks for it the first time. The logs do not name it.
- Answers are kept for an hour in `~/.cache/winux/weather.json`, readable only by the user.
- `ureq` with `rustls` was added for this (MIT or Apache-2.0). Its cryptography needs `cmake` to build.
  With `ring` instead, the program would be 4.9 MB and not 7.1 MB, but `rustls` advises against that.
- Open-Meteo is free for non-commercial use only, and has to be named beside its data. A commercial Winux needs
  another service or a contract; only `open_meteo.rs` knows about it.

Known gaps: only degrees Celsius; two times in one request ("today and tomorrow") are not understood; of several
places with the same name the largest is taken unless the country or region is added, as in "Lisbon, Portugal".

## Menu of the taskbar

A right click on a free place of the taskbar, on the clock or symbols beside it, or in the quick settings offers
*Settings*. On a program's button it still shows the commands for that program. The clock is on one line.

## On the computer's own screen

Without a desktop around it, `winux-compositor` takes the screen instead of opening a window. For now, start it with
`scripts/run-console.sh` in a text console (Ctrl+Alt+F3). It ends by itself after 60 seconds; `LIMIT` changes that. Ctrl+Alt+F2 leads
to GNOME, which is not touched. logind opens the devices, through libseat, so no special rights are needed, and it restores the console if Winux crashes.

First tried on 2026-12-23 on the MacBook Air: 2560x1600 at scale 2, typing, Start, sound, network and battery, and changing
to GNOME and back three times; then the pointer, a mouse, the touchpad and the light of Caps Lock.

The keyboard layout is that of the system (`/etc/default/keyboard` or `/etc/vconsole.conf`), only the first one if there are several.
Touchpads behave as in GNOME on Ubuntu; there are no settings for this yet. The pointer has the theme of GNOME, and
24 pixels of the screen whatever the scale (`XCURSOR_THEME`, `XCURSOR_SIZE` change it). X11 programs that draw their own pointer show it larger.

**Several screens** (all three ran at once on 2026-12-23, and closing the lid switched the built-in one off; plugging in and
out is not tried yet): the desktop extends over all of them. Each has its own taskbar, scale and pace of drawing.
One card draws; DisplayLink adapters are cards of their own and get the finished picture in memory that both can read. Monitors may come
and go while Winux runs, and under a closed lid the built-in screen is off if there is another one. Until the display settings exist,
places and scales are in `config.toml`, by the name of the monitor that the log tells:

```toml
[screens."XEC 1724"]
position = [1920, 0]
scale = 1.0
```

Inside a window the screens are called `winux-1`, `winux-2`, and so on, which is how `case_outputs_scale` tests this.

**Wallpapers of our own:** `assets/wallpapers/`, drawn by `make.py` there. One of them becomes the default when there are packages (Phase 5).

Not there yet: sleep, a lock screen. When another console comes to the
front, one frame may fail with a warning, because the screen is gone before we are told.

## Transparency

*Settings → Appearance* switches it (`appearance.transparency`, on by default). It applies at once to the taskbar, Start,
menus, banners and the title bars that we draw, and to that of the settings application. The compositor reads the
settings file for this, too. Programs that draw their own title bar, such as Chrome, are not affected.

There is no blur: over a window with text, that text can be seen faintly behind menus and title bars. That is
why those are less transparent than the taskbar, which has only the wallpaper behind it. The colors are corrected for
the GPU renderer; with software rendering the surfaces are slightly darker.

Session tests run without transparency (`--config`, only in test builds), except `case_transparency`.

## Phase 3, part A

The [plan](superpowers/plans/2026-12-23-phase-3-system.md) was approved on 2026-12-23. Part B follows
Phase 1b and needs a plan of its own.

| Step | State |
|---|---|
| 1. `winux-system`: follows D-Bus services that may be missing, crash or start late | Done |
| 2. Battery beside the clock, keys for the brightness | Done with fake services; to be checked on the MacBook |
| 3. Sound: loudspeaker with a menu for volume, mute and devices; wheel and keys | Done with a test server |
| 4. Network: symbol and a panel to choose, connect with a password, turn off | Done with a fake service; to be checked on the MacBook |
| 5. Bluetooth: symbol and a menu to connect paired devices, turn off | Done with a fake service; to be checked on the MacBook |
| 6. Quick settings: a panel with switches, volume and brightness, by its symbol or Alt+A | Done with fake services |
| 7. Notifications: banners with buttons, a panel at the clock, do not disturb | Done; to be checked with everyday programs on the MacBook |
| 8. `winux-settings`: wallpaper, taskbar, sound, network, about | Done with fake services |
| 9. Closing: crashing services, measurements, independent review | Done under WSL, see [the results](phase-3-results.md) |

Building needs `libpulse-dev`. Tests need `python3-dbusmock` and GTK 3 for Python (`python3-gi`, `gir1.2-gtk-3.0`), and download a sound server into
`target/tools` without installing it (`scripts/test-sound-server.sh`, needs `apt-get`). On the MacBook, check that the battery agrees with GNOME's, that pulling
the cable changes its symbol, and that the log shows `system Brightness(...)` when GNOME changes the
brightness (`RUST_LOG=winux_shell=debug`). GNOME keeps the brightness keys to itself, so the ones of
Winux only work once it runs on its own.

Company networks (802.1X) and WEP cannot be set up, only used if they are saved. Hidden
networks are not shown. Settings made for a new network are deleted again if it cannot connect. In a
nested session, GNOME may ask for the password in a window of its own if it was wrong.

Bluetooth devices cannot be paired yet. GNOME turns Bluetooth off by blocking the radio, so Winux
unblocks it through `/dev/rfkill` if the adapter cannot be turned on. That was only tested with an
ordinary file (`WINUX_RFKILL`): on the MacBook, turn Bluetooth off in GNOME and on in Winux.

Programs in Winux get a D-Bus session bus of their own (`dbus-daemon`), because the host desktop already
receives the notifications on the bus of the user. A gain is that programs which run only once, such as
Nautilus, no longer open their windows in the host. What only exists on the other bus is missing: on the
MacBook, check that browsers still know their saved passwords (GNOME keyring), that file dialogs open
without delay (portals), and that Nautilus opens inside Winux. Snaps such as Firefox do not start
without the bus of the user, so they get that one if they are opened from the taskbar or Start; in a
terminal they fail. Without `dbus-daemon` or `setpriv`, programs
use the bus of the host, and its desktop shows the notifications. Do not disturb and the list of
notifications are forgotten when the interface ends. What notifications say is never logged.

`winux-settings [page]` opens from the gear in quick settings, or from Start. It is a program of its own, so
it costs nothing while it is closed. It writes the settings file, and the interface watches that file
(inotify) and takes changes over at once, also those made in an editor. While the file has a mistake,
the last good settings stay in use. The controls it shares with the interface are in `winux-ui`. Until
Winux is installed with a `.desktop` file, the interface looks for the program beside its own.

The controls are real, even in a nested session. Tests must use a bus of their own: set
`DBUS_SYSTEM_BUS_ADDRESS` and `PULSE_SERVER`, or they change the settings of the computer.

## Decisions made on the way

- **Menus and the keyboard:** a layer surface in front that can use the keyboard and reserves no space
  is taken for a menu, and gets the keyboard when it appears. The Start menu closes when it loses it.
- **Switcher:** the compositor owns the keys and the order of use, so switching works even if the shell is
  not running. The shell only draws what `winux-ipc` tells it. While the switcher is open, Alt+Shift+Q
  goes back instead of closing a window. Windows cannot be chosen with the mouse there yet.
- **Screens:** a window belongs to the screen where its center is; for a maximized one the geometry it
  returns to decides. New windows, Start and the switcher appear on the screen with the pointer. If a
  screen goes, its windows move to the first one and do not go back when it returns. Nested, all screens
  are drawn in one go and share one scale; real monitors (Phase 1b) need a frame and a scale for each.
- **If the shell crashes**, programs survive because each has its own process group. `scripts/run-shell.sh`
  starts the shell again until `winux-session` exists (Phase 5).
- **Recent programs** are kept in `$XDG_STATE_HOME/winux/recent`, including those started from the
  taskbar. Pinned programs are the same in the taskbar and the Start menu.
- **The shell draws with the GPU (Iced with wgpu).** Moving the whole menu at 2560x1600, scale 1.5,
  took 33 ms per frame on the CPU, over the 16 ms limit, and 8 ms on the GPU. It is expected to cost
  about 115 MiB more, by the Phase 1 numbers. Under WSL everything together stays below 200 MiB; the
  MacBook has yet to confirm the 300 MiB limit.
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

- **Title bars:** the compositor draws them, below the surfaces of each window. Programs that insist on their own
  keep it. The space of a window in `winux-wm` includes the bar. Eight pixels outside such a window resize it,
  because its program draws no border. Icons and titles are drawn on a thread of their own, so a slow font
  or icon never holds up the session. They cost about 3 MiB with three windows (39.0 to
  42.1 MiB on the MacBook, release build, scale 1.5), and no CPU time at rest. A button acts when it is released on it.

## Known gaps

- `brightness::tests::a_refused_change_leaves_the_control` failed once and passed whenever repeated: the test
  itself has a race when the fake service appears.
- Fast-changing X11 programs slow the session down. No middle-click paste, drag icons or input methods.
- XPM icons (IDLE, Eclipse) cannot be decoded; a letter is shown.
- Programs that run only once by other means than D-Bus may open in the host desktop if they already run
  there, such as browsers with the same profile.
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

       sudo apt install cmake pkg-config libwayland-dev libxkbcommon-dev libgbm-dev libseat-dev libinput-dev libudev-dev libegl-dev libgles-dev libpulse-dev mold xwayland foot \
           alacritty python3-tk weston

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
