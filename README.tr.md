<p align="center"><img src="assets/zeiland.png" width="96" alt=""></p>
<h1 align="center">ZeiLand</h1>
<p align="center">Windows 11 için sakin, camdan bir masaüstü: dock, üst çubuk, ada, arama, denetim merkezi — Rust ile yazılmış tek ve küçük bir program.<br>
<a href="README.md">English</a></p>

<p align="center"><img src="docs/images/desk.jpg" alt="ZeiLand ile masaüstü: üstte adalı üst çubuk, altta dock"></p>

ZeiLand, Windows'un görev çubuğunun, Başlat'ın, Alt+Tab'ın, Win+V, Win+A ve Win+N'nin yerine geçer. Görünümü Apple'ın Liquid Glass tarzındadır: paneller arkalarında gerçekten ne varsa onu büker ve bulanıklaştırır; ekran kartında, ekranının tam hızında çizilir. Hiçbir şey kıpırdamıyorsa hiçbir şey çizilmez.

Seni asla görev çubuksuz bırakmaz. Kapatınca, güncellenince, görev yöneticisinden öldürülünce bile Windows'unki hemen geri gelir. Görev çubuğunun yerini almak ayarlarda bir düğmedir; kapalıyken ZeiLand yalnızca ekranın üstündeki adadır.

## Neler yapar

**Dock** — uygulamaların, imlecin altında büyüyen simgeler ve pencerelerin canlı önizlemesiyle. Sürükleyip sırala, dışarı sürükleyip çıkar, üstüne dosya bırak, orta tuşla yeni pencere aç. İstersen kendini gizler: her zaman ya da pencere gelince. Sonunda indirilenler ve geri dönüşüm kutusu durur.

**Üst çubuk** — öndeki uygulama ve penceresi, öteki programların saat yanındaki simgeleri, hava, klavye dili, ses, ağ, pil, saat.

<img align="right" width="380" src="docs/images/island.png" alt="Açık ada ve çalar">

