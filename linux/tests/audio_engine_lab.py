"""Private PipeWire + WirePlumber test. No host socket, ALSA nodes or audio files.

From linux/: python3 -IB tests/audio_engine_lab.py [--stress]
Needs NumPy, pw-cat, pw-link, WirePlumber's policy profile and libmysofa.
"""

import argparse
import json
import os
import select
import subprocess as sp
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

import numpy as np

TARGET = "alsa_output.usb-HyperX-test.stereo"
OTHER = "other-output"
SERVER = """
context.properties = {
    core.daemon = true
    core.name = hyperx-alpha-lab
    default.clock.rate = 48000
    default.clock.quantum = 256
}
context.spa-libs = {
    audio.convert.* = audioconvert/libspa-audioconvert
    support.* = support/libspa-support
}
context.modules = [
    { name = libpipewire-module-protocol-native }
    { name = libpipewire-module-metadata }
    { name = libpipewire-module-spa-node-factory }
    { name = libpipewire-module-client-node }
    { name = libpipewire-module-client-device }
    { name = libpipewire-module-access }
    { name = libpipewire-module-adapter }
    { name = libpipewire-module-link-factory }
    { name = libpipewire-module-session-manager }
]
context.objects = [
    { factory = spa-node-factory args = {
        factory.name = support.node.driver
        node.name = Dummy-Driver
        priority.driver = 200000
    } }
    { factory = adapter args = {
        factory.name = support.null-audio-sink
        node.name = alsa_output.usb-HyperX-test.stereo
        media.class = Audio/Sink
        alsa.components = "USB03f0:098d"
        device.api = alsa
        device.bus = usb
        device.class = sound
        api.alsa.pcm.stream = playback
        audio.channels = 2
        audio.position = [ FL FR ]
        priority.session = 1500
    } }
    { factory = adapter args = {
        factory.name = support.null-audio-sink
        node.name = other-output
        media.class = Audio/Sink
        audio.position = [ FL FR ]
        priority.session = 1000
    } }
]
"""


def build():
    cmd = [
        "cargo",
        "test",
        "--locked",
        "--no-default-features",
        "--no-run",
        "--test",
        "audio_engine",
        "--message-format=json",
    ]
    data = sp.check_output(cmd, cwd=Path(__file__).resolve().parents[1])
    return next(
        r["executable"]
        for r in map(json.loads, data.splitlines())
        if r.get("executable") and r["target"]["name"] == "audio_engine"
    )


@contextmanager
def process(args, **kw):
    with sp.Popen(args, **kw) as child:
        try:
            yield child
        finally:
            if child.poll() is None:
                child.terminate()
            try:
                child.wait(timeout=2)
            except sp.TimeoutExpired:
                child.kill()


def wait_for(check, seconds=3):
    start = time.monotonic()
    while time.monotonic() - start < seconds:
        if result := check():
            return result
        time.sleep(0.02)
    raise AssertionError(f"Timeout waiting for {check}")


def call(*args):
    return sp.check_output(args, timeout=3)


def dump():
    return json.loads(call("pw-dump", "-N", "-i", "0"))


def nodes():
    return {
        o["info"]["props"]["node.name"]: o["id"]
        for o in dump()
        if o["type"].endswith(":Node")
    }


def filters():
    return [name for name in nodes() if name.startswith("hyperx-alpha.")]


def links():
    graph = dump()
    names = {
        o["id"]: o["info"]["props"]["node.name"]
        for o in graph
        if o["type"].endswith(":Node")
    }
    return {
        (names.get(o["info"]["output-node-id"]), names.get(o["info"]["input-node-id"]))
        for o in graph
        if o["type"].endswith(":Link") and o["info"]["state"] == "active"
    }


def default_sink():
    for o in dump():
        if o["type"].endswith(":Metadata") and o["props"]["metadata.name"] == "default":
            for entry in o["metadata"]:
                if entry["key"] == "default.audio.sink":
                    return entry["value"]["name"]


