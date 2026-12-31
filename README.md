<p align="center">
  <img src="linux/assets/icon.png" width="72" height="72" alt="">
</p>

<h1 align="center">HyperX Alpha</h1>

<p align="center">
  A Linux control panel for the <strong>HyperX Cloud Alpha Wireless</strong>.<br>
  Check your battery, control the microphone and tune your sound with a 10-band equalizer.
</p>

<p align="center">
  <a href="https://github.com/Darayavaush-84/HyperxAlpha/releases/latest"><img src="https://img.shields.io/github/v/release/Darayavaush-84/HyperxAlpha?color=1677ae" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Linux-x86__64-34475e" alt="Linux x86_64">
  <img src="https://img.shields.io/badge/Arch_Linux-1376ab?logo=archlinux&amp;logoColor=white" alt="Arch Linux">
  <img src="https://img.shields.io/badge/CachyOS-087e76" alt="CachyOS">
  <img src="https://img.shields.io/badge/Rust-Tauri-94442c?logo=rust&amp;logoColor=white" alt="Built with Rust and Tauri">
</p>

<p align="center">
  <strong><a href="#installation">Install or update</a></strong> ·
  <a href="https://github.com/Darayavaush-84/HyperxAlpha/releases/latest">Latest release</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="linux/README.md">Guida in italiano</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <a href="docs/images/overview.png"><img src="docs/images/overview.png" width="49%" alt="Overview with battery level, microphone controls, sidetone and sleep timer"></a>
  <a href="docs/images/audio.png"><img src="docs/images/audio.png" width="49%" alt="Audio panel with the Gaming preset, ten EQ bands and 7.1 ambience"></a>
  <br>
  <em>Overview and Audio in demo mode. Click to enlarge.</em>
</p>

## Installation

**Arch Linux and CachyOS · x86_64** · PipeWire and WirePlumber 0.5 or later

