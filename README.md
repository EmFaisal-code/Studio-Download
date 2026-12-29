<div align="center">
  <img src="app_icon.png" alt="Studio Download Logo" width="100" height="100" style="border-radius: 20px; box-shadow: 0 4px 20px rgba(0,0,0,0.3);">
  <h1>Studio Download — Desktop Media Engine</h1>
  <p><strong>Versi 2.1.0 (v2.1) — High-Performance Rust + Tauri v2 Media Downloader &amp; Trimmer for Creators and Editors</strong></p>

  <p>
    <a href="https://github.com/EmFaisal-code/Studio-Download/releases"><img src="https://img.shields.io/badge/Release-v2.1.0-amber?style=for-the-badge" alt="Release v2.1.0"></a>
    <a href="./LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue?style=for-the-badge" alt="License GPL-3.0"></a>
    <a href="https://www.tiktok.com/@em.n.ef"><img src="https://img.shields.io/badge/Creator-%40em.n.ef-ff0050?style=for-the-badge&logo=tiktok&logoColor=white" alt="TikTok @em.n.ef"></a>
    <a href="https://sociabuzz.com/emef/tribe"><img src="https://img.shields.io/badge/Support-SociaBuzz%20Tribe-orange?style=for-the-badge" alt="SociaBuzz"></a>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6?style=for-the-badge&logo=windows" alt="Windows Platform">
  </p>

  <p>
    Dibuat oleh <strong><a href="https://www.tiktok.com/@em.n.ef">@em.n.ef</a></strong> (Em Faisal / EmEF)<br>
    Dukung kreator melalui <strong><a href="https://sociabuzz.com/emef/tribe">SociaBuzz Tribe</a></strong>
  </p>
</div>

---

## 🌟 Fitur Unggulan (v2.1.0)

- **Native Rust Engine (Tauri v2 + Axum)**: Ringan, cepat, responsif, tanpa ketergantungan Python di installer Windows, dan **tanpa login / akun apa pun** untuk langsung digunakan.
- **Ekstraksi Video Multi-Platform hingga 4K / 8K**: Mendukung YouTube (4K/8K 60fps & HDR), TikTok (No Watermark & Playlist 1000+ video), Instagram, serta stream HLS (`.m3u8`).
- **Visual Video Trimmer (Multi-Clip NLE)**: Pilih titik **IN / OUT** langsung di video player dengan dukungan durasi panjang (> 1 jam), zoom timeline (`Full` / `10m` / `2m`), dan unduh banyak potongan klip sekaligus.
- **Kompatibilitas NLE (Video Editor Ready)**: Mendukung H.264/VP9 + AAC (MKV/MP4), AV1, hingga **Apple ProRes 422 (.MOV Master)** untuk Premiere Pro, DaVinci Resolve, CapCut, dan After Effects tanpa *black screen*.
- **Ekstraksi Audio Studio-Grade**: Simpan ke **MP3 320kbps**, **M4A (AAC)**, FLAC, WAV, dan OPUS.
- **Batas Minimum Kapasitas Disk yang Bisa Diatur Pengguna**: Atur sendiri batas ruang kosong minimum disk (dalam MB, preset `0 MB` – `10 GB`, default `300 MB`) di menu Pengaturan; unduhan & konversi otomatis dijeda aman (*lossless pause*) saat penyimpanan menipis dan otomatis lanjut begitu ruang kosong mencukupi kembali.
- **Sistem Auto-Update GitHub 1-Klik**: Deteksi otomatis versi terbaru langsung dari **GitHub Releases**, lengkap dengan catatan rilis, notifikasi banner, serta unduh & jalankan installer pembaruan langsung dari dalam aplikasi.
- **Ekstensi Browser Pendamping (Chrome / Edge / Brave)**: Tangkap tautan video streaming dari tab aktif dan sinkronisasi cookies anti-bot YouTube dengan 1 klik.
- **Dukungan Bilingual (ID / EN) & Tema Ganda**: Beralih instan antara Bahasa Indonesia / English serta tema **Developer Dark Zinc** dan **Studio Modern Yellow**.

---

