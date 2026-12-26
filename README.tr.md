<div align="center">

# Hindsight

**WebAssembly programları için zamanda geri giden hata ayıklayıcı. Programı bir kez kaydedin, sonra çalışması boyunca iki yönde gezin ve her değer için sorun: bunu kim yazdı?**

[English](README.md) | Türkçe

[![CI](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml/badge.svg)](https://github.com/ayberkaarda/hindsight/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ayberkaarda/hindsight)](https://github.com/ayberkaarda/hindsight/releases/latest)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

<img src="docs/images/demo.gif" alt="Program bozuk bir işaretçi yüzünden çökmüş. Değişkenlere tıklanarak sorulan üç soru, çökmeden 48. satıra götürüyor; o satır 140 milyon komut önce bir bayt fazla yazmış" width="900">

</div>

Filmde kelime sayan bir program çökmüş. `n` işaretçisinde adres yerine harfler var. Üç kez sorulan *Bunu kim yazdı?* sorusu, çökmeden 140 milyon komut önce bir bayt fazla yazan satıra götürüyor. Son soru 0,3 saniye sürdü.

**Öne çıkanlar:**

- **Kendi sanal makinesi ve derleyicisi.** Burada yazılmış bir yorumlayıcı ile bir x86-64 derleyicisi, SIMD dışında WebAssembly 2.0 çalıştırır. İkisi de her komutu aynı biçimde sayar. Böylece her anın bir numarası olur ve ikisi de o anda durabilir ([yorumlayıcı](docs/internals/interpreter.md), [derleyici](docs/internals/compiler.md)).
- **Yeniden oynatma birebirdir ve bu denetlenir.** Kaydın her bölümü, bütün durumun özetiyle biter. CI'da Windows'ta alınan kayıtlar Linux'ta, Linux'ta alınanlar Windows'ta iki motorla da yeniden oynatılır ([dosya biçimi](docs/format/hsr.md)).
- **Hiçbir yanıt tahmin değildir.** Testler her arama türünü, komutları tek tek deneyen yavaş bir yöntemle karşılaştırır. Hata ayıklama bilgisinin kefil olmadığı değerler işaretlenir ([zamanda gezinme](docs/internals/time-travel.md), [kaynak düzeyi](docs/internals/source-level.md)).
- **Başkalarıyla, kaybettikleri de gösterilerek karşılaştırıldı.** Motor, desteklediği özellikler içinde resmi WebAssembly test takımının tamamını geçer. Rastgele programlar CI'da da Wasmtime ile karşılaştırılır. İki hız hedefi ve dosya boyutu hedefi bazı programlarda tutmadı, [tablo](#ölçümler) bunu gösterir.
- **Kayıtlara güvenilmez.** Bozuk dosyalar, modüller ve hata ayıklama bilgileri fuzzing ile denenir. `unsafe` kod yalnızca derlenmiş koda girilen yerdedir. Kaynak dosyalar yalnızca sizin verdiğiniz klasörlerin altından okunur.

## Deneyin

1. Windows ya da Linux arşivini [son sürümden](https://github.com/ayberkaarda/hindsight/releases/latest) indirip açın. Programlar imzalı değil, bu yüzden Windows uyarı gösterebilir. Linux sürümü glibc 2.39 ya da yenisini ister (Ubuntu 24.04).
2. Klasörün içinde, çöken örneği kaydedin ve kaydı açın. Linux'ta `./hindsight` yazın.

```sh
hindsight record example/ledger.wasm
hindsight serve ledger.hsr --source example
```

3. Yazdırılan adresi tarayıcıda açıp çöküşe gidin. `account->next` artık bir adres değil. *Değişkenler* altında `account` satırını açın ve `next` değerini kimin yazdığını sorun. Yanıt 19. satırdır: etiketi, boyutuna bakmadan kopyalıyor.

Aynısı komut satırında:

```console
$ hindsight state ledger.hsr --variables
#0   largest_gap  ledger.c:38  0x502  s8 = i64.load [s8 + 16]
       account: struct account * = 0x11080 -> {label: "travel expen", next: 0x21736573 -> <outside of the memory>, ...
$ hindsight find ledger.hsr --variable "account->next"
tick 1082
set_label  ledger.c:19  0x5bf  i32.store8 [s6 + 0], s5
```

## Kendi programınız

Programlar WASI preview 1 için, hata ayıklama bilgisiyle derlenmiş WebAssembly dosyalarıdır: Rust için `cargo build --target wasm32-wasip1`, C için [WASI SDK](https://github.com/WebAssembly/wasi-sdk) içindeki `clang --target=wasm32-wasip1 -g`.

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

## Nasıl çalışıyor

Program çalışırken Hindsight dosya içeriği ve saat gibi dışarıdan geleni yazar, arada bir de değişen bellek sayfalarının anlık görüntüsünü alır. Aradaki her şey komutlardan çıkar. Bir ana gitmek için ondan önceki görüntüyü yükler ve ileri doğru çalıştırır. Son yazmayı bulmak için bölümleri sondan başa yeniden oynatıp her yazmayı izler, o sayfaya dokunmayan bölümleri atlar.

Belgeler İngilizcedir:

- İç yapı: [yorumlayıcı](docs/internals/interpreter.md), [derleyici](docs/internals/compiler.md), [zamanda gezinme](docs/internals/time-travel.md), [kaynak düzeyi](docs/internals/source-level.md), [arayüz ve editör](docs/internals/interface.md), [kayıt dosyası](docs/format/hsr.md)
- Kararlar: [seçenekleriyle](docs/adr), [küçük olanlar](docs/DECISIONS.md)
- Raporlar: [ölçümler](docs/benchmarks.md), [resmi test takımı](docs/testsuite.md), [sürümler](docs/versions.md)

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

## Sınırlar

- SIMD dışında WebAssembly 2.0. İş parçacığı, çöp toplama, istisna, 64 bit bellek ve bileşen modeli yok.
- Soketler dışında WASI preview 1. Tek program; JavaScript ortamı yok.
- x86-64 üzerinde Windows ve Linux.
- Çok miktarda rastgele veri taşıyan programların dosyası büyür: durmadan rastgele sayı sıralamak bir dakikada 3,7 GB yazdı.
- Ayrı dosyadaki hata ayıklama bilgisi okunmaz. C++ denenmedi.
- Yeni bir sürüm eskisinin kayıtlarını reddedebilir, çünkü motordaki bir değişiklik komut sayısını değiştirir.
- Denenmeyenler: ekran okuyucular (otomatik erişilebilirlik denetimi var), Chromium dışındaki tarayıcılar, gerçek bir telefon.

## Derleme

Rust (sürümü `rust-toolchain.toml` seçer), Node.js 26.15.1, pnpm 12.30.1, [just](https://just.systems) ve cargo-deny 0.22.3 gerekir.

```sh
just setup
just check                         # CI'ın çalıştırdığı her şey
cargo build --release -p hs-cli    # target/release/hindsight
just package                       # arşiv ve eklenti
node scripts/demo.mjs              # filmdeki kayıt
```

## Benzer çalışmalar

- [rr](https://rr-project.org/), yerel Linux programlarında kaydedip yeniden oynatmayı gdb ile geriye doğru çalıştırmayla birlikte kullanışlı hale getirdi.
- [Wasmtime](https://github.com/bytecodealliance/wasmtime/blob/release-52.0.0/RELEASES.md) programları bugün lldb ile ayıklar. 52.0.0 sürüm notlarına göre (Aralık 2026) kaydetme ve yeniden oynatma desteği gelmeye başladı ama henüz tamamlanmadı.
- [Timecraft](https://github.com/dispatchrun/timecraft), WebAssembly'yi Wazero üzerinde kaydedip yeniden oynatıyordu. Şubat 2024'te arşivlendi.
- [Wasm-R3](https://github.com/sola-st/wasm-r3), web sayfalarındaki WebAssembly'yi kaydeder ve kayıtları karşılaştırma programlarına dönüştürür.

## Lisans

[Apache-2.0](LICENSE). Arşivlerde başkalarına ait yazılımların listesi vardır.
