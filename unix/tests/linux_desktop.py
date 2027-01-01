#!/usr/bin/python3
"""Runs the Linux program against a pretend USB headset and a pretend desktop.

Needs root for /dev/uhid, python3-dbus, python3-gi and a session bus:

    sudo dbus-run-session -- unix/tests/linux_desktop.py path/to/novaglance
"""

import fcntl
import os
import struct
import subprocess
import sys
import tempfile
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

UHID_DESTROY, UHID_OUTPUT, UHID_CREATE2, UHID_INPUT2 = 1, 6, 11, 12
# One vendor report of 64 bytes each way, without a report number.
DESCRIPTOR = bytes.fromhex(
    "06c0ff0901a101150026ff00750895400901810295400901910295400901b102c0"
)


class Headset:
    """The two USB interfaces that the program uses."""

    def __init__(self):
        self.battery, self.on = 60, True
        self.values = {0x37: 15, 0x39: 0, 0x27: 0, 0xA3: 30, 0xAE: 10, 0x35: 1}
        self.changes = []
        self.questions = 0
        self.files = {}

    def plug_in(self):
        for number in (5, 3):
            file = os.open("/dev/uhid", os.O_RDWR | os.O_NONBLOCK)
            os.write(file, struct.pack(
                "<I128s64s64sHHIIII4096s", UHID_CREATE2, b"Arctis Nova 5",
                b"usb-test-1/input%d" % number, b"", len(DESCRIPTOR), 3,
                0x1038, 0x2232, 0, 0, DESCRIPTOR))
            GLib.io_add_watch(file, GLib.IO_IN, self.read, number)
            self.files[number] = file

    def unplug(self):
        for file in self.files.values():
            os.write(file, struct.pack("<I", UHID_DESTROY))
            os.close(file)
        self.files = {}

    def read(self, file, _, number):
        if self.files.get(number) != file:
            return False
        try:
            event = os.read(file, 4380)
        except BlockingIOError:
            return True
        if struct.unpack_from("<I", event)[0] == UHID_OUTPUT:
            size, = struct.unpack_from("<H", event, 4 + 4096)
            self.asked(event[4:4 + size])
        return True

    def asked(self, report):
        # The first byte is the report number, 0.
        assert len(report) == 65 and report[0] == 0, report.hex()
        command, value = report[1], report[2]
        if command in self.values:
            self.values[command] = value
            self.changes.append((command, value))
            return
        if command == 0x09:
            self.changes.append((command, value))
            return
        self.questions += 1
        answer = bytearray(64)
        answer[0] = command
        v = self.values
        if command == 0xB0:
            answer[1:5] = bytes([3 if self.on else 2, 2, self.battery, 3])
        elif command == 0x20:
            answer[61:64] = bytes([v[0x37], v[0x39], v[0x27]])
        elif command == 0xA0:
            answer[1:3] = bytes([v[0xA3], v[0xAE]])
        elif command == 0x36:
            answer[1] = v[0x35]
        else:
            raise AssertionError(f"unknown command {command:#x}")
        self.say(3, answer)

    def say(self, number, frame):
        data = bytes(frame).ljust(64, b"\0")
        os.write(self.files[number], struct.pack("<IH", UHID_INPUT2, 64) + data)

    def news(self):
        """Something happened; the program should look at once."""
        self.say(5, [0xB7])


class Watcher(dbus.service.Object):
    NAME = "org.kde.StatusNotifierWatcher"

    def __init__(self, bus):
        self.name = dbus.service.BusName(self.NAME, bus)
        super().__init__(self.name, "/StatusNotifierWatcher")
        self.item = None

    @dbus.service.method(NAME, in_signature="s", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, item, sender=None):
        self.item = item if not item.startswith("/") else sender

    @dbus.service.method("org.freedesktop.DBus.Properties", "ss", "v")
    def Get(self, _, name):
        return {"IsStatusNotifierHostRegistered": True, "ProtocolVersion": 0,
                "RegisteredStatusNotifierItems": dbus.Array([], "s")}[name]

    @dbus.service.method("org.freedesktop.DBus.Properties", "s", "a{sv}")
    def GetAll(self, _):
        return {"IsStatusNotifierHostRegistered": True}


