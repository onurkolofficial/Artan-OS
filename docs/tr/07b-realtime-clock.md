# Artan OS — Faz 7B: Gerçek Zaman Saati (MC146818 CMOS / RTC)

Bu belge, **Faz 7B** kapsamında sıfırdan geliştirilen **MC146818 CMOS Gerçek Zaman Saati (`rtc.rs`)** sürücüsünü, Gregoryen takvim matematiğini, `SYS_GET_DATETIME` sistem çağrısını ve kalıcı **FAT zaman damgası** desteğini açıklar.

## 1. MC146818 CMOS / RTC Sürücüsü (`kernel/src/drivers/rtc.rs`)

- **Çift Okumalı Kararlılık (*Double-Read Stabilization*):** `Status Register A` (`0x0A`) içindeki `UIP` (`bit 7`, *Update-In-Progress*) bayrağı temizlenene kadar bekler ve ardışık iki özdeş anlık kayıt (`0x00` saniye .. `0x32` yüzyıl) yakalanana kadar okuyarak `:59 -> :00` geçiş kaymalarını önler.
- **BCD / İkili ve 12s / 24s Çözümleme:** `Status Register B` (`0x0B`) bayraklarını inceleyerek hem BCD hem ikili (`binary`) kipleri hem de 12 saatlik `PM` (`0x80`) bayrağını doğru şekilde 24 saatlik düzene çevirir.
- **Sıfır Port G/Ç Maliyetli Monoton Saat Çapası:** Açılışta donanım UTC zamanı Unix saniyesine (`i64`) çevrilip `100 Hz` PIT sayacıyla eşlenir. Böylece üst çubuk ve dosya sistemi her karede yavaş `inb/outb(0x70/0x71)` VM-çıkışı yapmak yerine nanosaniyeler içinde kesintisiz yerel saati hesaplar.
- **Kalıcı Saat Dilimi (`/Data/System/clock.cfg`):** Varsayılan olarak `UTC+03:00` (`+180` dk, Türkiye saati) ile başlar; `tz` komutuyla değiştirildiğinde `/Data/System/clock.cfg` içine kalıcı olarak kaydedilir.

## 2. Kalıcı FAT Dosya Zaman Damgaları (`kernel/src/fs/fat.rs`)

- Oluşturulan veya güncellenen her dosya ve dizinin 32 baytlık FAT dizin kaydına (`14..18` oluşturulma ve `22..26` son değiştirilme alanları) gerçek yerel `RtcDateTime` tarih ve saati kodlanır.
- `stat <yol>` komutu ve **Dosya Yöneticisi** önizleme çubuğu, diskteki FAT dizin kaydından gerçek son değiştirilme zamanını okuyup gösterir.

## 3. Sistem Çağrısı (`SYS_GET_DATETIME`) ve Masaüstü Entegrasyonu

- **`SYS_GET_DATETIME (12)`:** `artan_shared::RtcDateTime` yapısını `Ring 3` kullanıcı alanı uygulamalarına (`libartan::datetime()`) sunar.
- **Güncellenen `Ring 3` Uygulamaları:** `note.elf` artık kalıcı notları `[YYYY-AA-GG SS:DD:SN]` gerçek zaman damgasıyla kaydeder; `sysinfo.elf` sistem tarih/saatini raporlar.
- **Artan UI Üst Çubuk Saati:** Sağ üst köşede canlı gün, tarih ve saat rozeti (`Paz 06.12.2026  15:00:xx`) yer alır.
