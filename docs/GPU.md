# The graphics of the SM-T585: Mali-T830, one core

22 December 2026. Read in the sources of Mesa 26.3.2 and of the tablet's own
Linux 7.3.8, not taken from articles. The interface was then run
on the tablet from RAM the same day; what that showed is under "First run".

## What was wrong

| Found | Effect | Now |
|---|---|---|
| Only the browser was told where the GPU is (linux-dmabuf v4). The other apps got v3, and Mesa then draws on the processor | GTK apps, started with `GSK_RENDERER=gl`, very likely drew with the CPU. Android apps on ART would too | every app is told: `NOXEN_WL_DMABUF_V4=all` |
| Apps were offered one picture layout, the plain one | each app frame, about 9 MB for a full screen, went to memory and back uncompressed | the layouts the driver reads are offered, AFBC (Mali's own lossless compression) among them |
| The interface had the same turn on the GPU as any app | a heavy page could hold back the interface's frame | **not working yet**: the interface asks for the high priority and the kernel refuses, as it runs as a normal user without CAP_SYS_NICE |
| The GPU lost its power 50 ms after each frame | a wake up after every short pause of the finger | 400 ms in Turbo and Lite, 150 in Balanced, 50 in Saver |
| Balanced started from the lowest clock and looks at the load every 50 ms | the first three frames of a touch were slow | it starts from the step at half of the top |
| Mesa was built for any 64-bit ARM | the A53 does not reorder instructions, the compiler has to | built with `-mcpu=cortex-a53` |

If the GPU refuses an app's picture, the shell goes back to plain buffers for
every app by itself. By hand: `NOXEN_WL_LINEAR=1` turns the compressed layouts
off, `NOXEN_WL_DMABUF_V4=1` goes back to the browser only.

## First run on the tablet, 22 December

In Turbo mode, the program, its settings and `NOXEN_WL_DMABUF_V4=all` from RAM:

- 16 layouts offered to the apps. No app had opened yet, so whether they draw
  with the GPU and use the compressed ones is still to be seen.
- Scrolling: 57 to 60 frames a second, 7 ms of drawing each.
- The start animation: 19 frames a second, the wait is on the GPU (40 ms).
- 10 frames took more than 60 ms to draw in the first 90 seconds, up to 114 ms.
- Priority: `NORMAL` in `sched_ctxs`, so refused.
- The kernel log had no GPU fault. Large pages are on.
- Memory: the PLL reads 1804 MHz in `clk_summary`, so it was not left low.

There is no timing of the older interface to compare these with.

## The tricks of every Mali family, and whether they fit here

| Family | Trick | On the T830 |
|---|---|---|
| Utgard (400, 450) | larger tiles when little is drawn | written, off: `PAN_TILE_HEURISTIC=1`. The T720, T820 and T830 have one tile size for the whole frame and Mesa always takes the smallest |
| Midgard (T6xx to T8xx) | transaction elimination: a tile equal to the one before is not written | on in Mesa, also for the screen's own buffers |
| Midgard | AFBC inside an app | on in Mesa; between apps and the shell only since now |
| Midgard | forward pixel kill | in the hardware |
| Bifrost (G31 to G76) | empty tile elimination, split vertex work (IDVS) | Mesa only has them for newer chips. The shell redraws only what changed, which covers most of the first |
| Valhall (G57 and up) | textures packed again in the background | the code is not limited to new chips: a trial, `pan_force_afbc_packing=true` |
| Valhall and later | the Kraid shader compiler, firmware scheduling (CSF) | not possible: other instructions, other hardware |
| All, Linux 7 | 2 MB pages for graphics memory | already on in this kernel |
| All | cached instead of write-combined memory | in the kernel and in Mesa; Mesa decides where |

Arm's own closed driver is not a way out: it needs Android's kernel driver and
libraries, and this system runs neither.

## Past the interface: an app's picture on a plane of its own

The display controller has three planes and the interface used one. Drawing a
page (13.6 ms) and drawing it again inside the interface (12.3 ms) took 26 ms
of the graphics chip for one frame: 39 frames a second, whatever else was made
faster. An app that covers its place whole, with nothing over it, now goes on
the second plane as it is (`over.rs` in the display backend, `over` in
`ctl_wl.rs`). The planes read plain pictures only, so WebKit is asked for
those (`WEBKIT_DMABUF_RENDERER_BUFFER_FORMAT=XR24:0`); GTK hands them on by
its GraphicsOffload.

Measured on the tablet on 26 December, 201 of 205 frames in their turn on a
long page: 59 frames a second. `NOXEN_OVER=0` and `NOXEN_OFFLOAD=0` go back,
`NOXEN_OVER_WHY=1` names in the log what keeps a picture off its plane.

## Looked at and left alone

- More voltage or more than 1146 MHz: the chip's own table ends there, and a
  tablet is not worth it.
- The kernel's limits on reads and writes in flight: already at no limit.
- `L2` and tiler registers: the driver sets what this model needs.

## To try on the tablet, one at a time

First `sh gpu-check` (in `devices/samsung-gtaxllte/test`), which only reads. It
shows who draws with the GPU, how long it is on, how busy the processor is, and
the memory clock. Then, as `export` lines in `/var/lib/noxen/gpu-trial`, which a
crash turns off by itself:

1. `PAN_TILE_HEURISTIC=1`
2. `pan_force_afbc_packing=true`: less memory for pictures that do not change
3. `mesa_glthread=true`

**The memory clock** needs no driver: nothing in the kernel scales it, but the
bootloader leaves its PLL at 1804 MHz.

## Sources

- https://docs.mesa3d.org/drivers/panfrost.html
- https://github.com/alessandro-fontana/linux-exynos7870 (branch gtaxlwifi/7.3)
- https://www.collabora.com/news-and-blog/news-and-events/from-panthor-to-rk3588-advancing-graphics-video-soc-support-linux-kernel-7.html
- https://daily.dev/posts/panfrost-kraid-tyr-and-more-at-xdc-2026-rxhyon6pb
- https://lkml.org/lkml/2022/8/11/862
- https://developer.arm.com/community/arm-community-blogs/b/mobile-graphics-and-gaming-blog/posts/killing-pixels---a-new-optimization-for-shading-on-arm-mali-gpus
- https://arm.com/technologies/graphics-technologies/transaction-elimination
