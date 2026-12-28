# wlshare

[English](README.md) | [简体中文](README.zh-CN.md) | 繁體中文

> **不保證向後相容。** 任何版本都可能變更或移除某個設定項目、某個私有 RFB 擴充的傳輸格式或某項功能，且不再讀取舊的寫法。升級時請對照 [`wlshare.example.toml`](wlshare.example.toml) 檢查你的設定；如果 `wlshare --version` 列出的協定版本有變化，請同時升級 zDesk 閘道。

一個針對以 wlroots 為基礎的 Wayland 合成器的 VNC 伺服器，為 [zDesk](https://github.com/andrewtheguy/zdesk/blob/main/README.zh-TW.md) 閘道而打造。它透過 wlr-screencopy 擷取一個輸出，以 RFB 3.8 的 Raw 或 ZRLE 提供；或者，對於提出要求的用戶端（zDesk 就為它的瀏覽器這樣要求），以一路畫質和影格速率隨連線變化的 H.264 串流提供；或者以 4:4:4 提供這路串流，保留文字的色彩：分成三個平面的 H.264，主機有硬體 H.264 編碼器時由它編碼，沒有時以 libx264 編碼（alpha）；在連線頻寬充裕時，則以無損的 WebP 圖塊提供，並為每個移動區域提供一路視訊串流；兩者都是由主機硬體或 libx264 編碼的 H.264；或者在區域網路中，以無損圖塊提供，無論靜止還是移動：靜止的部分以 planar 編碼，移動的部分以中位數預測器編碼，不使用 H.264 串流，就像 Windows 主機在其 Lossless 原則下繪製的那樣（實驗性）。它透過虛擬鍵盤和虛擬指標協定注入輸入，透過 wlr-data-control 共用剪貼簿，把桌面來自 PipeWire 的聲音經由同一個連線傳輸；它還會告訴用戶端影格緩衝區是以什麼像素密度繪製的，而這是標準 RFB 做不到的，因此 `scale 2` 的輸出會以 2x 清晰顯示；在合成器提供 wlr-output-management 時，無頭輸出會把用戶端自己的密度當作縮放比例，顯示器則維持其設定的縮放比例。有多個顯示器的桌面會把清單傳給用戶端，由用戶端選擇共用哪一個；該用戶端的第二個連線會在旁邊顯示另一個輸出，從而同時看到兩個。合成器的指標不包含在擷取的影格中，因此 wlshare 自行擷取游標圖像（即指標下方的應用程式所選擇的任何形狀，依輸出的像素密度），並透過 RFB 的 Cursor 虛擬編碼（pseudo-encoding）傳送；對於列出 Cursor With Alpha 的用戶端，還會附帶 Alpha 透明度。用戶端移動游標時不必等待影格緩衝區更新。

在[它的頁面](https://zdesk.dev/zh-TW/wlshare#demo)上觀看實際效果，並依照
[設定 wlshare](https://zdesk.dev/zh-TW/guides/wlshare) 進行設定。

wlshare 在 sway 上能做的最多，這源自 sway 的設計：它接受的每個指令都能在執行時透過它的 IPC socket 傳送，因此主流 Wayland 協定沒有簡便方法做到的功能（例如用戶端的虛擬顯示器所需的無頭輸出）只需要 wlshare 內建一個小小的 IPC 用戶端即可。[`docs/sway.md`](docs/sway.md)（英文）說明了 wlshare 用 sway 做什麼，並提供為它設定好的 sway 工作階段範例。

在這組協定範圍內，它與特定合成器無關：任何提供所需協定、以 wlroots 為基礎的合成器都是同一類對等端。需要 `wlr-screencopy` 版本 2 或更新、具備輸出擷取來源的 `ext-image-copy-capture`（游標圖像來自它）、`xdg-output` 版本 3（它說明每個輸出在版面配置中的位置，指標就依此定位），以及 `wl_output` 版本 4（它提供每個輸出的名稱：沒有名稱的輸出無法共用）。調整輸出尺寸和縮放還需要 `wlr-output-management`；合成器提供虛擬鍵盤、虛擬指標和 `wlr-data-control` 協定時，輸入和剪貼簿會使用它們。在無頭輸出上讓游標保持獨立並擷取它，需要 wlroots 0.19 或更新版本。

在影格緩衝區層面，任何宣告了標準 Cursor 虛擬編碼並能繪製 Raw 矩形的 RFB 3.8 用戶端都可以連線。用戶端列出 ZRLE 時會使用它，除非用戶端還要求了 wlshare 私有的視訊串流或它的圖塊。設定了登入時，還需要 RSA-AES。之所以要求支援游標，是因為 wlshare 從不把指標畫進影格緩衝區的像素。密度和輸出擴充由用戶端要求，否則保持靜默；在設定了 `subtype = "wlshare"` 的 `vnc` 目標上，zDesk 會要求這兩者以及視訊串流（選擇器中選了 *Video 4:4:4 (alpha)* 時要求 4:4:4 的視訊串流，選了 *Settles to lossless* 或 *Fully lossless (experimental)* 時則要求圖塊），在未設定的目標上則以任何 VNC 伺服器的方式讀取 wlshare。音訊是一個私有擴充，zDesk 在這類目標上以聲音啟動的工作階段中會要求它：在用戶端收聽期間，wlshare 自己的輸出裝置（sink）是預設裝置，因此所有跟隨預設裝置的串流都在那裡播放，而不是在主機的喇叭上；該裝置的監聽來源會編碼為無損 FLAC 傳送，或在用戶端改為要求 Opus 時，以用戶端指定的位元率編碼為 Opus 傳送。固定到主機某個輸出裝置的應用程式會留在那裡，在主機上播放。沒有列出該擴充的用戶端聽不到任何聲音。
聲音、攝影機和麥克風一律開啟，不需要任何設定來開啟：套件相依於它們所經由的 PipeWire、WirePlumber 和 pipewire-pulse。列出攝影機擴充的用戶端（zDesk 在勾選了選擇器中 Camera 後啟動的工作階段中會這樣做）可以把它的攝影機借給桌面：它傳送的 H.264 由系統的 libavcodec 解碼到一個 PipeWire 視訊來源 "wlshare remote camera" 中，透過 PipeWire 存取攝影機的應用程式都可以開啟它，並且只有在有應用程式開啟它時才會向用戶端要求影格。瀏覽器透過 `xdg-desktop-portal` 的 Camera 介面成為這樣的應用程式，而 portal 只有在有實作了 Access 的後端（例如 `xdg-desktop-portal-gtk`）時才提供該介面——只有 `xdg-desktop-portal-wlr` 不行。套件建議安裝（Recommends）這兩者，因此安裝了建議套件的系統就有該介面。Chrome 還需要啟用 `chrome://flags/#enable-webrtc-pipewire-camera`；沒有這個旗標或 portal 時，它只查看 `/dev/video*`，列不出任何攝影機。列出麥克風擴充的用戶端可以用同樣的方式把它的麥克風借給桌面：一個 PipeWire 音訊來源 "wlshare remote microphone"，在有應用程式從它錄音時，由用戶端傳送的 16 位元 PCM 提供資料。
桌面同一時間只有一個用戶端：完成交握的連線會從目前持有者手中接管桌面，與 Windows 遠端桌面的做法一樣，RFB 的 shared 旗標不起任何作用。它的運作方式以及刻意不做的內容，請見 [`docs/architecture.md`](docs/architecture.md)（英文）。

## 適用於 Debian trixie 的 Sway、labwc 和 wlroots

Trixie 內建的 Sway 1.10 和 labwc 0.8.3 以 wlroots 0.18 為基礎，其無頭後端會把游標畫進擷取畫面。GitHub Pages 提供一個經過簽署的 APT 套件庫，其中有針對 trixie 本身的函式庫重新建置的 Sway 1.11、labwc 0.9.7 和 wlroots 0.19。wlshare 本身不在其中。

```sh
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSL -o /etc/apt/keyrings/wlshare.gpg https://andrewtheguy.github.io/wlshare/wlshare.gpg
sudo tee /etc/apt/sources.list.d/wlshare.sources <<'EOF'
Types: deb
URIs: https://andrewtheguy.github.io/wlshare
Suites: trixie
Components: main
Signed-By: /etc/apt/keyrings/wlshare.gpg
EOF
sudo apt update && sudo apt install sway  # 或 labwc
```

這些套件是 Debian 自己的原始碼套件，由 `packaging/apt/sources.env` 中 snapshot.debian.org 上的 `.dsc` 固定版本，`packaging/apt/patches/<source>/` 中的修補檔系列在 Debian 的修補檔之後套用。wlroots 維持在 0.19，這是 trixie 的 libdrm 和 wayland-protocols 能建置的最新系列；labwc 維持在 0.9，這是它以 wlroots 0.19 建置的最後一個系列。它們的版本號為 `<upstream>+<YYYYMMDD>-<N>~trixie`，高於 trixie 的套件以及 Debian 對同一版本的建置。`scripts/build-sway-debs.sh` 在 Docker 中把它們建置到 `dist/sway/<arch>/`。

**Release Sway packages** 工作流程建置兩種架構，並將它們發行為預先發行版本 `sway-<YYYYMMDD>-<N>`，它只用來存放套件。**Publish APT repository** 在其之後執行：它為最近的三個 `sway-*` 發行版本建立索引，用 `packaging/apt/pubkey.asc` 中的金鑰簽署索引，在 trixie 容器中從結果安裝 Sway 和 labwc，並把它部署為整個 Pages 網站。它需要以 `GPG_PRIVATE_KEY` secret 提供私密金鑰。這把金鑰與 podman-package 的套件庫使用的是同一把，其私密金鑰部分保存在被 gitignore 的 `keys/` 中。要在本機執行組裝流程，請先匯入這把金鑰：

```sh
gpg --import keys/apt-signing-key.private.asc
./scripts/apt-repo-build.sh dist/sway site https://andrewtheguy.github.io/wlshare
./scripts/apt-repo-smoke.sh site
```

## Ubuntu 26.04

Ubuntu 26.04（resolute）內建以 wlroots 0.19.2 為基礎的 Sway 1.11 和 labwc 0.9.3，wlshare 可以直接在其上執行，因此 APT 套件庫沒有為它提供套件組。

wlshare 的指標不綁定任何輸出，而是對整個版面配置定位，因此合成器重新載入設定（`swaymsg reload`、`labwc --reconfigure`）雖然會解除每個指標與其輸出的綁定，對它卻沒有任何影響，在 trixie 和 Ubuntu 26.04 上都一樣（[`docs/architecture.md`](docs/architecture.md)（英文）中的 “Input and clipboard”）。

## 執行

wlshare 在它擷取的 Wayland 工作階段中執行，以擁有該工作階段的使用者身分：

```sh
WAYLAND_DISPLAY=wayland-1 wlshare --config ~/.config/wlshare/config.toml
```

或者作為套件安裝的 systemd 使用者單元，在圖形工作階段的環境中包含 `WAYLAND_DISPLAY` 之後隨之啟動：

```sh
systemctl --user enable --now wlshare.service
```

設定是一個 TOML 檔案，預設為 `$XDG_CONFIG_HOME/wlshare/config.toml`。空檔案使用預設值，[`wlshare.example.toml`](wlshare.example.toml) 列出了所有設定。

誰可以連線由一項設定決定，有三種選擇。什麼都不設定：任何能連到連接埠的人都能進入，工作階段以明文傳輸，因此 `listen` 應維持在 loopback 位址上，或位於 VPN 或 SSH 通道之後。`[pam]`：RSA-AES，即 TigerVNC 和 zDesk 都支援的 RealVNC 安全性類型。用戶端傳送執行 wlshare 的帳號的使用者名稱和密碼，PAM 在服務名稱 `wlshare` 下檢查它們（套件會安裝 `/etc/pam.d/wlshare`），金鑰交換之後的所有內容都經過加密。不接受其他帳號，因為連接埠背後的桌面屬於這一位使用者。`[password]`：同樣的 RSA-AES，但只要求一組密碼，與設定檔中的 Argon2 雜湊比對，適用於不應以任何系統帳號的密碼作為入口的主機。用以下指令印出雜湊：

```sh
wlshare hash-password
```

並把它貼到該表格中；密碼本身從不寫下來。

三種方式都刻意不提供傳統的 VncAuth：它不識別任何人，把密碼截斷為八個字元，只證明知道某台機器的秘密，而且工作階段以明文傳輸。伺服器的 RSA 金鑰在第一次啟動時產生到 `rsa_key_file`，並記錄其指紋，以便與用戶端顯示的指紋比對。在 `[pam]` 下，由於 PAM 驗證的密碼就是帳號的密碼，PAM 堆疊可以把它傳遞下去：在其中加一行 `pam_exec ... expose_authtok`，就是無頭工作階段在 VNC 登入時解鎖其金鑰圈的方式。

`state_socket` 指定一個 Unix 通訊端，常駐程式在其上告知是否有用戶端在桌面上；`wlshare watch --held COMMAND --free COMMAND` 在一個獨立的處理程序中跟隨它，這樣 sway 工作階段就可以在桌面被別處觀看時，把視窗移到用戶端看到的無頭輸出上並關閉顯示器，之後再恢復原狀；常駐程式在有用戶端在桌面上時被終止也一樣，監看程式會將其視為桌面已被離開。無頭輸出本身在無人觀看時可以關閉：`output` 指定的是偏好而不是要求，`output_wait_secs` 讓接管桌面的用戶端在監看程式啟用該輸出期間等待它。範例設定列出了兩行 `swaymsg`，每一行何時執行請見 [`docs/architecture.md`](docs/architecture.md#the-state-socket)（英文）。

用戶端可以要求它想要的虛擬顯示器數量，就像 RDP 用戶端向 Windows 主機要求顯示器、Mac 的檢視器要求虛擬顯示器一樣：一個或兩個。在 sway 上，常駐程式透過 sway 的 IPC（在 `SWAYSOCK` 中找到）建立和拔除無頭輸出，直到數量相符，不需要任何設定：以一個無頭輸出啟動的工作階段，在 zDesk 閘道的目標要求兩個（`virtual_displays = 2`）時會得到第二個。在其他任何合成器上，輸出就是合成器已有的那些，清單也會如實說明（[`docs/architecture.md`](docs/architecture.md#virtual-displays)，英文）。

自訂鍵盤配置（用於工作階段中唯一的鍵盤必須承載的輔助鍵重新對應）放在 `[xkb]` 下，並在單元的環境中用 `XKB_CONFIG_EXTRA_PATH` 指定存放它的目錄。每個按鍵必須保留其 keysym：伺服器透過它上傳的同一份鍵盤對應表來解析用戶端的 keysym。這個配置不必與用戶端的相同：zDesk 送出的是瀏覽器本身配置所輸入的字元，設定的配置中沒有按鍵的字元，由伺服器繫結到一個閒置按鍵上輸入。

作為實驗性功能，wlshare 可以透過一條非常快的有線連線把編碼工作委派給另一台機器：最主要的情況是虛擬機器把編碼委派給其宿主機，宿主機具備虛擬機器所缺少的 GPU 或處理器，畫面只經過同一台機器內部的橋接器；其次是區域網路上一台有線連接的機器：Gigabit 或更快的區域網路，wlshare 在傳送前壓縮畫面（`compress`，預設開啟，無損，實測的視訊樣本在 1920×1080 時位元組數約為原本的一半，在 3840×2160 時不到五分之二）。那台機器執行編碼代理程式 `wlshare-enc-agent`，它是一個獨立的套件，以與 wlshare 相同的編碼器、依同一個 `video_encoder` 設定，編碼 wlshare 原本要編碼的每一幅畫面——H.264，以及分成三個平面的 H.264 4:4:4：有硬體編碼器時以硬體編碼，否則以 libx264。搭載 Apple 晶片、macOS 15 或更新版本的 Mac 也能執行它，為其上的 Linux 虛擬機器編碼，只透過網路傳送畫面，硬體編碼器是 VideoToolbox 的；它也可以改為把 4:4:4 的視訊編碼為一路 HEVC 串流，傳給能接受它的用戶端，三個平面是備援方案（何時如此請見 [On a Mac](docs/enc-agent.md#on-a-mac)，英文）。啟用代理程式時所有畫面都在代理程式上編碼，未啟用時一幅也不交給它。它不適用於 Wi-Fi 或跨據點的連線：畫面傳送時未加密，壓縮前每幅畫面有數 MB。兩端的設定方式請見 [`docs/enc-agent.md`](docs/enc-agent.md)（英文），其中有虛擬機器與宿主機從頭到尾的完整步驟。

## 建置

工作區有四個 crate：常駐程式 `wlshare`，它所使用的 RFB 協定就在其中；`wlshare-proto`，即 wlshare 私有擴充的位元組，zDesk 閘道也相依於它，依它的 `proto-v<N>` 標籤固定版本，即帶來該協定版本的那次發行所加上的標籤；`wlshare-core`，視訊的各個編碼器（在 Linux 上透過 libva、在 Mac 上透過 VideoToolbox 的硬體 H.264，以及 libx264），常駐程式與最後一個 crate 共用它；以及 `wlshare-enc-agent`，實驗性的編碼代理程式，一個獨立的執行檔，另一台機器上的常駐程式把編碼工作委派給它（見 [`docs/enc-agent.md`](docs/enc-agent.md)，英文），只需要 libva 和 libx264，在 Mac 上只需要來自 Homebrew 的 libx264。第二個 crate 不使用任何作業系統 API，可在任何平台上建置和測試。常駐程式需要 libxkbcommon、libpam、libpipewire、libavcodec、libx264 和 libva（Wayland 協定以 Rust 實作，不需要 libwayland），並且只能在以 wlroots 為基礎的 Wayland 合成器下執行；它的音訊測試還需要 `ffmpeg`，即把 Opus 封包讀回來的獨立解碼器。FLAC 編碼是 [sound-flac](https://github.com/andrewtheguy/sound-flac)，Opus 編碼是 [sound-opus](https://github.com/andrewtheguy/sound-opus)，兩者都與 zDesk 閘道共用，各自由其發行標籤固定版本。對處理器的要求不超過其目標的基準。常駐程式是儲存庫根目錄下的套件，其餘的 crate 位於 `crates/` 之下。直接執行 `cargo test` 涵蓋全部；在其他平台上，`cargo test -p wlshare-proto` 涵蓋第二個；在 Mac 上，`cargo test -p wlshare-proto -p wlshare-core -p wlshare-enc-agent` 涵蓋代理程式及其所相依的部分，需要 Homebrew 的 `x264` 和 `ffmpeg`，後者把 VideoToolbox 的影格讀回來。常駐程式的 H.264 測試以 libavcodec 解碼：每台機器上都測試 libx264 的影格，具備 VA-API 編碼器的機器上還測試硬體的影格。常駐程式的測試還需要 `libx265-dev` 和 `ffmpeg`，用來測試 4:4:4 的 HEVC；在測試以外，這種編碼只由 Mac 的硬體執行。常駐程式在裝有 `libxkbcommon-dev`、`libpam0g-dev`、`libpipewire-0.3-dev`、`libspa-0.2-dev`、`libavcodec-dev`、`libx264-dev`、`libva-dev`、`libclang-dev` 和 `pkg-config` 的 Linux 主機上用 `cargo build --release` 建置。libclang 不參與連結：PipeWire、FFmpeg 和 x264 的 `-sys` crate 用 bindgen 產生繫結，bindgen 在建置時載入它；libva 的繫結由 `wlshare-core` 自行手寫。

`scripts/capture-frames.sh` 用 docker 或 podman 建置並執行擷取容器（`docker/capture/`）：一個無頭 sway 和以 `--capture-frames` 啟動的常駐程式，在每種尺寸下播放一個指令碼化的桌面，讓交給視訊編碼器的內容（每一個影格的像素和變更區域（damage））以無損方式落在 `dist/captures/` 中；視訊情境以全螢幕播放 `--video` 指定的檔案。`examples/wlcap.rs` 說明一個擷取包含什麼，並能把它播放出來或截取其中一段。`scripts/capture-samples.sh` 把每個擷取截取為 120 個影格，以各自的名稱放入 `dist/capture-samples/`，用於在每個擷取的一部分上測量編碼器。`--capture-frames` 用於手動執行的常駐程式，由 systemd 啟動的常駐程式會拒絕它（[`docs/architecture.md`](docs/architecture.md#capturing-what-the-encoder-is-handed)，英文）。

適用於 Debian trixie 和 Ubuntu 26.04（resolute）的套件，各有 amd64 和 arm64 兩種架構，由 `scripts/build-debs.sh` 在 Docker 中建置，輸出到 `dist/<suite>/<arch>/wlshare-<suite>-<arch>.deb`，旁邊是編碼代理程式的套件 `wlshare-enc-agent-<suite>-<arch>.deb`，它是一個獨立的套件，只相依於 libva 和 libx264，以及為其單元的群組提供的 `systemd-sysusers`；適用於搭載 Apple 晶片之 Mac 的代理程式則在 Mac 上由 `scripts/build-macos-agent.sh` 建置，輸出到 `dist/macos/arm64/wlshare-enc-agent-macos-arm64.tar.gz`。**Release wlshare** 工作流程建置同樣的套件，並將它們發行為 GitHub 發行版本 `v<version>`，版本號為工作區 `Cargo.toml` 中的版本；執行工作流程前請先調升它。套件版本即 crate 的版本，發行版只反映在檔案名稱中：每個套件相依的是它自己那個套件組的函式庫，因此只能安裝在該套件組上。套件相依於 `libwlroots-0.19 (>= 0.19.0)`，即第一個把游標排除在無頭擷取之外的 wlroots，以及 `pipewire`、`wireplumber` 和 `pipewire-pulse`：喇叭、攝影機和麥克風所在的 PipeWire 伺服器，把喇叭設為預設並把串流連接到它的工作階段管理員，以及大多數應用程式透過它播放聲音的 PulseAudio 伺服器。少了它們，桌面的聲音永遠到不了喇叭，用戶端什麼也聽不到。
