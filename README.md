# Ruztpi File Manager (`rfm`)

Rust, X11 murni (x11rb), render CPU ke framebuffer, font DejaVu Sans dibaca saat jalan (fontdue). Tanpa GTK/GPU.

Tampilan meniru Explorer Windows NT 4 klasik: bilah menu (File, Edit, View, Help), toolbar, kotak Address, pohon folder
"All Folders", daftar rinci (Name, Size, Type, Modified) dengan header yang bisa diklik untuk mengurutkan, scrollbar dan
dialog gaya NT, serta status bar berpanel (jumlah objek, ukuran terpilih, ruang kosong).

![rfm gaya Explorer NT](docs/rfm-nt-explorer.png)

Toolbar: Back, Up, Cut, Copy, Paste, Delete, New folder, New file, Archive, Refresh. Fitur: jelajah (Panah Atas/Bawah memilih,
Enter/klik ganda membuka, Backspace naik, Alt+Kiri mundur, klik pohon folder), pilih banyak (Ctrl+klik, Shift+klik/panah, Spasi,
Ctrl+A), salin/potong/tempel (Ctrl+C/X/V), buat arsip TAR/TAR.GZ/TAR.BZ2/TAR.XZ/ZIP dari pilihan (Ctrl+T; format dipilih dari akhiran nama),
hapus ke tempat sampah freedesktop (Del), hapus permanen dengan konfirmasi (Shift+Delete), ganti nama (F2; tidak menimpa berkas
yang ada), folder baru (Ctrl+N), berkas kosong baru (Ctrl+Shift+N), tampilkan tersembunyi (Ctrl+H), lompat ke folder/berkas
lewat Ctrl+L atau klik kotak Address (mendukung `~`), muat ulang (F5), bersihkan pilihan (Esc), balik pilihan (Ctrl+I),
urut menurut nama/ukuran/jenis/tanggal, splitter pohon/daftar yang bisa digeser, menu lewat Alt+F/E/V/H atau F10.
Layar 16/24/32 bpp didukung (format piksel dibaca dari server X).

Baru di 0.14.0 (arsip):
- **Format arsip yang dijelajahi, diekstrak, dan dibuka seperti folder**: `.tar`, `.tar.gz/.tgz`, `.tar.bz2/.tbz2`, `.tar.xz/.txz` (perintah `tar`), `.zip` dan turunannya `.jar/.war/.whl/.xpi` (`unzip`), serta yang **baru**: `.tar.zst/.tzst` (`zstd` + `tar`), `.7z`, `.rar`, `.iso`, `.cpio`, `.deb`, `.rpm`, `.cab` (lewat 7-Zip), dan berkas tunggal `.gz/.bz2/.xz/.zst` (tampil sebagai arsip berisi satu berkas, diekstrak dengan perintah dekompresinya).
- **Dibuat** (Ctrl+T, nama berakhiran): `.tar`, `.tar.gz`, `.tar.bz2`, `.tar.xz`, `.zip`, dan yang baru `.tar.zst` dan `.7z`. `.rar` hanya bisa dibaca (formatnya tertutup).
- Paket tambahan sesuai format: `apk add 7zip` untuk 7z/rar/iso/cpio/deb/rpm/cab, `apk add zstd` untuk zst. Tanpa paketnya, rfm memberi pesan yang menyebut paket yang perlu dipasang; format lain tetap jalan.
![ikon dan dialog arsip baru](docs/rfm-v0140-arsip.png)

- Aman: jalur keluar folder dan symlink di dalam arsip (zip, 7z, tar) ditolak saat ekstrak; arsip 7z dibuat dengan symlink disimpan sebagai symlink (tidak diikuti). Arsip berpassword belum didukung (pesan galat dari 7z ditampilkan).

Baru di 0.11.1:
- Judul jendela dengan nama folder Arab (atau aksara lain) tampil benar, tidak lagi menjadi karakter rusak.

