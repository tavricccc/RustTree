<p align="center">
  <img src="docs/icon.png" alt="" width="96">
</p>

<h1 align="center">RustTree</h1>

<p align="center"><b>看清楚是什麼塞滿了硬碟，然後清掉它。</b></p>

<p align="center">
  <a href="../../releases/latest">下載</a> ·
  <a href="#可以做什麼">功能</a> ·
  <a href="#常見問題">常見問題</a>
  <br>
  <a href="README.md">English</a> · <strong>繁體中文</strong>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.zh-TW.png">
    <img src="docs/screenshot.zh-TW.png" alt="RustTree 正在顯示一個使用者資料夾：上面是依大小排列的資料夾，下面的方塊圖裡，每個檔案佔多少空間，方塊就有多大" width="820">
  </picture>
</p>

硬碟滿了，Windows 卻不告訴你為什麼。RustTree 幾秒就能掃完，再把所有檔案按大小畫成一張圖。忘了刪的光碟映像檔、4 GB 的舊備份，一眼就看得到。

在開發用的電腦上，一顆有 150 萬個檔案的硬碟，大約 5 秒掃完。

## 開始使用

1. [下載安裝檔](../../releases/latest)並執行。需要 64 位元的 Windows 10 或 11。
2. RustTree 還沒有數位簽章，SmartScreen 可能會跳出警告。點**其他資訊**，再點**仍要執行**。
3. 打開 RustTree，選一顆硬碟，按**掃描**。

只想看某個資料夾？在檔案總管對它按右鍵，選**用 RustTree 分析**。

## 可以做什麼

### 找出佔空間的東西

- **大小一眼看懂。** 方塊越大，檔案越大。影片、壓縮檔、程式和文件用顏色區分。
- **直接走進去。** 在清單選一個資料夾，方塊圖就跟著進去。也可以貼上路徑，直接跳過去。
- **列出最大的檔案，** 不管藏在哪裡。
- **縮小範圍。** 用名稱、大小、類型，或多久沒修改來找。

### 把它們清掉

<p align="center">
  <img src="docs/cleanup.zh-TW.png" alt="「清理」分頁，列出暫存檔、快取和編譯產物，以及各自的大小" width="820">
</p>

- **先從好清的開始。** 「清理」會整理出暫存檔、瀏覽器快取、當機報告，還有寫程式留下的產物。這些不是用不到，就是能重新下載或重新產生。
- **可以反悔。** 刪除前會先問你，而且只會移到資源回收筒。
- **不動 Windows。** 系統需要的項目，在 RustTree 裡刪不掉。

### 照你的習慣

淺色或深色、繁體中文或英文都可以。RustTree 會記得你上次的樣子。

## 資料留在你的電腦

RustTree 不用帳號、沒有廣告、不做追蹤，也完全不連網。檔案名稱不會離開你的電腦。

## 常見問題

**為什麼要系統管理員權限？**
有了權限，RustTree 可以直接讀取硬碟自己的索引，不用一個個打開資料夾，比較快也比較準。不給也能用，右下角會有一個小小的警告符號，之後想切換再點它就好。

**檔案刪了，硬碟怎麼還是滿的？**
檔案還在資源回收筒裡。清空之後，空間才會回來。

**為什麼總和比 Windows 顯示的還大？**
Windows 會讓同一個檔案同時出現在好幾個地方。沒有系統管理員權限時，RustTree 會每個都算一次。

## 自己編譯

需要先安裝 [Rust](https://rustup.rs)。

```sh
cargo run --release -p rusttree-app
```

要製作安裝檔，請先安裝 [NSIS](https://nsis.sourceforge.io)，再用 PowerShell 7 執行 `packaging/build-installer.ps1`。

## 授權

[Apache 2.0](LICENSE)