@contextmanager
def isolated():
    # Build beforehand. Every subsequent subprocess inherits this private ENV.
    with tempfile.TemporaryDirectory(prefix="hx-lab-") as tmp:
        os.environ.clear()
        os.environ.update(
            PATH="/usr/bin",
            LANG="C.UTF-8",
            HOME=tmp,
            XDG_RUNTIME_DIR=tmp,
            XDG_CONFIG_HOME=tmp,
            XDG_STATE_HOME=tmp,
            PIPEWIRE_RUNTIME_DIR=tmp,
            PIPEWIRE_REMOTE="hyperx-alpha-lab",
            DBUS_SESSION_BUS_ADDRESS="unix:path=" + tmp + "/no-session",
            DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + tmp + "/no-system",
        )
        config = Path(tmp, "lab.conf")
        config.write_text(SERVER)
        with process(["pipewire", "-c", str(config)]):
            wait_for(lambda: Path(tmp, "hyperx-alpha-lab").is_socket())
            # Policy only. No machine audio, video or Bluetooth monitoring.
            with process(["wireplumber", "-p", "policy"], stderr=sp.DEVNULL):
                wait_for(lambda: default_sink() == TARGET)
                assert set(nodes()) == {"Dummy-Driver", TARGET, OTHER}
                yield


@contextmanager
def bridge(binary):
    args = [
        binary,
        "--exact",
        "isolated_client",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ]
    with process(args, stdin=sp.PIPE, stdout=sp.PIPE) as test:

        def edit(command, ok=True):
            raw = command if isinstance(command, str) else json.dumps(command)
            test.stdin.write((raw + "\n").encode())
            test.stdin.flush()
            data = b""
            while b"HX-RESULT " not in data or not data.endswith(b"\n"):
                assert select.select([test.stdout], [], [], 7)[0], data
                chunk = os.read(test.stdout.fileno(), 65536)
                assert chunk, data
                data += chunk
            reply = json.loads(data.split(b"HX-RESULT ")[1])
            assert ("Ok" in reply["result"]) == ok, reply
            return reply["result"].get("Ok"), reply["plan"]

        yield edit, test


@contextmanager
def player(name, target):
    args = [
        "pw-cat",
        "-p",
        "--raw",
        "--target",
        target,
        "--channels",
        "2",
        "--latency",
        "256",
        "-P",
        "{ node.name = " + name + " }",
        "-",
    ]
    with open("/dev/zero", "rb") as silence, process(args, stdin=silence):
        yield


def test_routing(binary):
    with (
        bridge(binary) as (edit, test),
        player("existing", "auto"),
        player("speaker", OTHER),
    ):
        before = {("existing", TARGET), ("speaker", OTHER)}
        wait_for(lambda: links() == before)
        edit({"action": "enable", "enabled": True})
        assert not filters()
        state, _ = edit({"action": "select", "name": "Balanced"})
        assert state["active"] and state["channels"] == 2 and state["target"] == TARGET
        capture, output = sorted(filters())
        assert default_sink() == TARGET
        routed = {("existing", capture), (output, TARGET), ("speaker", OTHER)}
        wait_for(lambda: links() == routed)
        with player("gaming", TARGET):
            wait_for(lambda: links() == routed | {("gaming", capture)})
            edit({"action": "select", "name": "Gaming"})
            assert set(filters()) == {capture, output} and links() == routed | {
                ("gaming", capture)
            }
        edit("stop")
        wait_for(lambda: not filters() and links() == before)
        edit({"action": "select", "name": "Voice Chat"})
        wait_for(lambda: filters())
        test.kill()
        test.wait(timeout=2)
        wait_for(lambda: not filters() and links() == before)
        assert default_sink() == TARGET
    print(
        "OK  Routing, stream esistenti, aggiornamento in diretta, bypass e arresto improvviso"
    )


CHANNELS = {2: "FL,FR", 6: "FL,FR,FC,LFE,RL,RR", 8: "FL,FR,FC,LFE,RL,RR,SL,SR"}
FORMAT = ["--rate", "48000", "--format", "f32", "--raw", "--latency", "256"]