Baru di 0.11.0:
- **Ganti nama langsung di daftar** (F2, menu Berkas > Ganti nama, atau klik kanan > Rename), tanpa dialog: nama berubah menjadi kotak isian di barisnya. Nama tanpa ekstensi langsung terpilih; Enter menerapkan, Esc membatalkan, klik di luar kotak menerapkan, klik di dalam memindahkan kursor. Semua tombol kotak teks (Home/End, panah, seleksi Shift, papan klip, urung) bekerja, juga pada nama Arab (kursor dan seleksi mengikuti urutan gambar kanan-ke-kiri).

![ganti nama langsung di daftar](docs/rfm-v0110-ganti-nama-langsung.png)

Baru di 0.9.0:
- **Kotak isian teks bisa digerakkan** (Ganti nama, Folder/Berkas baru, Buat arsip, Ekstrak, Open With, Cari, dan bilah alamat). Sebelumnya kursor selalu di ujung dan hanya Backspace yang bekerja, sedangkan Home malah memilih berkas pertama. Kini Home/End, panah kiri/kanan (Ctrl = per kata), Delete, Ctrl+Backspace, seleksi dengan Shift, Ctrl+A/C/X/V (papan klip X), serta Ctrl+Z/Y bekerja. Kotak isian ini dipakai bersama dari pustaka `ruztpi-field` (oldraspi-common v0.10.0). Pada Ganti nama, nama tanpa ekstensi langsung terpilih, sehingga mengetik tidak menghapus ekstensi.

![kotak isian: kursor di tengah teks](docs/rfm-v090-kolom-teks.png)

Baru di 0.8.1:
- **Symlink ke folder tampil sebagai folder** di panel kanan (sebelumnya tampil sebagai berkas), dengan ikon sesuai tujuan, dan Enter masuk ke folder tujuan. Semua symlink ditulis **miring** supaya mudah dibedakan; symlink rusak tampil sebagai berkas miring. Jenis, ukuran, dan tanggal mengikuti tujuan; Properties menambah baris "Link ke". Pencarian tetap tidak mengikuti symlink folder (mencegah putaran tak berujung).
- **Berkas yang bisa dieksekusi dijalankan** dengan Enter atau klik ganda, termasuk lewat symlink: berkas biasa berizin eksekusi yang isinya program (ELF) atau skrip berawalan `#!` dijalankan di foldernya, terlepas dari rfm. Teks biasa yang kebetulan berizin eksekusi tetap dibuka di rpad, dan pilihan "Open With" yang tersimpan di `apps.conf` tetap didahulukan.

![symlink: ikon menurut tujuan, tulisan miring](docs/rfm-v081-symlink.png)

Baru di 0.8.0:
- **Pencarian berkas (Ctrl+F, menu Sunting > Cari)**, ditulis sendiri di Rust tanpa memanggil `find`. Menelusuri folder yang sedang dibuka beserta seluruh subfoldernya sedikit demi sedikit dari event loop (tanpa utas): hasil muncul bertahap, bilah status menampilkan jumlah ditemukan dan diperiksa, dan **Esc membatalkan** kapan saja (hasil yang sudah ada tetap dipakai; Esc sekali lagi, Backspace, atau Back menutup hasil). Symlink tidak diikuti dan berkas tersembunyi dilewati kecuali "Show Hidden Files" aktif.
- Sintaks satu baris: kata nama (tanpa huruf besar-kecil; `*` dan `?` boleh, tanpa itu berarti "mengandung"), `jenis:berkas` atau `jenis:folder`, `ukuran:>1M` atau `ukuran:<500K` (K, M, G; hanya berkas), `hari:7` (diubah dalam 7 hari terakhir). Semua syarat harus cocok. Contoh: `*.txt jenis:berkas ukuran:>1M hari:7`. Kata kunci Inggris (`type:file|dir`, `size:`, `days:`) juga diterima.
- Hasil tampil di daftar dengan nama relatif (`dokumen/catatan1.txt`); Enter membuka berkas atau masuk ke folder, klik kanan, Copy/Cut/Delete, Open With, dan Properties bekerja. Rename, buat baru, Paste, dan arsip dimatikan di tampilan hasil. F5 mengulang pencarian.
- Belum ada: pencarian isi berkas (jauh lebih lambat; akan jadi pilihan terpisah).

