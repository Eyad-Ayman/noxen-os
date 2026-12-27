# Samsung Galaxy Tab A 10.1 (2016) LTE — SM-T585 (`samsung-gtaxllte`)

**Status: running every day on a real tablet.** What works and what is left: the [list in the main README](../../README.md#what-works-and-what-is-left) and `device.json`.

| | |
|---|---|
| SoC | Exynos 7870 (8x Cortex-A53), Mali-T830 MP1 |
| RAM | 2 GB |
| Screen | 1200x1920 |
| Kernel | `linux-postmarketos-exynos7870` 7.3.11 + `kernel/exynos7870-gtaxllte.dts` |
| Boot | Samsung S-Boot → `boot.img` (Exynos DT image) in `BOOT`, installed from the recovery |

## What is in this folder

- `kernel/exynos7870-gtaxllte.dts`: the tablet's mainline device tree. Facts come
  from the vendor (GPL) device tree `exynos7870-gtaxl_common.dtsi` /
  `exynos7870-gtaxllte_eur_open_05.dts`.
- `kernel/APKBUILD`: the kernel package. Its source is
  [linux-noxen](https://github.com/Eyad-Ayman/linux-noxen).
- `pmaports/device-samsung-gtaxllte/`: the postmarketOS device package (start,
  sleep, charging screen).
- `pmaports/mesa/`: the graphics driver changes for the Mali-T830.
- `test/`: small checks that run on the tablet.
- `build-shell.sh`, `build.sh`, `image.conf`: the build.

The partition map is in [docs/PARTITIONS.md](../../docs/PARTITIONS.md). Nothing
writes to a tablet without asking its owner.
