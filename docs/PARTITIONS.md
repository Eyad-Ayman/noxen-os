# Partitions of the SM-T585 and the plan for them

Read from the tablet on 25 December 2026. Step 1 was carried out that day.

The table has 23 partitions on a 29,820 MB eMMC. The ones that matter:

| Partition | MB | Holds | Plan |
|---|---|---|---|
| BOOT (p9) | 32 | kernel, first files, device tree | kernel 7.3.11 |
| SYSTEM (p19) | 3400 | the system: /boot 487 MB and / 2.8 GB inside it | read it without the loop layer |
| VENDOR (p20) | 410 | cold memory (zram writeback) | done; the Windows trial is kept on the PC |
| USERDATA (p23) | 25693 | /home, /opt, /usr/local, Android and flatpak data, swap file | stays; f2fs only after a full copy elsewhere |
| PARAM (p8) | 8 | start pictures | NOXEN start picture |
| CACHE (p21) | 64 | recovery's own files | stays |
| RECOVERY (p10) | 38 | TWRP, the way back | never |
| BOTA0/1, EFS, CPEFS, m9kefs1-3, RADIO, PERSISTENT, PERSDATA, boot0/1 | | bootloader, IMEI, modem, Samsung's own | never |

## Measured (reads only, 3 rounds of 3000)

/ is read through a loop device over SYSTEM. 4 KB random reads, mean:
0.186-0.193 ms through it, 0.163-0.170 ms from the partition: about 12% less.
Long reads are the same (278-279 and 280-282 MB/s).

## Steps, one at a time, each asked for first

1. VENDOR as the zram backing device (the running kernel has ZRAM_WRITEBACK).
   Pages nobody touched leave memory for good instead of staying compressed.
   Helps when memory is full; writes are to be limited (writeback_limit).
   Written: noxen-coldmem (at most 256 MB a day). Tried on the tablet with a
   stand-in in RAM: 73 MB of compressed pages left RAM and came back the same.
   On VENDOR itself: 61 MB left RAM in 3.0 s, and the 80 MB they unpack to came
   back the same in 2.75 s. So it only runs with less than a quarter of RAM free.
2. SYSTEM through device-mapper linear targets in the initramfs, no loop.
   Falls back to the loop if a target cannot be made.
3. No change to the partition table: SYSTEM, VENDOR and CACHE are neighbours
   and could be joined for 474 MB, but a broken table means no start at all.
