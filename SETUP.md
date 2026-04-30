# Panduan Setup & Penggunaan — MT5 Execution Engine

Panduan ini untuk kamu yang **tidak perlu paham coding** — cukup ikuti langkah-langkahnya. Engine akan otomatis mengeksekusi hasil analisis TradingAgents ke akun MT5 kamu.

---

## Arsitektur (Versi Sederhana)

Kemungkinan besar setup kamu seperti ini:

```
┌─ Windows (PC kamu) ───────────────────────┐
│                                            │
│  MetaTrader 5 ───┤ login akun trial       │
│                   │                        │
│  Engine .exe ─────┤ baca folder logs       │
│                   │ kirim order ke MT5     │
│                                            │
│  Python Sidecar ──┤ jembatan engine → MT5 │
│                                            │
├────────────────────────────────────────────┤
│  WSL (Linux di dalam Windows)              │
│                                            │
│  TradingAgents ───┤ analisis AI            │
│                   │ tulis hasil ke folder  │
│                   │ yg sama (shared)       │
└────────────────────────────────────────────┘
```

MT5 dan engine jalan di **Windows** (native). TradingAgents jalan di **WSL** (Linux). Mereka ketemu lewat folder yang sama.

---

## Yang Kamu Butuhkan

| Kebutuhan | Status |
|-----------|--------|
| **Windows 10/11** | ✅ Sudah |
| **MetaTrader 5** terinstall dan login akun trial | ✅ Sudah login |
| **TradingAgents** di WSL, bisa jalan | ✅ Sudah |
| **Folder `C:\Users\Akhmfz\mt5-execution-engine\`** | ✅ Sudah di-copy |
| **Python + MetaTrader5 package** di Windows | ✅ Sudah di `C:\Users\Akhmfz\mt5-sidecar\` |

Semua sudah disiapkan. Tinggal jalan.

---

## Cara Menjalankan — Tiap Hari

### Urutan WAJIB:

```
① Buka MT5          (Windows)
② Jalankan engine    (Windows)
③ Jalankan analisis  (WSL)
④ Lihat hasil di MT5 (Windows)
```

### Step 1: Buka MT5

Buka MetaTrader 5 seperti biasa. **Pastikan sudah login** ke akun trial kamu. Lihat pojok kanan atas — harus ada nomor akun dan nama broker.

Biarkan MT5 tetap terbuka. **Jangan di-close.**

### Step 2: Jalankan Engine (Dry-Run Dulu)

Buka **Command Prompt** di Windows:

```
Tekan Windows + R → ketik "cmd" → Enter
```

Masuk ke folder engine:

```cmd
cd C:\Users\Akhmfz\mt5-execution-engine
```

Jalankan mode **dry-run** (test, tanpa eksekusi real):

```cmd
mt5-execution-engine.exe --dry-run
```

Kamu akan lihat output seperti ini:

```
INFO MT5 Execution Engine v0.1.0 starting
INFO Config: watcher=C:\Users\Akhmfz\.tradingagents\logs risk.min_rating=Hold
INFO DRY RUN MODE — orders will be validated but NOT sent to MT5.
INFO Pre-marked 0 existing decision files as processed.
INFO File watcher started on: C:\Users\Akhmfz\.tradingagents\logs
```

**Biarkan jendela Command Prompt ini terbuka. Jangan ditutup.**

Engine sekarang sedang memantau folder. Setiap TradingAgents selesai analisis, engine akan otomatis membaca hasilnya.

### Step 3: Jalankan TradingAgents di WSL

Buka **terminal WSL** (bisa dari Windows Terminal atau `wsl` di Command Prompt).

```bash
# Pastikan environment variable sudah aktif
source ~/.bashrc

