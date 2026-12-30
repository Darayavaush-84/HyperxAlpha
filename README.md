# HyperX Alpha

A Linux control panel for the **HyperX Cloud Alpha Wireless**. Check battery life, mute the microphone, adjust sidetone and set the sleep timer from one window.

[Latest release](https://github.com/Darayavaush-84/HyperxAlpha/releases/latest) · [Guida in italiano](linux/README.md) · [Changelog](CHANGELOG.md)

<a href="docs/images/overview.png"><img src="docs/images/overview.png" width="49%" alt="Overview with headset battery, microphone controls and sleep timer"></a>
<a href="docs/images/audio.png"><img src="docs/images/audio.png" width="49%" alt="Audio panel with the Gaming preset, ten EQ bands and 7.1 ambience"></a>

*HyperX Alpha 0.3.0 in demo mode. Select a screenshot to enlarge it.*

The audio panel includes a 10-band equalizer, seven presets and custom profiles. Switch between stereo and virtual 5.1 or 7.1 during playback. The **Ambience** slider adds reflections to stereo audio. Multichannel sources can send separate side and rear channels.

## Languages

English · Italiano · Deutsch · Français · Español · Polski · Svenska · Norsk bokmål

The app follows the desktop language. Choose **Settings → Language** to switch the window and tray menu immediately. Your custom profiles keep their names. [Add a translation](linux/locales/README.md).

## Try it on Linux

The app supports the first-generation headset with USB receiver `03f0:098d`. It uses Rust, Tauri and PipeWire.

With the [build dependencies](linux/README.md#arch-e-cachyos) installed, run the demo without connecting a headset or changing system audio.

```sh
cd linux
cargo run --release --locked -- --demo
```

For Arch Linux and CachyOS, run `./packaging/package.sh` from the `linux` directory. The [installation guide](linux/README.md#arch-e-cachyos) covers the package and USB permissions.

Independent project. HyperX and DTS are trademarks of their respective owners. No proprietary drivers or firmware are included.
