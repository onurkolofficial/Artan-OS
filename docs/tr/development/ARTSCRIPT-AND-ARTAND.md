# Artan Betik Motoru (`.artsc`), Arka Plan İşleri ve `artand` Zamanlayıcı (Faz 26A)

Artan OS; sıfır dış bağımlılıklı, saf tamsayılı **Artan Betik (`.artsc`)** yorumlayıcısını (`kernel/src/script.rs`), eşzamansız arka plan komut çalıştırıcısını (`kernel/src/task/jobs.rs`) ve korumalı **`artan.svc.artand`** sistem servisi olarak çalışan **`artand`** zamanlanmış görev yöneticisini (`kernel/src/task/artand.rs`) içerir.

---

## 1. Artan Betik Dili (`.artsc`)

`.artsc` dosyaları `#` yorum satırlarını ve isteğe bağlı `#!/System/artsc` başlığını destekleyen UTF-8 metin dosyalarıdır. Çalıştırıcı donma/yığın taşması korumalıdır (`MAX_STEPS = 10_000`, `MAX_CALL_DEPTH = 16`) ve sıfıra bölme korumalı saf `i64` tamsayı aritmetiği kullanır.

### Değişkenler, Genişletme ve Aritmetik
- **Tanımlama:** `set ad = değer` / `let ad = değer`, `unset ad`
- **Tırnaklar:** `'ham metin'` genişletme yapmaz; `"..."` ve tırnaksız sözcükler `$ad`, `${ad}`, `$((ifade))` ve `$(komut)` genişletmesi yapar.
- **Yerleşik Değişkenler:**
  - `$?` (son çıkış kodu), `$0` (betik yolu), `$1`..`$9` (konumsal parametreler), `$#` (parametre sayısı), `$@` (tüm parametreler)
  - `$CWD`, `$USER`, `$HOME`, `$PATHS`, `$OS_VERSION`, `$UPTIME_MS`, `$DATE` (`YYYY-AA-GG`), `$TIME` (`SS:DD:SN`), `$THEME`
- **Tamsayı Aritmetiği:** `$((a + b * 2))` (`+`, `-`, `*`, `/`, `%`, tekli `+`/`-`, parantez).
- **Komut Çıktısı Yakalama:** `set cikti = $(echo merhaba)` komut çıktısını değişkene aktarır.

### Akış Kontrolü, Döngüler ve Fonksiyonlar
```sh
#!/System/artsc
fn selamla
    echo "Merhaba $1 — Artan OS $OS_VERSION!"
    return 0
end

set kisi = "$1"
if empty $kisi
    set kisi = "$USER"
end
selamla $kisi

set toplam = 0
for i in 1..=5
    set toplam = $((toplam + i))
end
echo "1..=5 toplam = $toplam (cikis=$?)"
```

- **Koşullar (`if` / `elif` / `else` / `end`):** `exists <yol>`, `isdir <yol>`, `isfile <yol>`, `empty <değer>`, `nonempty <değer>`, `<a> contains <b>`, `<a> eq <b>`, `<a> ne <b>`, tamsayı `==`, `!=`, `<`, `<=`, `>`, `>=`, `not <koşul>` ve `ok <komut>`.
- **Döngüler:** `while <koşul> ... end`, `for x in a b c ... end`, `for i in 1..10 ... end` veya `1..=10`, `break`, `continue`.
- **Alt Yordamlar & Zincirleme:** `fn ad ... end`, `return [kod]`, `exit [kod]`, ayrıca `&&`, `||`, `;`, `|`, `>` ve `>>`.
- **Yerleşik Betik Komutları:** `echo`, `print`, `vars`, `source` / `.`, `sleep <ms>`, `read_file <yol> into <degisken>`, `write_file <yol> <metin...>`, `notify <başlık> | <mesaj...>` ve tüm Artan kabuk komutları.

### Etkileşimli Terminal Betik Oturumu ve 2 Sütunlu Yardım
`.artsc` betik motoru doğrudan **Terminal** oturumuna entegredir:
- **Kalıcı Oturum Ortamı:** `set`, `let`, `unset`, `vars`, `source <betik>`, `$degisken` / `$((...))` / `$(...)` genişletmeleri, `&&` / `||` / `;` zincirleme ve `fn ... end` fonksiyonları Terminal istemleri arasında kalıcıdır.
- **Çok Satırlı Blok Girişi:** `if ...`, `for ...`, `while ...` veya `fn ...` yazıldığında kapanış `end` satırına kadar `... ` devam istemine geçilir (`Esc` veya `Ctrl+C` bloğu iptal eder).
- **2 Sütunlu Genel Bakış ve Dinamik Manifest Yardımı:**
  - `help` veya `?` komutu `[Artan Script (.artsc)]`, `[Apps ($PATHS)]` (yüklü `.artapp` manifestlerinden otomatik toplanır), `[Files & Storage]`, `[Paths, Jobs & Packages]`, `[Scripts ($PATHS)]`, `[Desktop & UI]`, `[System, Time & Security]` ve `[Hardware & Network]` kategorilerini **2 sütunlu** hizalı düzende gösterir.
  - Kategori filtresi: `help <script|core|fs|apps|ui|sys|hw>`.
  - Herhangi bir yerleşik komut, yüklü `.artapp` veya `.artsc` betiği için ayrıntılı yardım: `help <ad>`, `? <ad>`, `<ad> help`, `<ad> -?`, `<ad> /?`, `<ad> ?`, `<ad> --help` veya `<ad> -h`.
  - **Uygulama Manifest Yardım Alanları:** Her `.artapp` paketi `app.manifest` içinde `help_summary=`, `help_usage=`, `help_details=` ve `|` ile ayrılmış `help_examples=` tanımlayabilir. Yeni yüklenen uygulamalar çekirdek değişikliği gerektirmeden `help` çıktısında otomatik görünür ve `$PATHS` üzerinden kısa adla çalışır.
  - **Betik Yardım Başlıkları:** `$PATHS` dizinlerindeki herhangi bir `.artsc` dosyası üst yorumlarda `# @help_summary:`, `# @help_usage:`, `# @help_details:` ve `# @help_examples:` tanımlayabilir.