def record(signal, target=TARGET):
    # Connect *explicitly* to both monitors. Automated routing of a sink monitor
    # would capture the smart filter's input instead of the processed samples.
    capture, _ = sorted(filters())
    recorder = [
        "pw-cat",
        "-r",
        "--target",
        "0",
        *FORMAT,
        "--channels",
        "4",
        "--channel-map",
        "FL,FR,RL,RR",
        "-P",
        "{ node.name = meter stream.dont-remix = true }",
        "-",
    ]
    with tempfile.TemporaryFile() as output:
        with process(recorder, stdout=output):
            wait_for(lambda: b"meter:input_RR" in call("pw-link", "-i"))
            for port in ["L", "R"]:
                call("pw-link", capture + ":monitor_F" + port, "meter:input_F" + port)
                call("pw-link", TARGET + ":monitor_F" + port, "meter:input_R" + port)
            channels = signal.shape[1]
            args = [
                "pw-cat",
                "-p",
                "--target",
                target,
                *FORMAT,
                "--channels",
                str(channels),
                "--channel-map",
                CHANNELS[channels],
                "-",
            ]
            sp.run(args, input=signal.astype("f").tobytes(), timeout=6, check=True)
            time.sleep(0.08)
        output.seek(0)
        data = np.frombuffer(output.read(), dtype="f").reshape(-1, 4)
    assert np.isfinite(data).all() and len(data) >= len(signal)
    return data[:, :2], data[:, 2:]


def impulses(channels, target=TARGET):
    spacing = 12288 if channels == 2 else 4800
    signal = np.zeros((spacing * (channels + 1) + 9600, channels))
    for ch in range(channels):
        signal[9600 + ch * spacing, ch] = 0.25
    ref, result = record(signal, target)
    start = np.argmax(ref[:, 0])
    assert abs(ref[start, 0] - 0.25) < 1e-5
    delay = np.argmax(abs(result[start - 512 : start + 2048, 0])) - 512
    assert -1 <= delay <= 512, delay
    print(
        f"  {channels} canali, differenza tra picchi ingresso/uscita {delay} campioni"
    )
    # Keep a small margin around each pulse for the individual HRTF delays.
    base = start + delay - 128
    return np.array(
        [
            result[base + ch * spacing : base + (ch + 1) * spacing] / 0.25
            for ch in range(channels)
        ]
    )


def profile_error(plan, measured):
    frequencies = np.array([32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000])
    omega = 2 * np.pi * frequencies / 48000
    z = np.exp(-1j * omega)
    expected = 10 ** (plan["preamp_db"] / 20) * np.ones_like(z)
    for w, db in zip(omega, plan["gains_db"]):
        alpha = np.sin(w) / (2 * np.sqrt(2))
        gain = 10 ** (db / 40)
        base = 1 - 2 * np.cos(w) * z + z**2
        expected *= (base + gain * alpha * (1 - z**2)) / (
            base + alpha / gain * (1 - z**2)
        )
    basis = np.exp(-1j * omega[:, None] * np.arange(measured.shape[1]))
    errors = []
    for side in [0, 1]:
        assert abs(measured[side, :, 1 - side]).max() < 0.001
        response = basis @ measured[side, :, side]
        errors.extend(abs(20 * np.log10(abs(response / expected))))
    return max(errors)


