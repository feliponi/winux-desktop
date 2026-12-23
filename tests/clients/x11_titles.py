"""X11 client whose window names are malformed: NUL bytes, three class parts, and a very long title."""

import ctypes
import time

x11 = ctypes.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
display = ctypes.c_void_p(x11.XOpenDisplay(None))
x11.XDefaultRootWindow.restype = ctypes.c_ulong
root = ctypes.c_ulong(x11.XDefaultRootWindow(display))
x11.XCreateSimpleWindow.restype = ctypes.c_ulong
window = ctypes.c_ulong(x11.XCreateSimpleWindow(display, root, 0, 0, 300, 200, 0, 0, 0x208040))
x11.XInternAtom.restype = ctypes.c_ulong


def atom(name):
    return ctypes.c_ulong(x11.XInternAtom(display, name, 0))


def change(name, kind, data):
    x11.XChangeProperty(display, window, atom(name), atom(kind), 8, 0, data, len(data))
    x11.XFlush(display)


change(b"WM_CLASS", b"STRING", b"odd\0Oddclient\0more\0")
change(b"_NET_WM_NAME", b"UTF8_STRING", b"first\0second\0")
x11.XMapWindow(display, window)
x11.XFlush(display)
time.sleep(2.5)
change(b"_NET_WM_NAME", b"UTF8_STRING", "é".encode() * 4000)
print("titles: long title set", flush=True)
time.sleep(60)
