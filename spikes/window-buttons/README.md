# Window buttons

A throwaway test: can Files, Chrome and Firefox show the window buttons of Winux? Yes, see
[the plan](../../docs/superpowers/plans/2026-12-23-window-frames.md) (in Portuguese).

    target/debug/winux-compositor --command "spikes/window-buttons/app.sh winux chrome"

`plain` instead of `winux` shows the program as it is; `files` and `firefox` are the other choices.
Profiles and settings are temporary, below `target/spike-buttons`.

- Files and Chrome take a GTK theme and icons. Chrome needs its "Use GTK" setting.
- Firefox as a snap ignores the theme. It takes a `userChrome.css` in its profile.
- A photograph of `--input-script` holds the session up for about a second in a development build, so
  what follows it reaches the programs late.