class Popups(dbus.service.Object):
    NAME = "org.freedesktop.Notifications"

    def __init__(self, bus):
        self.name = dbus.service.BusName(self.NAME, bus)
        super().__init__(self.name, "/org/freedesktop/Notifications")
        self.shown = []

    @dbus.service.method(NAME, "susssasa{sv}i", "u")
    def Notify(self, app, replaces, icon, title, body, actions, hints, wait):
        self.shown.append((str(title), str(body), int(hints["urgency"])))
        print("popup:", *self.shown[-1], flush=True)
        return dbus.UInt32(1)


def main():
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    loop = GLib.MainContext.default()
    watcher, popups, headset = Watcher(bus), Popups(bus), Headset()

    def until(what, check, seconds=6):
        end = time.time() + seconds
        while time.time() < end:
            loop.iteration(False)
            result = check()
            if result:
                print("ok:", what, flush=True)
                return result
            time.sleep(0.005)
        raise AssertionError(f"never happened: {what}")

    def ask(object_path, interface, method, *arguments):
        """Without blocking, as the program may be waiting for us."""
        answer = []
        proxy = bus.get_object(watcher.item, object_path, introspect=False)
        proxy.get_dbus_method(method, interface)(
            *arguments, reply_handler=lambda *a: answer.append(a),
            error_handler=lambda e: answer.append(e))
        end = time.time() + 5
        while not answer and time.time() < end:
            loop.iteration(False)
        assert answer and isinstance(answer[0], tuple), answer
        return answer[0]

    def icon(name):
        return ask("/StatusNotifierItem", "org.freedesktop.DBus.Properties",
                   "Get", "org.kde.StatusNotifierItem", name)[0]

    def menu():
        """Every entry as (number, text, properties), submenus included."""
        def walk(entry):
            number, properties, children = entry
            yield int(number), str(properties.get("label", "")), properties
            for child in children:
                yield from walk(child)
        _, layout = ask("/MenuBar", "com.canonical.dbusmenu", "GetLayout",
                     dbus.Int32(0), dbus.Int32(-1), dbus.Array([], "s"))
        return list(walk(layout))

    def click(text, after=""):
        entries = menu()
        start = next(i for i, e in enumerate(entries) if e[1].startswith(after))
        number = next(e[0] for e in entries[start:] if e[1] == text)
        ask("/MenuBar", "com.canonical.dbusmenu", "Event", dbus.Int32(number),
            "clicked", dbus.String("", variant_level=1), dbus.UInt32(0))

    def says(text):
        return lambda: any(e[1].startswith(text) for e in menu())

    home = tempfile.mkdtemp()
    # Pretend helpers, so that the test needs no network and no browser.
    tools = os.path.join(home, "tools")
    os.mkdir(tools)
    opened = os.path.join(home, "opened")
    page = "https://github.com/gitzetazero/novaglance/releases"
    for name, does in (("curl", f"echo 'location: {page}/tag/v99.1.0'"),
                       ("xdg-open", f"echo \"$1\" > {opened}")):
        with open(os.path.join(tools, name), "w") as tool:
            tool.write(f"#!/bin/sh\n{does}\n")
        os.chmod(tool.name, 0o755)
    headset.plug_in()
    time.sleep(0.5)
    program = subprocess.Popen(
        [os.path.abspath(sys.argv[1])],
        env={**os.environ, "HOME": home, "XDG_CONFIG_HOME": home, "LANG": "en_US.UTF-8",
             "PATH": tools + ":" + os.environ["PATH"]})
    try:
        until("the icon registers", lambda: watcher.item)
        until("the battery shows", says("Nova 5: 60% · On battery"))
        until("the settings show", says("Mic volume: 15 / 15"))
        assert icon("Status") == "Active"
        pictures = icon("IconPixmap")
        assert [int(p[0]) for p in pictures] == [22, 44], pictures
        assert not popups.shown, popups.shown

        click("4 / 10", after="Sidetone")
        until("the headset gets the change", lambda: headset.changes == [(0x39, 4)])
        until("the menu follows", says("Sidetone: 4 / 10"))
        until("the headset keeps it", lambda: headset.changes[1:] == [(0x09, 0)])
        until("the warning pops up", lambda: [p[:2] for p in popups.shown] ==
              [("Sidetone", "Pull the mic out and turn the wheel down.")])
        popups.shown.clear()
        click("Volume limiter")
        until("the switch works", lambda: headset.changes[2:3] == [(0x27, 1)])

        click("Check for updates")
        until("a new version pops up", lambda: popups.shown ==
              [("Update available", "NovaGlance 99.1.0", 1)])
        until("the menu offers it", says("Update available: NovaGlance 99.1.0"))
        click("Update available: NovaGlance 99.1.0")
        until("its page opens", lambda: os.path.exists(opened) and
              open(opened).read() == page + "/latest\n")

        headset.battery = 62
        headset.news()
        until("charging pops up", lambda: popups.shown[-1:] ==
              [("Headset is charging", "62% charged", 1)])
        headset.on = False
        headset.news()
        until("switching off pops up", lambda: popups.shown[-1][0] == "Headset disconnected")
        assert icon("Status") == "Passive"
        headset.on, headset.battery = True, 15
        headset.news()
        until("a low battery pops up", lambda: popups.shown[-1] ==
              ("Headset battery is low", "15% left. Charge it soon.", 2))
        assert popups.shown[-2][0] == "Headset connected"

        headset.unplug()
        until("unplugging pops up", lambda: popups.shown[-1] ==
              ("Headset disconnected", "Dongle not plugged in", 1), 15)
        headset.plug_in()
        # The low battery was already announced.
        until("it comes back", lambda: popups.shown[-1] ==
              ("Headset connected", "15% left", 1), 15)

        click("Español")
        until("the language changes", says("Nova 5: 15% · Con batería"))
        click("Iniciar al abrir sesión")
        entry = os.path.join(home, "autostart/novaglance.desktop")
        until("it starts at login", lambda: os.path.exists(entry))
        print(open(entry).read())

        second = subprocess.run([sys.argv[1]], env={**os.environ, "XDG_CONFIG_HOME": home},
                                capture_output=True, text=True, timeout=5)
        assert "already running" in second.stderr, second

        def used():
            stat = open(f"/proc/{program.pid}/stat").read().rsplit(")", 1)[1].split()
            return (int(stat[11]) + int(stat[12])) * 1000 / os.sysconf("SC_CLK_TCK")

        def switches():
            total = 0
            for task in os.listdir(f"/proc/{program.pid}/task"):
                for line in open(f"/proc/{program.pid}/task/{task}/status"):
                    if "ctxt_switches" in line:
                        total += int(line.split()[1])
            return total

        before = used(), switches(), headset.questions
        end = time.time() + 30
        while time.time() < end:
            loop.iteration(False)
            time.sleep(0.01)
        print(f"30 s idle: {used() - before[0]:.0f} ms of CPU, {switches() - before[1]} "
              f"wake-ups, {headset.questions - before[2]} questions")
        memory = [l for l in open(f"/proc/{program.pid}/smaps_rollup")
                  if l.startswith(("Rss", "Private_Dirty"))]
        print("memory:", *" ".join(memory).split())

        try:
            click("Salir")
        except AssertionError as gone:
            # It may be gone before it answers.
            assert "without replying" in str(gone), gone
        until("it quits", lambda: program.poll() == 0)
    finally:
        program.kill()


main()
