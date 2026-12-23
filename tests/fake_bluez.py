"""The fake BlueZ of python3-dbusmock, with paired devices that take a moment to connect.

The mouse is connected, the headphones can be, and the speaker is out of reach. There is also a
television of somebody else, which is not paired.
"""

import time

import dbus

import dbusmock
from dbusmock import mockobject
from dbusmock.templates import bluez5 as upstream
from dbusmock.templates.bluez5 import *  # noqa: F403
from dbusmock.templates.bluez5 import DEVICE_IFACE


@dbus.service.method(DEVICE_IFACE, in_signature="", out_signature="")
def Connect(device):
    time.sleep(0.4)
    if device.props[DEVICE_IFACE]["Alias"] == "Speaker":
        raise dbus.exceptions.DBusException("br-connection-page-timeout", name="org.bluez.Error.Failed")
    device.UpdateProperties(DEVICE_IFACE, {"Connected": dbus.Boolean(True)})


@dbus.service.method(DEVICE_IFACE, in_signature="", out_signature="")
def Disconnect(device):
    device.UpdateProperties(DEVICE_IFACE, {"Connected": dbus.Boolean(False)})


def load(mock, parameters):
    upstream.load(mock, parameters)
    # Those of the template do not change the property.
    upstream.Connect, upstream.Disconnect = Connect, Disconnect
    # The template expects itself there, but is only listed after this function.
    mockobject.objects.setdefault("/", mock)
    upstream.AddAdapter(mock, "hci0", "Computer")
    for number, name in enumerate(("Speaker", "Mouse", "Headphones", "Television")):
        address = f"00:00:00:00:00:{number:02d}"
        device = dbusmock.get_object(upstream.AddDevice(mock, "hci0", address, name))
        paired = name != "Television"
        device.UpdateProperties(
            DEVICE_IFACE,
            {"Paired": dbus.Boolean(paired), "Connected": dbus.Boolean(name == "Mouse")},
        )
