"""X11 windows of several kinds, each with a class of its own. "Later" gives up its title bar after 1.5 s."""

import ctypes
import tkinter

x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XInternAtom.restype = ctypes.c_ulong
display = ctypes.c_void_p(x11.XOpenDisplay(None))


def application_window(window):
    """The window that Tk presents to the window manager: the parent of its content."""
    ids = [ctypes.c_ulong() for _ in range(2)]
    children, count = ctypes.c_void_p(), ctypes.c_uint()
    content = ctypes.c_ulong(window.winfo_id())
    x11.XQueryTree(display, content, *map(ctypes.byref, (*ids, children, count)))
    return ctypes.c_ulong(ids[1].value)


def set_decorations(window, decorations):
    name = ctypes.c_ulong(x11.XInternAtom(display, b"_MOTIF_WM_HINTS", 0))
    only_decorations = 2
    hints = (ctypes.c_long * 5)(only_decorations, 0, decorations, 0, 0)
    x11.XChangeProperty(display, application_window(window), name, name, 32, 0, hints, 5)
    x11.XSync(display, 0)


root = tkinter.Tk(className="plain")
root.geometry("300x200")
for name, kind, decorations in (
    ("Dialog", "dialog", None),
    ("Splash", "splash", None),
    ("Bare", "normal", 0),
    # All parts but the title.
    ("Untitled", "normal", 1 | 8),
    ("Titled", "normal", 2 | 8),
    ("Later", "normal", None),
):
    window = tkinter.Toplevel(root, class_=name)
    window.withdraw()
    window.geometry("300x200")
    window.attributes("-type", kind)
    window.update()
    if decorations is not None:
        set_decorations(window, decorations)
    window.deiconify()
    window.update()
root.after(1500, lambda: set_decorations(window, 0))
root.mainloop()