### Genel `$PATHS` Çözümleme Sistemi
- Varsayılan değer: `/System/Apps;/Artan/Apps;/System/Scripts;/Artan/Users/<kullanici>/Scripts` (`;` ile ayrılmış; `~`, `$HOME`, `$USER` destekli).
- Yönetim: `paths [show | add <dizin> | remove <dizin> | set <yol1;yol2> | reset]` veya `set PATHS = "$PATHS;/Uygulamalarim"` / `echo $PATHS` (`unset PATHS` varsayılana sıfırlar).
- Terminalde kısa bir ad yazıldığında (örn. `calculator`, `terminal`, `hello` veya yeni yüklenen bir uygulama/betik), `$PATHS` sırayla taranarak `.artapp`, `.artsc`, `.elf` veya paketin `entry` / kısa `id` adına göre otomatik çalıştırılır.

---

## 2. Sistem Betikleri ve Masaüstü / Terminal Entegrasyonu

Sistem betikleri `/System/Scripts/` altında (kullanıcı betikleri `/Artan/Users/<kullanici>/Scripts/` altında) bulunur:
- `/System/Scripts/listdir.artsc` — Dizin listeleme betiği (`listdir [yol]`)
- `/System/Scripts/sysinfo.artsc` — Sistem bilgisi betiği (`sysinfo`, `/Data/Temp/last_sysinfo.txt` raporunu yazar)
- `/System/Scripts/hello.artsc` — Örnek `.artsc` betiği
- `/System/Scripts/cleanup_temp.artsc` — Örnek zamanlanmış temizlik betiği

`.artsc` çalıştırma yolları:
- **Terminal:** `artsc <betik> [arg...]`, `/yol/betik.artsc` veya `$PATHS` üzerinden doğrudan kısa ad (`listdir /System`, `sysinfo`, `hello`). `.artsc` dosyasını Terminale sürükleyip bırakmak betiği anında çalıştırır.
- **Dosya Yöneticisi ve Masaüstü:** `.artsc` dosyaları özel çalıştırılabilir betik simgesiyle (`IconId::FileScript` / `file_script.png`) gösterilir ve satır içi yeniden adlandırmada dosya uzantısı değiştiğinde simge anında güncellenir. `.artsc` dosyasına çift tıklandığında doğrudan **Terminalde çalışır** (`terminal.artapp --run <yol>`). Bağlam menüsündeki **Düzenle** seçeneği yalnızca betikler (`.artsc`), kısayollar (`.artcut`) ve metin belgelerinde gösterilir (**Not Defteri** ile açar).

> Donanım Ring 3 hata yalıtımı testi ayrı bir yerel ELF64 tanı aracı olarak [`apps/artan_crashtest/`](../../../apps/artan_crashtest/) (`/Artan/Apps/crashtest.artapp`) altında korunur.

---

## 3. Arka Plan Komut Çalıştırma (`&`, `bg`, `jobs`)

Herhangi bir komutun veya `.artsc` betiğinin sonuna `&` ekleyerek (veya başına `bg` yazarak) kesilebilir `artan_bg_worker` çekirdek iş parçacığında arka planda çalıştırabilirsiniz:

```text
sysinfo &                     # #1 numaralı arka plan işini başlatır
bg artsc /System/Scripts/hello.artsc Artan
jobs                          # Aktif ve tamamlanan işleri çıkış kodu ve süreyle listeler
joblog 1                      # #1 numaralı işin yakalanan çıktısını gösterir
jobkill 1                     # Kuyruktaki veya çalışan #1 işini iptal eder
```

Tamamlanan işler konsol kuyruğuna canlı özet (`[job #1] done (exit=0)`) göndererek açık Terminal penceresinde akışı kilitlemeden görünür.

---

## 4. Zamanlanmış Görev Yöneticisi (`artand`)

`artand`, `/Data/System/artand.cfg` yapılandırması ve `/Data/Logs/System/artand.log` günlüğü ile korumalı **`artan.svc.artand`** (*Artan Task Scheduler (`artand`)*) sistem servisi olarak çalışır.

### Zamanlama Biçimleri
- `@boot` — Servis/oturum başlangıcında bir kez çalışır
- `@every <N>s|m|h` — Periyodik aralık (örn. `@every 30m`)
- Standart 5 alanlı cron (`dk saat gün ay haftanın_günü`; `*`, `*/adım`, `N`, `N-M`, `A,B` destekli, gerçek RTC saatine göre tetiklenir)

### Kabuk ve Sistem İzleyici Yönetimi
```text
artand status                                       # Servis durumu, PID ve aktif görev sayısı
artand list                                         # Kayıtlı tüm görevleri listeler
artand add yedek "@every 10m" /System/Scripts/sysinfo.artsc
artand add saatlik "0 * * * *" /System/Scripts/cleanup_temp.artsc
artand enable temp_cleanup | artand disable temp_cleanup
artand run temp_cleanup                             # Görevi hemen çalıştırır
artand remove yedek
artand log                                          # Son çalıştırma günlüklerini gösterir
artand start | stop | restart                       # Servis yaşam döngüsü kontrolü
```

`artan.svc.artand` ayrıca **Sistem İzleyici → Hizmetler** sekmesinde listelenir ve `[SVC]` koruması altında doğrudan Başlat / Durdur / Yeniden Başlat yapılabilir.