def test_audio(binary):
    profiles = [
        "Balanced",
        "Gaming",
        "Voice Chat",
        "Bass Boost",
        "Bass Cut",
        "Treble Boost",
        "Treble Cut",
    ]
    with bridge(binary) as (edit, _):
        edit({"action": "enable", "enabled": True})
        for name in profiles:
            state, plan = edit({"action": "select", "name": name})
            assert state["active"] and state["channels"] == 2
            error = profile_error(plan, impulses(2))
            print(f"  {name}, errore massimo alle 10 frequenze {error:.4f} dB")
            assert error < 0.20, error

        # Stress the final guard with above-full-scale floats on the private bus.
        _, ceiling = record(np.ones((14400, 2)) * 8.0)
        assert 0.96 <= abs(ceiling).max() < 0.981
        original = sorted(filters())
        edit({"action": "select", "name": "Flat"})
        assert sorted(filters()) == original
        stereo_responses = []
        for mode, channels in [("5.1", 6), ("7.1", 8)]:
            state, _ = edit({"action": "spatial", "spatial": mode})
            assert state["active"] and state["channels"] == channels
            response = impulses(channels)
            # The direct fronts arrive together, before the room. Unequal
            # reflection times should not shift the level to one ear.
            assert 0.90 < response[0, 128, 0] <= 1.0
            assert abs(response).max() * 0.25 < 0.98
            assert sorted(filters()) == original
            if channels == 6:
                full = impulses(8)
                assert np.max(abs(full[:6] - response)) < 0.001
                assert np.max(abs(full[4:6] - full[6:])) < 0.001
            else:
                assert np.max(abs(response[4:6] - response[6:])) > 0.05
            # This exercises the dynamic stereo limiter rather than adding
            # independent low-level impulse responses past the clipping point.
            t = np.arange(36000) / 48000
            test = np.repeat((0.95 * np.sin(2 * np.pi * 125 * t))[:, None], 8, axis=1)
            _, limited = record(test)
            assert 0.90 < abs(limited).max() < 0.981, abs(limited).max()
            print(f"  Otto ingressi in fase, picco limitato a {abs(limited).max():.4f}")
            powers = np.linalg.norm(response, axis=1)
            assert powers.min() > 0.005
            assert np.max(abs(response[0, :310] - response[1, :310, ::-1])) < 0.001
            assert abs(powers[0, 0] - powers[1, 1]) < 0.01
            assert powers[0, 0] > 3 * powers[0, 1]
            for index in range(4, channels, 2):
                left, right = response[index : index + 2]
                assert np.max(abs(left - right[:, ::-1])) < 0.001
                assert powers[index, 0] > 1.2 * powers[index, 1]
                assert np.argmax(abs(left[:, 0])) < np.argmax(abs(left[:, 1]))
            assert np.max(abs(response[2:4, :, 0] - response[2:4, :, 1])) < 0.001
            bass = np.abs(np.fft.rfft(response[3, :, 0]))
            assert bass[6] > 20 * bass[100]
            # A normal auto-routed stereo application must remain audible.
            stereo = impulses(2, "auto")
            stereo_responses.append(stereo)
            assert np.min(np.linalg.norm(stereo, axis=1)) > 0.01
            assert np.max(abs(stereo[:, :4000] - response[:2, :4000])) < 0.001
            # At zero the two-channel input must stay dry, while actual
            # center, LFE, side and rear impulses retain their direction.
            edit({"action": "ambience", "amount": 0})
            dry = impulses(channels)
            expected = np.zeros_like(dry[:2])
            expected[0, 128, 0] = expected[1, 128, 1] = 1
            assert np.max(abs(dry[:2] - expected)) < 0.001
            assert np.max(abs(dry[2:] - response[2:])) < 0.001
            edit({"action": "ambience", "amount": 70})
            edit({"action": "select", "name": "Gaming"})
            assert edit("status")[0]["active"]
            edit({"action": "select", "name": "Flat"})
        assert np.linalg.norm(stereo_responses[0] - stereo_responses[1]) > 0.15
        edit({"action": "spatial", "spatial": "stereo"})
        assert sorted(filters()) == original
        # Same route, no spatial processing in Stereo.
        x = np.random.default_rng(42).normal(0, 0.07, (48000, 2))
        ref, out = record(x)
        assert np.max(abs(ref[:-240] - out[240:])) < 1e-5
        edit("stop")
        wait_for(lambda: not filters())
    print("OK  Sette profili stereo, protezione picchi, 5.1 e 7.1 binaurali")


def test_ambience(binary):
    """Distinguish a real stereo-input change from a gain-only difference."""
    rng = np.random.default_rng(42)
    n = 24000
    spectrum = 1 / np.sqrt(np.maximum(40, np.fft.rfftfreq(n, 1 / 48000)))

    def pink():
        x = np.fft.irfft(spectrum * np.fft.rfft(rng.normal(size=n)))
        return x * 0.045 / np.std(x)

    # Centered, narrowly panned, uncorrelated and almost opposite signals.
    cases = []
    for spread in [0, 0.2, 1, 10]:
        mid, side = pink(), pink() * spread
        cases.append(np.column_stack([mid + side, mid - side]) / np.hypot(1, spread))
    signal = np.concatenate(cases)
    padded = np.pad(signal, ((9600, 9600), (0, 0)))
    measured = {}
    with bridge(binary) as (edit, _):
        for mode in ["5.1", "7.1"]:
            edit({"action": "spatial", "spatial": mode})
            previous = 1
            for value in [70, 100, 0]:
                state, plan = edit({"action": "ambience", "amount": value})
                assert state["active"] and plan["ambience"] == value
                ref, out = record(padded, "auto")
                start = np.argmax(abs(ref[:, 0])) - np.argmax(abs(signal[:, 0]))
                assert np.max(abs(ref[start : start + len(signal)] - signal)) < 1e-5
                y = out[start + 240 : start + 240 + len(signal)]
                if value == 0:
                    assert np.max(abs(y - signal)) < 1e-5
                    continue
                errors = []
                blocks = np.split(y, len(cases))
                for x, z in zip(cases, blocks, strict=True):
                    x, z = x[4800:-960], z[4800:-960]
                    errors.append(10 * np.log10(np.mean(z**2) / np.mean(x**2)))
                center = blocks[0][4800:-960]
                corr = np.corrcoef(center.T)[0, 1]
                levels = np.mean(center**2, axis=0)
                print(
                    f"  {mode} al {value}%, correlazione al centro {corr:.3f}, "
                    f"scarti di livello in dB {np.round(errors, 2)}"
                )
                assert max(map(abs, errors)) < 0.45
                assert abs(10 * np.log10(levels[0] / levels[1])) < 0.35
                assert 0.4 < corr < previous - 0.04
                measured[mode, value] = (corr, center)
                previous = corr
        for value in [70, 100]:
            corr5, x = measured["5.1", value]
            corr7, y = measured["7.1", value]
            assert corr7 < corr5 - 0.04
            assert np.linalg.norm(x - y) > 0.4 * np.linalg.norm(x)
        edit("stop")
        wait_for(lambda: not filters())
    print("OK  Ambiente su due canali, differenze tra modalità e ritorno a zero")


