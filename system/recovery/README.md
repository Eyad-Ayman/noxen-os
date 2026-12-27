# NOXEN Recovery

The small system beside NOXEN OS: it repairs it, keeps whole copies of it, brings them back, and installs updates. English and Arabic. It has the version of the system (`/RELEASE`) and is made by the same command.

```sh
./build.sh --only recovery     # from the top folder: the recovery and nothing else
./build.sh                     # the system, its kernel, the recovery and the start pictures in one file
```

| File | What it is |
| --- | --- |
| `ui/nxui.c` | the interface: drawn by itself, straight to the screen |
| `ui/assets.py`, `ui/make.sh` | its letters, pictures and words; how it is compiled |
| `overlay/sbin/nxgo` | what starts it, and the plain pages when it does not come up |
| `overlay/sbin/nx` | the engine: every job is one word, `nx health` for example |
| `pages.py`, `words.py`, `messages.py`, `draw_art.py` | the plain pages, their words, the engine's words in Arabic, the pictures |
| `build.py` | puts all of it into a recovery image of the SM-T585 |
| `tests/engine.sh` | the engine and the boot guard on made-up partitions |
| `tests/walk.sh`, `tests/desk.c` | walks through the interface on a PC, with pictures |

**What the build needs.** A base image with Samsung's kernel, which may not lie here: `../noxen-os-private/recovery/` with `base.img`, `tools/` (static arm64 programs for the engine), `fonts/` and `DejaVuSans.ttf`. Also clang, lld and an arm64 sysroot (`NOXEN_SYSROOT`), and Python with Pillow and numpy.

**If the new interface does not come up** twice in a row, or volume up is held for four seconds, the plain pages start instead.

NOXEN OS and the recovery talk through files in `noxen-recovery` on USERDATA: `todo` (a job the system asks for), `last` and `out.txt` (how it went), `look` (language, whom to call), `recovery` (the recovery's version), `snapshots`, `orders`.

Based on TWRP and work built on it, GPLv3: every notice is in `LICENCES.txt`.