# Jalankan analisis
tradingagents analyze
```

Pilih saham yang kamu mau, pilih tanggal, pilih LLM provider, lalu jalankan.

TradingAgents akan menganalisis selama beberapa menit (tergantung provider dan depth). Setelah selesai, dia menulis hasilnya ke folder yang dimonitor engine.

### Step 4: Lihat Hasil di Jendela Engine

Begitu TradingAgents selesai, **kembali ke jendela Command Prompt** (yang menjalankan engine). Kamu akan lihat:

```
INFO New decision file detected: ...\full_states_log_2026-04-30.json
INFO Parsed decision: NVDA | 2026-04-30 | Buy | entry=950.00 | sl=880.00 | tp=1200.00
INFO Processing decision: NVDA | 2026-04-30 | Buy
INFO Risk check PASSED for NVDA
INFO DRY RUN — would have sent order: NVDA Buy sl=880.00 tp=1200.00
```

Setiap baris artinya:

| Baris | Artinya |
|-------|---------|
| `New decision file detected` | Engine menemukan hasil analisis baru |
| `Parsed decision: NVDA ... Buy` | Engine membaca: saham NVDA, rekomendasi **Buy**, entry $950, stop loss $880, target $1200 |
| `Risk check PASSED` | Lulus pengecekan risk management |
| `DRY RUN — would have sent order` | **TEST MODE**: order tidak benar-benar dikirim. Di live mode nanti, baris ini akan berubah jadi `Order FILLED` |

Kalau kamu lihat 4 baris di atas, **semua berfungsi dengan benar.**

---

## Live Mode — Eksekusi Real

Kalau test dry-run sudah oke, kamu bisa jalankan live mode. **Gunakan akun trial/demo dulu.**

### Cara:

1. Tutup engine dry-run dengan **Ctrl+C** di jendela Command Prompt
2. Jalankan ulang tanpa `--dry-run`:

```cmd
cd C:\Users\Akhmfz\mt5-execution-engine
mt5-execution-engine.exe
```

Output akan mirip, tapi tanpa tulisan `DRY RUN MODE`:

```
INFO MT5 Execution Engine v0.1.0 starting
INFO MT5 connected. Syncing initial account state...
INFO Synced 0 open positions from MT5 (equity=10035.42)
INFO File watcher started on: C:\Users\Akhmfz\.tradingagents\logs
```

Sekarang kalau kamu jalankan TradingAgents dan hasilnya Buy/Sell, **order akan langsung masuk ke MT5**. Kamu bisa lihat posisi baru di tab "Trade" di MT5.

---

## Setting Risk Management

Buka file `C:\Users\Akhmfz\mt5-execution-engine\config\default.toml` pakai Notepad.

Bagian yang bisa kamu ubah:

```toml
[risk]
max_position_pct = 10.0          # Maksimal 10% modal untuk 1 saham
max_total_exposure_pct = 50.0    # Maksimal 50% modal total semua posisi
min_rating = "Hold"              # Rating minimum yg dieksekusi
require_stop_loss = true         # WAJIB true — jangan diubah!
default_stop_loss_pct = 5.0      # SL default 5% dari harga entry
```

**Contoh:** Modal $10,000
- Maksimal 1 posisi = $1,000 (10%)
- Maksimal semua posisi = $5,000 (50%)
- Rating "Hold" tidak dieksekusi
- Kalau analisis tidak kasih stop loss, engine pakai 5% dari harga entry

### Rekomendasi Profil

| Profil | max_position | max_exposure | min_rating |
|--------|-------------|-------------|------------|
| **Hati-hati** | 5% | 25% | Overweight (hanya Buy & Overweight) |
| **Normal** | 10% | 50% | Hold |
| **Berani** | 15% | 75% | Underweight (semua kecuali Sell) |

---

## Pertanyaan Umum

### "Engine tidak mendeteksi file hasil analisis"

1. Pastikan WSL sudah menjalankan `source ~/.bashrc` sebelum `tradingagents analyze`
2. Cek folder `C:\Users\Akhmfz\.tradingagents\logs\` di File Explorer — harus ada subfolder dengan nama saham
3. Restart engine (Ctrl+C, lalu jalankan lagi)

### "Ada error 'sidecar connection failed'"

Engine tidak bisa connect ke MT5. Pastikan:
- **MT5 sedang terbuka dan login** (harus, tidak boleh ditutup)
- Cek `config/default.toml` — `mt5_login = 0` sudah benar (pakai sesi MT5 yang sedang login)

### "Order tidak muncul di MT5"

Cek di jendela engine:
- Kalau ada tulisan **REJECTED** merah → baca alasannya
- Kalau rating-nya **Hold** → memang tidak dieksekusi (sesuai setting `min_rating`)
- Kalau sudah ada posisi di saham yang sama → engine mencegah duplicate
- Kalau saldo tidak cukup → exposure limit tercapai

### "Volume order = 0 di dry-run?"

Normal. Di dry-run, engine tidak connect ke MT5, jadi tidak tahu saldo real kamu. Di **live mode**, engine akan membaca saldo dari MT5 dan menghitung volume yang benar (sekian % dari equity).

### "Cara berhentiin engine"

Di jendela Command Prompt, tekan **Ctrl+C**. Engine akan berhenti. Posisi yang sudah terbuka di MT5 **tidak** ditutup — tetap ada.

### "Aman pakai akun real?"

**Tes dulu pakai akun demo/trial minimal 1 minggu.** Pastikan:
- Order masuk dengan benar
- Stop loss terpasang
- Tidak ada order aneh
- Profit/loss sesuai ekspektasi

Setelah yakin, baru ganti ke akun real.

---

## Troubleshooting

| Masalah | Solusi |
|---------|--------|
| `'mt5-execution-engine.exe' is not recognized` | Kamu belum `cd` ke folder `C:\Users\Akhmfz\mt5-execution-engine` |
| Engine tidak ada output sama sekali | Cek apakah antivirus mem-block `.exe`-nya |
| `python: command not found` di log engine | File `config/default.toml` salah path python_bin — harusnya `C:\Users\Akhmfz\mt5-sidecar\Scripts\python.exe` |
| TradingAgents tidak menghasilkan file | Jalankan `source ~/.bashrc` dulu, lalu cek `echo $TRADINGAGENTS_RESULTS_DIR` harus menunjuk ke `/mnt/c/Users/Akhmfz/.tradingagents/logs` |
| Posisi tidak muncul di MT5 live mode | Buka tab "Journal" di MT5 (Ctrl+T → tab Journal) — cek error di situ |

---

## Ringkasan — Sekali Baca

```
SETUP AWAL (sekali saja — sudah dilakukan):
  ✅ Semua file ada di C:\Users\Akhmfz\mt5-execution-engine\
  ✅ Python + MetaTrader5 di C:\Users\Akhmfz\mt5-sidecar\
  ✅ TradingAgents di WSL → output ke shared folder
  ✅ Config sudah disesuaikan

SETIAP HARI:
  1. Buka MT5 → pastikan login
  2. CMD: cd C:\Users\Akhmfz\mt5-execution-engine
  3. CMD: mt5-execution-engine.exe --dry-run  (test)
  4. WSL: source ~/.bashrc && tradingagents analyze
  5. Kembali ke CMD → lihat hasil deteksi
  6. Kalau sudah pede: Ctrl+C → mt5-execution-engine.exe (live)
  7. Done — engine eksekusi otomatis
```