def test_disconnect(binary):
    # The explicitly chosen other sink must stay the default before, during
    # and after a receiver disconnect. No host configuration is involved.
    call("wpctl", "set-default", str(nodes()[OTHER]))
    wait_for(lambda: default_sink() == OTHER)
    with bridge(binary) as (edit, _), player("system", "auto"):
        edit({"action": "spatial", "spatial": "5.1"})
        capture, output = sorted(filters())
        with player("phones", TARGET):
            expected = {("system", OTHER), ("phones", capture), (output, TARGET)}
            wait_for(lambda: links() == expected)
            assert default_sink() == OTHER
        call("pw-cli", "destroy", str(nodes()[TARGET]))
        state, _ = edit("status")
        assert state["error"] and not state["active"]
        wait_for(lambda: not filters() and links() == {("system", OTHER)})
        edit({"action": "spatial", "spatial": "7.1"}, ok=False)
        assert not filters()
        fixture = SERVER.split("factory = adapter args = ")[1].split("} }")[0]
        call("pw-cli", "create-node", "adapter", fixture + " object.linger = true }")
        wait_for(lambda: TARGET in nodes())
        state, _ = edit({"action": "spatial", "spatial": "7.1"})
        assert state["active"] and state["channels"] == 8
        assert default_sink() == OTHER
        capture, _ = sorted(filters())
        # A foreign change of our DSP must not appear as a confirmed setting.
        call(
            "pw-cli",
            "set-param",
            capture,
            "Props",
            '{ params = [ "preL:Mult" 0.125 ] }',
        )
        state, _ = edit("status")
        assert state["error"] and not state["active"]
        wait_for(lambda: not filters() and links() == {("system", OTHER)})
    print(
        "OK  Altra uscita predefinita, scollegamento, riconnessione e rilettura dei controlli"
    )


def filter_stats(capture, engine):
    graph = dump()
    client = next(
        o["info"]["props"]["client.id"]
        for o in graph
        if o.get("info", {}).get("props", {}).get("node.name") == capture
    )
    pid = next(
        o["info"]["props"]["application.process.id"] for o in graph if o["id"] == client
    )
    path = Path("/proc", str(pid), "stat")

    def stats():
        fields = path.read_text().split()
        assert int(fields[3]) == engine.pid
        ticks = int(fields[13]) + int(fields[14])
        return ticks, int(fields[23]) * os.sysconf("SC_PAGE_SIZE") / 2**20

    return stats


