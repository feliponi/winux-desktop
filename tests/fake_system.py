"""Runs a command with fake system services, on a message bus of its own.

Usage: fake_system.py <directory> <command...>
The directory gets the address of the bus (`bus`) and a fake screen (`backlight/screen/brightness`).
There are networks and Bluetooth devices (see the other files here), a sound server with two outputs and two microphones,
and a battery with 80 percent. `fake_system.py <directory> battery <state> <percent> <present>`
changes the battery later, with the states of UPower: 1 is charging, 2 is discharging.
`fake_system.py <directory> crash` kills all services at once, and `restart` starts them again.
"""

import os
import pathlib
import signal
import subprocess
import sys
import time

import dbus
import dbus.bus

MOCK = "org.freedesktop.DBus.Mock"


def set_battery(bus, state, percent, present):
    upower = bus.get_object("org.freedesktop.UPower", "/org/freedesktop/UPower")
    upower.SetupDisplayDevice(
        dbus.UInt32(2), dbus.UInt32(state), dbus.Double(percent), 0.0, 0.0, 0.0,
        dbus.Int64(0), dbus.Int64(0), present, "", dbus.UInt32(1), dbus_interface=MOCK,
    )  # fmt: skip


def wait_for(bus, name):
    for _ in range(100):
        if bus.name_has_owner(name):
            return
        time.sleep(0.05)
    sys.exit(f"fake system: {name} did not start")


def start_services(directory, address, env):
    tests = pathlib.Path(__file__).absolute().parent
    sound = tests.parent / "scripts/test-sound-server.sh"
    (directory / "sound").unlink(missing_ok=True)
    running = [subprocess.Popen([sound, directory / "sound"])]
    session = "/org/freedesktop/login1/session/auto"
    for arguments in (
        ["--template", "upower"],
        ["--template", str(tests / "fake_networkmanager.py")],
        ["--template", str(tests / "fake_bluez.py")],
        ["org.freedesktop.login1", session, "org.freedesktop.login1.Session"],
    ):
        mock = [sys.executable, "-m", "dbusmock", "--system", *arguments]
        running.append(subprocess.Popen(mock, env=env, stdout=subprocess.DEVNULL))
    bus = dbus.bus.BusConnection(address)
    wait_for(bus, "org.freedesktop.login1")
    code = f"open('{directory}/backlight/' + args[1] + '/brightness', 'w').write(str(args[2]))"
    bus.get_object("org.freedesktop.login1", session).AddMethod(
        "org.freedesktop.login1.Session", "SetBrightness", "ssu", "", code, dbus_interface=MOCK
    )
    wait_for(bus, "org.freedesktop.UPower")
    set_battery(bus, 2, 80, True)
    return running


def stop(running):
    while running:
        process = running.pop()
        process.kill()
        process.wait()


def main(directory, command):
    screen = directory / "backlight/screen"
    screen.mkdir(parents=True, exist_ok=True)
    for name, value in {"type": "firmware", "max_brightness": 1000, "brightness": 500}.items():
        (screen / name).write_text(f"{value}\n")
    daemon = subprocess.Popen(
        ["dbus-daemon", "--session", "--nofork", "--nopidfile", "--print-address"],
        stdout=subprocess.PIPE, text=True,
    )  # fmt: skip
    running = []
    try:
        address = daemon.stdout.readline().strip()
        (directory / "bus").write_text(address)
        (directory / "pid").write_text(str(os.getpid()))
        env = os.environ | {
            "DBUS_SYSTEM_BUS_ADDRESS": address,
            "WINUX_BACKLIGHT": str(directory / "backlight"),
            "WINUX_RFKILL": str(directory / "rfkill"),
            "PULSE_SERVER": f"unix:{directory}/sound",
        }
        running += start_services(directory, address, env)
        signal.signal(signal.SIGUSR1, lambda *_: stop(running))
        signal.signal(signal.SIGUSR2, lambda *_: running.extend(start_services(directory, address, env)))
        return subprocess.call(command, env=env)
    finally:
        stop(running)
        daemon.kill()
        daemon.wait()


directory = pathlib.Path(sys.argv[1]).absolute()
if sys.argv[2] == "battery":
    connection = dbus.bus.BusConnection((directory / "bus").read_text())
    set_battery(connection, int(sys.argv[3]), float(sys.argv[4]), sys.argv[5] == "yes")
elif sys.argv[2] in ("crash", "restart"):
    number = signal.SIGUSR1 if sys.argv[2] == "crash" else signal.SIGUSR2
    os.kill(int((directory / "pid").read_text()), number)
else:
    sys.exit(main(directory, sys.argv[2:]))
