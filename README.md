<div align="center">

# NOXEN OS

**A fast, light Linux system for the Samsung Galaxy Tab A 10.1 (2016) LTE, SM-T585.**

Its own interface, smooth at 60 fps on the GPU, Linux and Android apps, signed over-the-air updates, and a full control center for people who like to tune their device.

[Website](https://eyad-ayman.github.io/noxen-os/) · [Download](https://github.com/Eyad-Ayman/noxen-os/releases/latest) · [Install guide](#install) · [Features](#features)

</div>

---

## What is NOXEN OS?

NOXEN OS turns an old 2 GB tablet into a quick, modern device. It runs on postmarketOS (Alpine Linux) with a kernel built for the Exynos 7870. On top sits the NOXEN shell: a home screen, lock screen, controls, notifications and system apps, all written in Rust with the Slint toolkit and drawn by the tablet's Mali-T830 GPU through Skia.

There is no desktop compositor and no Android underneath: the shell draws straight to the screen (DRM/KMS). That keeps memory free for your apps and makes every tap feel instant.

| | |
|---|---|
| Device | Samsung Galaxy Tab A 10.1 (2016) LTE, SM-T585 (`gtaxllte`) |
| Chip | Exynos 7870, 8× Cortex-A53, Mali-T830 MP1 (panfrost) |
| RAM | 2 GB (plus zram and swap, managed by the system) |
| Base | postmarketOS edge, OpenRC, Linux 7.3 |
| Interface | NOXEN shell: Rust + Slint, Skia on OpenGL ES, 60 fps |

## Features

### A smooth interface
- **60 fps on the GPU**: Skia OpenGL rendering on panfrost, with a fast memory allocator (mimalloc) that took frame time from 19 ms to about 15 ms.
- **Instant taps**: app lists and package lookups are cached, so nothing blocks the screen while you use it.
- Home screen, app library, lock screen, quick controls and notifications.
- Works upright and sideways, with automatic rotation.
- Status bar with battery percentage, and optional RAM, temperature and network speed.
- Light and dark themes, Night Light, **Extra dim** below the lowest brightness, and high contrast.
- English, Arabic, Italian and Hungarian.

### Built-in apps
Browser (WebKit) · Files · Notes · Mail · Camera · Calendar · Clock · Calculator · Weather · Music · Maps (with 3D navigation) · Code (editor and terminal) · Terminal · Settings · Store · Screen Cast · Windows Apps

### Apps from everywhere
- **Store** with a curated list of Linux apps (Celluloid, Papers, Rnote, Xournal++, Pinta, Resources, Kooha and many more), each with pictures and one-tap install.
- **Any package** from the Alpine and postmarketOS repositories can be installed from the Store or with `apk` and `apt` in the terminal.
- **Android apps** through Waydroid.
- Linux apps open and save files with the NOXEN file picker.

### Screen Cast
Show your phone or computer on the tablet: AirPlay (UxPlay), Miracast and Android mirroring (scrcpy), started from one screen.

### Care tools
- **Safe mode**: start without extras when something goes wrong.
- **Monitor** and **Health**: CPU, memory, temperature, storage and battery at a glance.
- **Backup**: your settings and data in one file.
- **Focus**: fewer distractions while you work.

### NOXEN Advanced Lab
For people who like to tune their device. Every control here works on this tablet; nothing is shown that doesn't.
- **Performance**: CPU governor (performance, schedutil, ondemand), Saver and Ultra Lite modes.
- **Kernel**: I/O scheduler (none, mq-deadline, kyber), kernel and partition info.
- **Visual**: extra dim level, status bar extras.
- **Hardware**: sensors, display, audio cards, USB devices, router ping.
- **Privacy and security**: lock type, SSH state, running services at a glance.
- **Developer tools**: processes, services, live system log, crash list, system properties, memory history and memory pressure alerts.
- **Restore defaults** with one tap.

### Battery and power
Battery Saver and Ultra Lite, a charge limit to protect an old battery, deep sleep, and a battery model that learns how you use the tablet.

### Updates over the air
NOXEN OS updates itself from its own signed repository on GitHub Pages. Settings shows when a new version is ready; you choose when to install it. There are two channels: **stable** for everyone and **test** for trying new builds first.

## Install

> ⚠️ Flashing replaces Android on the tablet. Back up your data first. You need a Windows, macOS or Linux computer and a USB cable.

1. Download `boot.img` and `samsung-gtaxllte.img.zst` from the [latest release](https://github.com/Eyad-Ayman/noxen-os/releases/latest), and check them against `SHA256SUMS`.
2. Unlock the bootloader (Developer options → OEM unlock) and install TWRP for `gtaxllte` with Odin.
3. In TWRP, back up BOOT first. Then, over `adb`, unpack the image (`zstd -d samsung-gtaxllte.img.zst`) and write it to the SYSTEM partition, then write `boot.img` to BOOT (`mmcblk0p9`).
4. Reboot. NOXEN OS starts in about 15 seconds. To go back, restore your BOOT backup from TWRP.

The first login over SSH (`ssh user@172.16.42.1` over USB) uses the password `147147`. Change it with `passwd`.

## Updates (OTA)

The tablet reads updates from:

```
https://eyad-ayman.github.io/noxen-os/ota/stable
```

Packages and the index are signed with the NOXEN OS key (`keys/noxen-os.rsa.pub`), so the tablet installs only updates built by this project.

## Building

Everything builds in GitHub Actions:

- **Build NOXEN OS** (`.github/workflows/build.yml`): cross-compiles the shell for aarch64, builds the packages and images with pmbootstrap, and publishes a release. Run it from the Actions tab or push a tag such as `v1.0.0`.
- **Website and OTA** (`.github/workflows/pages.yml`): publishes `site/` and the OTA repository from the newest release to GitHub Pages.

To sign updates, add the private key as the repository secret `NOXEN_APK_KEY` (Settings → Secrets and variables → Actions).

To build only the shell on a Linux PC:

```sh
rustup target add aarch64-unknown-linux-musl
sh devices/samsung-gtaxllte/build-shell.sh noxen-shell-aarch64
```

## Project layout

| Folder | What is in it |
|---|---|
| `noxen-shell/` | The interface and system apps (Rust + Slint) |
| `apps/` | Larger apps the shell includes (Code, Maps, Calculator, Novagram) |
| `system/` | Session, helper, services and scripts installed on the tablet |
| `packaging/` | The Alpine packages (`noxen-shell`, `postmarketos-ui-noxen`) |
| `devices/samsung-gtaxllte/` | Kernel, device package and build scripts for the SM-T585 |
| `translations/` | Interface translations |
| `site/` | The website on GitHub Pages |
| `keys/` | Public key that verifies updates |

## License

NOXEN OS is free software under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

---

<div dir="rtl">

## بالعربي

**NOXEN OS** نظام لينكس سريع وخفيف لتابلت سامسونج Galaxy Tab A 10.1 موديل SM-T585. ليه واجهته الخاصة اللي بتشتغل 60 فريم على كرت الشاشة، ومتجر فيه برامج لينكس وأندرويد، وتحديثات بتوصل لوحدها وموقّعة، و"المعمل المتقدم" للي بيحب يظبط جهازه بنفسه.

</div>
