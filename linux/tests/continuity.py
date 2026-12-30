"""Measure the signal after the smart filter while one client keeps playing."""

import os
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).parent.resolve()))
import audio_engine_lab as lab


@contextmanager
def output_meter(output):
    """Read the dummy HyperX sink after processing, never a microphone."""
    assert os.environ["PIPEWIRE_REMOTE"] == "hyperx-alpha-lab"
    assert os.environ["PIPEWIRE_RUNTIME_DIR"] == os.environ["HOME"]
    record = [
        "pw-cat",
        "-r",
        "--target",
        "0",
        *lab.FORMAT,
        "--channels",
        "2",
        "--channel-map",
        "FL,FR",
        "-P",
        "{ node.name = continuity-meter stream.dont-remix = true }",
        "-",
    ]
    with lab.process(record, stdout=output):
        lab.wait_for(lambda: b"continuity-meter:input_FR" in lab.call("pw-link", "-i"))
        for port in ["FL", "FR"]:
            lab.call(
                "pw-link",
                lab.TARGET + ":monitor_" + port,
                "continuity-meter:input_" + port,
            )
        yield


def verify(binary, channels, first, changes, *, pulse=False):
    assert os.environ["PIPEWIRE_REMOTE"] == "hyperx-alpha-lab"
    with (
        lab.bridge(binary) as (edit, _),
        tempfile.TemporaryFile() as output,
        tempfile.TemporaryFile() as tone,
    ):
        edit({"action": "spatial", "spatial": first})
        old = sorted(lab.filters())
        if pulse:
            assert (
                os.environ["PULSE_SERVER"]
                == "unix:" + os.environ["HOME"] + "/pulse/native"
            )
            edit({"action": "select", "name": "Gaming"})
            edit({"action": "enable", "enabled": True})
        # Keep a continuous, low-level reference in the front channels.
        t = np.arange(48000) / 48000
        block = np.zeros((48000, channels), dtype="f")
        block[:, 0] = 0.08 * np.sin(2 * np.pi * 553 * t)
        block[:, 1] = 0.08 * np.sin(2 * np.pi * 733 * t)
        if channels > 2:
            # Exercise only the changing positions. A nonzero front signal
            # would mask a dropout confined to the surround pair.
            block[:, :2] = 0
            block[:, -2] = 0.08 * np.sin(2 * np.pi * 443 * t)
            block[:, -1] = 0.08 * np.sin(2 * np.pi * 337 * t)
        for _ in range(20):
            tone.write(block.tobytes())
        tone.seek(0)
        play = [
            "pw-cat",
            "-p",
            "--target",
            "auto",
            *lab.FORMAT,
            "--channels",
            str(channels),
            "--channel-map",
            lab.CHANNELS[channels],
            "-P",
            "{ node.name = continuous }",
            "-",
        ]
        if pulse:
            positions = [
                "front-left",
                "front-right",
                "front-center",
                "lfe",
                "rear-left",
                "rear-right",
                "side-left",
                "side-right",
            ]
            play = [
                "pacat",
                "-p",
                "--rate=48000",
                "--format=float32le",
                "--latency-msec=40",
                "--channels=" + str(channels),
                "--channel-map=" + ",".join(positions[:channels]),
                "--client-name=continuous",
            ]
        with output_meter(output), lab.process(play, stdin=tone) as player:
            lab.wait_for(lambda: ("continuous", old[0]) in lab.links())
            lab.wait_for(lambda: os.fstat(output.fileno()).st_size >= 48000 * 8 // 2)
            time.sleep(0.15)
            start = os.fstat(output.fileno()).st_size
            initial_links = serials()
            stable = True
            for i in range(changes):
                other = "7.1" if first == "5.1" else "5.1"
                mode = [other, "stereo", first, "stereo", other, first][i % 6]
                state, _ = edit({"action": "spatial", "spatial": mode})
                assert (
                    state["active"]
                    and state["channels"] == {"stereo": 2, "5.1": 6, "7.1": 8}[mode]
                )
                assert state["source_channels"] == channels, state
                if mode != "stereo":
                    amount = [0, 100, 25, 70][i % 4]
                    state, plan = edit({"action": "ambience", "amount": amount})
                    assert state["active"] and plan["ambience"] == amount
                stable &= sorted(lab.filters()) == old and serials() == initial_links
                time.sleep(0.09)
            time.sleep(0.3)
            assert player.poll() is None
            end = os.fstat(output.fileno()).st_size
        assert end > start + 48000 * 8 * 0.25 and initial_links
        output.seek(start)
        x = np.frombuffer(output.read(end - start), dtype="f").reshape(-1, 2)
        assert np.isfinite(x).all()
        silence = []
        for samples in x.T:
            hits = np.flatnonzero(abs(samples) > 1e-5)
            silence.append(int(np.diff(np.r_[-1, hits, len(samples)]).max() - 1))
        print(
            f"{'Pulse' if pulse else 'PipeWire'}, {channels} ch, {first} iniziale, {changes} cambi e {changes // 3 * 2} regolazioni, {len(x) / 48000:.3f} s osservati, collegamenti invariati={stable}, massimo silenzio L/R {silence} campioni ({max(silence) / 48:.3f} ms)"
        )
        assert stable and max(silence) < 48, "Interruzione durante il cambio surround"
        # The stereo ambience deliberately changes the waveform. Check every
        # 10ms window for a dropout rather than requiring identical periods.
        blocks = x[: len(x) // 480 * 480].reshape(-1, 480, 2)
        rms = np.sqrt(np.mean(blocks**2, axis=1))
        print(
            "  Intervallo RMS su finestre da 10 ms",
            round(float(rms.min()), 5),
            round(float(rms.max()), 5),
        )
        assert np.min(rms) > 0.002
        assert lab.default_sink() == lab.TARGET
        edit("stop")
        lab.wait_for(lambda: not lab.filters())


def serials():
    return {
        o["info"]["props"]["object.serial"]
        for o in lab.dump()
        if o["type"].endswith(":Link") and o["info"]["state"] == "active"
    }


if __name__ == "__main__":
    executable = lab.build()
    with lab.isolated():
        for count, first in [(2, "5.1"), (6, "7.1"), (8, "5.1")]:
            verify(executable, count, first, 12)