![hasil pencarian](docs/rfm-v080-pencarian.png)

Baru di 0.7.0:
- **Antarmuka berbahasa Indonesia** (bawaan): menu, kolom, tombol, dan dialog memakai daftar istilah bersama `ruztpi-text` dari `oldraspi-common` (tag v0.5.1), ditambah kata khusus rfm di `lang/id.txt`. Bahasa mengikuti locale (`LC_ALL`, `LC_MESSAGES`, `LANG`); `LANG=en_US.UTF-8 rfm` memakai bahasa Inggris (`lang/en.txt`). Bahasa baru cukup menambah berkas `lang/xx.txt`. Pesan status panjang di bilah bawah (galat, hasil operasi) masih Indonesia saja.
- Lebar menu disesuaikan dengan kata Indonesia.

![menu berbahasa Indonesia](docs/rfm-v070-bahasa-indonesia.png)

Baru di 0.6.0:
- **Menu klik kanan** pada berkas/folder (Open, Open With, Cut, Copy, Rename, Delete, Properties) dan pada area kosong (New Folder, New File, Paste, Refresh, Properties).
- **Open With...** (File menu): masukkan perintah, dan centang "Selalu pakai untuk berkas .ext" untuk menyimpannya di `~/.config/rfm/apps.conf` (baris `ekstensi=perintah`). Aplikasi bawaan baru: PDF memakai `rpdf` (`RFM_PDF_VIEWER`), audio (mp3 ogg opus wav flac m4a aac mid) memakai `rplay` (`RFM_PLAYER`); bila programnya belum terpasang, dicoba `xdg-open`.
- **Properties** (Alt+Enter): nama, jenis, lokasi, ukuran, waktu ubah, izin, pemilik.
- **Salin/pindah dengan jendela kemajuan**: persen dan tombol Cancel; bila nama sudah ada muncul pilihan Replace / Skip / Keep Both (opsi "Terapkan ke semua"). Salinan folder ke dalam dirinya sendiri ditolak, berkas setengah jadi dihapus saat dibatalkan.

![menu klik kanan](docs/rfm-v060-context-menu.png)
![dialog konflik nama](docs/rfm-v060-konflik.png)

Baru di 0.5.0: berkas arsip punya ikon sendiri (kertas dengan ritsleting hijau), jenis "ZIP Archive"/"GZ Archive" di kolom Type, serta dukungan **zip**: jelajah, Extract (Ctrl+E), dan buat (nama berakhiran `.zip` di Create Archive). Pembuatan juga mendukung `.tar.bz2` dan `.tar.xz`. Butuh paket `zip` dan `unzip` (`apk add zip unzip`; sudah jadi dependensi paket apk). Zip yang berisi symlink ditolak saat diekstrak.

Baru di 0.4.0:
- **Berkas baru langsung muncul.** Folder yang dibuka dipantau lewat inotify (tanpa polling, CPU idle nol), jadi berkas yang
  dibuat, dihapus, atau diganti nama oleh program lain (mis. rpad) tampil otomatis; pilihan dan posisi gulir dipertahankan.
- **Dialog NT untuk Rename (F2), New Folder (Ctrl+N), New File (Ctrl+Shift+N)**, lengkap dengan tombol OK/Cancel.
- **Trash bisa dibuka**: View > Open Trash (Ctrl+Shift+T) atau simpul "Trash" di pohon folder. Isinya `~/.local/share/Trash/files`
  (dengan `info/*.trashinfo`, standar freedesktop). File > Restore from Trash mengembalikan ke lokasi asal tanpa menimpa,
  File > Empty Trash mengosongkan, Delete di dalam Trash menghapus permanen setelah konfirmasi.
