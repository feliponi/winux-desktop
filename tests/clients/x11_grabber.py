"""X11 test client that asks to be moved by the pointer 1.5 s after it opened, with or without a
pointer button held on it. Uses _NET_WM_MOVERESIZE like title bars drawn by applications do."""

import ctypes
import tkinter

x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XDefaultRootWindow.restype = ctypes.c_ulong
x11.XInternAtom.restype = ctypes.c_ulong
MOVE = 8


class ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
        ("padding", ctypes.c_long * 16),
    ]


def application_window(display):
    """The window that Tk presents to the window manager: the parent of its content."""
    ids = [ctypes.c_ulong() for _ in range(2)]
    children, count = ctypes.c_void_p(), ctypes.c_uint()
    content = ctypes.c_ulong(root.winfo_id())
    x11.XQueryTree(display, content, *map(ctypes.byref, (*ids, children, count)))
    return ids[1].value


def request_move():
    display = ctypes.c_void_p(x11.XOpenDisplay(None))
    target = x11.XDefaultRootWindow(display)
    event = ClientMessage(type=33, window=application_window(display), format=32)
    event.message_type = x11.XInternAtom(display, b"_NET_WM_MOVERESIZE", 0)
    event.data[:] = [0, 0, MOVE, 1, 1]
    x11.XSendEvent(display, ctypes.c_ulong(target), 0, ctypes.c_long(0x180000), ctypes.byref(event))
    x11.XFlush(display)
    print("grabber: asked to be moved", flush=True)


root = tkinter.Tk(className="grabber")
root.geometry("200x150")
root.after(1500, request_move)
root.mainloop()
