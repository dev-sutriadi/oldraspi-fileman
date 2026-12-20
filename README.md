# rfm — pengelola berkas ringan untuk Raspberry Pi 1

Rust, X11 murni (x11rb), render CPU ke framebuffer, font DejaVu Sans dibaca saat jalan (fontdue). Tanpa GTK/GPU.

Fitur: jelajah (klik ganda/Enter, Backspace naik, Alt+Kiri mundur), pilih banyak (Ctrl+klik, Spasi, Ctrl+A),
salin/potong/tempel (Ctrl+C/X/V), hapus ke tempat sampah freedesktop (Del), ganti nama (F2), folder baru (Ctrl+N),
tampilkan tersembunyi (Ctrl+H), buka dengan `xdg-open` (atau `$RFM_OPENER`).

Build ARMv6: `sh armv6/build-armv6-musl.sh` (lihat .github/workflows/armv6.yml).

## Ukuran dan RAM (emulator `qemu-arm -cpu arm1176`, BUKAN Pi asli)
| | rfm | PCManFM 1.4 (Alpine 3.25) |
|---|---|---|
| Biner | 711 KB (statis, musl) | 192 KB + libfm 0,8 MB + GTK3 8,7 MB; seluruh dependensi ±84 MiB terpasang (termasuk ikon) |
| Puncak RSS proses QEMU, idle | 33 MB (lantai QEMU: busybox 9,6 MB) | tidak terukur (lihat bawah) |
| 5.000 berkas | 33,6 MB | - |

Catatan: RSS QEMU memuat cache terjemahan TCG, jadi angka RSS tamu sebenarnya lebih kecil dari selisih 23 MB; ini batas atas.
PCManFM tidak bisa dijalankan di emulator ini: GTK3 Alpine 3.25 memuat semua gambar/ikon lewat glycin yang butuh `bwrap`
(namespace), dan itu gagal di bawah qemu-user di kontainer ini. Jadi perbandingan RAM PCManFM harus diukur di Pi asli.
