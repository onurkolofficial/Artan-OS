# Artan OS — Faz 4: Çoklu Görev, Zamanlayıcı, Ring 3 ve Sistem Çağrıları

Bu belge, **Faz 4** kapsamında sıfırdan geliştirilen kesme tabanlı (*preemptive*) çoklu görev zamanlayıcısını, `Ring 3` kullanıcı modu adres yalıtımını, donanım `syscall`/`sysretq` arayüzünü ve kullanıcı alanı hata yalıtımını açıklar.

## 1. Kesme Çerçevesi Tabanlı Çoklu Görev (`kernel/src/task/mod.rs`)

Artan OS zamanlayıcısı **Round-Robin** algoritmasıyla çalışır (`100 Hz` PIT üzerinde `4` tık = `40 ms` zaman dilimi):

- **Birleşik Bağlam Kaydı (`InterruptFrame`):** Hem donanım kesmeleri (`isr_common`) hem de sistem çağrıları (`syscall_entry`), görevlerin çekirdek yığını üzerinde aynı `InterruptFrame` düzenini oluşturur. `interrupt_dispatch` ve `syscall_dispatch`, sıradaki görevin kaydedilmiş `InterruptFrame` işaretçisini döndürerek kesintisiz bağlam değişimi (*context switch*) yapar.
- **Görev Durumları (`TaskState`):** `Running`, `Ready`, `Sleeping { wake_tick }` ve `Exited(i32)`.
- **Zombi Görev Temizliği (`reap_zombies`):** Sonlanan (`Exited`) bir görev kendi yığını üzerindeyken belleğini silemeyeceği için, `PID 0` (`kernel-shell`) döngüsü sonlanan görevlerin `16 KiB` çekirdek yığınlarını ve `Ring 3` fiziksel çerçevelerini güvenli biçimde geri toplar (sıfır bellek sızıntısı).

## 2. `SYSCALL` / `SYSRETQ` Arayüzü (`kernel/src/arch/syscall.rs`)

`arch::syscall::init` fonksiyonu `x86_64` MSR yazmaçlarını yapılandırır:
- `IA32_EFER.SCE` (`0xC0000080`): `syscall` ve `sysretq` komutlarını etkinleştirir.
- `IA32_STAR` (`0xC0000081`): Çekirdek (`CS=0x08`, `SS=0x10`) ve kullanıcı (`SS=0x1B`, `CS=0x23`) seçicilerini tanımlar.
- `IA32_LSTAR` (`0xC0000082`): `syscall_entry` Assembly giriş noktasını gösterir.
- `IA32_FMASK` (`0xC0000084`): Girişte `IF`, `DF` ve `TF` bayraklarını atomik olarak temizler.

### Sistem Çağrısı Tablosu (ABI)

| Numara (`rax`) | Ad | Parametreler | Açıklama |
| :--- | :--- | :--- | :--- |
| `1` | `SYS_WRITE` | `rdi=ptr`, `rsi=len` | Kullanıcı tamponunu (`PAGE_USER` doğrulamalı) konsola ve seri porta yazar. |
| `2` | `SYS_YIELD` | — | Mevcut zaman dilimini gönüllü olarak sıradaki göreve devreder. |
| `3` | `SYS_SLEEP_MS` | `rdi=ms` | Görevi belirtilen milisaniye boyunca `Sleeping` durumuna alır. |
| `4` | `SYS_GETPID` | — | Çalışan görevin `PID` numarasını döndürür. |
| `5` | `SYS_UPTIME_MS` | — | Sistem çalışma süresini milisaniye cinsinden döndürür. |
| `60` | `SYS_EXIT` | `rdi=status` | Görevi sonlandırır ve zamanlayıcıyı bir sonraki göreve geçirir. |

## 3. `Ring 3` Kullanıcı Modu ve Hata Yalıtımı (`kernel/src/task/user.rs`)

- **Kullanıcı Sayfaları:** `0x0000_0000_0040_0000` adresinden itibaren her süreç için ayrı yuva (`slot`) ayrılır; kod sayfası `PAGE_PRESENT | PAGE_USER` (`R-X`), `16 KiB` kullanıcı yığını ise `PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NO_EXECUTE` (`RW-`, `NX`) olarak eşlenir.
- **Yetki İhlali Koruması (`CPL=3`):** Kullanıcı modundaki bir süreç ayrıcalıklı bir komut (`cli` vb.) veya geçersiz bellek erişimi denediğinde donanım `TSS.RSP0` üzerinden çekirdeğe geçer; `idt.rs` hatanın `CPL == 3` kaynaklı olduğunu tespit ederek **yalnızca ilgili kullanıcı sürecini sonlandırır**, çekirdek kesintisiz çalışmaya devam eder (`ring3fault` komutu ile doğrulanabilir).

## 4. Faz 25A — Gerçek Çok Çekirdekli AP Zamanlama, Tek Pencereli Uygulamalar ve Bellek Telemetrisi
- **Çekirdek Başına Çalışma Kuyrukları ve İş Çalma (`kernel/src/task/mod.rs`):** Çevrimiçi tüm AP çekirdekleri kendi yerel kuyruklarından (`per_cpu_rq`) Ring 3 ve Ring 0 görevlerini paralel çalıştırır, yoğun çekirdeklerden Chase-Lev iş çalma (`cpu_steals`) ile görev alır ve boşta bekleyen AP'leri IPI (`Vektör 254`) ile uyandırır.
- **Yarışsız Yığın Devri (`TASK_STACK_BUSY`):** Yuva bazlı atomik kilit bayrağı, ayrılan işlemci `isr_restore_from_rax` içinde `mov rsp, rax` adımını tamamlamadan başka bir çekirdeğin aynı görevi çalıştırmasını veya toplamasını engeller.
- **Tek Pencereli Uygulama Odaklama ve `OPEN_ARGS`:** `artan.settings` ve `artan.monitor` gibi uygulamalar ikinci kez açıldığında mevcut pencerelerine odaklanır ve `win_event::OPEN_ARGS` üzerinden canlı argüman alır (örn. Başlatıcı *Özellikler* -> Ayarlar `--app <id>`).
- **Görev Başına Bellek Telemetrisi (`SYS_LIST_TASKS`):** 7 sütunlu çıktı (`PID|RING|TICKS|STATE|NAME|KIND|MEM_KIB`) her sürecin `owned_frames`, korumalı çekirdek yığını ve canlı SHM tahsislerini (`shm::bytes_for_pid`) toplayarak Sistem İzleyici'deki görev başına **CPU (%)** ve **Bellek (%)** sütunlarını besler.
