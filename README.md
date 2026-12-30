# HyperX Alpha

A Linux control panel for the **HyperX Cloud Alpha Wireless**. Check battery life, mute the microphone, adjust sidetone and set the sleep timer from one window.

[Guida in italiano](linux/README.md) · [Changelog](CHANGELOG.md)

<a href="docs/images/overview.png"><img src="docs/images/overview.png" width="49%" alt="Overview with headset battery, microphone controls and sleep timer"></a>
<a href="docs/images/audio.png"><img src="docs/images/audio.png" width="49%" alt="Audio panel with the Gaming preset, ten EQ bands and 7.1 ambience"></a>

*HyperX Alpha 0.2.3 in demo mode. Select a screenshot to enlarge it.*

The audio panel includes a 10-band equalizer, seven presets and custom profiles. Switch between stereo and virtual 5.1 or 7.1 during playback. The **Ambiente** slider adds reflections to stereo audio. Multichannel sources can send separate side and rear channels.

## Try it on Linux

The app supports the first-generation headset with USB receiver `03f0:098d`. It uses Rust, Tauri and PipeWire. The interface is in Italian.

With the [build dependencies](linux/README.md#arch-e-cachyos) installed, run the demo without connecting a headset or changing system audio.

```sh
cd linux
cargo run --release --locked -- --demo
```

For Arch Linux and CachyOS, run `./packaging/package.sh` from the `linux` directory. The [installation guide](linux/README.md#arch-e-cachyos) covers the package and USB permissions.

Independent project. HyperX and DTS are trademarks of their respective owners. No proprietary drivers or firmware are included.
