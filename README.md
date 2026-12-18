<p align="center"><img src="assets/icon-256.png" width="128" alt="DyskRar"></p>

# DyskRar

Pengarsip file sederhana ala WinRAR, ditulis dengan Rust. Ada antarmuka grafis (egui) dan perintah CLI.

Format: `.zip`, `.7z`, `.rar` (hanya baca/ekstrak), `.tar`, `.tar.gz`, `.tar.bz2`, `.tar.xz`

## Build

```
cargo build --release
./target/release/dyskrar
```

## Pemakaian

```
dyskrar                         # buka GUI
dyskrar arsip.zip               # buka arsip di GUI (atau seret file ke jendela)
dyskrar a arsip.zip file folder # buat   (-l 0-9 tingkat kompresi)
dyskrar add arsip.zip lagi.txt  # tambah (khusus .zip)
dyskrar l arsip.zip             # daftar isi
dyskrar x arsip.zip -o tujuan   # ekstrak (-p password, atau sebutkan nama entri)
dyskrar t arsip.zip             # uji integritas
```

Batasan: `.rar` tidak bisa dibuat (format proprietary, hanya bisa dibaca lewat pustaka unrar); `add` hanya untuk `.zip`; zip ber-password hanya bisa diekstrak, belum dibuat.
