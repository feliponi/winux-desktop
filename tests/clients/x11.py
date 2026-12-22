"""X11 test client. Prints what reaches it. `c` copies text, `v` prints the clipboard, `e` toggles fullscreen."""

import tkinter

root = tkinter.Tk(className="tkclient")
root.geometry("300x200")


def say(*words):
    print("tk:", *words, flush=True)


def paste():
    try:
        return root.clipboard_get()
    except tkinter.TclError:
        return "(empty)"


def on_key(event):
    say("key", event.keysym)
    if event.keysym == "c":
        root.clipboard_clear()
        root.clipboard_append("x11-text")
    elif event.keysym == "e":
        root.attributes("-fullscreen", not root.attributes("-fullscreen"))
    elif event.keysym == "v":
        say("clipboard", paste())


def on_configure(event):
    if event.widget is root:
        say(f"size {event.width}x{event.height}")


bar = tkinter.Menu(root)
menu = tkinter.Menu(bar, tearoff=False, postcommand=lambda: say("menu opened"))
menu.add_command(label="First entry", command=lambda: say("menu item chosen"))
bar.add_cascade(label="File", menu=menu)
root.config(menu=bar)
root.bind("<Key>", on_key)
root.bind("<Configure>", on_configure)
canvas = tkinter.Canvas(root, background="#208040")
canvas.pack(fill="both", expand=True)
canvas.bind("<Button-1>", lambda event: say("click"))
root.mainloop()