## 🚀 Cara Menjalankan & Instalasi

### Opsi 1: Installer Standalone Windows (Rekomendasi)
1. Unduh installer terbaru dari **[GitHub Releases](https://github.com/EmFaisal-code/Studio-Download/releases)**:
   - **`Studio Download_2.1.0_x64-setup.exe`** (NSIS Installer — rekomendasi, ringan & cepat)
   - **`Studio Download_2.1.0_x64_en-US.msi`** (WiX MSI Installer)
2. Jalankan installer — `yt-dlp`, `FFmpeg`, dan folder `Extension/` sudah terbundel lengkap di dalamnya (*zero dependencies*).

### Opsi 2: Build dari Source Code (Rust + Tauri v2)
Pastikan **Rust (`cargo`)** dan **Node.js** sudah terpasang:

```bash
# 1. Clone repositori
git clone https://github.com/EmFaisal-code/Studio-Download.git
cd Studio-Download/studio-download-rs

# 2. Install dependensi Tauri CLI
npm install

# 3. Jalankan mode pengembangan atau build installer
npm run dev
# atau build installer release:
npm run build
```

---

## 🔄 Pembaruan Otomatis (GitHub Releases)

Studio Download v2.1+ memeriksa rilis terbaru secara otomatis dari [GitHub Releases](https://github.com/EmFaisal-code/Studio-Download/releases):

1. Saat versi baru tersedia, muncul **banner notifikasi pembaruan** di bagian atas aplikasi serta titik indikator di tombol **Cek Update** (footer).
2. Klik **Unduh & Install** untuk mengunduh installer `.exe` / `.msi` resmi dari GitHub Releases dengan progress bar *real-time*, lalu aplikasi otomatis menjalankan installer pembaruan.
3. Anda juga dapat memeriksa update kapan saja secara manual lewat tombol **Cek Update** di footer aplikasi.

---

## 🧩 Memasang Ekstensi Browser Companion

1. Buka menu **Pengaturan** (`CONFIG`) di pojok kanan atas aplikasi.
2. Pilih tab **[04] Ekstensi Browser**, lalu klik **"Buka Folder Ekstensi"**.
3. Di Google Chrome / Edge / Brave, buka `chrome://extensions`, aktifkan **Developer mode**, klik **Load unpacked**, dan pilih folder `Extension` / `extra`.

---

## 📂 Struktur Repositori

```
Studio-Download/
├── studio-download-rs/     # Aplikasi Desktop Native (Rust + Tauri v2 + Axum)
│   └── src-tauri/src/      # Core downloader, parser, conversion_guard, GitHub updater, server
├── frontend/               # Antarmuka Webview Desktop (HTML/CSS/JS + i18n ID/EN)
├── extra/                  # Ekstensi Browser Companion (Manifest v3)
├── backend/                # Legacy Python FastAPI backend (tersinkronisasi)
├── ui/                     # Legacy PySide6 UI
├── LICENSE                 # Lisensi GNU GPL v3.0
└── README.md               # Dokumentasi proyek
```

---

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0)**.
You may use, study, modify, and redistribute this software under the terms of
the license. If you distribute a modified version or a work covered by the
GPL, you must comply with its source-code, notice, and same-license
requirements.

See [LICENSE](./LICENSE) for the complete license text.

Copyright (C) 2026 Em Faisal (EmEF), for the original portions of this project.

---

## ☕ Dukungan & Donasi

Jika Studio Download bermanfaat untuk kebutuhan konten dan editing Anda, dukung pengembangannya melalui:

- 💸 **SociaBuzz Tribe**: [https://sociabuzz.com/emef/tribe](https://sociabuzz.com/emef/tribe)
- 📱 **TikTok**: [@em.n.ef](https://www.tiktok.com/@em.n.ef)
- 💻 **GitHub Releases**: [https://github.com/EmFaisal-code/Studio-Download/releases](https://github.com/EmFaisal-code/Studio-Download/releases)

---

<div align="center">
  <sub>Studio Download — Licensed under <a href="./LICENSE">GPL-3.0</a>. Made with ❤️ by <strong>@em.n.ef</strong></sub>
</div>
