# Winux Desktop website

The landing page at <https://feliponi.github.io/winux-desktop/>. Plain HTML, CSS and a little
JavaScript: no build step, no dependencies, no tracking.

    index.html              all content
    assets/css/styles.css   all styles; the colors are at the top
    assets/js/main.js       small-screen menu, current section, copy buttons
    assets/images/          captures of the desktop, waves, preview for shared links
    assets/icons/           the Winux symbol, also the tab icon

## Preview

    python3 -m http.server 8000 --directory website

Then open <http://localhost:8000/>. The published site lives below `/winux-desktop/`, so local
links must stay relative: `assets/...`, never `/assets/...`. To check that, serve it from the same path:

    mkdir -p /tmp/site && ln -sfn "$PWD/website" /tmp/site/winux-desktop
    python3 -m http.server 8000 --directory /tmp/site

and open <http://localhost:8000/winux-desktop/>.

## Deployment

A push to the **`website`** branch runs `.github/workflows/deploy-website.yml`, which publishes this
directory with the official GitHub Pages actions. Pushes to other branches do not publish anything.

It can also be started by hand under *Actions → deploy website → Run workflow*, with the `website`
branch selected. GitHub shows that button only once the workflow file is on the default branch, `main`.

### Settings needed once

1. *Settings → Pages → Build and deployment → Source*: choose **GitHub Actions**.
2. *Settings → Environments → github-pages → Deployment branches and tags*: make sure that `website`
   is allowed. GitHub creates this environment with only the default branch in it, and then rejects
   deployments from `website`. If the environment is not there yet, do step 1 first.
3. Push to `website`, or run the failed workflow again.

## Keeping it up to date

**Project status:** the section marked `PROJECT STATUS` in `index.html` follows
[`docs/STATUS.md`](../docs/STATUS.md). Move an `<li>` from one list to another and change the date.

**Captures:** all of them are real, taken from the nested session at scale 2 with the scripted input of
the test build (see `screenshot` in `scripts/smoke.sh`). The sound and battery picture uses the simulated
devices of `tests/fake_system.py`, and the text beside it says so. Before publishing a new one, check that
no user or computer name can be seen in a terminal.

The three pictures at the top (`start`, `desktop`, `switcher`) come from one session, so that
nothing jumps when changing between them. Take all three again together, at 2400x1500 and 1280x800. If the
Start button moves, adjust `.start-spot` in the styles.
