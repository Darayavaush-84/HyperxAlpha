"""Private HTML video test. Requires CHROMIUM, playwright-core and FFmpeg."""

import json
import os
import subprocess as sp
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).parent.resolve()))
import audio_engine_lab as lab
import continuity


def run():
    if Path("/dev/snd").exists():
        raise RuntimeError(
            "Usa il test video solo in un ambiente senza dispositivi audio fisici"
        )
    browser = os.environ["CHROMIUM"]
    node_path = os.environ.get("NODE_PATH", "")
    binary = lab.build()
    with lab.isolated():
        private = Path(os.environ["HOME"])
        os.environ.update(
            CHROMIUM=browser,
            NODE_PATH=node_path,
            PULSE_SERVER="unix:" + str(private / "pulse/native"),
        )
        clip = private / "test.webm"
        sp.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:rate=24",
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=pink:amplitude=0.1:sample_rate=48000:seed=42",
                "-ac",
                "2",
                "-c:a",
                "libopus",
                "-c:v",
                "libvpx",
                "-deadline",
                "realtime",
                "-t",
                "24",
                str(clip),
            ],
            check=True,
            timeout=12,
        )
        with (
            lab.process(["pipewire-pulse"], stderr=sp.DEVNULL),
            lab.bridge(binary) as (edit, _),
            tempfile.TemporaryFile() as output,
            continuity.output_meter(output),
        ):
            lab.wait_for(lambda: (private / "pulse/native").is_socket())
            assert lab.default_sink() == lab.TARGET
            with lab.process(
                ["node", str(Path(__file__).with_name("video.cjs"))],
                stdin=sp.PIPE,
                stdout=sp.PIPE,
            ) as client:

                def playback():
                    client.stdin.write(b"check\n")
                    client.stdin.flush()
                    data = json.loads(client.stdout.readline())
                    assert (
                        not data["paused"] and not data["pauses"] and not data["ended"]
                    ), data
                    return data

                lab.wait_for(
                    lambda: (private / "playing").exists() or client.poll() is not None,
                    10,
                )
                assert client.poll() is None
                lab.wait_for(lambda: any(t == lab.TARGET for _, t in lab.links()))
                start = playback()
                print(
                    "Video avviato sull'uscita virtuale, prima di attivare il filtro",
                    start,
                )
                nodes = []
                last = start
                observations = {}
                for i, mode in enumerate(
                    ["5.1", "7.1", "stereo", "7.1", "5.1", "stereo"] * 3
                ):
                    state, _ = edit({"action": "spatial", "spatial": mode})
                    assert state["active"]
                    amount = [70, 0, 100][i // 6] if mode != "stereo" else 0
                    if mode != "stereo":
                        state, _ = edit({"action": "ambience", "amount": amount})
                        assert state["active"]
                    live = sorted(lab.filters())
                    if not nodes:
                        nodes = live
                        time.sleep(0.8)
                    assert nodes == live
                    # The video has a centered audio track duplicated into
                    # two channels. Measure the settled virtual output, too.
                    time.sleep(0.15)
                    start_offset = os.fstat(output.fileno()).st_size
                    size = 9600 * 8
                    lab.wait_for(
                        lambda start=start_offset, size=size: (
                            os.fstat(output.fileno()).st_size >= start + size
                        )
                    )
                    data = os.pread(output.fileno(), size, start_offset)
                    signal = np.frombuffer(data, dtype="f").reshape(-1, 2)
                    assert np.isfinite(signal).all() and np.std(signal) > 0.001
                    corr = float(np.corrcoef(signal.T)[0, 1])
                    observations.setdefault((mode, amount), []).append(corr)
                    current = playback()
                    assert current["time"] > last["time"], (current, last)
                    assert any(t == live[0] for _, t in lab.links())
                    assert edit("status")[0]["source_channels"] == 2
                    last = current
                print(
                    "18 cambi inclusi 6 ritorni a Stereo, senza altri comandi play",
                    last,
                )
                for (mode, amount), values in observations.items():
                    print(f"  {mode} al {amount}%, correlazione {np.round(values, 3)}")
                    if not amount:
                        assert min(values) > 0.99
                    else:
                        assert max(values) < 0.94
                for amount in [70, 100]:
                    assert np.mean(observations["7.1", amount]) < np.mean(
                        observations["5.1", amount]
                    )
                client.stdin.close()
                assert client.wait(timeout=5) == 0
            edit("stop")
            lab.wait_for(lambda: not lab.filters())


if __name__ == "__main__":
    run()
