<div align="center">

# Hindsight

**WebAssembly programları için zamanda geri giden hata ayıklayıcı. Programı bir kez kaydedin, sonra çalışması boyunca iki yönde gezin ve her değer için sorun: bunu kim yazdı?**

[English](README.md) | Türkçe

[![CI](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml/badge.svg)](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ayberkaarda/hindsight)](https://github.com/ayberkaarda/hindsight/releases/latest)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

<img src="docs/images/tr/03-answer.png" alt="Hindsight bir çökmeden 140 milyon komut önce: n->next değerini yazan satır olarak add() içindeki 48. satır işaretli, işaretçinin yazmadan önceki ve sonraki hali görünüyor, sinyal şeritleri yazma anını okuma anıyla karşılaştırıyor" width="900">

</div>

Kelime sayan bir program çökmüş. `n` işaretçisinde adres yerine harfler var. Üç kez sorulan *Bunu kim yazdı?* sorusu, çökmeden 140 milyon komut önce bir bayt fazla yazan yukarıdaki satıra götürüyor. Son soru 0,3 saniye sürdü.

**Öne çıkanlar:**

- **Kendi sanal makinesi ve derleyicisi.** Burada yazılmış bir yorumlayıcı ile bir x86-64 derleyicisi, SIMD dışında WebAssembly 2.0 çalıştırır. İkisi de her komutu aynı biçimde sayar. Böylece her anın bir numarası olur ve ikisi de o anda durabilir ([yorumlayıcı](docs/internals/interpreter.md), [derleyici](docs/internals/compiler.md)).
- **Yeniden oynatma birebirdir ve bu denetlenir.** Kaydın her bölümü, bütün durumun özetiyle biter. CI'da Windows'ta alınan kayıtlar Linux'ta, Linux'ta alınanlar Windows'ta iki motorla da yeniden oynatılır ([dosya biçimi](docs/format/hsr.md)).
- **Hiçbir yanıt tahmin değildir.** Testler her arama türünü, komutları tek tek deneyen yavaş bir yöntemle karşılaştırır. Hata ayıklama bilgisinin kefil olmadığı değerler işaretlenir ([zamanda gezinme](docs/internals/time-travel.md), [kaynak düzeyi](docs/internals/source-level.md)).
- **Başkalarıyla, kaybettikleri de gösterilerek karşılaştırıldı.** Motor, desteklediği özellikler içinde resmi WebAssembly test takımının tamamını geçer. Rastgele programlar CI'da da Wasmtime ile karşılaştırılır. İki hız hedefi ve dosya boyutu hedefi bazı programlarda tutmadı, [tablo](#ölçümler) bunu gösterir.
- **Kayıtlara güvenilmez.** Bozuk dosyalar, modüller ve hata ayıklama bilgileri fuzzing ile denenir. `unsafe` kod yalnızca derlenmiş koda girilen yerdedir. Kaynak dosyalar yalnızca sizin verdiğiniz klasörlerin altından okunur.

## Demo

<img src="docs/images/demo.gif" alt="Kayıt: program bozuk bir işaretçi yüzünden çökmüş. Değişkenlere tıklanarak sorulan üç soru, çökmeden 48. satıra götürüyor; o satır 140 milyon komut önce bir bayt fazla yazmış" width="900">

Gerçek arayüzden, arkasında gerçek motorla, ekransız bir tarayıcıda çekildi. Fare işaretçisi sonradan çizildi; kareler, yanıtların sürdüğünden daha uzun durur.

## Özellikler

- **Kayıt.** Dosyalar, saat, rastgele sayılar, argümanlar ve dışarıdan gelen her şey bir kez yazılır; değişen bellek sayfalarının anlık görüntüleri eklenir. Kayıt almak süreyi 1,31 katına çıkarır.
- **İstenen an.** Zaman çizelgesini sürükleyin ya da komut numarasını yazın: 5 milyar komutluk kayıtta 95. yüzdelik 76 ms.
- **Bunu kim yazdı?** Bir değişken, `list[2].name` gibi bir parçası, modülün bir yereli ya da düz baytlar için. Her yanıttan sonra yeniden sorulabilir, dönüş yolu saklanır.
- **İki yönde adımlar ve kesme noktaları.** Bir komut, bir kaynak satırı, işlevin içine, üstünden ya da dışına, veya bir kesme noktasına kadar.
- **Kaynak düzeyi.** C ve Rust programlarının DWARF bilgisinden satırlar, işlevler ve türleriyle değişkenler; bilgi yoksa ara kod.
- **Birbirini tutan iki motor.** Komutları aynı biçimde sayan bir yorumlayıcı ve bir x86-64 derleyicisi. `--interpret` derleyiciyi kapatır.
- **Doğrulama.** `replay --verify` kaydı yeniden çalıştırır ve her bölümden sonra durumun özetini karşılaştırır.
- **Üç kullanım yolu.** Yerel web arayüzü, komut satırı ve Debug Adapter Protocol ile Visual Studio Code.
- **Türkçe ve İngilizce**, ikisi de eksiksiz; klavyeyle kullanılır, tarayıcı testlerinde axe ile denetlenir.

Kapsam dışı: gerçek ortamda kötü niyetli programlar için korumalı alan, iş parçacıkları ve yerel programlarda hata ayıklama.

## Mimari

```mermaid
flowchart LR
  WASM["Program<br/>.wasm + DWARF"]
  subgraph Record["Program çalışırken"]
    VM["Sanal makine<br/>hs-vm + hs-jit"]
    WASI["WASI preview 1<br/>hs-wasi"]
  end
  HSR[("Kayıt<br/>.hsr")]
  subgraph Ask["Sonrasında"]
    Q["Zamanda gezinme ve aramalar<br/>hs-query"]
    SYM["Satırlar ve değişkenler<br/>hs-symbols"]
    SES["Hata ayıklayıcının gösterdiği<br/>hs-session"]
  end
  CLI["Komut satırı<br/>hs-cli"]
  UI["Web arayüzü<br/>React + TypeScript"]
  ED["Visual Studio Code"]

  WASM --> VM
  WASI -- "olaylar" --> VM
  VM -- "olaylar, anlık görüntüler, özetler" --> HSR
  HSR --> Q --> SES
  WASM -.-> SYM --> SES
  Q -- "bir bölümü yeniden oynatır" --> VM
  SES --> CLI
  SES -- "HTTP, 127.0.0.1" --> UI
  SES -- "DAP, stdio" --> ED
```

Üç ön yüz de yalnızca `hs-session` yanıtlarını gösterir, bu yüzden birbirleriyle çelişemezler. Makinenin kendi girdisi, çıktısı ya da saati yoktur ([ADR-0001](docs/adr/0001-own-virtual-machine.md), [ADR-0002](docs/adr/0002-instruction-count-as-clock.md)).

**Kritik yol: bu baytları kim yazdı?**

```mermaid
sequenceDiagram
  participant U as Siz
  participant Q as Arama
  participant R as Kayıt
  participant V as Sanal makine
  U->>Q: 831.209.149. komuttan önce n->next değerini kim yazdı?
  loop son bölümden ilkine, bulunana kadar
    Q->>R: bu baytların sayfaları burada değişti mi?
    alt değişmedi
      R-->>Q: bölümü atla
    else değişti
      R->>V: anlık görüntüyü yükle, bölümü yeniden oynat
      V-->>Q: varsa bu baytlara son yazma
    end
  end
  Q-->>U: 691.104.879. komut, 48. satır, önceki ve sonraki baytlar
```

İki anlık görüntü arasındaki her şey komutlardan çıkar. Bir ana, ondan önceki görüntü yüklenip ileri doğru çalıştırılarak gidilir ([ADR-0003](docs/adr/0003-snapshots-and-replay.md), [zamanda gezinme](docs/internals/time-travel.md)).

## Ekran görüntüleri

Aksi yazmıyorsa hepsi demodaki örneği gösterir; [`ui/scripts/pictures.ts`](ui/scripts/pictures.ts) bunları gerçek arayüzden çeker.

### Kayıtta ne var

İlk sayfa programın nasıl bittiğini söyler, açtığı dosyalarla birlikte bütün çalışmayı çizer ve dosyadaki özel verileri listeler. Böylece kimse bunları bilmeden paylaşmaz.

![İlk sayfa: program find() içinde 36. satırda çökmüş; yedi dosya boyunca 831 milyon komutluk zaman çizelgesi, kaydın bilgileri ve içindeki özel veriler](docs/images/tr/01-recording.png)

### Çökme

`n` işaretçisinde `0x63746f62`, yani “botc” harfleri var. Şeritler son komutlardaki satırı, değişkeni ve her bellek erişimini kendi anında gösterir.

![find() içinde 36. satırda çökme: kaynak kod, çağrı yığını, değişkenler ve son 13 komutun sinyal şeritleri; bozuk işaretçi kırmızı](docs/images/tr/02-crash.png)

### Bunu kim yazdı?

48. satır, on altı harflik yeri olan bir kelimenin on altıncı harfinden sonra bir sıfır yazmış. Baytın önceki ve sonraki hali, buraya getiren sıçramalar ve yazma ile okuma arasındaki 140.104.270 komut tek ekranda.

![n->next değerini add() içindeki 48. satır yazdı: 0x00089340, 0x00089300 olmuş; çökmeden buraya gelen dört sıçrama solda](docs/images/tr/03-answer.png)

### Geriye doğru çalıştırma

48. satıra bir kesme noktası, sonra geri çalıştırma: program bu satırın bir sonraki değil, son başladığı anda durur.

![Çökmeden geriye çalıştırılınca add() içinde 48. satırda durulmuş, kenarda kesme noktası işareti var](docs/images/tr/04-breakpoint.png)

### Bellek

Herhangi baytlar işaretlenip sorulabilir, onlara ait bir değişken olmasa da.

![0x0010b778 adresinde belleğin onaltılık görünümü, işaretli dört bayt ve bunları kimin yazdığını soran düğme](docs/images/tr/05-memory.png)

### Ara kod ve makine kodu

İç komutlar ve şu ana uzaklıkları, onlardan üretilen x86-64 kodu, işlevin yuvaları ve bu anın çevresindeki anlık görüntüler.

![İç yapı: değişen sayfalarıyla bölümler, find() işlevinin ara kodu, derleyicinin x86-64 kodu, yuvalar ve yazmaçlar](docs/images/tr/06-internals.png)

### Hata ayıklama bilgisi olmadan

`-g` olmadan derlenmiş bir programa da soru sorulabilir. İşlevlerin adı yerine numarası, değişkenlerin yerine makinenin yuvaları görünür.

![Bilgileri silinmiş program: s0 değerini 48 komut önce 18 numaralı işlev yazmış; kaynak kod yerine ara kod görünüyor](docs/images/tr/07-no-debug-information.png)

### Bozuk dosya

Erken biten bir dosya son tam bölümüne kadar açılır ve sayfa neyin eksik olduğunu söyler.

![Bozuk dosya: 11 tam bölüm açılabildi, çizelgenin geri kalanı dosyada olmadığı için taralı](docs/images/tr/08-damaged.png)

### Dar ekranlar

Aynı sayfa telefon genişliğinde, o boyuttaki bir tarayıcı penceresinde.

<img src="docs/images/tr/09-phone.png" alt="390 piksel genişliğinde arayüz" width="300">

## Teknolojiler

| Bileşen | Yol | Teknoloji |
|---|---|---|
| Sanal makine | [`crates/hs-vm`](crates/hs-vm) | Rust 2024, kendi yazmaçlı ara kodu için kendi yorumlayıcısı, doğrulama için `wasmparser` |
| Derleyici | [`crates/hs-jit`](crates/hs-jit) | x86-64 için kendi derleyicisi, çevirici olarak `iced-x86` |
| Kayıt | [`crates/hs-record`](crates/hs-record), [`crates/hs-wasi`](crates/hs-wasi) | Denetlenen parçalardan oluşan kendi dosya biçimi, zstd, kendi WASI preview 1 uygulaması |
| Aramalar ve kaynak düzeyi | [`crates/hs-query`](crates/hs-query), [`crates/hs-symbols`](crates/hs-symbols) | `gimli` ile okunan DWARF üzerinde kendi dizini |
| Sunucu | [`crates/hs-server`](crates/hs-server) | Yalnızca bu bilgisayarda HTTP, arayüz içinde gömülü |
| Arayüz | [`ui`](ui) | React, TypeScript, Vite, CodeMirror; türler `ts-rs` ile Rust'tan üretilir |
| Editör | [`crates/hs-dap`](crates/hs-dap), [`editors/vscode`](editors/vscode) | Debug Adapter Protocol |
| Testler | | resmi WebAssembly test takımı, karşılaştırma için Wasmtime ve wasmi, `cargo-fuzz`, Vitest, Playwright, axe |

## Hızlı başlangıç

**Örnekle deneyin.**

1. Windows ya da Linux arşivini [son sürümden](https://github.com/ayberkaarda/hindsight/releases/latest) indirip açın. Programlar imzalı değil, bu yüzden Windows uyarı gösterebilir. Linux sürümü glibc 2.39 ya da yenisini ister (Ubuntu 24.04).
2. Klasörün içinde, çöken örneği kaydedin ve kaydı açın. Komutlar PowerShell'de ve Linux'ta aynıdır; eski Windows komut isteminde `./` olmadan `hindsight` yazın.

```sh
./hindsight record example/ledger.wasm
./hindsight serve ledger.hsr --source example
```

3. Yazdırılan adresi tarayıcıda açıp çöküşe gidin. `account->next` artık bir adres değil. *Değişkenler* altında `account` satırını açın ve `next` değerini kimin yazdığını sorun. Yanıt 19. satırdır: etiketi, boyutuna bakmadan kopyalıyor.

Aynısı komut satırında:

```console
$ ./hindsight state ledger.hsr --variables
#0   largest_gap  ledger.c:38  0x502  s8 = i64.load [s8 + 16]
       account: struct account * = 0x11080 -> {label: "travel expen", next: 0x21736573 -> <outside of the memory>, ...
$ ./hindsight find ledger.hsr --variable "account->next"
tick 1082
set_label  ledger.c:19  0x5bf  i32.store8 [s6 + 0], s5
```

### Kendi programınız

Programlar WASI preview 1 için, hata ayıklama bilgisiyle derlenmiş WebAssembly dosyalarıdır: Rust için `cargo build --target wasm32-wasip1`, C için [WASI SDK](https://github.com/WebAssembly/wasi-sdk) içindeki `clang --target=wasm32-wasip1 -g`. Bundan sonraki komutlar, `hindsight` programının PATH üzerinde olduğunu varsayar.

```sh
hindsight record --dir ./data::/data --env MODE=test program.wasm argument
hindsight serve program.hsr --source ./src
```

Program yalnızca `--dir` ile verilen klasörleri ve `--env` ile verilen değişkenleri görür. Sunucu yalnızca bu bilgisayarı dinler ve adresinde gizli bir anahtar vardır. Arayüzde zaman çizelgesini sürükleyebilir, iki yönde adımlayabilir, kesme noktası koyabilir, belleğe ve derlenmiş koda bakabilirsiniz. Bütün tuşları <kbd>?</kbd> gösterir. Arayüz Türkçe ve İngilizcedir.

**Kayıt, programın okuduğu her şeyi içerir**, gizli bilgileri de. Paylaşmadan önce buna göre değerlendirin. Arayüzün ilk sayfası içindekileri listeler.

**Bu bir hata ayıklayıcıdır**, gerçek ortamda kötü niyetli programları çalıştırmak için bir korumalı alan değildir.

### Komut satırı

```sh
hindsight info program.hsr
hindsight replay --verify program.hsr                 # yeniden çalıştırır, her bölümü karşılaştırır
hindsight state program.hsr --at 1200 --variables     # işlevler, satırlar ve değişkenler
hindsight state program.hsr --at 1200 --locals        # modülün parametreleri ve yerelleri
hindsight memory program.hsr 0x100 16 --at 1200       # baytlar
hindsight find program.hsr --variable "list[2].name"  # bir değişkene ya da parçasına son yazma
hindsight find program.hsr --memory 0x100:4           # bu baytlara son yazma
hindsight find program.hsr --line main.c:40           # bir satırın son başladığı an
hindsight find program.hsr --step --before 1200       # bir kaynak satırı geri
hindsight find program.hsr --function parse --before 1200
hindsight find program.hsr --caller --before 1200
```

Bir an, o ana kadar çalışan komut sayısıdır. `--after` ileriye doğru arar.

### Visual Studio Code

Sürümdeki `hindsight-vscode-*.vsix` dosyasını *Extensions: Install from VSIX* ile kurun. *Step Back* ve *Reverse* geçmişe gider, *Break on Value Change* son yazmayı bulur. [Kurulum](editors/vscode/README.md) (İngilizce). `hindsight dap` başka editörler için Debug Adapter Protocol konuşur, ama yalnızca Visual Studio Code ile denendi.

### Derleme

Rust (sürümü `rust-toolchain.toml` seçer), Node.js 26.15.1, pnpm 12.30.1, [just](https://just.systems) ve cargo-deny 0.22.3 gerekir.

```sh
git clone https://github.com/ayberkaarda/hindsight.git
cd hindsight
just setup                         # arayüz paketlerini kurar
pnpm --dir ui build                # arayüz programın içine gömülür
cargo build --release -p hs-cli    # target/release/hindsight
just package                       # arşiv ve eklenti
node scripts/demo.mjs              # demodaki kayıt
```

## Ölçümler

AMD Ryzen 5 7600, 32 GB, Windows 11. Yöntemler ve bütün sayılar [ölçüm belgesinde](docs/benchmarks.md).

| Hedef | Sonuç | |
|---|---|---|
| Resmi test takımının desteklenen özellikler içindeki her testi iki motorda da geçer | 0 başarısız; [atlananlar gerekçeleriyle](docs/testsuite.md) | tuttu |
| Yorumlayıcı, wasmi'den en çok 3 kat yavaş | 1,4 ile 3,4 kat arası | altı programdan birinde tutmadı |
| Derlenmiş kod, yorumlayıcıdan en az 5 kat hızlı | 3,0 ile 8,7 kat arası, ortalama 6,5 | altı programdan birinde tutmadı |
| Wasmtime ile karşılaştırma | 1,7 ile 4,6 kat arası yavaş | hedef yok |
| Kayıt almak süreyi en çok 1,5 katına çıkarır | 1,31 kat | tuttu |
| 5 milyar komut içinde herhangi bir ana gitmek, p95 en çok 100 ms | 76 ms | tuttu |
| Orada son yazmayı bulmak, p95 en çok 1 sn | 0,69 sn | tuttu |
| Kaydedilen her dakika için en çok 100 MB, altı programın ortancası | yaklaşık 129 MB; 2 MB ile 3,7 GB arası | **tutmadı** |
| Bir milyon dış çağrı varken çizelgeyi saniyede 60 kareyle sürüklemek | 60, ekransız tarayıcıda | tuttu |

## Testleri çalıştırma

```sh
just check      # aşağıdakilerin hepsi
just rust       # biçim, clippy, birim ve özellik testleri, resmi WebAssembly test takımı
just ui         # arayüzün tür denetimi, lint ve birim testleri
just e2e        # gerçek programa karşı ekransız tarayıcı testleri
just deny       # bütün paketlerin lisansları, güvenlik uyarıları ve kaynakları
just diff 60    # bir dakika boyunca rastgele programları Wasmtime ile karşılaştırır
```

`just rust` ilk çalıştırmada resmi test takımını ve bir C derleyicisini indirir.

## CI

- **c-programs:** C örneklerini diğer işler için bir kez derler.
- **rust:** Windows ve Linux'ta biçim, uyarıları hata sayan clippy ve bütün Rust testleri; Linux'ta ayrıca sanal ekrandaki gerçek Visual Studio Code içinde geriye adımlar.
- **replay:** Windows'ta alınan kayıtlar Linux'ta, Linux'ta alınanlar Windows'ta iki motorla doğrulanır.
- **interface:** Windows ve Linux'ta tür denetimi, lint, birim testleri ve erişilebilirlik denetimli tarayıcı testleri.
- **supply-chain:** lisanslar ve güvenlik uyarıları, bütün geçmişte gizli bilgi taraması, bilinen açıklar.
- **fuzz:** bozuk modüller, kayıtlar ve hata ayıklama bilgileri ile Wasmtime'a karşı rastgele programlar; her hafta ve motor değişince.
- **release:** paketleri üretir, açar, onlarla örnekteki hatayı bulur ve sürüm etiketi için taslak hazırlar.

## Güvenlik notları

- **Kayıt, programın okuduğu her şeyi içerir**, gizli bilgileri de. Arayüzün ilk sayfası bunları listeler.
- **Kayıtlara, modüllere ve hata ayıklama bilgisine güvenilmez.** Boyutlar ve sayılar sınırlıdır, bozuk dosyalar bildirilir, bütün okuyucular fuzzing ile denenir.
- **Sunucu yalnızca bu bilgisayarı dinler** ve adresinde gizli bir anahtar vardır ([ADR-0005](docs/adr/0005-local-web-ui.md)).
- **Kaynak dosyalar yalnızca verdiğiniz klasörlerin altından okunur.** Kaydın içindeki yollar hiç açılmaz.
- **Kaydedilen program yalnızca `--dir` ve `--env` ile verdiğinizi görür**; bu klasörlerdeki bağlantılar izlenmez.
- **`unsafe` yalnızca derleyicide**, derlenmiş koda girilen yerde kullanılır.

## Proje durumu

| Faz | Kapsam | Durum |
|---|---|---|
| 0 | Çalışma alanı, CI, kararlar | Tamam |
| 1 | Yorumlayıcı, resmi test takımı | Tamam |
| 2 | Kayıt ve birebir yeniden oynatma | Tamam |
| 3 | Zamanda gezinme ve aramalar | Tamam |
| 4 | Kaynak satırları ve değişkenler | Tamam |
| 5 | x86-64 derleyicisi | Tamam |
| 6 | Web arayüzü ve editör | Tamam |
| 7 | Paketler, ölçümler, belgeler | Tamam |

### Bilinen sınırlar

- SIMD dışında WebAssembly 2.0. İş parçacığı, çöp toplama, istisna, 64 bit bellek ve bileşen modeli yok.
- Soketler dışında WASI preview 1. Tek program; JavaScript ortamı yok.
- x86-64 üzerinde Windows ve Linux.
- Çok miktarda rastgele veri taşıyan programların dosyası büyür: durmadan rastgele sayı sıralamak bir dakikada 3,7 GB yazdı.
- Ayrı dosyadaki hata ayıklama bilgisi okunmaz. C++ denenmedi.
- Yeni bir sürüm eskisinin kayıtlarını reddedebilir, çünkü motordaki bir değişiklik komut sayısını değiştirir.
- Denenmeyenler: ekran okuyucular (otomatik erişilebilirlik denetimi var), Chromium dışındaki tarayıcılar, gerçek bir telefon.

## Proje yapısı

```text
hindsight/
├── crates/
│   ├── hs-vm/        Sanal makine: doğrulama, ara kod, yorumlayıcı
│   ├── hs-jit/       x86-64 derleyicisi
│   ├── hs-wasi/      Kaydedilen programlar için dosya, saat ve argümanlar
│   ├── hs-record/    Kayıt dosyası, kayıt ve yeniden oynatma
│   ├── hs-query/     Zamanda gezinme, aramalar
│   ├── hs-symbols/   DWARF'tan satırlar, işlevler ve değişkenler
│   ├── hs-session/   Bütün ön yüzler için çağrılar, değişkenler, adımlar, sorular
│   ├── hs-server/    Arayüzü içinde taşıyan yerel sunucu
│   ├── hs-dap/       Hata ayıklama bağdaştırıcısı
│   ├── hs-cli/       `hindsight` programı
│   └── hs-diff/      Wasmtime ve wasmi ile karşılaştırma
├── ui/                   Arayüz, tarayıcı testleri, görüntü betikleri
├── editors/vscode/       Visual Studio Code eklentisi
├── guests/               Rust ve C ile örnek programlar
├── fuzz/                 Fuzzing hedefleri
├── scripts/              Paketler, lisans bildirimleri, demo
└── docs/                 Kararlar, iç yapı, dosya biçimi, ölçümler
```

## Belgeler

Belgeler İngilizcedir.

| Belge | İçerik |
|---|---|
| [Yorumlayıcı](docs/internals/interpreter.md), [derleyici](docs/internals/compiler.md) | Program nasıl çalışır, komutlar nasıl sayılır |
| [Zamanda gezinme](docs/internals/time-travel.md) | Bir ana gitme, aramalar ve hızları |
| [Kaynak düzeyi](docs/internals/source-level.md) | DWARF'tan satırlara ve değişkenlere |
| [Arayüz ve editör](docs/internals/interface.md) | Sunucu, zaman çizelgesi, bağdaştırıcı |
| [Kayıt dosyası](docs/format/hsr.md) | `.hsr` biçimi, bayt bayt |
| [Ölçümler](docs/benchmarks.md), [resmi test takımı](docs/testsuite.md), [sürümler](docs/versions.md) | Raporlar |
| [docs/adr/](docs/adr/) | Kararlar: [0001](docs/adr/0001-own-virtual-machine.md) kendi sanal makinesi, [0002](docs/adr/0002-instruction-count-as-clock.md) saat olarak komut sayısı, [0003](docs/adr/0003-snapshots-and-replay.md) anlık görüntüler ve yeniden oynatma, [0004](docs/adr/0004-own-baseline-jit.md) kendi derleyicisi, [0005](docs/adr/0005-local-web-ui.md) yerel web arayüzü |
| [docs/DECISIONS.md](docs/DECISIONS.md), [docs/BACKLOG.md](docs/BACKLOG.md) | Küçük kararlar ve kapsam dışı fikirler |

## Benzer çalışmalar

- [rr](https://rr-project.org/), yerel Linux programlarında kaydedip yeniden oynatmayı gdb ile geriye doğru çalıştırmayla birlikte kullanışlı hale getirdi.
- [Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/release-52.0.0/RELEASES.md) programları bugün lldb ile ayıklar. 52.0.0 sürüm notlarına göre (Aralık 2026) kaydetme ve yeniden oynatma desteği gelmeye başladı ama henüz tamamlanmadı.
- [Timecraft](https://github.com/dispatchrun/timecraft), WebAssembly'yi Wazero üzerinde kaydedip yeniden oynatıyordu. Şubat 2024'te arşivlendi.
- [Wasm-R3](https://github.com/sola-st/wasm-r3), web sayfalarındaki WebAssembly'yi kaydeder ve kayıtları karşılaştırma programlarına dönüştürür.

## Lisans

Apache-2.0, bkz. [LICENSE](LICENSE). Arşivlerde başkalarına ait yazılımların listesi vardır.
