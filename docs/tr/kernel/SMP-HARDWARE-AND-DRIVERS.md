# Faz 16: Gerçek SMP, APIC/HPET, USB xHCI/HID, NVMe/ATA-IDE, Çoklu Çözünürlük ve DMA Ses

Bu belge **Faz 16A–16D** kapsamında geliştirilen gerçek donanım ve sanallaştırma sürücülerini (çok çekirdekli SMP, APIC/HPET, USB 3.x HID, NVMe/ATA-IDE depolama, 128-girdili GPT/FAT32, Dirty-Rect + çoklu çözünürlük ve Intel HDA/AC'97 DMA ses) belgeler.

## 1. Faz 16A — Gerçek Çok Çekirdekli Çalışma (SMP), Local APIC, I/O APIC ve HPET
- **ACPI MADT & HPET Keşfi (`kernel/src/drivers/cpu.rs`):** `RSDP -> XSDT/RSDT -> MADT ("APIC")` üzerinden tüm işlemci Local APIC ID'leri (Tip 0), I/O APIC taban adresi (Tip 1), ISA kesme yönlendirme geçersiz kılmaları (`ISO`, Tip 2), 64-bit LAPIC adresi (Tip 5) ve ACPI `"HPET"` tablosu okunur.
- **HPET Yüksek Hassasiyetli Zamanlayıcı (`kernel/src/drivers/apic.rs`):** `0xFED0_0000` MMIO tabanlı 64-bit ana sayaç (`~100 MHz`, `10 ns` çözünürlük) etkinleştirilir; nanosaniye zaman damgası (`hpet_ns()`) ve mikrosaniye gecikme (`delay_us()`) sağlar (HPET yoksa sessiz PIT Ch2 yedeği kullanılır).
- **Local APIC & I/O APIC Geçişi (`apic.rs`, `pic.rs`, `idt.rs`):**
  - Eski çift 8259A PIC tamamen maskelenir (`pic::disable_for_apic()`).
  - I/O APIC, MADT ISO bayraklarına uyarak PS/2 Klavye (`IRQ1 -> Vektör 33`) ve PS/2 Fare (`IRQ12 -> Vektör 44`) kesmelerini BSP Local APIC'e yönlendirir.
  - BSP Local APIC Zamanlayıcısı HPET referansıyla `10 ms` penceresinde kalibre edilir ve `100 Hz` periyodik modda (`Vektör 32`) başlatılarak 8254 PIT `IRQ0` yerine geçer.
- **Gerçek Çok Çekirdekli AP Başlatma (`INIT-SIPI-SIPI` + `0x8000` Trambolini):**
  - `0x8000` fiziksel sayfasında 16-bit Real -> 32-bit Protected -> 64-bit Long Mode geçiş trambolini ile tüm yardımcı işlemci çekirdekleri (AP) uyandırılır.
  - Her çekirdeğe kendi bağımsız 64-bit GDT, 64-bit TSS, 8 KiB `#DF` IST1 yığını (`gdt::init_ap`) ve 16 KiB çekirdek yığını atanır; her AP kendi periyodik Local APIC zamanlayıcısını (`Vektör 253`) başlatır ve SMP IPI uyanma vektörüne (`Vektör 254`) yanıt verir.
  - Önyüklemede `0x8000` geçici kimlik eşlemesi temizlenir (`vmm::clear_low_identity()`) ve tüm çevrimiçi AP çekirdeklerine paralel IPI doğrulama testi uygulanır (`cpuinfo`, `smp`, `smp ping`).

## 2. Faz 16B — USB 3.x xHCI Denetleyici ve USB HID (`USB Tablet` + Klavye/Fare)
- **`kernel/src/drivers/usb_xhci.rs`:** PCI `0C:03:30` BAR0 (`64 KiB`) eşleme, BIOS-OS `USBLEGSUP` devri, `HCRST` sıfırlama, `CSZ` 32/64B bağlam algılama, Scratchpad/DCBAA, 256-TRB Command/Event Ring + ERST, Root Hub port sıfırlama, `Enable Slot`, `Address Device`, EP0 kontrol transferleri (`GET_DESCRIPTOR`, `SET_CONFIGURATION`, `SET_PROTOCOL`, `SET_IDLE`) ve Interrupt IN uç noktaları (`Configure Endpoint`).
- **Canlı HID Report Descriptor Çözümleyici:** Mutlak (`Absolute 0..32767`) ve göreli (`Relative`) işaretçileri otomatik ayırt eder; QEMU `usb-tablet` (`0627:0001`), VirtualBox USB Tablet (`80EE:0021`), USB fare ve USB klavyeleri destekler.
- **Sorunsuz Girdi Entegrasyonu (`mouse.rs`, `keyboard.rs`, `ui/mod.rs`, `recovery.rs`):** Fare yakalamasız (`Seamless`) mutlak konumlama (`mouse::inject_absolute`), aktif TR-Q / TR-F / US klavye düzenine yönlendirilen USB HID klavye (`keyboard::inject_usb_hid_report`), `usb` kabuk komutu ve `scripts/build.ps1` içinde varsayılan `-device usb-tablet -device usb-kbd`.

## 3. Faz 16C — PCIe NVMe I/O, Legacy ATA/IDE PIO, Birleşik Blok Katmanı ve Tam GPT / FAT32
- **PCIe NVMe 1.x Blok Sürücüsü (`kernel/src/drivers/nvme.rs`):** PCI `01:08:02` BAR0 (`16 KiB`), Admin & I/O Submission/Completion kuyrukları (`ASQ`/`ACQ`/`IOSQ`/`IOCQ`), Doorbell kaydı erişimi, `Identify Controller (CNS=1)`, `Identify Namespace 1 (CNS=0)`, hem 512 B hem 4096 B yerel blok boyutu desteği ve donanımsal NVM `Read (0x02)` / `Write (0x01)` / `Flush (0x00)` DMA transferleri.
- **Legacy ATA / PIIX4 IDE PIO Sürücüsü (`kernel/src/drivers/ata_ide.rs`, `io.rs`):** Birincil (`0x1F0/0x3F6`) ve İkincil (`0x170/0x376`) Master/Slave taraması (ATAPI CD-ROM ve boş veri yolu filtrelemeli), `inw`/`outw` 16-bit PIO LBA28/LBA48 okuma/yazma/flush desteği — VirtualBox varsayılan PIIX4 IDE diskleriyle tam uyumlu.
- **Birleşik Kök Blok Katmanı (`ahci.rs`, `drivers/mod.rs`, `fs/mod.rs`, `storage.rs`):** Otomatik öncelikli kök disk seçimi (`AHCI SATA -> PCIe NVMe -> Legacy ATA/IDE -> Live ISO RAM-Disk`), biçimlendirilmemiş fiziksel diskte otomatik ikincil disk / Live ISO geçişi ve tüm disklerde canlı 128-girdili GPT/MBR taraması (`storage`, `disk`).
- **Tam 128-Girdili GPT ve `> 2 GiB` FAT32 Sertleştirmesi (`kernel/src/fs/fat.rs`):** LBA 1 `"EFI PART"` başlığından 128 girdiye kadar bölüm taraması (`ARTAN*` / Basic Data / ESP önceliklendirmeli), 64-bit LBA aritmetiği, `O(1)` FAT32 `FSInfo` okuma/güncelleme ve `32 MiB` tekil dosya okuma/yazma limiti.

## 4. Faz 16D — Dirty-Rect Kompozitör, Çoklu Çözünürlük ve Hardware DMA Ses
- **Dirty-Rect Kısmi Çizim ve 64-Bit Fark Tarayıcı (`compositor.rs`):** 16 dikdörtgen birleştirmeli `DirtyRegion`, 64-bit (`u64`) çift piksel VRAM fark tarayıcısı, lokal `O(1)` imleç ve saat çubuğu yenilemesi (`render_clock_bar_only`) ile `perf [dirty on|off]` telemetrisi.
- **Çalışma Zamanı Çoklu Çözünürlük Değiştirme (`display.rs`, `gpu.rs`, `compositor.rs`, `desktop.rs`):**
  - **Bochs VBE/BGA (`0x01CE`/`0x01CF`)** — QEMU Standard VGA (`1234:1111`) ve VirtualBox VBoxVGA/VBoxSVGA (`80EE:BEEF`).
  - **VMware SVGA II (`15AD:0405`)** — VirtualBox VMSVGA ve VMware.
  - `1024×768`, `1280×720`, `1600×900`, `1920×1080` kiplerinde canlı tampon yeniden boyutlandırma (`Compositor::resize`, `ArtanDesktop::resize`), fare sınırı güncelleme, `/Data/System/display.cfg` kalıcılığı ve `display mode <WxH>` komutu.
- **Intel HDA & AC'97 Donanımsal DMA PCM Ses (`kernel/src/drivers/audio.rs`):**
  - **Intel HD Audio (`04:03`):** `GCTL.CRST` sıfırlama, `STATESTS` kodek keşfi, hızlı Immediate Command (`ICW/IRR/ICS`) + CORB/RIRB yedekli AFG/DAC/Pin yapılandırması, 4-girdili BDL (`16 KiB` halka tamponu) üzerinden `48 kHz 16-bit Stereo` Bus-Master DMA akışı.
  - **Intel AC'97 (`04:01`):** `NAMBAR` mikser açma ve `NABMBAR` 4-girdili PCM Out BDL DMA akışı (VirtualBox varsayılan ICH AC'97 uyumlu).
  - **Çok Biçimli Çekirdek Ses Motoru (`kernel/src/audio/{mod,wav,flac,pcm_containers,mp3,ogg,containers}.rs`):**
    - **Doğrudan Çalınabilen Biçimler (saf tam sayılı 48 kHz Stereo doğrusal aradeğerleme yeniden örnekleyici ile HDA/AC'97 DMA'ya):** `.wav` (8/16/24/32-bit PCM, IEEE Float32, G.711 A-Law / u-Law, IMA ADPCM + `LIST/INFO`), **`.flac`** (tam kayıpsız çözücü: `CONSTANT`, `VERBATIM`, `FIXED 0..4`, `LPC 1..32`, Rice/Rice2, Mid/Side stereo + `VORBIS_COMMENT`), `.aiff`/`.aif` (big-endian PCM + 80-bit IEEE örnek hızı), `.au`/`.snd`, `.artau` (Artan yerel PCM16 / 4:1 IMA-ADPCM) ve **Ogg-FLAC** (`.ogg`/`.oga`).
    - **Tam Üst Veri & Etiket Çözümleyiciler:** `.mp3`/`.mp2` (ID3v2.2/2.3/2.4 + ID3v1 + MPEG-1/2/2.5 + Xing/Info/VBRI VBR), `.ogg`/`.oga` (Ogg Vorbis + Vorbis Comments + granül süresi), `.opus` (`OpusHead` + `OpusTags` + 48 kHz granül süresi), `.m4a` (ISO BMFF `mvhd`/`stsd`) ve `.aac` (ADTS).
    - **Sistem Çağrısı, SDK & Masaüstü Entegrasyonu:** `SYS_AUDIO_OP (47)` (`audio_op::{PROBE, PLAY_FILE, PLAY_TONE}`), `libartan::{is_audio_extension, audio_probe, audio_play_file, audio_play_tone}`, `/Artan/Users/<kullanici>/Music` klasörü, Dosya Yöneticisi `[AUD]` etiketi + tek tıkla çalma/önizleme, Spotlight arama desteği ve `audio [0..100 | mute | chime | tone <hz> <ms> | info <dosya> | play <dosya> | formats]` komutu.

