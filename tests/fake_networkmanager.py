"""The fake NetworkManager of python3-dbusmock, with Wi-Fi networks, and passwords that can be wrong.

The password of every network is "cassette". Connecting takes a moment, and a connection with a
wrong password fails, as it does in reality. "Phone" is known already, but its password has changed.
"""

import dbus
from gi.repository import GLib

import dbusmock
from dbusmock.templates.networkmanager import *  # noqa: F403
from dbusmock.templates.networkmanager import (
    ACTIVE_CONNECTION_IFACE,
    DEVICE_IFACE,
    MANAGER_IFACE,
    MANAGER_OBJ,
)
from dbusmock.templates import networkmanager as upstream

PASSWORD = "cassette"
# The template knows only one kind with a password, by this very number.
WPA2, ENTERPRISE = 0x100, 0x200
WIRELESS = "/org/freedesktop/NetworkManager/Devices/wifi"
SECURITY = "802-11-wireless-security"


def needs_password(connection):
    return SECURITY in dbusmock.get_object(connection).settings


def finish(manager, active, right):
    """The end of an attempt, some time after its start."""
    try:
        attempt = dbusmock.get_object(active)
    except KeyError:
        return False
    attempt.Set(ACTIVE_CONNECTION_IFACE, "State", dbus.UInt32(2 if right else 4))
    if not right:
        manager.RemoveActiveConnection(WIRELESS, active)
    return False


def activate(manager, connection, device, access_point):
    # A device has one connection at a time.
    for active in list(manager.Get(MANAGER_IFACE, "ActiveConnections")):
        manager.RemoveActiveConnection(device, active)
    active = upstream.activate_connection(manager, connection, device, access_point)
    dbusmock.get_object(active).Set(ACTIVE_CONNECTION_IFACE, "State", dbus.UInt32(1))
    settings = dbusmock.get_object(connection).settings
    right = not needs_password(connection) or settings[SECURITY].get("psk") == PASSWORD
    GLib.timeout_add(400, finish, manager, active, right)
    return active


def add_and_activate(manager, settings, device, access_point):
    connection, active = upstream.add_and_activate_connection(manager, settings, device, access_point)
    # The template shares one dictionary among all networks.
    saved = dbusmock.get_object(connection).settings
    if SECURITY in saved:
        saved[SECURITY] = {**saved[SECURITY], **settings.get(SECURITY, {})}
    manager.RemoveActiveConnection(device, active)
    return connection, activate(manager, connection, device, access_point)


def load(mock, parameters):
    upstream.load(mock, parameters)
    manager = dbusmock.get_object(MANAGER_OBJ)
    manager.activate_connection = activate
    manager.add_and_activate_connection = add_and_activate
    if parameters.get("empty"):
        return
    manager.AddWiFiDevice("wifi", "wlan0", 30)
    for name, ssid, strength, security in (
        ("home", "Home", 82, WPA2),
        ("home_upstairs", "Home", 35, WPA2),
        ("cafe", "Café", 55, 0),
        ("office", "Office", 40, ENTERPRISE),
        ("phone", "Phone", 60, WPA2),
        ("hidden", "", 90, WPA2),
    ):
        address = f"00:00:00:00:00:{len(manager.Get(MANAGER_IFACE, 'Devices')):02d}"
        manager.AddAccessPoint(WIRELESS, name, ssid, address, 2, 2425, 5400, strength, security)
    phone = dbusmock.get_object(manager.AddWiFiConnection(WIRELESS, "phone", "Phone", ""))
    phone.settings[SECURITY] = dict(phone.settings[SECURITY])
