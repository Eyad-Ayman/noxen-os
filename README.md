<div align="center">

<a href="https://eyad-ayman.github.io/noxen-os/"><img src="site/img/banner.jpg" alt="NOXEN OS: a system for every device, for now on the Galaxy Tab A 10.1" width="100%"></a>

# NOXEN OS

**A fast, light Linux system meant for every device. For now it runs on one: the Samsung Galaxy Tab A 10.1 (2016) LTE, SM-T585.**

Its own interface, smooth at 60 fps on the GPU, Linux and Android apps, signed over-the-air updates, and a full control center for people who like to tune their device.

[Website](https://eyad-ayman.github.io/noxen-os/) · [Telegram: @noxenos](https://t.me/noxenos) · [What works](#what-works-and-what-is-left) · [Features](#features) · [Building](#building)

Made by **[Eyad Ayman](https://eyad-ayman.github.io/)**, designer and developer from Cairo, Egypt.

</div>

---

## What is NOXEN OS?

NOXEN OS turns an old 2 GB tablet into a quick, modern device. It runs on postmarketOS (Alpine Linux) with a kernel built for the Exynos 7870. On top sits the NOXEN shell: a home screen, lock screen, controls, notifications and system apps, all written in Rust with the Slint toolkit and drawn by the tablet's Mali-T830 GPU through Skia.

There is no desktop compositor and no Android underneath: the shell draws straight to the screen (DRM/KMS). That keeps memory free for your apps and makes every tap feel instant.

| | |
|---|---|
| Device, for now | Samsung Galaxy Tab A 10.1 (2016) LTE, SM-T585 (`gtaxllte`) |
| Chip | Exynos 7870, 8× Cortex-A53, Mali-T830 MP1 (panfrost) |
| RAM | 2 GB (plus zram and swap, managed by the system) |
| Base | postmarketOS edge, OpenRC, Linux 7.3.11 |
| Interface | NOXEN shell: Rust + Slint, Skia on OpenGL ES, 60 fps |

## What we made

- **The interface**: one native Rust program that draws the lock screen, home, windows and system apps straight to the display.
- **Android apps without Android**: a translation layer on ART with its sound, message boxes, video path and drawing calls rewritten or repaired.
- **A Miracast receiver** of our own: a Windows laptop shows on the tablet at 1080p60, decoded by the video chip.
- **Graphics driver work** for the one-core Mali-T830: compressed pictures between apps and shell, longer waits, a build for this processor.
- **[A kernel](https://github.com/Eyad-Ayman/linux-noxen)** for this tablet: Linux 7.3.11 with its device tree, drivers and storage at 251 MB/s (it began at 21).
- **NOXEN Recovery and one install file** with system, kernel, recovery and start picture, which reads every byte back.
- **Lily**, an assistant in Egyptian Arabic and English that needs no internet.

### NOXEN Recovery

![NOXEN Recovery: snapshots, the start page, and the page after failed starts](site/img/recovery.jpg)

The small system beside NOXEN OS that repairs it, copies it and brings it back. Its interface is our own, in English and Arabic.

- **Fix it for me**: a report, a repair and a careful start in one touch.
- **Boot guard**: steps in after three failed starts in a row.
- **Snapshots**: the system without your files; the newest two stay, one can go to a memory card, and a damaged copy is never written back.
- **Go back**: the interface before the update, the kernel from before, or a whole snapshot.
- **Care**: health check, repair, memory, screen and touch tests.
- **Install**: from the tablet, a memory card or a computer.
- **Tools**: files, terminal, copies of partitions, and a lock code.

How it is built: [system/recovery](system/recovery/README.md).

### Measured on the tablet

| | |
|---|---|
| Swiping between home pages | 56 to 60 fps |
| Scrolling a heavy web page | 59 fps, was 39 |
| Storage reading | 251 MB/s, was 21 |
| Preparing a video picture in an Android app | 3.7 ms, was 90 |
| Automatic tests of the shell | 351 pass |

## What works, and what is left

As of 27 December 2026. This list is written by `tools/site/make.py`, the same one the website shows.

<!-- status -->
### Tablet hardware

| | State | Notes |
|---|---|---|
| Screen and touch | Works | Full 1920 x 1200 at 60 Hz, with the touch keys. |
| Graphics on the GPU | Works | Mali-T830 through the open panfrost driver. |
| Wi-Fi | Works |  |
| Sound | Works | Speaker and volume keys. |
| Video chip | Works | Decodes 1080p at 134 pictures a second when asked directly. |
| Internal storage | Works | HS400 mode, 251 MB a second. |
| Battery, charging and heat guard | Works | With a charging screen while it is off. |
| Motion and light sensors | Works |  |
| Cameras | Partly | Front and back take pictures. Quality is basic and the newest modes need more testing. |
| Bluetooth | Partly | Classic devices only. Low Energy is not in the kernel yet. |
| Vibration | Partly | The motor is described to the kernel, not proven yet. |
| Mobile data, calls and SMS | Left to fix | The modem has no open driver. Use Wi-Fi. |

### Interface

| | State | Notes |
|---|---|---|
| Home, lock, controls and notifications | Works | Page swipes measured at 56 to 60 fps. |
| Split view, floating windows, desktop | Works |  |
| Themes, widgets and icons | Works |  |
| Arabic, right to left | Works |  |
| App library scrolling | Partly | 56 fps on the first scroll, 45 on the second. |
| Voice typing | Partly | Works offline. Arabic still makes mistakes. |
| Screen recording | Partly | Half size and 8 pictures a second: no video encoder to use. |
| Keyboard in the browser | Partly | Once it did not open after many apps. A likely fix is in, the cause is not proven. |
| Reading websites and Android apps aloud | Left to fix |  |

### Android apps

| | State | Notes |
|---|---|---|
| Install and run APK, XAPK, APKS and APKM | Works |  |
| Message boxes, permissions and accounts | Works | Terms and permission boxes show up now; they used to be invisible. |
| Sound | Works | Rewritten: 12 of 12 checks right. |
| 720p video | Works | 30 of 30 pictures reach the screen. |
| 1080p60 video inside apps | Partly | About 25 pictures a second for now. |
| Heavy 3D games | Partly | SuperTuxKart 38 to 39 fps, Mindustry 45 to 51. |
| Telegram | Partly | Works after log-in. It died in about one start of eleven, and is opened again by itself. |
| TikTok Lite | Partly | Opens, then its own protection closes it after about 39 seconds. |
| Camera and location for Android apps | Left to fix |  |
| Animations between app screens | Left to fix | They change at once. |
| Google Play services | Left to fix | Apps that insist on them may not open. |
| Firefox | Left to fix | It needs several processes at once, which the layer cannot give. |

### Casting and computers

| | State | Notes |
|---|---|---|
| Miracast from Windows | Works | 1080p at 60, over Wi-Fi or Wi-Fi Direct. |
| Miracast from Android phones | Partly | Written, not tried on enough phones. |
| AirPlay, scrcpy and browser sharing | Partly | Built in, waiting for testers. |
| Shared folder, trackpad over USB | Partly | Built in, waiting for testers. |
| Windows programs | Partly | Through Wine, after a separate download. Light programs only. |

### System and installing

| | State | Notes |
|---|---|---|
| Linux 7.3.11 with its drivers | Works | In the newest build. |
| One ZIP that verifies itself | Works | Checked on copies of the tablet's partitions and in an emulator. |
| Automatic way back | Works | The old kernel is kept, and a safe mode starts after three failed starts. |
| Build number and serial on every build | Works |  |
| NOXEN Recovery | Partly | The stuck buttons are fixed in the newest build, now being tried. |
| Updates over the air | Partly | Signed and ready; the first public version has to come first. |
| Other tablets and phones | Left to fix | Planned. For now only the SM-T585. |
| Public download | Left to fix | The first version will be on this website. |
<!-- /status -->

## Features

### A smooth interface
- **Drawn on the GPU**: Skia OpenGL rendering on panfrost, with a fast memory allocator (mimalloc) that took frame time from 19 ms to about 15 ms.
- **Web pages straight on the screen**: a page or website app that covers the screen goes to the display by itself, the interface does not draw it again. Scrolling went from 39 to 59 frames a second on a test page.
- **Full screen is full**: both bars go when an app or a video fills the screen, and a swipe from the edge brings them back.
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
- **Android apps** straight on ART (Android Translation Layer), each in its own process, with no Android system behind them. The Store lists every F-Droid app that has a build for this processor. Apps that need Google services may not open.
- Linux apps open and save files with the NOXEN file picker.

### Screen Cast
Show your phone or computer on the tablet: AirPlay (UxPlay), Miracast and Android mirroring (scrcpy), started from one screen.

### With a computer
- **A folder on both**: the `Computer` folder on the tablet and a folder on Windows stay the same over the Wi-Fi while a small program runs there. The older version of a file goes to the bin, never away.
- Files, clipboard, music and the screen from the computer's browser, with nothing to install.

### Made for everyone
- **Screen reader** for the system's own pages: one tap speaks, two taps use, two fingers scroll. Websites and Android apps are not read.
- **Voice typing without the internet**: the microphone key of the keyboard; the tablet does the listening itself.
- **Offline dictionary**, English and Arabic both ways, from the home's search.
- **Photo search by what is in the picture**, in Arabic or English; the pictures never leave the tablet.
- **Any website as an app** of its own, with its own window, icon and logins.
- Larger touch areas, bold text, high contrast and a simple mode.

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
Battery Saver and Ultra Lite, light sleep, and a battery model that learns how you use the tablet.

### Updates over the air
NOXEN OS updates itself from its own signed repository on GitHub Pages. Settings shows when a new version is ready; you choose when to install it. There are two channels: **stable** for everyone and **test** for trying new builds first.

## Install

**The first version is not out yet.** It will be downloaded from the [website](https://eyad-ayman.github.io/noxen-os/#get). News: [@noxenos](https://t.me/noxenos) on Telegram.

> Installing replaces Android on the tablet. Back up your data first. This version is for the SM-T585 only; other devices come later.

1. Unlock the bootloader (Developer options, OEM unlock) and put a custom recovery for `gtaxllte` on the tablet.
2. Back up everything, BOOT first.
3. Download the ZIP from the website, copy it to the tablet or an SD card, and install it from the recovery. It checks the tablet's model and itself before it writes.
4. Restart. The first start takes longer than the later ones.

The first login over SSH (`ssh user@172.16.42.1` over USB) uses the password `147147`. Change it with `passwd`.

## Updates (OTA)

The tablet reads updates from:

```
https://eyad-ayman.github.io/noxen-os/ota/stable
```

Packages and the index are signed with the NOXEN OS key (`keys/noxen-os.rsa.pub`), so the tablet installs only updates built by this project.

## Building

One command makes one install file with today's date in its name:

```sh
./build.sh                    # system, kernel, recovery and start pictures
./build.sh --only recovery    # only the recovery
./build.sh --only splash      # only the start pictures
./build.sh --share            # to give away: nothing private, not locked
```

It comes out in `out/`. With the project's key the file is sealed: NOXEN Recovery refuses it if one byte changed. The recovery and the start pictures need parts that may not lie in this repository; `build.sh` says which and where to put them.

The same builds in GitHub Actions:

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
| `site/` | The website on GitHub Pages (`index.html` is written by `tools/site/make.py`) |
| `tools/` | Scripts for the Android layer, start pictures, share builds and the website |
| `docs/` | Partition map, graphics and speed notes, idea lists |
| `keys/` | Public key that verifies updates |

## License

NOXEN OS is free software under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The idea was inspired by Cheip OS. Where code comes from other projects, NOTICE says so.

The tablet in the pictures: photographs by Alekc2m on Wikimedia Commons ([front](https://commons.wikimedia.org/?curid=103336318), [back](https://commons.wikimedia.org/?curid=103336301)), [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), edited; the edited pictures carry the same licence.

Not made by or linked to Samsung or Google.

---

<div dir="rtl">

## بالعربي

**NOXEN OS** نظام لينكس سريع وخفيف لكل الأجهزة. حاليًا شغال على تابلت سامسونج Galaxy Tab A 10.1 موديل SM-T585 بس، والباقي بعدين. ليه واجهته الخاصة اللي بتشتغل 60 فريم على كرت الشاشة، ومتجر فيه برامج لينكس وأندرويد، وتحديثات بتوصل لوحدها وموقّعة، و"المعمل المتقدم" للي بيحب يظبط جهازه بنفسه.

من عمل **إياد أيمن**. التحميل هيبقى من [الويبسايت](https://eyad-ayman.github.io/noxen-os/#get)، والأخبار على قناة تيليجرام [@noxenos](https://t.me/noxenos).

</div>
