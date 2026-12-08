# Artan OS — Faz 5C: PS/2 Fare Sürücüsü ve Artan UI Grafik Masaüstü

Bu belge, **Faz 5C** kapsamında sıfırdan geliştirilen **8042 PS/2 yardımcı fare sürücüsünü (`IRQ12`)**, **çift tamponlu (*double-buffered*) Artan UI birleştiricisini (`Compositor`)** ve pencere yöneticili **Artan UI Masaüstü Ortamını** açıklar.

## 1. 8042 PS/2 Fare Sürücüsü (`kernel/src/drivers/mouse.rs`)

- **Kesme Hattı:** Master 8259A PIC üzerinde `IRQ2` (Slave kaskad) ve Slave 8259A PIC üzerinde `IRQ12` (`vektör 44`) etkinleştirildi.
- **8042 Çoğullama (`AUXB`):** Hem `on_irq1` hem `on_irq12`, `0x64` durum yazmacındaki `bit 5` (`AUXB`) bayrağını kontrol ederek klavye ve fare baytlarının birbirine karışmasını önler.
- **3 Baytlık Paket Senkronizasyonu:** İlk bayttaki sabit `bit 3 == 1` senkronizasyon bitini ve taşma (`overflow`) bitlerini doğrular, Y eksenini ekran koordinatlarına çevirir ve imleci ekran sınırları içinde tutar.

## 2. Çift Tamponlu Artan UI Birleştirici (`kernel/src/ui/compositor.rs`)

- **RAM Arka Tampon (`Backbuffer`):** Çekirdek heap üzerinde `1280x720` boyutunda (`~3.5 MiB`) arka tampon ve önceden hesaplanmış Artan UI gradyan/ızgara duvar kağıdı tamponu tutar; yırtılmasız (*tear-free*) tarama satırı aktarımıyla GOP VRAM'e kopyalar.
- **Yarı Saydamlık ve Cam Efektleri:** Pencere gölgeleri, üst görev çubuğu ve cam kenarlık yansımaları için gerçek alfa harmanlama (`fill_rect_alpha`) uygular.
- **Yazı Tipi ve İmleç:** `8x16` ölçekli keskin arayüz/terminal metin çizimi ve `12x18` dış hatlı ok fare imleci içerir.

## 3. Artan UI Pencere Yöneticisi ve Masaüstü Uygulamaları (`kernel/src/ui/desktop.rs`)

- **Dinamik Tema:** Açılışta VFS üzerinden `/System/ui/Themes/artan-ui.cfg` dosyasını okuyarak renk paletini yükler.
- **Pencere Yönetimi:** `Z-order` sıralaması, başlık çubuğundan fareyle sürükleme, `[x]` ile gizleme/kapatma, üst çubuktaki sekme düğmelerinden (`Terminal`, `Dosyalar`, `Sistem`) geri açma/odaklama ve `Tab` tuşuyla pencere geçişi sunar.
- **Yerleşik 3 Masaüstü Penceresi:**
  1. **Artan Terminal:** Tam renkli kaydırmalı kabuk penceresi (`ls`, `cd`, `cat`, `write`, `hello`, `sysinfo`, `listdir`, `tasks`, `mem` vb.).
  2. **Dosya Yöneticisi (`filemanager`):** Artan OS `/` dizin ağacında fare tıklamasıyla gezinme (`< Ust`, klasör açma, metin önizleme ve `.elf` uygulamalarına tıklayarak doğrudan `Ring 3` altında çalıştırma).
  3. **Sistem İzleyici:** Canlı Fiziksel RAM ve Çekirdek Heap doluluk çubukları, `CtxSw`/`Syscall`/`FarePkt` sayaçları ve anlık görev tablosu.
