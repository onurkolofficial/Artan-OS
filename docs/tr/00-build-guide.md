# Artan OS — Derleme, ISO Oluşturma ve Sanal Makine Test Rehberi

Bu belge, **Artan OS** önyükleyicisinin (`artan-boot`), 64-bit yalın donanım çekirdeğinin (`artan-kernel`), bağımsız Ring 3 `.artapp` uygulamalarının, kalıcı SATA disk imajının (`build\artan-disk.img`) ve VirtualBox/QEMU/VMware uyumlu önyüklenebilir **UEFI Live ISO** imajının (`build\artan-os.iso`) nasıl derlenip test edileceğini açıklar.

---

## 1. Gereksinimler

| Bileşen | Gereksinim | Açıklama |
| --- | --- | --- |
| **İşletim Sistemi / Kabuk** | Windows 10/11 — PowerShell 5.1+ | `scripts\build.ps1` ve `scripts\build-app.ps1` |
| **Rust Araç Zinciri** | `stable` (`rustup`) | Kök dizindeki `rust-toolchain.toml` otomatik olarak `rust-src`, `llvm-tools`, `x86_64-unknown-uefi` ve `x86_64-unknown-none` hedeflerini kurar |
| **İmaj / ISO Paketleme** | Ek araç gerekmez | `FatDiskBuilder.cs`, `IsoImageBuilder.cs` ve `ArtAppPacker.cs` Windows yerleşik .NET/C# ile çalışır (`xorriso`, `oscdimg`, `mkisofs` veya Yönetici yetkisi gerekmez) |
| **QEMU (Opsiyonel)** | `qemu-system-x86_64` + OVMF | `C:\Program Files\qemu\` içinde `edk2-x86_64-code.fd` veya `OVMF.fd` |
| **VirtualBox (Opsiyonel)** | Oracle VirtualBox 6.1 / 7.x | UEFI (`Enable EFI`) destekli |

> **Sıfır Dış Crate Politikası:** Tüm çalışma alanı crate'leri (`shared`, `boot`, `kernel`, `sdk/*`, `apps/*`) tamamen `#![no_std]` olup hiçbir harici `crates.io` bağımlılığı kullanmaz; internet bağlantısı olmadan çevrimdışı derlenebilir.

---

## 2. Hızlı Başlangıç Komutları

Proje kök dizininde (`c:\Onur\Artan OS Core`) PowerShell üzerinden çalıştırın:

```powershell
# 1. Standart Release LTO derleme (boot + kernel + 12 .artapp + build\artan-disk.img)
.\scripts\build.ps1 -Release

# 2. Derle ve QEMU (UEFI + WHPX) içinde hemen başlat
.\scripts\build.ps1 -Release -Run

# 3. VirtualBox / QEMU / VMware için önyüklenebilir UEFI Live ISO üret (build\artan-os.iso)
.\scripts\build.ps1 -Release -Iso

# 4. Üretilen ISO imajını QEMU'da saf optik CD-ROM olarak test et
.\scripts\build.ps1 -BootOnly -Iso

# 5. Mevcut kalıcı kullanıcı verilerini sıfırlayarak temiz disk imajı oluştur
.\scripts\build.ps1 -Release -ResetDisk

# 6. Yeniden derlemeden mevcut build\artan-disk.img ile QEMU'yu başlat
.\scripts\build.ps1 -BootOnly
```

---

## 3. `scripts\build.ps1` Parametre Referansı

| Parametre | Varsayılan | Açıklama |
| --- | --- | --- |
| `-Release` | `false` (`debug`) | LTO optimizasyonlu Release derleme profili (önerilen; kernel ve `.artapp` boyutlarını belirgin biçimde küçültür) |
| `-Iso` | `false` | `build\artan-disk.img` yanında önyüklenebilir **UEFI Live ISO** (`build\artan-os.iso`) oluşturur; `-BootOnly` veya `-Run` ile birlikte verilirse QEMU'yu CD-ROM'dan başlatır |
| `-Run` | `false` | Derleme tamamlandıktan sonra QEMU'yu otomatik başlatır |
| `-BootOnly` | `false` | Derleme ve disk paketleme adımlarını atlayarak mevcut imajı doğrudan QEMU ile açar |
| `-ResetDisk` | `false` | Mevcut `build\artan-disk.img` içindeki kullanıcı verilerini (`/Artan/Users`, `/Data/*`, `/System/Logs`) taşımadan sıfır disk üretir |
| `-SoftwareTcg` | `false` | WHPX donanım sanallaştırması yerine çok çekirdekli yazılım TCG (`-accel tcg,thread=multi`) kullanır |
| `-Memory <boyut>` | `"4G"` | QEMU sanal bellek miktarı (ör. `-Memory 2G`) |
| `-Cpus <adet>` | `6` | QEMU sanal işlemci çekirdeği sayısı |

---

## 4. Derleme Boru Hattı ve Üretilen Çıktılar

`scripts\build.ps1` sırasıyla şu adımları yürütür:

1. **UEFI Önyükleyici (`artan-boot`):** `x86_64-unknown-uefi` hedefiyle derlenir ve `/EFI/BOOT/BOOTX64.EFI` olarak yerleştirilir.
2. **64-bit Çekirdek (`artan-kernel`):** `kernel\.cargo\config.toml` ve `kernel\linker.ld` ile üst-yarı (`0xFFFFFFFF80000000+`) ELF64 biçiminde derlenip `/Boot/kernel.elf` konumuna kopyalanır.
3. **Bağımsız Ring 3 `.artapp` Uygulamaları:** `sdk/libartan` ve `sdk/libartan-ui` ile derlenen 8 grafik uygulama (`calculator`, `uikit`, `monitor`, `devices`, `filemanager`, `settings`, `terminal`, `installer`) ve 4 CLI/yardımcı araç (`note`, `crashtest`, `sysinfo`, `listdir`), `ArtAppPacker.cs` ile CRC32 doğrulamalı tek dosya `.artapp` konteynerlerine paketlenir. Ayrıca `/Artan/Users/calculator-setup.artapp` örnek kurulum paketi üretilir.
4. **Sistem Varlıklarının Hazırlanması (`build\esp`):**
   - `assets\Images\*` -> `/System/ui/Images/`
   - `assets\Wallpapers\*` -> `/System/ui/Wallpapers/`
   - `assets\Icons\*` (232 Artan SVG vektör simgesi) -> `/System/ui/Icons/`
   - `assets\Fonts\*.ttf` ve isteğe bağlı `assets\Fonts\local\*.ttf` -> `/System/Fonts/`
   - `assets\Languages\*.artloc` -> `/System/Languages/`
5. **Kalıcı Veri Koruma:** `-ResetDisk` verilmedikçe önceki `build\artan-disk.img` içindeki `/Artan/Users`, `/Data/Apps`, `/Data/Logs`, `/Data/System` ve `/System/Logs` dizinleri yeni imaja otomatik aktarılır.
6. **Disk ve ISO Paketleme:**
   - **`build\artan-disk.img` (64 MiB):** `FatDiskBuilder.cs` tarafından oluşturulan MBR (`0xEF` EFI Sistem Bölümü, LBA `2048`) + VFAT LFN destekli FAT16 sabit disk imajı.
   - **`build\artan-os.iso` (~30 MiB, `-Iso` verildiğinde):** `IsoImageBuilder.cs` tarafından oluşturulan ECMA-119 ISO9660 + El Torito UEFI (`Platform 0xEF`, No-Emulation) optik disk imajı. İçinde `/Boot/live.flag` işaretçisi bulunan 30 MiB saf FAT16 EFI bölümü gömülüdür.

---

## 5. Tekil `.artapp` Uygulama Derleme (`scripts\build-app.ps1`)

Sadece tek bir Ring 3 uygulamasını veya kurulum paketini (`*-setup.artapp`) yeniden derlemek için:

```powershell
# Uygulama paketi üret (build\apps\calculator.artapp)
.\scripts\build-app.ps1 apps\artan_calculator -Release

# Uygulama + Setup Yükleyici paketi üret (build\apps\calculator-setup.artapp)
.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer -OutDir build\apps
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
   - **İşaret Aygıtı (Pointing Device):** **PS/2 Fare** *(Önerilen — Artan OS 8042 PS/2 fare ve kaydırma tekerleği sürücüsüyle tam uyumludur)*
   - **Ana Bellek:** `2048 MB` veya `4096 MB`
3. **Sistem -> İşlemci:** `2` veya `4` çekirdek.
4. **Ekran:**
   - **Video Belleği:** `64 MB` – `128 MB`
   - **Grafik Denetleyici:** `VMSVGA` veya `VBoxSVGA`
5. **Depolama:**
   - **Optik Sürücüye (IDE veya SATA)** `build\artan-os.iso` dosyasını bağlayın.
   - Sabit disk eklemeseniz **veya** VirtualBox'ın oluşturduğu boş/biçimlendirilmemiş bir `.vdi` sabit disk bağlı kalsa dahi sistem sorunsuz açılır.

### 7.2. Live ISO RAM-Disk Çalışma Mantığı

- VirtualBox UEFI optik sürücüdeki El Torito EFI bölümünden `\EFI\BOOT\BOOTX64.EFI` dosyasını başlatır.
- `artan-boot`, `\Boot\live.flag` işaretçisini (veya salt-okunur optik medyayı) algılayarak 30 MiB FAT16 sistem görüntüsünü `EFI_BLOCK_IO_PROTOCOL` üzerinden `EFI_LOADER_DATA` belleğine yükler ve `BootInfo` (v3) ile çekirdeğe aktarır.
- Çekirdek, bağlı biçimlendirilmiş bir Artan SATA diski bulamazsa (disk yok veya boş VDI takılıysa) otomatik olarak bellek içi yazılabilir `ARTAN_LIVE` FAT16 RAM-Disk'e geçer. Ayarlar, notlar, loglar ve hesap makinesi geçmişi oturum boyunca tam okuma/yazma desteğiyle çalışır.

### 7.3. Opsiyonel: VirtualBox Seri Port (COM1) Logları

Çekirdek ve önyükleyici tanılama çıktılarını izlemek isterseniz VirtualBox'ta **Seri Bağlantı Noktaları -> Bağlantı Noktası 1** sekmesinden `COM1` (`0x3F8`, `IRQ4`) etkinleştirip **Ham Dosya (Raw File)** moduna yönlendirebilirsiniz. COM1 kapalı bırakılsa bile Artan OS zaman aşımı koruması sayesinde takılmadan normal şekilde önyüklenir.

---

## 8. Sorun Giderme

- **VirtualBox "önyükleme medyası bulunamadı" (No bootable medium) hatası veriyorsa:**
  1. **Genel -> Temel -> Sürüm** ayarının `Other/Unknown` (32-bit) değil **`Other/Unknown (64-bit)`** olduğunu doğrulayın. 32-bit seçiliyse VirtualBox `VBoxEFI-x86.fd` (32-bit UEFI) yükler ve 64-bit `BOOTX64.EFI` önyükleyicisini görmez. Mevcut VM'i komutla düzeltmek için (64-bit Long Mode ve donanımsal NX dahil): `VBoxManage modifyvm "Artan OS Core" --ostype Other_64 --firmware efi64 --longmode on --pae on`
  2. **Sistem -> Anakart -> EFI'yi Etkinleştir (Enable EFI)** kutusunun işaretli olduğunu doğrulayın.
- **VirtualBox'ta fare hareket etmiyorsa:** **Sistem -> Anakart -> İşaret Aygıtı** ayarını `USB Tablet` yerine **PS/2 Fare** olarak değiştirin.
- **QEMU WHPX başlatılamıyorsa (Hyper-V/WHPX kapalı makinede):** `.\scripts\build.ps1 -Run -SoftwareTcg` parametresiyle yazılım hızlandırmalı QEMU kullanabilirsiniz.
- **Kişisel TrueType yazı tipi eklemek için:** `.ttf` dosyalarını `assets\Fonts\local\` klasörüne koyup yeniden derlemeniz yeterlidir (`assets/Fonts/local/` git tarafından izlenmez).
