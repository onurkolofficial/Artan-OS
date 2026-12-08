# Faz 7C — Artan Başlat Menüsü, Kalıcı Duvar Kağıdı Yöneticisi ve Aydınlık/Koyu Tema

Faz 7C ile **Artan UI** masaüstü ortamına 5. katman kaplama (*overlay*) olarak çalışan **Artan Başlat Menüsü**, etkileşimli **Görünüm ve Duvar Kağıdı** kişiselleştirme uygulaması, sistem genelinde canlı **Aydınlık Tema (`Artan UI Light`) / Koyu Tema (`Artan UI Dark`)** desteği ve donanımsal **ACPI Kapatma / Yeniden Başlatma** kontrolleri eklenmiştir.

## 1. Aydınlık ve Koyu Tema Sistemi (`kernel/src/ui/theme.rs`)

- **`ThemeMode::Dark` (*Koyu Tema — Artan UI Dark*):** Koyu füme buzlu cam paneller/pencereler, kobalt mavi vurgu (`#1F6FEB`) ve gece aurorası prosedürel arka planı.
- **`ThemeMode::Light` (*Aydınlık Tema — Artan UI Light*):** Sütlü buzlu cam (*frosted milk-glass*) paneller/pencereler, safir mavi vurgu (`#0969DA`), porselen iç yüzeyler (`#FAFCFF`), yüksek kontrastlı koyu mürekkep metinler ve gündüz kristal-gökyüzü prosedürel arka planı.
- **Canlı Geçiş:** Tema değiştirildiğinde tüm açık pencereler, paneller, Başlat Menüsü ve **Artan Terminal** geçmiş satırları (`adapt_terminal_color`) yeniden başlatmaya gerek kalmadan anında yeni palete uyum sağlar.

## 2. Artan Başlat Menüsü (`kernel/src/ui/start_menu.rs`)

Aktif panel düzenine (`Sadece Üst`, `Sadece Alt`, `Üst ve Alt`) göre `ARTAN OS` düğmesinin hemen altında veya üstünde açılan `Layer 4` buzlu cam menü:

- **Marka Başlığı:** `/System/ui/Images/logo.png` (`214x64` -> pürüzsüz `107x32` RGBA) rozeti ve tek tıkla **Aydınlık / Koyu Tema** değiştirme düğmesi.
- **Uygulama Başlatıcıları:**
  1. `Artan Terminal` (`>_`)
  2. `Dosya Yöneticisi` (`DY`)
  3. `Sistem Izleyici` (`SI`)
  4. `Gorunum ve Duvar Kagidi` (`GD`)
  5. `Artan Notlar` (`/Artan/Apps/note.elf` Ring 3 kullanıcı uygulaması)
- **Güç Kontrolleri (`kernel/src/arch/power.rs`):**
  - **`Yeniden Baslat`:** Tüm açık pencerelerde `onSaveState` çalıştırıp VFS önbelleğini diske yazar (`fs::sync`), ardından `8042` (`0x64 <- 0xFE`), PCI Reset Control (`0xCF9 <- 0x06`) ve IDT Triple-Fault geri dönüşüyle sistemi yeniden başlatır.
  - **`Sistemi Kapat`:** Durumları ve diski senkronize ettikten sonra ACPI `PM1a_CNT` (`0x0604`, `0xB004`, `0x4004`) portları üzerinden makineyi temiz şekilde kapatır.

## 3. Görünüm ve Duvar Kağıdı Yöneticisi (`kernel/src/ui/apps/settings.rs`)

`DesktopApp` yaşam döngüsü üzerinde çalışan yerleşik kişiselleştirme penceresi:
1. **Sistem Teması:** `Koyu Tema` ve `Aydinlik Tema` kartları.
2. **Masaüstü Panel Düzeni:** `Sadece Ust`, `Sadece Alt` ve `Ust ve Alt` seçicileri.
3. **Duvar Kağıdı Seçici:** `/System/ui/Wallpapers` altındaki `wallpaper_01..09.jpg` görsellerini ve `Artan Varsayilan` seçeneğini listeler; sağdaki buzlu cam önizleme kartında seçili görselin küçük resmini ve çözünürlüğünü gösterir.

## 4. Kalıcı Görünüm Yapılandırması (`DesktopConfig`)

Seçilen tüm görünüm tercihleri hem `/Data/System/desktop.cfg` (derlemeler arasında da korunan kalıcı veri alanı) hem de `/System/ui/Themes/artan-ui.cfg` dosyasına yazılır:

```ini
panel_mode=both
theme_mode=light
wallpaper=/System/ui/Wallpapers/wallpaper_03.jpg
```

Sistem soğuk açılışta (`ArtanDesktop::new`) bu dosyayı okuyarak ilk kare çizilmeden önce kullanıcının temasını, panel düzenini ve duvar kağıdını doğrudan yükler.

## 5. Yeni Kabuk Komutları (`kernel/src/shell.rs`)

- `theme [dark | light | toggle]` (`tema [koyu | aydinlik]`): Aktif temayı gösterir veya canlı değiştirip kaydeder.
- `open settings` (`open gorunum` / `open ayarlar`): **Görünüm ve Duvar Kağıdı** penceresini açar.
- `start` (`menu`): Artan Başlat Menüsü'nü açar/kapatır.
- `shutdown` (`poweroff` / `kapat`) ve `reboot` (`yenidenbaslat`): Diski eşitleyip sistemi kapatır veya yeniden başlatır.