## 5. Faz 25A & 25B — Gerçek Çok Çekirdekli AP Zamanlama, USB BOT/SCSI Depolama ve Gerçek ACPI AML
- **Gerçek Çok Çekirdekli AP Görev Zamanlama (Faz 25A):** Faz 16A AP başlatma temeli üzerinde çekirdek başına çalışma kuyrukları, Chase-Lev iş çalma, boşta AP IPI uyandırma ve `TASK_STACK_BUSY` güvenli yığın devri ile tüm çevrimiçi çekirdeklerde paralel Ring 3/0 yürütme sağlar.
- **Sıcak Tak-Çıkar USB Depolama (BOT/SCSI), Slot Geri Kazanımı ve UAC/UVC Keşfi (Faz 25B):** `usb_xhci.rs` ve `usb_xhci.artdrv`, xHCI Bulk-Only Transport + SCSI (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`), `/Volumes/<etiket>` otomatik sıcak bağlama (`DiskKind::Usb(0..7)`), Güvenli Çıkar (`eject` komutu ve Dosya Yöneticisi kenar çubuğu), USB Ses (UAC) / USB Video (UVC) sınıf keşfi ve aygıt çıkarıldığında xHCI **`Disable Slot` (TRB Tip 10)** komutu + `DCBAA[slot_id]` sıfırlama + port bazlı DMA tampon serbest bırakma (`ActiveSlotResources`) mekanizmalarını uygular.
- **Gerçek ACPI AML Bayt Kodu Ayrıştırıcısı (`kernel/src/drivers/acpi_aml.rs`):** ACPI `DSDT`, `SSDT` ve `ECDT` tablolarını tarayarak canlı pil, AC adaptör ve termal bölge telemetrisi için `_BIF`, `_BST`, `_PSR`, `_TMP` ve `_CRT` yöntemlerini değerlendirir (`acpi`, `thermal`, `power` komutları).

## 6. GPS / GNSS ve Konum Hizmetleri (`kernel/src/drivers/location.rs`)
- **Çok Kaynaklı Sağlayıcı Mimarisi (`Auto`, `NMEA Seri`, `Simüle`):**
  - `COM2` (`0x2F8`) ve `COM3` (`0x3E8`) seri portlarından standart **NMEA-0183** GNSS akışlarını (`$GPGGA`/`$GNGGA` ve `$GPRMC`/`$GNRMC`) kayan nokta kullanmadan saf tam sayılı mikro-derece (`10^-6` derece) ve desimetre irtifa formatında ayrıştırır.
  - Sanallaştırma/QEMU testleri için `/Data/System/location.cfg` dosyasında saklanan şehir önayarlarını (`istanbul`, `ankara`, `izmir`, `london`, `tokyo`, `newyork`) ve özel koordinat girişini destekler.
- **Uygulama Bazlı Gizlilik ve Sistem Çağrısı (`SYS_LOCATION_OP = 57`):**
  - `location_op::{GET_FIX, STATUS, SET_CONFIG, SET_APP_PERM, LIST_APP_PERMS}`, `libartan::{location_get_fix, location_status}` ve `location` kabuk komutlarını sunar.
  - Uygulama başına konum erişim izinlerini `/Data/System/location_perms.cfg` içinde saklar, son konum isteyen uygulamayı (`last_access_app`) kaydeder, izinsiz uygulamalar için `SYS_SYS_CONFIG` içindeki koordinatları maskeler ve Konum açıkken hızlı ayarlar kapsülünde konum simgesini gösterir.