**Ada** — olup bitene göre biçim değiştiren koyu bir cam damlası: çalan şarkı ve sesle oynayan çubuklar, zamanlayıcı, arama ve süresi, ses düzeyi, bağlanan kulaklık ve pili, biten indirmeler, USB sürücüler, ekran görüntüleri, bildirimler (giriş kodunu kopyalama düğmesiyle), mikrofon ve kamera ışıkları. Üstüne gelince çalar, kısayolların ve bilgisayarın yükü açılır; tekerlek sesi ayarlar. Sesli asistanımız [ZEI](https://github.com/zeigarn)'nin duyduğunu ve söylediğini de gösterir.

**Arama** (Win) — uygulamalar, açık pencereler, dosyalar, Windows ayarları, eylemler, web. Hesap da yapar: `80'in %15'i`, `12 km kaç mil`, `50 dolar kaç tl`; `10 dk` zamanlayıcı başlatır, `yarın 15'te dişçi` takvime girer.

<p align="center"><img width="640" src="docs/images/search.png" alt="Bir cümleyi takvim kaydı olarak anlayan arama"></p>

**Denetim merkezi** (Win+A) — ağlarıyla Wi-Fi, pilleriyle Bluetooth, odak, koyu görünüm, gece ışığı, her ekranın parlaklığı (harici ekranlar dahil), uygulama başına ses, mikrofon, zamanlayıcı, güç.

**Bildirimler ve takvim** (Win+N) — uygulamaya göre yığılmış bildirimler, ay, günün, görevler, önümüzdeki saatlerin ve günlerin havası. Google, Outlook ve iCloud takvimleri iCal adresleriyle okunur.

<p align="center"><img width="600" src="docs/images/centre.png" alt="Bildirimler, hava, ay ve gün"> <img width="260" src="docs/images/control.png" alt="Denetim merkezi"></p>

**Pano** (Win+V) — kopyaladıkların kart kart: metin, renk, bağlantı, resim, dosya. Yazarak ara, Enter yapıştırır, Shift+Enter düz metin olarak yapıştırır. Parola yöneticilerinin gizli işaretledikleri hiç tutulmaz.

<p align="center"><img src="docs/images/clipboard.png" alt="Pano rafı"></p>

**Ayrıca** — canlı pencerelerle Alt+Tab, büyük saatli her zaman açık ekran, kablosuz fare, klavye ve kulaklıkların pili, işlemci sıcaklığı, en çok kaynak kullanan uygulamalar, açık ve koyu görünüm, Türkçe ve İngilizce.

<p align="center"><img width="640" src="docs/images/settings.png" alt="Açık görünümde ayarlar"></p>

## Kurulum

[Sürümler](https://github.com/zeigarn/ZeiLand/releases) sayfasından `ZEIGARN-Setup-….exe` dosyasını indir. Kurulum dosyası kod imzalı değildir: Windows "Windows kişisel bilgisayarınızı korudu" derse **Ek bilgi → Yine de çalıştır**'ı seç. Güncellemeler uygun bir anda kendiliğinden kurulur; bu kapatılabilir.

Windows 11 için yapıldı ve onda denendi. Eski sürümlerde açılır ama bazı parçaları çalışmaz.

## Bilmen iyi olur

- **Sana dair hiçbir şey bilgisayardan çıkmaz.** ZeiLand yeni sürüm için GitHub'a bakar. Bunun dışında yalnızca sen istersen: seçtiğin şehrin havası ([Open-Meteo](https://open-meteo.com)), adresini girdiğin takvimler ve aramaya para tutarı yazdığında günün kurları.
- **Her şey** `%LOCALAPPDATA%\ZeiLand` klasöründedir: ayarlar, görevler ve kayıtlar, pano geçmişi.
- **Tam ekran oyunda** ZeiLand yoktur: pencere yok, klavye dinleyicisi yok, bütün tuşlar oyunun.
- **İşlemci sıcaklığı** yönetici yetkisi ve [PawnIO](https://pawnio.eu) sürücüsü ister; kurulum bunu önerir. Geri kalan her şey ikisi olmadan da çalışır.
- **Kablosuz aygıtlar:** Logitech, Corsair ve SONiX alıcıları dışındakileri [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) okur; ayrı bir programdır, birlikte gelir.

## Derleme

[Rust](https://rustup.rs) ve bir bağlayıcı gerekir: ya Visual Studio'nun C++ araçları ya da `x86_64-pc-windows-gnullvm` hedefiyle [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw).

```
cargo build --release -p zeiland
cargo test --workspace
```

`ZeiLand.exe --try` normal masaüstünün yanında çalışır ve hiçbir şeyi değiştirmez: görev çubuğuna ve tuşlara dokunmaz, ayarların kendi kopyasını kullanır. `--do="w 900; o centre; w 800; s 1700 0 860 900 out.png"` kimsenin görmediği bir sahnede bir senaryo oynatır ve resim çeker; bu sayfadaki bütün resimler böyle çekildi.

`installer\build.ps1` kurulum dosyasını yapar ([Inno Setup 6](https://jrsoftware.org/isinfo.php) gerekir), `installer\release.ps1` yayımlar.

| Parça | İçinde ne var |
|---|---|
| `app` | programın kendisi: pencereler, görünümler, aralarındaki konuşma |
| `gfx` | çizim: Direct3D 11, Direct2D, DirectWrite, DirectComposition, cam |
| `shell` | görev çubuğu, bildirim alanı, tuşlar, pencereler, uygulamalar, önizlemeler |
| `audio`, `devices`, `machine`, `content` | ses ve çalarlar · Wi-Fi, Bluetooth, parlaklık, alıcılar · güç, yük, güncelleme · pano, dosyalar, bildirimler |
| `brain` | yazılanı anlama: hesap, tarih, takvim, hava |
| `core` | geometri, yaylar, ayarlar |

## Lisans

[MIT](LICENSE). Kullandığı parçalar [THIRD-PARTY-NOTICES](installer/THIRD-PARTY-NOTICES.txt) dosyasında.
