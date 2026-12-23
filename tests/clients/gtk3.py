"""Two GTK windows: one leaves its title bar to the desktop, the other draws a header bar."""

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

for name in ("gtk-plain", "gtk-header"):
    GLib.set_prgname(name)
    window = Gtk.Window(title=name)
    window.set_default_size(400, 200)
    if name == "gtk-header":
        window.set_titlebar(Gtk.HeaderBar(title=name, show_close_button=True))
    window.show_all()
    # The name is read when the window is shown.
    while Gtk.events_pending():
        Gtk.main_iteration()
Gtk.main()