Install or update HyperX Alpha for the [first-generation Cloud Alpha Wireless](#supported-devices) with USB receiver `03f0:098d`. Run this command in a terminal as your regular user.

```sh
curl -fsSL https://raw.githubusercontent.com/Darayavaush-84/HyperxAlpha/main/setup.sh | bash
```

This runs [setup.sh from main](https://github.com/Darayavaush-84/HyperxAlpha/blob/main/setup.sh). It downloads the latest prebuilt package, checks its SHA-256 checksum, name, version and architecture, then asks Pacman to install it with `sudo`. Review the transaction before confirming. No compilation required.

**Updating?** Use the same command. If prompted, choose **Quit** in the system tray and press Enter in the terminal. Your saved profiles stay in place. The installer skips the current version and refuses downgrades.

<details>
<summary>Check the download without installing</summary>

```sh
curl -fsSL https://raw.githubusercontent.com/Darayavaush-84/HyperxAlpha/main/setup.sh | bash -s -- --check
```

This checks the release package without requesting administrator privileges or closing the app. The checksum comes from the same GitHub release. It verifies file integrity and provides no independent signature.

</details>

<details>
<summary>Install manually without running the script</summary>

Save both files from [release 0.3.2](https://github.com/Darayavaush-84/HyperxAlpha/releases/tag/0.3.2) in one empty folder. Keep their original names.

- [**hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst**](https://github.com/Darayavaush-84/HyperxAlpha/releases/download/0.3.2/hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst) · Application package. Leave it compressed.
- [**SHA256SUMS**](https://github.com/Darayavaush-84/HyperxAlpha/releases/download/0.3.2/SHA256SUMS) · Checksums for this release.

Quit any running instance from the tray. Open a terminal in that folder and run both lines together.

```sh
sha256sum --check --ignore-missing SHA256SUMS &&
  sudo pacman -U ./hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst
```

Confirm the installation when the package check reports `OK`. The package includes a desktop launcher and a USB permission rule for the receiver.

</details>

### Connect and launch

Plug in the receiver, turn on the headset and open **HyperX Alpha** from the application menu or run `hyperx-alpha` as your regular user.

**Overview** should show **Connected** and your battery level. Select the headset in your desktop sound settings if audio is playing elsewhere.

### Uninstall

Choose **Quit** from the system tray to stop any active audio effects. Run `sudo pacman -R hyperx-alpha`. Preferences and battery history stay in your home directory.

## Features

| Control | What you can do |
| --- | --- |
| Battery | Check charge and estimated time remaining. Set alerts at 20%, 10%, 5% and full charge. |
| Microphone | Mute the mic, set input volume and adjust how much of your voice you hear through sidetone. |
| Headset | Set volume, voice prompts and the sleep timer (10, 20 or 30 minutes, or Never). |
| Equalizer | Tune ten bands from 32 Hz to 16 kHz. Choose from seven presets or save up to 32 custom profiles. |
| Spatial audio | Switch between Stereo, virtual 5.1 and virtual 7.1 during playback. |
| System tray | Minimize to keep effects and alerts active. Start minimized with `hyperx-alpha --tray`. |

## Supported devices

**HyperX Cloud Alpha Wireless, first generation only.** Run `lsusb -d 03f0:098d` to identify the receiver if you have `lsusb` installed. The headset needs the wireless receiver even when connected by USB-C.

Linux handles USB audio. HyperX Alpha controls the headset through the receiver's HID interface and leaves the firmware untouched.

## How spatial audio works

On first launch, **Stereo** is selected and the EQ is off. PipeWire applies effects while the app runs.

- **Stereo videos and music** · In 5.1 or 7.1, move **Ambience** from 0% to 100% to hear simulated reflections. Stereo sources have no separate rear channels.
- **Multichannel games and films** · A binaural filter uses the MIT KEMAR model to position each surround channel. If a game already provides binaural headphone audio, choose Stereo in HyperX Alpha.

## Languages

English · Italiano · Deutsch · Français · Español · Polski · Svenska · Norsk bokmål

The app follows your desktop language. Switch the window and tray menu instantly in **Settings → Language**. [Add a translation](linux/locales/README.md).

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Receiver not found | Check the [receiver ID](#supported-devices) and try another USB port. |
| Headset disconnected | The receiver is ready. Turn on the headset. |
| Access denied | After any active calls, unplug the receiver and plug it back in to apply the USB permission rule. |
| Receiver in use | Check for another headset controller in the tray or a terminal. If this happens during a Wine game on 0.3.0 or earlier, [update HyperX Alpha](#installation). |
| No audible effect | Check the HyperX output. Enable **Equalizer** and select **Gaming**, or try **7.1** with **Ambience** above 0%. |
| No battery estimate yet | The estimate needs five hours of observed use and a drop of at least five percentage points. |

## Build from source

<details>
<summary>Build an Arch Linux or CachyOS package from the repository</summary>

Install `base-devel` and the runtime, build and test dependencies in the [PKGBUILD template](linux/packaging/PKGBUILD.in). From the repository root, run these commands as your regular user.

```sh
cd linux &&
  ./packaging/package.sh &&
  cd dist/0.3.2-1 &&
  sha256sum --check SHA256SUMS &&
  sudo pacman -U ./hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst
```

The build script runs the app tests before packaging. The final two lines verify the local build and install it. To test the installer separately, run `python3 -IB tests/setup.py` from the repository root. Those tests run offline with simulated downloads and package management.

</details>

## Try the demo

Run `hyperx-alpha --demo` to explore the controls with simulated data. The demo leaves your headset, saved profiles and system audio untouched.

With the [build dependencies](#build-from-source) installed, you can also run the demo from the repository root.

```sh
cd linux
cargo run --release --locked -- --demo
```

---

HyperX Alpha is an independent project. HyperX and DTS are trademarks of their respective owners. The app includes no proprietary Windows drivers, firmware or DTS software. [Notices](linux/NOTICE)
