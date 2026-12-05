# Artan OS — Faz 2: CPU Tabloları, Kesmeler ve Girdi

Bu belge, **Faz 2** kapsamında sıfırdan geliştirilen `x86_64` işlemci tablolarını, kesme/istisna altyapısını ve temel donanım sürücülerini açıklar.

## 1. GDT ve 64-Bit TSS (`kernel/src/arch/gdt.rs`)

UEFI firmware tarafından bırakılan geçici GDT yerine çekirdeğin kendi **Global Descriptor Table (GDT)** ve **Task State Segment (TSS)** yapıları yüklenir:

| Seçici (Selector) | İndeks | Açıklama |
| :--- | :--- | :--- |
| `0x00` | 0 | Null tanımlayıcı |
| `0x08` | 1 | Çekirdek 64-bit Kod Segmenti (`DPL = 0`) |
| `0x10` | 2 | Çekirdek Veri Segmenti (`DPL = 0`) |
| `0x18` (`0x1B`) | 3 | Kullanıcı Veri Segmenti (`DPL = 3`, Faz 4 `sysret` uyumlu sıra) |
| `0x20` (`0x23`) | 4 | Kullanıcı 64-bit Kod Segmenti (`DPL = 3`) |
| `0x28` | 5..6 | 16 baytlık 64-bit TSS Sistem Tanımlayıcısı |

- **Double Fault Yalıtımı (`IST1`):** TSS içindeki `IST1` girişine `.bss` üzerinde hizalanmış 16 KiB büyüklüğünde ayrı bir yığın atanmıştır. Böylece olası bir çekirdek yığın taşması sessiz bir Triple Fault yerine yakalanabilir bir `#DF` üretir.

## 2. IDT ve Assembly ISR Giriş Noktaları (`kernel/src/arch/idt.rs`)

Stable Rust üzerinde kararsız ABI özelliklerine ihtiyaç duymamak için `global_asm!` ile kesme giriş noktaları (`isr_stub_0..47` ve `isr_stub_spurious`) yazılmıştır:

- **Vektör `0..=31` (CPU İstisnaları):** `#BP` (`int3`, vektör 3) yakalanıp sayaç artırılarak çalışmaya devam eder; açılışta `arch::init()` içinde öz-test olarak doğrulanır. `#PF` (sayfa hatası, `CR2` adresiyle birlikte), `#GP`, `#DF` gibi ölümcül istisnalar kaydedici dökümüyle seri porta yazılır.
- **Vektör `32..=47` (Donanım Kesmeleri):** Yeniden eşlenen çift 8259A PIC üzerinden gelen `IRQ 0..15` kesmelerini `drivers::on_hardware_irq` fonksiyonuna iletir.

## 3. Donanım Sürücüleri (`kernel/src/drivers/`)

- **Çift 8259A PIC (`pic.rs`):** Master PIC `32..39`, Slave PIC `40..47` vektörlerine taşınır; sahte kesme (`spurious IRQ7/IRQ15`) kontrolü ve `EOI` bildirimi içerir. Şu aşamada yalnızca `IRQ0` (Zamanlayıcı) ve `IRQ1` (Klavye) açıktır.
- **8254 PIT Zamanlayıcı (`timer.rs`):** Kanal 0, `100 Hz` (`10 ms` periyot) kare dalga modunda çalışır ve sistem çalışma süresini (`uptime`) sayar.
- **8042 PS/2 Klavye (`keyboard.rs`):** UEFI'den kalan tampon verilerini temizler, Scancode Set 1 çevirisini etkinleştirir; `Shift`, `Caps Lock`, `Backspace`, `Enter` ve yazılabilir ASCII tuşlarını kilitsiz (`lock-free`) halka tampona (`KEY_BUFFER`) aktarır.
