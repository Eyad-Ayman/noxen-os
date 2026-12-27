# Speed: what was looked up, what was written, what to measure

Search of 22 December 2026. The tablet was not connected: nothing here has been
measured on it.

## Written, not tried on the tablet

| What | Why | Where |
|---|---|---|
| Android apps compiled to native code, on the charger, once per version | they were installed with `verify` only, so interpreted and compiled while in use | `noxen-helper android compile` |
| Bigger browser cache with 1.7 GB of RAM or more | pages seen before open from the disk or memory | `noxen-web` |
| `vm.watermark_boost_factor = 0` | no bursts of memory cleaning, usual with zram | `noxen-shell.initd` |
| Mali tile size chosen by the amount of drawing, **off** | T720, T820 and T830 have no hierarchical tiling and Mesa always takes the smallest tile | `mesa/0002`, `PAN_TILE_HEURISTIC=1` |
| Graphics settings on trial from a file, dropped after a crash | try one without a new build | `/var/lib/noxen/gpu-trial` |

The graphics have a page of their own: [GPU.md](GPU.md).

## Already there

zram with lz4 and swappiness 180, page-cluster 0, MGLRU with a 1 s guard,
CPU and GPU at the top with a heat guard, schedutil in the balanced mode, BO cache cap, partial
redraw in Skia, GPU buffers from the browser without a copy, H.264 forced on
YouTube, ad blocking, Android's low memory settings, BBR.

## To measure on the tablet, one at a time

1. `PAN_TILE_HEURISTIC=1`: frame time of the home and an app opening, and any
   wrong pixel.
2. `mesa_glthread=true`: GL calls on a second core. It helps some programs and
   slows others.
3. 64 KB pages (`hugepages-64kB/enabled`): faster memory, a little more used.
4. Whether the kernel runs with KPTI (`dmesg | grep -i isolation`). KASLR turns
   it on for processors without E0PD. Turning it off weakens a protection: only
   if asked for.
5. The memory clock left by the bootloader (`clk_summary`): the kernel config
   has no driver that scales it.

## For later

- Video decoder (s5p-mfc): LibreELEC fixed the end-of-stream flag, the drain and
  START after a seek on the Exynos 5422. Ours stalls in a similar way, but this
  was not tested on the 7870, and VP9 is not covered. A kernel change: needs its
  own build and restart.
- Android's cached app freezer: Android as a whole is already frozen when no
  app of it is open, so there is little to gain.

## Sources

- https://docs.mesa3d.org/drivers/panfrost.html
- https://www.collabora.com/news-and-blog/blog/2019/12/20/opening-up-mali-t720
- https://github.com/LibreELEC/LibreELEC.tv/pull/12105
- https://wiki.archlinux.org/title/ZRAM
- https://docs.kernel.org/admin-guide/mm/multigen_lru.html
- https://docs.kernel.org/admin-guide/mm/transhuge.html
- https://source.android.com/docs/core/runtime/configure
- https://source.android.com/docs/core/perf/cached-apps-freezer
- https://github.com/alessandro-fontana/gtaxlwifi-lineageos