def measure_cpu(binary):
    # A short process-level sample on the current machine, not a latency or
    # performance guarantee. Do not include process or HRTF initialization.
    with bridge(binary) as (edit, engine):
        edit({"action": "select", "name": "Gaming"})
        edit({"action": "enable", "enabled": True})
        for mode, channels in [("stereo", 2), ("5.1", 6), ("7.1", 8)]:
            edit({"action": "spatial", "spatial": mode})
            capture, _ = sorted(filters())
            stats = filter_stats(capture, engine)
            signal = (
                np.random.default_rng(7)
                .normal(0, 0.04, (3 * 48000, channels))
                .astype("f")
            )
            args = [
                "pw-cat",
                "-p",
                "--target",
                TARGET,
                *FORMAT,
                "--channels",
                str(channels),
                "--channel-map",
                CHANNELS[channels],
                "-",
            ]
            start = time.monotonic()
            sp.run(args, input=signal[:12000].tobytes(), timeout=6, check=True)
            cold = time.monotonic() - start - 0.25
            start = time.monotonic()
            before = stats()[0]
            sp.run(args, input=signal.tobytes(), timeout=6, check=True)
            elapsed = time.monotonic() - start
            percent = (stats()[0] - before) / os.sysconf("SC_CLK_TCK") / elapsed * 100
            print(f"  Primo flusso {mode}, tempo oltre la durata {cold:.3f} s")
            print(
                f"  CPU filtro {mode} con Gaming su {elapsed:.2f} s, {percent:.2f}% di un core"
            )


def stress(binary):
    """Continuous signal, repeated live updates, idle resume and layout switches."""
    with bridge(binary) as (edit, engine):
        edit({"action": "select", "name": "Gaming"})
        edit({"action": "enable", "enabled": True})
        modes = [("stereo", 2), ("5.1", 6), ("7.1", 8)]
        for mode, channels in modes:
            edit({"action": "spatial", "spatial": mode})
            capture, output = sorted(filters())
            stats = filter_stats(capture, engine)
            args = [
                "pw-cat",
                "-p",
                "--target",
                "auto",
                *FORMAT,
                "--channels",
                str(channels),
                "--channel-map",
                CHANNELS[channels],
                "-P",
                "{ node.name = pressure }",
                "-",
            ]
            with tempfile.TemporaryFile(dir=os.environ["HOME"]) as audio:
                rng = np.random.default_rng(channels)
                for _ in range(25):
                    audio.write(
                        rng.normal(0, 0.075, (48000, channels)).astype("f").tobytes()
                    )
                audio.seek(0)
                with process(args, stdin=audio):
                    wait_for(lambda capture=capture: ("pressure", capture) in links())
                    time.sleep(1)
                    start = time.monotonic()
                    before, rss = stats()
                    for _ in range(10):
                        assert edit("status")[0]["active"]
                        time.sleep(1)
                    elapsed = time.monotonic() - start
                    after, current = stats()
                    cpu = (after - before) / os.sysconf("SC_CLK_TCK") * 100 / elapsed
                    print(
                        f"  {mode}, {elapsed:.2f} s, CPU {cpu:.2f}% di un core, RSS da {rss:.1f} a {current:.1f} MiB"
                    )
                    times = []
                    for i in range(64):
                        gains = [float((i + j) % 20) - 10 for j in range(10)]
                        start = time.monotonic()
                        assert edit({"action": "gains", "gains_db": gains})[0]["active"]
                        times.append(1000 * (time.monotonic() - start))
                        assert {("pressure", capture), (output, TARGET)}.issubset(
                            links()
                        )
                        time.sleep(0.04)
                    print(
                        "  Tempi di aggiornamento ms (mediana, p95, massimo)",
                        np.round(np.percentile(times, [50, 95, 100]), 2),
                    )
            edit({"action": "select", "name": "Gaming"})
            time.sleep(6)
            assert edit("status")[0]["active"]
            start = time.monotonic()
            sp.run(
                args,
                input=np.zeros((12000, channels), dtype="f").tobytes(),
                timeout=3,
                check=True,
            )
            print(
                f"  Ripresa del flusso dopo 6 s, tempo oltre la durata {time.monotonic() - start - 0.25:.3f} s"
            )
        for i in range(20):
            mode, channels = modes[i % 3]
            state, _ = edit({"action": "spatial", "spatial": mode})
            assert (
                state["active"]
                and state["channels"] == channels
                and len(filters()) == 2
            )
        edit("stop")
        wait_for(lambda: not filters())
        print(
            "OK  192 modifiche in diretta, ripresa dopo inattività e 20 cambi di modalità"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stress", action="store_true")
    options = parser.parse_args()
    binary = build()
    with isolated():
        test_routing(binary)
        test_audio(binary)
        test_ambience(binary)
        measure_cpu(binary)
        if options.stress:
            stress(binary)
        test_disconnect(binary)
