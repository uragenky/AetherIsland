# AetherIsland (Windows Dynamic Island & Emoticon Companion)

An ultra-lightweight, high-performance Dynamic Island utility primarily built for Windows 10/11 (with cross-platform Linux build support) featuring an expressive eye companion, hardware telemetry monitor, universal media playback controls, Ghost Mode transparency, and auto-synchronized lyrics.

---

## Features

1. **Eyes Companion Emoticon (Desktop Pet Companion)**
   - Vektor mata ekspresif berbasis SVG tanpa bloat.
   - Kedipan mata natural (*random natural blinking*).
   - Melirik mengikuti pergerakan kursor mouse di seluruh layar (*global cursor tracking* via Win32 `GetCursorPos`).
   - **Reaksi & Ekspresi Interaktif Dinamis**:
     - **Dizzy Drag Spin**: Mata berputar menjadi spiral anime lucu berwarna ungu lilac saat jendela di-drag dengan kursor.
     - **Petting / Scratching (`^ ^`)**: Mengusap kursor bolak-balik di atas mata memicu ekspresi squint bahagia tersenyum dengan pantulan ceria.
     - **Electric Charging Flash (`⚡ ⚡`)**: Saat laptop dicolok ke charger, mata menyala menjadi kilatan petir neon kuning amber cerah selama 2,2 detik.
     - **Deep Sleep State**: Jika tidak ada pemutaran musik dan input OS idle selama 3 menit (`GetLastInputInfo`), mata tertidur rileks dengan animasi pernapasan halus dan partikel `"z"` melayang ke atas.
     - Reaksi musik (*music groove bouncing*), stres hardware (*stressed eyes* saat CPU > 80%), dan kedipan klik (*wink*).

2. **Liquid Morphing Dynamic Island, Ghost Mode & Multi-Edge Docking**
   - Transisi fisik lentur berbasis spring physics (*Framer Motion*).
   - **Multi-Edge Docking & Magnetic Snapping**:
     - Mendukung penempatan di **sisi atas** (*Top Notch*), **sisi bawah layar tepat di atas Windows Taskbar** (*Bottom Dock* via Win32 `GetMonitorInfoW` `rcWork`), maupun **melayang bebas** (*Floating Pill*).
     - **Tarikan Magnetik Fisik**: Menarik jendela secara otomatis saat dilepas dalam jarak $\le 20\text{px}$ dari tepi atas/bawah, $\le 22\text{px}$ dari sisi kiri/kanan (margin $16\text{px}$), atau $\le 30\text{px}$ dari sumbu tengah.
     - **Ekspansi Arah Cerdas & Tahan DPI**: Saat membesar di sisi bawah, jendela tumbuh ke arah atas secara atomik via `SetWindowPos`, serta otomatis menyesuaikan ulang saat terjadi `WM_DISPLAYCHANGE` atau `WM_DPICHANGED`.
   - **Ghost / Transparent Mode & Ambient Lyrics**:
     - Mode transparan click-through pada Windows (tahan `Alt` untuk berinteraksi) dengan tampilan scrim gelap semi-transparan yang tetap terbaca saat diperluas, serta **Ambient Lyrics** satu baris di samping kapsul compact.
   - **Smart Taskbar Z-Order & Fullscreen Auto-Hide**:
     - Memeriksa `GW_HWNDPREV` dan visibilitas flyout/Start Menu (`Shell_LightDismissOverlay`), serta otomatis menyembunyikan island saat aplikasi/game fullscreen aktif di monitor yang sama.
   - **Kontrol Cepat Audio & Context Menu**:
     - Scroll roda mouse di mode compact untuk mengatur master volume Windows, klik tengah untuk Play/Pause atau Mute, dan klik kanan untuk context menu native OS.

3. **System Resource Monitor & Modular Telemetry**
   - Pemantauan real-time CPU & RAM (`sysinfo`), GPU via Windows PDH (`\GPU Engine(*)\Utilization Percentage`, dengan fallback `N/A`), status Baterai & AC via Win32 `GetSystemPowerStatus`, serta bandwidth download/upload real-time.
   - **Actionable Telemetry**: Klik kartu CPU atau RAM untuk membuka Windows Task Manager (`taskmgr.exe`).
   - **Persistent Mini Sparklines**: Grafik garis tren 12 titik terakhir tersimpan konsisten di `App.tsx` meski dashboard ditutup/dibuka ulang.

4. **Universal Media Controls (Windows GSMTC)**
   - Mendukung Spotify, YouTube di browser Chromium/Gecko, Foobar2000, VLC, dan Apple Music melalui worker COM MTA + channel perintah dedicated.
   - Ekstraksi **Album Art Thumbnail** (`cover_url`), judul dengan marquee otomatis untuk judul panjang, timeline scrubber dengan interpolasi `LastUpdatedTime` + micro-clock `100ms`, kontrol Play/Pause/Next/Previous, serta deteksi `IsPlaybackPositionEnabled()` untuk mencegah seek palsu.

5. **Live Synced Lyrics & Multi-Script Romanizer**
   - Pencarian lirik otomatis via LRCLIB REST API (dengan fallback pencarian synced apabila `/api/get` hanya mengembalikan lirik polos, serta tampilan fallback plain lyrics).
   - **Manual Lyrics Candidate Selector**: Modal pemilihan versi lirik dengan kolom pencarian manual dan tombol `Reset to default` tanpa merusak cache default.
   - Pembersih metadata cerdas (`- Topic`, `VEVO`, `[Official MV]` tanpa menghapus `[Alexandros]`).
   - Parser LRC lengkap (multi-timestamp `[00:15.20][01:30.40]`, `[offset: +/-ms]`, jeda instrumental), kontrol offset `±0.25s`, **Click-to-Seek**, dan auto-scroll *dead-center* yang berhenti sementara saat user scroll/drag scrollbar.
   - **Engine Transliterasi Multi-Aksara**:
     - **Jepang**: Hepburn Romaji single-pass (sokuon akurat seperti `issho`/`happyou`, small kana, `々`, 3.116 Kanji).
     - **Korea**: Revised Romanization Hangul + Compatibility Jamo (`ㅋㅋㅋ`, `ㅠㅠ`).
     - **Sirilik & Arab**: Peta lengkap Sirilik (termasuk `П`) dan Arab (termasuk `ش`, ligatur `لا`, dan strip harakat).

---

## Tech Stack

- **Backend**: Rust 2021 + Tauri v2 (`windows-rs`, `sysinfo`, `reqwest`, `tokio`, `regex`).
- **Frontend**: React 19, TypeScript, Tailwind CSS, Framer Motion, Lucide Icons.

---

## How to Run & Develop

### Prerequisites
- Node.js v22+ & npm
- Rust toolchain (`rustc` & `cargo`)
- On Windows: WebView2 Runtime (pre-installed on Windows 10 & 11)
- Untuk build installer `.msi`: WiX Toolset v3 (`winget install -e --id FireGiant.WiX`)

### Development
```bash
# Install dependencies
npm install

# Run frontend dev server + Tauri desktop window
npm run tauri dev
```

### Production Build
```bash
# Build semua installer (NSIS .exe setup + .msi)
npm run tauri build

# Hanya build installer .msi Windows:
npm run tauri build -- --bundles msi
```

### Run Tests
```bash
npm test
npm run build
cd src-tauri && cargo test --lib
```
