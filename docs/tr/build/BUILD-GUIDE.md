# Artan OS — Derleme, ISO Oluşturma ve Sanal Makine Test Rehberi

Bu belge, **Artan OS** önyükleyicisinin (`artan-boot`), 64-bit yalın donanım çekirdeğinin (`artan-kernel`), bağımsız Ring 3 `.artapp` uygulamalarının, kalıcı SATA disk imajının (`build\artan-disk.img`) ve VirtualBox/QEMU/VMware uyumlu önyüklenebilir **UEFI Live ISO** imajının (`build\artan-os.iso`) nasıl derlenip test edileceğini açıklar.

---

## 1. Gereksinimler

| Bileşen | Gereksinim | Açıklama |
| --- | --- | --- |
| **İşletim Sistemi / Kabuk** | Windows (`PowerShell`, `CMD`), Linux/macOS (`sh`/`bash`) veya `Python 3.8+` | `scripts/` altında `build.ps1`, `build.py`, `build.sh`, `build.bat` (ve tekil paket için `build-app.*`) |
| **Rust Araç Zinciri** | `stable` (`rustup`) | Kök dizindeki `rust-toolchain.toml` otomatik olarak `rust-src`, `llvm-tools`, `x86_64-unknown-uefi` ve `x86_64-unknown-none` hedeflerini kurar |
| **İmaj / ISO Paketleme** | Ek araç gerekmez | `scripts/lib/*.py` (Python 3 standart kütüphanesi, çapraz platform) ve `scripts/dotnet/*.cs` (Windows yerleşik .NET/C#) ile çalışır (`xorriso`, `oscdimg`, `mkisofs`, `pip` veya Yönetici yetkisi gerekmez) |
| **QEMU (Opsiyonel)** | `qemu-system-x86_64` + OVMF | Windows'ta `C:\Program Files\qemu\share`, Linux/macOS'ta sistem OVMF yolları otomatik bulunur (`--ovmf` ile özel yol verilebilir) |
| **VirtualBox (Opsiyonel)** | Oracle VirtualBox 6.1 / 7.x | UEFI (`Enable EFI`) destekli |

> **Sıfır Dış Crate Politikası:** Tüm çalışma alanı crate'leri (`shared`, `boot`, `kernel`, `sdk/*`, `apps/*`) tamamen `#![no_std]` olup hiçbir harici `crates.io` bağımlılığı kullanmaz; internet bağlantısı olmadan çevrimdışı derlenebilir.

---

## 2. Hızlı Başlangıç Komutları

Proje kök dizininde tercih ettiğiniz ortam üzerinden çalıştırabilirsiniz:

### PowerShell (Windows)

```powershell
# 1. Standart Release LTO derleme (33 hedef: boot + kernel + 21 .artapp + 12 .artdrv + 256 MiB 3 Bölümlü Hibrit UEFI+AFS+Kurtarma build\artan-disk.img)
.\scripts\build.ps1 -Release

# 2. Derle ve QEMU (UEFI + WHPX) içinde hemen başlat
.\scripts\build.ps1 -Release -Run

# 3. VirtualBox / QEMU / VMware için önyüklenebilir UEFI Live ISO üret (build\artan-os.iso)
.\scripts\build.ps1 -Release -Iso

# 4. Üretilen ISO imajını QEMU'da saf optik CD-ROM olarak test et
.\scripts\build.ps1 -BootOnly -Iso

# 5. Mevcut kalıcı kullanıcı verilerini sıfırlayarak temiz disk imajı oluştur
.\scripts\build.ps1 -Release -ResetDisk

# 6. Yeniden derlemeden mevcut build\artan-disk.img ile QEMU'yu başlat (isteğe bağlı -Display sdl)
.\scripts\build.ps1 -BootOnly
```

### Python 3 (Windows / Linux / macOS)

```bash
python3 scripts/build.py --release --iso
python3 scripts/build.py --release --run
python3 scripts/build.py --boot-only --iso
```

### Windows CMD (`.bat`)

```bat
scripts\build.bat --release --iso
scripts\build.bat --release --run
scripts\build.bat -BootOnly -Display sdl
```

### POSIX `sh` / Bash (Linux / macOS / WSL / Git Bash)

```sh
./scripts/build.sh --release --iso
./scripts/build.sh --release --run
./scripts/build.sh --boot-only --iso
```

---

## 3. Derleme Parametre Referansı (`build.ps1` / `build.py` / `build.sh` / `build.bat`)

| PowerShell | Python / `sh` / `bat` | Varsayılan | Açıklama |
| --- | --- | --- | --- |
| `-Release` | `--release` | `false` (`debug`) | LTO optimizasyonlu Release derleme profili (önerilen; kernel ve `.artapp` boyutlarını belirgin biçimde küçültür) |
| `-Iso` | `--iso` | `false` | `build/artan-disk.img` yanında önyüklenebilir **UEFI Live ISO** (`build/artan-os.iso`; `\Boot\live.flag` içerir ve kurulu işaretçisi taşımaz, böylece açılışta 2 kartlı Canlı Karşılama ekranı açılır) oluşturur; `-Run`/`--run` veya `-BootOnly`/`--boot-only` ile birlikte verilirse QEMU'yu CD-ROM'dan başlatır |
| — | `--uninstalled` | `false` | `build/artan-disk.img` üzerinde `\Boot\installed.flag` ve `/Data/System/installed.cfg` dosyalarını oluşturmaz; SATA diskte 2 kartlı **"Artan OS'u Yükle / Dene"** ekranını QEMU'da test etmeyi sağlar |
| `-Run` | `--run` | `false` | Derleme tamamlandıktan sonra QEMU'yu otomatik başlatır |
| `-BootOnly` | `--boot-only` | `false` | Derleme ve disk paketleme adımlarını atlayarak mevcut imajı doğrudan QEMU ile açar |
| `-ResetDisk` | `--reset-disk` | `false` | Mevcut `build/artan-disk.img` içindeki kullanıcı verilerini (`/Artan/Users`, `/Data/*`, `/System/Logs`) taşımadan sıfır disk üretir |
| `-SoftwareTcg` | `--software-tcg` | `false` | Donanım sanallaştırması (`WHPX`/`KVM`/`HVF`) yerine çok çekirdekli yazılım TCG (`-accel tcg,thread=multi`) kullanır |
| `-Memory <boyut>` | `--memory <boyut>` | `"4G"` | QEMU sanal bellek miktarı (ör. `2G`) |
| `-Cpus <adet>` | `--cpus <adet>` | `6` | QEMU sanal işlemci çekirdeği sayısı |
| `-Display <ad>` | `--display <ad>` | Windows'ta `sdl` (destekleniyorsa) | İsteğe bağlı QEMU görüntü arka ucu (`sdl`, `gtk`, `none` vb.). Windows'ta `sdl` otomatik olarak `-device usb-mouse` ile eşleştirilir (GTK3 Win32 `DestroyCursor`/SVG uyarılarını ve QEMU 11.1.0 Windows SDL2 `usb-tablet` kilitlenmesini önler; tıklayınca yakalar, `Ctrl+Alt+G` ile bırakır). `gtk` gibi SDL dışı arka uçlarda yakalamasız `-device usb-tablet` kullanılır |
| — | `--ovmf <yol>` | *(otomatik)* | Python/`sh` çalıştırıcılarında özel OVMF/EDK2 UEFI yazılım dosyası yolu |

---

## 4. Derleme Boru Hattı ve Üretilen Çıktılar

`scripts\build.ps1` sırasıyla şu adımları yürütür:

1. **UEFI Önyükleyici (`artan-boot`):** `x86_64-unknown-uefi` hedefiyle derlenir ve `/EFI/BOOT/BOOTX64.EFI` olarak yerleştirilir.
2. **64-bit Çekirdek (`artan-kernel`):** `kernel\.cargo\config.toml` ve `kernel\linker.ld` ile üst-yarı (`0xFFFFFFFF80000000+`) ELF64 biçiminde derlenip `/Boot/kernel.elf` konumuna kopyalanır.
3. **Bağımsız Ring 3 `.artapp` Uygulamaları (19 crate -> 21 paket):** `sdk/libartan` ve `sdk/libartan-ui` ile derlenen **18 grafik sistem uygulaması** (`desktop`, `shell`, `calculator`, `uikit`, `monitor`, `devices`, `filemanager`, `settings`, `terminal`, `installer`, `capture`, `notepad`, `photos`, `clock`, `video`, `media`, `archive`, `camera`) `/System/Apps/*.artapp` altına ve **3 CLI/yardımcı araç** (`crashtest`, `sysinfo`, `listdir` — `apps/artan_cli`) `scripts/lib/artapp_packer.py` (veya Windows'ta `scripts/dotnet/ArtAppPacker.cs`) ile CRC32 + Ed25519 imzalı tek dosya `.artapp` konteynerlerine paketlenir.
4. **Modüler Ring 3 `.artdrv` Sürücüleri (12 crate -> 12 paket):** **11 Resmî Sistem Sürücüsü** (`audio_hda`, `battery`, `bluetooth`, `camera_uvc`, `display_modeset`, `gpu`, `net_e1000`, `net_rtl81xx`, `net_virtio`, `sys_telemetry`, `usb_xhci`) `/System/Drivers/*.artdrv` altına ve **1 3. Parti örnek sürücü** (`sample_vendor_gpu.artdrv`) `/Artan/Drivers/` altına `scripts/lib/artdrv_packer.py` / `ArtDrvPacker.cs` ile paketlenir (toplam **33 derleme hedefi**).
5. **Sistem Varlıklarının Hazırlanması (`build\esp`):**
   - `assets\Images\*` -> `/System/ui/Images/`
   - `assets\Wallpapers\*` -> `/System/ui/Wallpapers/`
   - `assets\Icons\*` (Artan SVG vektör simge paketi) -> `/System/ui/Icons/`
   - `assets\Fonts\*.ttf` ve isteğe bağlı `assets\Fonts\local\*.ttf` -> `/System/Fonts/`
   - `assets\Languages\*.artloc` -> `/System/Languages/`
6. **Temiz ISO & Kalıcı SATA Veri Koruma:**
   - **`build/artan-os.iso` (`--iso` / `-Iso` verildiğinde):** Yerel test verileri eklenmeden **önce** sıfır fabrika `build/esp` dizininden oluşturulur; bu sayede ISO içinde eski loglar, değiştirilmiş ayarlar veya yerel test dosyaları kesinlikle yer almaz.
   - **`build/artan-disk.img` (256 MiB 3 Bölümlü Hibrit UEFI + Yerel AFS + Gizli Kurtarma):** `-ResetDisk` / `--reset-disk` verilmedikçe önceki `ARTAN_OS` bölümündeki `/Artan/Users`, `/Data/Apps`, `/Data/Logs`, `/Data/System`, `/System/Logs` dizinleri ve `ARTAN_RECOVERY` içindeki `/snapshots` geri yükleme noktaları yerel geliştirme diskine aktarılır.
7. **Disk ve ISO Paketleme:**
   - **`build/artan-disk.img` (256 MiB):** `scripts/lib/afs_disk.py` tarafından oluşturulan **3 Bölümlü Hibrit MBR** SATA imajı: Bölüm 1 (`0xEF`, `60 MiB` FAT16 `ARTAN_EFI` ESP), Bölüm 2 (`0x83`, `131 MiB` Yerel Günlüklü AFS `ARTAN_OS`) ve Bölüm 3 (`0x27`, `64 MiB` Gizli Yerel AFS `ARTAN_RECOVERY` — temiz `/factory` imajı, `/snapshots` ve `/updates`); `--uninstalled` verilmedikçe `\Boot\installed.flag` ve `/Data/System/installed.cfg` yazar.
   - **`build/artan-os.iso`:** `scripts/lib/iso_builder.py` / `scripts/dotnet/IsoImageBuilder.cs` tarafından oluşturulan ECMA-119 ISO9660 + El Torito UEFI (`Platform 0xEF`, No-Emulation) optik disk imajı (`/Boot/live.flag` işaretçili).
   - **QEMU Ses & Donanım Yapılandırması:** QEMU başlatıcıları `-device ich9-intel-hda -device hda-duplex` ile çift yönlü Intel HDA (hoparlör/kulaklık çıkışı + Input Stream 0 mikrofon girişi) donanımını otomatik bağlar.

---

## 5. Tekil `.artapp` Uygulama Derleme (`build-app.*`)

Sadece tek bir Ring 3 uygulamasını veya kurulum paketini (`*-setup.artapp`) yeniden derlemek için:

```powershell
# PowerShell
.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer -OutDir build\apps

# Python 3 (Windows / Linux / macOS)
python3 scripts/build-app.py apps/artan_calculator --release --installer --out-dir build/apps

# Windows CMD
scripts\build-app.bat apps\artan_calculator --release --installer --out-dir build\apps

# POSIX sh / Bash
./scripts/build-app.sh apps/artan_calculator --release --installer --out-dir build/apps
```

---

## 6. Hızlı Sözdizimi Kontrolü (`cargo check`)

Tam disk/ISO paketlemesi yapmadan yalnızca derleyici ve uyarı kontrolü çalıştırmak için:

```powershell
# Bootloader kontrolü
cargo check -p artan-boot --target x86_64-unknown-uefi

# Çekirdek kontrolü (kernel\.cargo\config.toml bağlayıcı bayraklarını okumak için kernel/ içinden çalıştırılır)
Push-Location kernel
cargo check --target x86_64-unknown-none
Pop-Location
```

---

## 7. VirtualBox'ta Test Etme (`build\artan-os.iso`)

### 7.1. Sanal Makine Ayarları

1. **Yeni Sanal Makine:**
   - **Ad:** `Artan OS`
   - **Tür:** `Other` | **Sürüm:** `Other/Unknown (64-bit)`
2. **Sistem -> Anakart:**
   - **EFI'yi Etkinleştir (Enable EFI):** **İşaretli** *(Zorunlu — Artan OS saf 64-bit UEFI önyükleyicisi kullanır)*
   - **İşaret Aygıtı (Pointing Device):** **USB Tablet** *(USB 3.0 xHCI seçiliyse fare yakalamasız Seamless kontrol)* veya **PS/2 Fare**
   - **Ana Bellek:** `2048 MB` veya `4096 MB`
3. **Sistem -> İşlemci:** `2` veya `4` çekirdek *(Artan OS gerçek SMP + Local APIC / I/O APIC / HPET ile tüm çekirdekleri uyandırır)*.
4. **Ekran:**
   - **Video Belleği:** `64 MB` – `128 MB`
   - **Grafik Denetleyici:** `VMSVGA` veya `VBoxSVGA` *(her ikisinde de çalışma zamanı çoklu çözünürlük `display mode 1600x900` / `1920x1080` desteklenir)*
5. **Ses & USB:**
   - **Ses Denetleyici:** `Intel HD Audio` veya `ICH AC97` *(her ikisi de 48 kHz 16-bit Stereo DMA ile desteklenir)*
   - **USB Denetleyici:** `USB 3.0 (xHCI)` *(Seamless USB Tablet ve USB klavye için önerilir)*
6. **Depolama:**
   - **Optik Sürücüye (IDE veya SATA)** `build\artan-os.iso` dosyasını bağlayın.
   - `AHCI SATA`, `PCIe NVMe` ve `PIIX4 IDE` sabit diskleri doğrudan desteklenir; disk eklenmese veya boş bir `.vdi` bağlı kalsa dahi sistem otomatik olarak `ARTAN_LIVE` RAM-Disk üzerinden sorunsuz açılır.

### 7.2. Live ISO RAM-Disk Çalışma Mantığı

- VirtualBox UEFI optik sürücüdeki El Torito EFI bölümünden `\EFI\BOOT\BOOTX64.EFI` dosyasını başlatır.
- `artan-boot`, `\Boot\live.flag` işaretçisini (veya salt-okunur optik medya / USB cihaz yolunu) algılayarak `ARTAN_LIVE` FAT16 sistem görüntüsünü `EFI_BLOCK_IO_PROTOCOL` üzerinden `EFI_LOADER_DATA` belleğine yükler ve HHDM adresi, boyutu ve `boot_flags` bilgisini **`BootInfo` (v4)** ile çekirdeğe aktarır; masaüstünden önce fare destekli 2 kartlı **"Artan OS'u Yükle / Artan OS'u Dene"** ekranı otomatik açılır.
- Çekirdek, bağlı biçimlendirilmiş bir Artan SATA diski bulamazsa (disk yok veya boş VDI takılıysa) otomatik olarak bellek içi yazılabilir `ARTAN_LIVE` FAT16 RAM-Disk'e geçer. Ayarlar, notlar, loglar ve hesap makinesi geçmişi oturum boyunca tam okuma/yazma desteğiyle çalışır.

### 7.3. Opsiyonel: VirtualBox Seri Port (COM1) Logları

Çekirdek ve önyükleyici tanılama çıktılarını izlemek isterseniz VirtualBox'ta **Seri Bağlantı Noktaları -> Bağlantı Noktası 1** sekmesinden `COM1` (`0x3F8`, `IRQ4`) etkinleştirip **Ham Dosya (Raw File)** moduna yönlendirebilirsiniz. COM1 kapalı bırakılsa bile Artan OS zaman aşımı koruması sayesinde takılmadan normal şekilde önyüklenir.

---

## 8. Sorun Giderme

- **VirtualBox "önyükleme medyası bulunamadı" (No bootable medium) hatası veriyorsa:**
  1. **Genel -> Temel -> Sürüm** ayarının `Other/Unknown` (32-bit) değil **`Other/Unknown (64-bit)`** olduğunu doğrulayın. 32-bit seçiliyse VirtualBox `VBoxEFI-x86.fd` (32-bit UEFI) yükler ve 64-bit `BOOTX64.EFI` önyükleyicisini görmez. Mevcut VM'i komutla düzeltmek için (64-bit Long Mode ve donanımsal NX dahil): `VBoxManage modifyvm "Artan OS Core" --ostype Other_64 --firmware efi64 --longmode on --pae on`
  2. **Sistem -> Anakart -> EFI'yi Etkinleştir (Enable EFI)** kutusunun işaretli olduğunu doğrulayın.
- **VirtualBox'ta USB Tablet fare hareket etmiyorsa:** **USB** ayarlarından **USB 3.0 (xHCI)** denetleyicisini etkinleştirin (OHCI 1.1 seçiliyse USB Tablet yerine **PS/2 Fare** kullanabilirsiniz).
- **QEMU WHPX başlatılamıyorsa (Hyper-V/WHPX kapalı makinede):** `.\scripts\build.ps1 -Run -SoftwareTcg` parametresiyle yazılım hızlandırmalı QEMU kullanabilirsiniz.
- **Kişisel TrueType yazı tipi eklemek için:** `.ttf` dosyalarını `assets\Fonts\local\` klasörüne koyup yeniden derlemeniz yeterlidir (`assets/Fonts/local/` git tarafından izlenmez).

---

## 9. İmzalı `.artupd` OTA Paketleme ve GitHub Pages Dağıtımı

- **İmzalı sürüm paketi üretme (`scripts/build-update.py` + `scripts/lib/artupd_packer.py`):**
  ```bash
  python scripts/build-update.py --version 1.0.0.2702 --channel stable --from-build \
    --summary "Artan OS Toplu Güncellemesi" --github-release-tag os-v1.0.0.2702 \
    --out-dir store/updates
  ```
  Sıfır dış bağımlılıkla `artan-os-<sürüm>.artupd` (CRC-32 + dosya bazlı SHA-256 + Ed25519), imzalı `manifest.cfg` ve `release.json` üretir (`--include-kernel` ile `Boot/kernel.elf` ve `EFI/BOOT/BOOTX64.EFI` de dahil edilebilir).
- **GitHub Pages ve GitHub Releases dağıtımı (`store/`, `scripts/build-github-repo.py`, `.github/workflows/deploy-pages.yml`):**
  ```bash
  python scripts/build-github-repo.py --validate-only
  python scripts/build-github-repo.py --out-dir dist/gh-pages
  ```
  `.artupd` / `.artapp` ikili paketlerini ilgili GitHub Release etiketine yükleyin ve `store/` kayıtlarını depoya göndererek statik Mağaza & OTA API'sini GitHub Pages üzerinden otomatik yayınlayın. Artan OS istemcisinde **Sistem Ayarları → Sistem Güncellemesi** veya `update config url https://<kullanici>.github.io/<depo>` ile sunucuyu bağlayın.
