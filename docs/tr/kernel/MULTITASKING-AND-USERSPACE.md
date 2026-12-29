# Artan OS — Faz 4: Çoklu Görev, Zamanlayıcı, Ring 3 ve Sistem Çağrıları

Bu belge, **Faz 4** kapsamında sıfırdan geliştirilen kesme tabanlı (*preemptive*) çoklu görev zamanlayıcısını, `Ring 3` kullanıcı modu adres yalıtımını, donanım `syscall`/`sysretq` arayüzünü ve kullanıcı alanı hata yalıtımını açıklar.

## 1. Kesme Çerçevesi Tabanlı Çoklu Görev (`kernel/src/task/mod.rs`)

Artan OS zamanlayıcısı **Round-Robin** algoritmasıyla çalışır (`100 Hz` PIT üzerinde `4` tık = `40 ms` zaman dilimi):

- **Birleşik Bağlam Kaydı (`InterruptFrame`):** Hem donanım kesmeleri (`isr_common`) hem de sistem çağrıları (`syscall_entry`), görevlerin çekirdek yığını üzerinde aynı `InterruptFrame` düzenini oluşturur. `interrupt_dispatch` ve `syscall_dispatch`, sıradaki görevin kaydedilmiş `InterruptFrame` işaretçisini döndürerek kesintisiz bağlam değişimi (*context switch*) yapar.
- **Görev Durumları (`TaskState`):** `Running`, `Ready`, `Sleeping { wake_tick }` ve `Exited(i32)`.
- **Zombi Görev Temizliği (`reap_zombies`):** Sonlanan (`Exited`) bir görev kendi yığını üzerindeyken belleğini silemeyeceği için, `PID 0` (`kernel-shell`) döngüsü sonlanan görevlerin `16 KiB` çekirdek yığınlarını ve `Ring 3` fiziksel çerçevelerini güvenli biçimde geri toplar (sıfır bellek sızıntısı).

## 2. Modüler `SYSCALL` / `SYSRETQ` Arayüzü (`kernel/src/arch/syscall/`)

`arch::syscall::init` fonksiyonu BSP ve tüm AP çekirdeklerinde (`init_ap`) `x86_64` MSR yazmaçlarını yapılandırır:
- `IA32_EFER.SCE` (`0xC0000080`): `syscall` ve `sysretq` komutlarını etkinleştirir.
- `IA32_STAR` (`0xC0000081`): Çekirdek (`CS=0x08`, `SS=0x10`) ve kullanıcı (`SS=0x1B`, `CS=0x23`) seçicilerini tanımlar.
- `IA32_LSTAR` (`0xC0000082`): `syscall_entry` Assembly giriş noktasını gösterir.
- `IA32_FMASK` (`0xC0000084`): Girişte `IF`, `DF`, `TF` ve `AC` (donanımsal SMAP) bayraklarını atomik olarak temizler.
- **`sysretq` Sertleştirmesi (CVE-2012-0217):** `syscall_entry`, `sysretq` öncesinde `RCX` (`frame.rip`) adresinin kanonik alt-yarı kullanıcı adresi olduğunu doğrular; değilse veya `TF`/`RF` ayarlıysa güvenli `iretq` yoluna düşer ve `IOPL = 0`, `IF = 1` kuralını zorunlu kılar.
- **Modüler Alan Yapısı (`58` sistem çağrısı):** `mod.rs` (trambolin, `CpuLocal`, `PreemptibleSyscallGuard`, yetki denetimleri), `user_mem.rs` (sıkı SMAP kapsamlı `copy_from_user_*`/`copy_to_user_*`/`read_user_struct`/`write_user_struct`), tüm VFS/disk/ELF/kabuk işini SMAP `AC = 0` etkin yürüten `fs.rs` ve `proc.rs` ile `ui.rs`, `media.rs` ve `sys.rs` alt modüllerine bölünmüştür.
- **Kesintiye Açık Uzun Sistem Çağrıları:** `PreemptibleSyscallGuard`, 13 ağır/bloklayıcı sistem çağrısında (`SYS_READ_FILE`, `SYS_WRITE_FILE`, `SYS_LIST_DIR`, `SYS_MKDIR`, `SYS_REMOVE`, `SYS_SYNC`, `SYS_SPAWN_APP`, `SYS_EXEC_SHELL`, `SYS_INSTALL_APP`, `SYS_VIDEO_OP`, `SYS_IMAGE_OP`, `SYS_NET_OP`, `SYS_FS_OP`) `IF = 1` (`sti` / RAII `cli`) açarak zamanlayıcı, fare ve arayüz akıcılığını korur.
- **Kirli-Dikdörtgen Sunumu (`SYS_WIN_PRESENT_RECT = 58`):** Ring 3 pencerelerinin tam çerçeve yerine yalnızca değişen alt-dikdörtgeni sunmasını sağlar.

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
- **Görev Başına FPU/SSE Bağlam Yalıtımı (`FxSaveArea`):** Donanımsal x87 FPU ve SSE (`CR0.MP|NE`, `CR4.OSFXSR|OSXMMEXCPT`, `MXCSR = 0x1F80`) BSP ve tüm AP'lerde etkindir; her `Task`, bağlam değişiminde `fxsave64`/`fxrstor64` ile kaydedilip geri yüklenen hizalı 512 bayt `FxSaveArea` içerir.
- **O(1) Çekirdek İndeksi ve PID (`CpuLocal`):** `apic::current_cpu_index()` (`gs:[16]`) ve `task::current_pid()` (`gs:[24]`) LAPIC MMIO okuması veya doğrusal tarama olmadan doğrudan `CpuLocal` üzerinden O(1) okunur.
- **Görev Başına `system_write_depth`:** Geçici çekirdek yazma yetkisi (`security::with_system_write`) her görevin TCB yapısında saklanır (`ACTIVE_SYSTEM_WRITERS` kilitsiz hızlı yolu ile); kesme veya SMP çekirdek göçü başka görevlere yetki sızdırmaz.
