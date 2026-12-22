# rfm — pengelola berkas ringan untuk Raspberry Pi 1

Rust, X11 murni (x11rb), render CPU ke framebuffer, font DejaVu Sans dibaca saat jalan (fontdue). Tanpa GTK/GPU.

Toolbar: Back, Up, Refresh, New folder, New file, Archive. Fitur: jelajah (Panah Atas/Bawah untuk memilih, Enter/klik ganda membuka, Backspace naik, Alt+Kiri mundur), pilih banyak (Ctrl+klik, Spasi, Ctrl+A),
salin/potong/tempel (Ctrl+C/X/V), buat arsip TAR/TAR.GZ dari pilihan (Ctrl+T; nama berakhiran `.tar` atau `.tar.gz`), hapus ke tempat sampah freedesktop (Del), hapus permanen dengan konfirmasi (Shift+Delete), ganti nama (F2), folder baru (Ctrl+N), berkas kosong baru (Ctrl+Shift+N),
tampilkan tersembunyi (Ctrl+H), lompat ke folder/berkas lewat Ctrl+L, muat ulang direktori (F5), bersihkan pilihan (Esc), balik pilihan (Ctrl+I), ringkasan ukuran pilihan.

## Pembukaan berkas

RFM dapat membuat arsip TAR dan TAR.GZ tanpa pustaka Rust tambahan: pilih satu atau beberapa berkas/folder, tekan Ctrl+T, lalu masukkan nama dengan akhiran `.tar` atau `.tar.gz`. RFM memanggil perintah sistem `tar` (BusyBox atau GNU tar); arsip dibuat di direktori aktif dan tidak menimpa berkas yang sudah ada.

RFM memakai asosiasi internal agar aplikasi dalam proyek OldRaspi dapat digunakan langsung:

| Jenis berkas | Aplikasi |
|---|---|
| Teks, konfigurasi, dan source code | `rpad` |
| JPEG, PNG, BMP, GIF | `rpv` |
| PDF, arsip, audio/video, dan format lain | `xdg-open` |

Jika Picture Viewer belum terpasang, RFM otomatis mencoba `xdg-open` untuk gambar. Editor teks diarahkan langsung ke `rpad`; pasang editor tersebut agar pembukaan teks berfungsi.

Perintah aplikasi dapat diganti melalui environment:
- `(editor teks ditetapkan langsung ke `rpad`; tidak memakai asosiasi MIME desktop)` — default `rpad`
- `RFM_IMAGE_VIEWER` — default `rpv`
- `RFM_OPENER` — default `xdg-open`

Contoh: `RFM_IMAGE_VIEWER=/usr/local/bin/rpv rfm`.

## Instalasi (Raspberry Pi OS / Alpine di Pi 1)

Biner RFM statis ARMv6, tanpa dependensi pustaka. Butuh font DejaVu Sans dan `xdg-utils` untuk format yang memakai aplikasi desktop default.

```sh
# Alpine:        apk add font-dejavu xdg-utils
# Raspberry Pi OS: sudo apt install fonts-dejavu-core xdg-utils
V=nightly   # atau tag rilis, mis. v0.1.0
B=https://github.com/dev-sutriadi/oldraspi-fileman/releases/download/$V
curl -LO $B/rfm-armv6-musl -O $B/SHA256SUMS -O $B/rfm.desktop
sha256sum -c SHA256SUMS --ignore-missing
sudo install -m755 rfm-armv6-musl /usr/local/bin/rfm
sudo install -m644 rfm.desktop /usr/share/applications/rfm.desktop
rfm            # atau: rfm /folder
```

Build dari sumber: `sh armv6/build-armv6-musl.sh` (lihat .github/workflows/armv6.yml). Setiap push ke branch pengembangan menerbitkan preview release di GitHub Releases; push tag `v*` membuat rilis bernomor. Binary dan checksum tersedia pada halaman release, bukan hanya sebagai artifact Actions.

## Ukuran dan RAM (emulator `qemu-arm -cpu arm1176`, BUKAN Pi asli)

| | rfm | PCManFM 1.4 (Alpine 3.25) |
|---|---|---|
| Biner | 711 KB (statis, musl) | 192 KB + libfm 0,8 MB + GTK3 8,7 MB; seluruh dependensi ±84 MiB terpasang (termasuk ikon) |
| Puncak RSS proses QEMU, idle | 33 MB (lantai QEMU: busybox 9,6 MB) | tidak terukur (lihat bawah) |
| 5.000 berkas | 33,6 MB | - |

Catatan: RSS QEMU memuat cache terjemahan TCG, jadi angka RSS tamu sebenarnya lebih kecil dari selisih 23 MB; ini batas atas.
PCManFM tidak bisa dijalankan di emulator ini: GTK3 Alpine 3.25 memuat semua gambar/ikon lewat glycin yang butuh `bwrap`
(namespace), dan itu gagal di bawah qemu-user di kontainer ini. Jadi perbandingan RAM PCManFM harus diukur di Pi asli.
