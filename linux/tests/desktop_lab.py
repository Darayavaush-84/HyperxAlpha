"""Verifica di integrazione privata. Uso da linux con python3 -IB tests/desktop_lab.py."""

import json
import os
import subprocess as sp
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.resolve()))
import audio_engine_lab as lab
import continuity

SOURCE = "alsa_input.usb-HyperX-test.mono"
MIC = """{ capture.props = {
            stream.dont-remix = true
            audio.channels = 1
            audio.position = [ MONO ]
            node.autoconnect = false
          }
          playback.props = {
            node.name = alsa_input.usb-HyperX-test.mono
            media.class = Audio/Source
            alsa.components = "USB03f0:098d"
            device.api = alsa
            device.bus = usb
            device.class = sound
            api.alsa.pcm.stream = capture
            audio.channels = 1
            audio.position = [ MONO ]
            priority.session = 1500 } }"""


def notifications():
    import dbus.mainloop.glib
    import dbus.service
    from gi.repository import GLib

    name = "org.freedesktop.Notifications"
    assert os.environ["DBUS_SESSION_BUS_ADDRESS"].startswith(
        "unix:path=" + os.environ["HOME"] + "/bus"
    )
    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()

    class Listener(dbus.service.Object):
        @dbus.service.method(name, out_signature="as")
        def GetCapabilities(self):
            return ["body"]

        @dbus.service.method(name, out_signature="ssss")
        def GetServerInformation(self):
            return ("Test", "Test", "1", "1.2")

        @dbus.service.method(name, in_signature="susssasa{sv}i", out_signature="u")
        def Notify(self, app, previous, icon, title, body, actions, hints, timeout):
            assert app == "HyperX Alpha" and hints.get("suppress-sound")
            with open(Path(os.environ["HOME"], "delivered"), "a") as out:
                print(body, file=out)
            return 1

    _server = Listener(
        dbus.service.BusName(name, bus), "/org/freedesktop/Notifications"
    )
    Path(os.environ["HOME"], "ready").touch()
    GLib.MainLoop().run()


def compile_tests():
    build = sp.check_output(
        [
            "cargo",
            "test",
            "--no-default-features",
            "--locked",
            "--lib",
            "--test",
            "studio",
            "--no-run",
            "--message-format=json",
        ]
    )
    return {
        m["target"]["name"]: m["executable"]
        for m in map(json.loads, build.splitlines())
        if m.get("executable")
    }


def pulse_channels(binary):
    # Emulate games using the default Pulse server with 6 or 8 distinct channels.
    with lab.bridge(binary) as (edit, _):
        for mode, count in [("5.1", 6), ("7.1", 8)]:
            active, _ = edit({"action": "spatial", "spatial": mode})
            assert active["active"]
            name, _ = sorted(lab.filters())
            channel_map = "front-left,front-right,front-center,lfe,rear-left,rear-right"
            if count == 8:
                channel_map += ",side-left,side-right"
            args = [
                "pacat",
                "-p",
                "--rate=48000",
                "--channels=" + str(count),
                "--channel-map=" + channel_map,
                "--client-name=hyperxlab",
            ]
            with open("/dev/zero", "rb") as zeros, lab.process(args, stdin=zeros):
                lab.wait_for(lambda name=name: ("hyperxlab", name) in lab.links())
                items = lab.dump()
                ids = {
                    o["info"]["props"]["node.name"]: o["id"]
                    for o in items
                    if o["type"].endswith(":Node")
                }
                ports = {
                    o["id"]: o["info"]["props"]["port.name"]
                    for o in items
                    if o["type"].endswith(":Port")
                }
                links = [
                    o["info"]
                    for o in items
                    if o["type"].endswith(":Link")
                    and o["info"]["output-node-id"] == ids["hyperxlab"]
                ]
                # Pulse exposes an eight-port stream adapter for both modes.
                assert len(links) == 8
                assert {
                    ports[link["input-port-id"]].split("_")[-1] for link in links
                } == set(lab.CHANNELS[8].split(","))
                assert all(
                    link["input-node-id"] == ids[name]
                    and ports[link["output-port-id"]].split("_")[-1]
                    == ports[link["input-port-id"]].split("_")[-1]
                    for link in links
                ), links
            lab.wait_for(lambda: "hyperxlab" not in lab.nodes())
        edit("stop")
        lab.wait_for(lambda: not lab.filters())
        print("Pulse 5.1 e 7.1, tutti i canali arrivano agli ingressi previsti")


def run():
    bins = compile_tests()
    binary = lab.build()
    with lab.isolated():
        private = Path(os.environ["HOME"])
        assert os.environ["PIPEWIRE_REMOTE"] == "hyperx-alpha-lab"
        assert private == Path(os.environ["XDG_RUNTIME_DIR"])
        os.environ["PULSE_SERVER"] = "unix:" + str(private / "pulse/native")
        os.environ["DBUS_SESSION_BUS_ADDRESS"] = "unix:path=" + str(private / "bus")
        with (
            lab.process(["pipewire-pulse"], stderr=sp.DEVNULL),
            lab.process(
                ["pw-cli", "-m", "load-module", "libpipewire-module-loopback", MIC],
                stdout=sp.DEVNULL,
            ),
        ):
            lab.wait_for(lambda: (private / "pulse/native").is_socket())

            def other():
                sinks = json.loads(lab.call("pactl", "-f", "json", "list", "sinks"))
                return next(n["volume"] for n in sinks if n["name"] == lab.OTHER)

            original = other()
            lab.wait_for(lambda: SOURCE in lab.nodes())
            sp.run(
                [bins["hyperx_alpha"], "--exact", "mixer::isolated_mixer", "--ignored"],
                check=True,
                timeout=10,
            )
            assert other() == original
            print("Mixer, volume, mute e isolamento della seconda uscita confermati")
            pulse_channels(binary)
            continuity.verify(binary, 2, "7.1", 12, pulse=True)
            continuity.verify(binary, 8, "5.1", 12, pulse=True)
            with lab.process(
                [
                    "dbus-daemon",
                    "--session",
                    "--nofork",
                    "--address=" + os.environ["DBUS_SESSION_BUS_ADDRESS"],
                ]
            ):
                lab.wait_for(lambda: (private / "bus").is_socket())
                with lab.process([sys.executable, "-IB", __file__, "--alerts"]):
                    lab.wait_for(lambda: (private / "ready").exists())
                    sp.run(
                        [bins["studio"], "--exact", "private_studio", "--ignored"],
                        check=True,
                        timeout=20,
                    )
                    sent = (private / "delivered").read_text().splitlines()
                    messages = json.loads(
                        (
                            Path(__file__).resolve().parents[1] / "locales/de.json"
                        ).read_text()
                    )["messages"]
                    assert sent == [messages["notify_low"].replace("{level}", "9")], (
                        sent
                    )
                    lab.wait_for(lambda: not lab.filters())
                    assert other() == original and lab.default_sink() == lab.TARGET
                    print(
                        "Una notifica privata, riconnessione, riavvio e ripristino confermati"
                    )


if __name__ == "__main__":
    if sys.argv[1:] == ["--alerts"]:
        notifications()
    else:
        run()