- **Arsip terintegrasi**: Enter/klik ganda pada `.tar`, `.tar.gz`, `.tgz`, `.tar.bz2`, `.tar.xz` membukanya seperti folder (hanya baca).
  File > Extract... (Ctrl+E) mengekstrak seluruh arsip atau item terpilih ke folder baru; membuka berkas di dalam arsip
  mengekstraknya ke folder sementara lalu membukanya dengan aplikasi terkait. Jalur absolut atau `..` di dalam arsip ditolak.

![berkas arsip punya ikon sendiri, zip didukung](docs/rfm-v050-zip.png)
![dialog New Folder](docs/rfm-v030-dialog.png)
![menjelajah arsip seperti folder](docs/rfm-v030-archive.png)

Tes: `cargo test` (tes gambar dilewati bila font DejaVu Sans tidak terpasang).

## Membuka sebagai root

Klik kanan berkas atau folder, lalu **Buka sebagai root** (**Jalankan sebagai root** untuk berkas yang bisa
dieksekusi). Di area kosong, pilihan yang sama membuka folder saat ini. Kata sandi ditanyakan oleh
`rdesk --as-root` (Ruztpi Desktop 0.12.0 atau lebih baru); tanpa `rdesk`, pilihan ini tidak muncul. Jendela
rfm yang berjalan sebagai root ditandai **(root)** di judulnya.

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
for n in 16 32 48; do sudo install -Dm644 assets/ruztpi-fileman-$n.png /usr/share/icons/hicolor/${n}x$n/apps/ruztpi-fileman.png; done   # ikon launcher (dari repo)
rfm            # atau: rfm /folder
```

Rilis bernomor (semver X.Y.Z; versi sama di `Cargo.toml`, tag `vX.Y.Z`, dan `pkgver` apkrepo): jalankan workflow `armv6` lewat *Run workflow* dengan input versi. Actions memeriksa kesamaan dengan `Cargo.toml`, menolak tag yang sudah terbit, lalu membuat tag dan rilis. Tag tidak didorong manual dan tidak dipakai ulang. Workflow tidak menyimpan artefak Actions.

Build dari sumber: `sh armv6/build-armv6-musl.sh` (lihat .github/workflows/armv6.yml). Setiap push ke branch pengembangan menerbitkan preview release di GitHub Releases; push tag `v*` membuat rilis bernomor. Binary dan checksum tersedia pada halaman release, bukan hanya sebagai artifact Actions.

## Ukuran dan RAM (emulator `qemu-arm -cpu arm1176`, BUKAN Pi asli)

| | rfm | PCManFM 1.4 (Alpine 3.25) |
|---|---|---|
| Biner | 830 KB (statis, musl) | 192 KB + libfm 0,8 MB + GTK3 8,7 MB; seluruh dependensi ±84 MiB terpasang (termasuk ikon) |
| Puncak RSS proses QEMU, idle | 35,3 MB (lantai QEMU: busybox 9,6 MB; v0.2.0: 36,0 MB) | tidak terukur (lihat bawah) |
| 5.000 berkas | 35,7 MB (v0.2.0: 36,5 MB) | - |

Catatan: RSS QEMU memuat cache terjemahan TCG, jadi angka RSS tamu sebenarnya lebih kecil dari selisih 23 MB; ini batas atas.
PCManFM tidak bisa dijalankan di emulator ini: GTK3 Alpine 3.25 memuat semua gambar/ikon lewat glycin yang butuh `bwrap`
(namespace), dan itu gagal di bawah qemu-user di kontainer ini. Jadi perbandingan RAM PCManFM harus diukur di Pi asli.
