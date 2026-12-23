# rfm — pengelola berkas ringan untuk Raspberry Pi 1

Rust, X11 murni (x11rb), render CPU ke framebuffer, font DejaVu Sans dibaca saat jalan (fontdue). Tanpa GTK/GPU.
Tampilan meniru Explorer Windows NT 4 klasik: bilah menu (File, Edit, View, Help), toolbar, kolom Address, pohon folder
"All Folders", daftar rinci (Name, Size, Type, Modified) dengan header yang bisa diklik untuk mengurutkan, scrollbar gaya NT,
dan status bar berpanel (jumlah objek, ukuran terpilih, ruang kosong).

![rfm gaya Explorer NT](docs/rfm-nt-explorer.png)

Fitur: jelajah (klik ganda/Enter, Backspace naik, Alt+Kiri mundur), pohon folder dengan [+]/[-], kotak Address yang bisa
diketik (klik atau Ctrl+L; mendukung `~`), pilih banyak (Ctrl+klik, Shift+klik/panah, Spasi, Ctrl+A), salin/potong/tempel
(Ctrl+C/X/V), hapus ke tempat sampah freedesktop (Del), ganti nama (F2), folder baru (Ctrl+N), berkas tersembunyi (Ctrl+H),
urut berdasarkan nama/ukuran/jenis/tanggal, splitter pohon/daftar yang bisa digeser, menu lewat Alt+F/E/V/H atau F10.
Gambar JPEG/PNG/BMP/GIF dibuka dengan `rpv` sebagai penampil default, jenis lain dengan `xdg-open`.
Jika `rpv` belum tersedia, RFM kembali menggunakan `xdg-open`. Perintah dapat diubah melalui `RFM_IMAGE_VIEWER` dan `RFM_OPENER`.
Layar 16/24/32 bpp didukung (format piksel dibaca dari server X).

Tes: `cargo test` (butuh font DejaVu Sans terpasang).

## Instalasi (Raspberry Pi OS / Alpine di Pi 1)

Biner statis ARMv6, tanpa dependensi pustaka. Butuh font DejaVu Sans dan `xdg-utils` (untuk membuka berkas).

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

Build dari sumber: `sh armv6/build-armv6-musl.sh` (lihat .github/workflows/armv6.yml). Rilis dibuat oleh Actions: setiap push ke `main` memperbarui rilis `nightly`; push tag `v*` membuat rilis bernomor. Actions tidak menyimpan artefak.

Build ARMv6 (ringkas): `sh armv6/build-armv6-musl.sh` (lihat .github/workflows/armv6.yml).

## Ukuran dan RAM (emulator `qemu-arm -cpu arm1176`, BUKAN Pi asli)
| | rfm | PCManFM 1.4 (Alpine 3.25) |
|---|---|---|
| Biner | 760 KB (statis, musl) | 192 KB + libfm 0,8 MB + GTK3 8,7 MB; seluruh dependensi ±84 MiB terpasang (termasuk ikon) |
| Puncak RSS proses QEMU, idle | 33,8 MB (lantai QEMU: busybox 9,6 MB) | tidak terukur (lihat bawah) |
| 5.000 berkas | 36,3 MB | - |

Catatan: RSS QEMU memuat cache terjemahan TCG, jadi angka RSS tamu sebenarnya lebih kecil dari selisih 23 MB; ini batas atas.
PCManFM tidak bisa dijalankan di emulator ini: GTK3 Alpine 3.25 memuat semua gambar/ikon lewat glycin yang butuh `bwrap`
(namespace), dan itu gagal di bawah qemu-user di kontainer ini. Jadi perbandingan RAM PCManFM harus diukur di Pi asli.

## Project responsibilities

See [PROJECT-RESPONSIBILITIES.md](PROJECT-RESPONSIBILITIES.md) for this repository's ownership, work boundaries, release requirements, and hand-off rules within the Raspi + Alpine + Rust App ecosystem.
