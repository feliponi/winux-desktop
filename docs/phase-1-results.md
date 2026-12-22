# Phase 1 results

Measured on 2026-12-22 on a MacBook Air 8,2 (i5-8210Y, 15 GiB RAM, UHD 617, 2560x1600) with Ubuntu
26.04.1, inside a window of a GNOME Wayland session. Release builds unless noted.

**Exit test: met.** The listed applications work nested, and the toolkit is chosen from measurements.

## Toolkit decision: Iced with its CPU renderer

The spike in `spikes/taskbar` draws a 48 px taskbar and a 640x720 Start menu with 18 real icons at
scale 1.5. Values are the range over three runs per renderer.

| | Limit | CPU (tiny-skia) | GPU (wgpu) |
|---|---|---|---|
| Memory, menu closed (PSS) | | 9.5 MiB | 32.4-37.9 MiB |
| Memory, menu open (PSS) | 120 MiB | 15.6 MiB | 34.1-38.7 MiB |
| Graphics memory, not part of PSS | | none | 96 MiB |
| CPU, menu closed | 0.5% | 0.00% | 0.00% |
| CPU, menu open (blinking cursor) | 0.5% | 0.20-0.25% | 0.40-0.55% |
| Menu opening, median of 22 | 100 ms | 25-31 ms | 24-27 ms |
| Menu opening, worst | | 46 ms | 48 ms |
| Growth after 20 reopenings | 5 MiB | 2.1 MiB | 0.1-0.9 MiB |
| Outside click closes, typing works, sharp text | yes | yes | yes |

CPU rendering costs less on every count except growth, so Phase 2 starts with it. Three cautions:

- Animations are not measured. Redrawing a large area every frame is where a CPU renderer is weakest.
- Opening time runs from releasing the button to handing the frame to the host. The screen adds one or
  two frames.
- The spike uses `iced_exwlshell` 0.20.1. Versions 0.21.x do not compile with our Rust 1.93.1, so
  using them needs a compiler update first.

## Compositor

| | |
|---|---|
| Memory with one terminal at 2560x1600 | 30 MiB PSS, plus 63 MiB graphics memory |
| Xwayland, one idle instance | 26 MiB PSS |
| CPU while idle | 0.00% over 20 s |
| Clean development build | 327 s |
| Rebuild after touching one source file | 1.4 s |

For comparison, `gnome-shell` used 205 MiB PSS at the same moment, but it runs the whole session.

## Applications

| Application | Kind | Tried |
|---|---|---|
| foot, Alacritty | Wayland | Input, move, resize, maximize, minimize, close |
| Firefox (snap) | Wayland | Page, typing, main menu, maximize and restore |
| gedit | GTK, Wayland | Typing, tooltip, maximize, "save changes" dialog |
| Falkon | Qt, Wayland | Page, maximize, close |
| Alacritty, a Tk program | X11 | Input, menus, move, resize, maximize, clipboard both ways |

Input came from scripts. The project author also tried the session by hand and judged it very good.
Hardware display output, several monitors and touchpads belong to Phase 1b and later.

## Known gaps

- New windows and dialogs open near the top left; dialogs are not centered on their parent.
- Clicking outside a menu closes it but does not reach the window below. Windows passes the click on.
- No middle-click paste, drag icons, input methods or title bars drawn by the compositor. Applications
  draw their own title bars.
- Fullscreen requests are ignored, so F11 and fullscreen video do nothing. X11 applications cannot
  bring themselves to the front.
- X11 applications that change their title or colors a thousand times a second make the session
  sluggish. An X11 application can also take over a drag that began in another window.
- The cursor always has the host's default shape.
- The GitHub workflow has not run yet; there is no remote repository.

## Test output

`scripts/check.sh` and `scripts/smoke.sh`:

```
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 23 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
PASS case_alacritty
PASS case_busy_client
PASS case_client_killed
PASS case_drag_moves
PASS case_drag_resizes
PASS case_drag_unmaximizes
PASS case_focus_next
PASS case_foot
PASS case_host_resize
PASS case_host_unfocus
PASS case_idle
PASS case_idle_client
PASS case_killed_mid_drag
PASS case_layer
PASS case_layer_closes_menu
PASS case_layer_killed
PASS case_layer_new_window
PASS case_layer_order
PASS case_maximize_keys
PASS case_minimize_restore_close
PASS case_quit_key
PASS case_resize_top
PASS case_scale
PASS case_x11
PASS case_x11_clipboard
PASS case_x11_dies
PASS case_x11_drag
PASS case_x11_input
PASS case_x11_missing
PASS case_x11_reopen
```
