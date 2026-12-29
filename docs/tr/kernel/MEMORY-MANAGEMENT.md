# Artan OS — Faz 3: Bellek Yönetimi (PMM, VMM ve Çekirdek Heap)

Bu belge, **Faz 3** kapsamında sıfırdan geliştirilen fiziksel çerçeve ayırıcısını (**PMM**), 4 seviyeli sanal bellek yöneticisini (**VMM**), kesme güvenli kilitleme altyapısını (`IrqSpinLock`) ve birleştirici serbest liste (**coalescing free-list**) çekirdek heap ayırıcısını açıklar.

## 1. Kesme Güvenli Senkronizasyon (`kernel/src/sync.rs`)

`IrqSpinLock<T>` kilidi alınmadan önce mevcut `RFLAGS` kaydedilir ve `cli` ile maskelenebilir kesmeler kapatılır; kilit bırakıldığında (`Drop`) önceki `RFLAGS.IF` durumu geri yüklenir. Bu sayede:
- Erken açılış aşamasında (`sti` öncesi) kilit kullanımı kesmeleri yanlışlıkla açmaz.
- Kesme işleyicileri ile çekirdek kodu arasında kilitlenme (*deadlock*) oluşmaz.

## 2. Fiziksel Bellek Yöneticisi — PMM (`kernel/src/memory/pmm.rs`)

- **Birim:** `4 KiB` fiziksel çerçeve (`FRAME_SIZE = 4096`).
- **Dinamik Bitmap:** UEFI bellek haritasındaki `1 MiB` (`0x100000`) üzerindeki ilk uygun `Usable` bölgeden bitmap alanı ayrılır ve `HHDM` (`0xFFFF800000000000 + phys`) üzerinden erişilir.
- **Güvenli Varsayılan:** Başlangıçta tüm bitler `1` (*kullanımda/ayrılmış*) olarak doldurulur; yalnızca `1 MiB` üzerindeki tam `Usable` çerçeveler `0` (*boş*) yapılır ve ardından bitmap'in kendi çerçeveleri tekrar `1` olarak işaretlenir.
- **Çift Serbest Bırakma Koruması:** `free_frame` çağrısı hizalama, sınır ve çift serbest bırakma (*double-free*) doğrulaması yapar.

## 3. Sanal Bellek Yöneticisi — VMM (`kernel/src/memory/vmm.rs`)

- Aktif `CR3` tablosunu `HHDM` üzerinden yönetir (`PML4 -> PDPT -> PD -> PT`).
- **Alt Yarı Temizliği:** Bootloader'ın sıçrama sırasında kullandığı geçici alt yarı kimlik eşlemesi (`PML4[0..256]`) `vmm::init` sırasında temizlenir ve TLB yenilenir. Böylece `NULL` (`0x0`) işaretçi erişimleri anında `#PF` üretir ve alt kanonik adres alanı (`0x0000_0000_0000_0000..0x0000_7FFF_FFFF_FFFF`) **Faz 4 Ring 3 kullanıcı alanı** için hazır hale gelir.
- `map_page`, `unmap_page` (tek sayfa `invlpg` + çekirdek başına `CPU_ACTIVE_CR3` hedefli **SMP TLB Shootdown IPI `Vektör 252 = 0xFC`**), `translate` (4 KiB / 2 MiB / 1 GiB sayfa çevirisi) ve panik/istisna çağrı yığını taramaları için kilit almayan `is_mapped_lockfree` işlevlerini sunar.
- **Tek Yönlü SMP Kilit Hiyerarşisi ve Korumalı Yığınlar:** AB-BA kilitlenmelerini önlemek için tek yönlü kilit sırası (`KERNEL_HEAP -> VMM_LOCK -> PMM_LOCK`; `VMM_LOCK` tutulurken heap ayırmaz ve `SCHEDULER` kilidi VMM/PMM/seri öncesinde bırakılır) zorunlu kılınır. Hem görev çekirdek yığınları hem SMP AP boşta yığınları (`vmm::alloc_guarded_kernel_stack(4)`) eşlenmemiş 4 KiB donanım koruma sayfasıyla korunur. `VMM_SELFTEST_VIRT` çakışmasız `0xFFFF_FFFF_AF00_0000` adresini kullanır ve tüm çıkış yollarında eşlemeyi/çerçeveyi serbest bırakır.
- **Güvenli SHM Önce-Eşleme-Kaldır (`memory/shm.rs`):** `current_task_unmap_shm`, fiziksel çerçeveleri PMM'e iade etmeden **önce** tüm Ring 3 PTE girişlerini kaldırır (UAF önlemi); `shm::copy_u32_rect` ise sıfır israflı dirty-rect pencere/panel kopyalamasını sağlar.

## 4. Çekirdek Heap ve `alloc` Desteği (`kernel/src/memory/heap.rs`)

- **Sanal Adres Aralığı:** `0xFFFFFFFFA0000000` adresinden başlar; açılışta `1 MiB` (`256` sayfa) eşlenir ve ihtiyaç halinde `32 MiB` sınırına kadar PMM + VMM ile dinamik büyür.
- **16 Bayt Kuantum ve Çift Yönlü Birleştirme:** Adres sıralı bağlı liste kullanılır; tüm blok başlangıçları ve boyutları `16` baytın katıdır. `dealloc` sırasında serbest bırakılan blok hem sol hem sağ komşusuyla anında birleştirilir (*coalescing*), böylece parça kaybı oluşmaz.
- **Modüler Tanılama Kabuğu (`kernel/src/shell/`):** Konsoldan `help`, `dmesg` / `klog`, `selftest`, `mem`, `heaptest`, `uptime` ve `clear` komutları ile bellek, 64 KiB `.bss` çekirdek günlüğü ve sıfır sızıntılı `Vec`/`String`/`Box` testleri incelenebilir.
