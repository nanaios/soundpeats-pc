# SOUNDPEATS Unofficial App

SOUNDPEATS のイヤホンを Windows から操作する、**非公式**のアプリです（Rust / egui）。

> SOUNDPEATS とは関係のない個人の作品です。SOUNDPEATS 公式 Android アプリの通信を解析して作りました。動作は保証できません。使うときは自己責任でお願いします。

## 対応機種

SOUNDPEATS の名前でペアリングされているイヤホンに接続します。接続すると、SOUNDPEATS のイヤホンが持ちうる機能をすべて問い合わせ、答えが返ってきた機能だけを画面に出します。一覧に無い機種も同じように扱うので、新しい機種もそのまま使える見込みです。

| 確認の程度 | 機種 |
|---|---|
| 作者が実機で確認 | Air6 Pro（ファームウェア v0.2.5、S27） |
| 公開されている実機の応答を再現した模擬イヤホンで確認 | H3、C30、POP Clip2、Clip1、T3 Pro、Capsule3 Pro |
| 未確認 | そのほかの機種 |

動かない機種やおかしな表示があったら、「情報」ページの「診断情報」をコピーして [Issue](https://github.com/nanaios/soundpeats-pc/issues) に貼ってください。イヤホンの応答の一覧で、Bluetooth アドレスや、イヤホンが覚えているほかの機器の名前は入りません。

## できること

機種によって違います。

- バッテリー残量（左右・ケース）とファームウェアの表示
- ノイズキャンセリング / 外音取り込みの切り替えと、それぞれのシーン
- ゲームモード、Dolby Audio、空間オーディオ、ムービーモード、パノラマサウンド、ダイナミック EQ、ダイナミックバス、自動音量調整、プライバシーモード
- 音量の上限と左右のバランス
- イコライザー（Qualcomm のチップを使う機種）
- タッチ操作の割り当てと、タッチ操作の無効化
- マルチポイント、LDAC、LE Audio
- 装着検出、落下検知、ライト、自動電源オフ
- 通知音の音量と言語
- イヤホンを探す（左右を鳴らす）、フィット感検出、排水
- 複数のイヤホンをペアリングしているときの切り替え

## 各機能について

- **マルチポイントと LDAC**: 切り替えるとイヤホンが再起動し、アプリは自動で接続し直します。Air6 Pro、H3、Air5 Pro+ では常にどちらか一方だけが有効です。LDAC の使用中は使えなくなる機能があります（ゲームモードなど。機種によって違います）。Windows は標準では LDAC に対応していないので、LDAC は対応する Android スマートフォンなどで使う設定です
- **LE Audio**: 設定を送る処理だけを実装していて、実機での動作は確かめていません。LE Audio に対応する機種でだけ表示します
- **イコライザー**: イヤホン本体にある Qualcomm 標準のもので、公式アプリのイコライザーとは別の仕組みです。イヤホンはプリセットの名前を持っていないので、番号で表示します。公式アプリのイコライザーは、設定をイヤホンから読み戻せないため扱っていません
- **音量の上限、左右のバランス、自動電源オフ**: Air6 Pro の実機で、設定を変えて読み戻せるところまで確かめています
- **シーン名**: ノイズキャンセリングは公式アプリの表示、外音取り込みは同じメーカーの別機種の設定に合わせています
- **音声ガイドの言語**: 動作を確かめた Air6 Pro でだけ、日本語と English から選べます。ほかの機種では、言語を変えたあとにイヤホンが再起動を繰り返すようになったという報告があるので、表示しません

## 動作環境

- Windows 11（Windows 10 では試していません）
- Bluetooth でイヤホンをペアリング済みであること
- 接続方式は機種に合わせて選びます。Qualcomm のチップを使う機種は Bluetooth LE、ほかの機種は Bluetooth Classic で接続し、つながらなければもう一方を試します。「接続」ページで固定することもできます。Capsule3 Pro と Pro+ は QCY の方式（Bluetooth LE）で接続します

## インストール

[Releases](https://github.com/nanaios/soundpeats-pc/releases) から `soundpeats-pc-setup-<バージョン>.exe` をダウンロードして実行します。

- 自分のユーザーだけに入ります（`%LOCALAPPDATA%\Programs\soundpeats-pc`）。管理者権限は要りません
- コード署名をしていないので、「Windows によって PC が保護されました」と表示されます。「詳細情報」→「実行」で進めてください
- アンインストールは「設定」→「アプリ」→「インストールされているアプリ」から行います

## トレイへの常駐

ウィンドウを閉じてもアプリは終了せず、通知領域（トレイ）にアイコンを残して、イヤホンにつないだまま動き続けます。

- アイコンを左クリックするとウィンドウが開きます。右クリックすると Windows 11 風のメニューが開き、イヤホンの残量を見たり、ノイズキャンセリング・外音取り込み・オフを切り替えたり、「開く」「終了」を選んだりできます
- アイコンにマウスを乗せると、イヤホンの名前とバッテリー残量が出ます
- 動いている間にもう一度起動すると、2 つ目は起動せず、動いているほうのウィンドウが開きます
- 「情報」ページの「閉じてもトレイに常駐」をオフにすると、ウィンドウを閉じたときに終了します。この設定は `%APPDATA%\soundpeats-pc\settings.ini` に保存し、アンインストールで消えます
- Windows の起動時に自動で起動することはしません

## 更新

アプリは起動時に新しいバージョンがないか確認します（GitHub の Releases を見るだけで、ほかの情報は送りません）。新しいバージョンがあると上に表示が出るので、「更新する」を押してください。インストーラーをダウンロードし、公開されている SHA-256 と一致するか確かめてから実行します。更新が終わるとアプリは自動で起動し直します。「情報」ページの「更新を確認」でも確認できます。

## ビルド

最新の stable の Rust でビルドしてください（1.99 で確認）。exe にアイコンを埋め込むため、GNU ツールチェーンでは `windres`（MinGW）、MSVC ツールチェーンでは Windows SDK の `rc.exe` が必要です。

```powershell
cargo build --release
```

- `target\release\soundpeats-pc.exe`: GUI アプリ
- `target\release\peats-cli.exe`: 試験用のコマンドラインツール（`peats-cli devices` でペアリング済みのイヤホンを一覧、`peats-cli status` で状態の読み取り、`peats-cli probe` で診断情報の表示、`peats-cli update-check` で最新リリースの確認。`--sim C30` のように付けると模擬イヤホンを使う）

アプリ名は `Cargo.toml` の `display-name` で決まり、ウィンドウ、exe の情報、インストーラー、ショートカットがすべてこれを使います。リポジトリ、exe、インストール先のフォルダーの名前は `soundpeats-pc` です。

アイコン（`assets\app.ico`）はコードで描いたものです（`src\gui\app_icon.rs`）。描き方を変えたら `$env:SOUNDPEATS_WRITE_ICON=1; cargo test app_ico` で作り直します。

## 構成

| 場所 | 内容 |
|---|---|
| `src\feature.rs` | イヤホンが持ちうる機能の一覧 |
| `src\model.rs` | 機種の一覧と、機種ごとの例外 |
| `src\driver\` | 通信方式ごとのドライバー（SOUNDPEATS の方式と、QCY の方式） |
| `src\proto\` | 通信の中身（フレーム、コマンド番号、値の読み方） |
| `src\transport.rs`、`src\sim.rs` | Windows の Bluetooth と、模擬イヤホン |
| `src\controller.rs` | Bluetooth 用のスレッド。画面とはコマンドとイベントでやり取りする |
| `src\gui\` | 画面 |
| `src\gui\resident.rs`、`tray.rs`、`tray_menu.rs`、`instance.rs` | トレイへの常駐、トレイのアイコン、その右クリックのメニュー、2 つ目を起動させない仕組み |

機種を追加するには:

1. `peats-cli probe`（または「診断情報」）で、ファームウェアのコードと応答を調べる
2. `src\model.rs` の `MODELS` で、チップの欄にコードと名前を足す。その機種だけの例外があれば、同じファイルの関数に書く
3. `src\sim.rs` に応答を足す。`cargo test` が、その機種の画面と設定の変更をイヤホンなしで確かめる

機能を追加するには、`src\feature.rs` に項目を足し、`src\proto\mod.rs` の表にコマンド番号を書き、画面に並べます。通信方式が違うイヤホンには、`src\driver\` に `Driver` を実装します。

## リリース

[Inno Setup 6](https://jrsoftware.org/isinfo.php) と [GitHub CLI](https://cli.github.com/) が必要です。`Cargo.toml` のバージョンを上げてコミット・push してから:

```powershell
pwsh scripts\release.ps1            # インストーラーを作るだけ（target\installer\）
pwsh scripts\release.ps1 -Publish   # タグ v<バージョン> を付けて GitHub のリリースを作る
```

リリースにはインストーラーと、その SHA-256（`.sha256`）を載せます。アプリの更新機能はこの2つを使います。

## 開発用の環境変数

| 変数 | 内容 |
|---|---|
| `SOUNDPEATS_DEMO=1` | イヤホンの代わりに模擬イヤホンを使う。`1` は Air6 Pro。機種名（`C30` など）と場面（`disconnected`、`busy`、`confirm`、`update`）をコンマ区切りで指定できる |
| `SOUNDPEATS_UPDATE_URL=<URL>` | 更新の確認先を GitHub API の代わりにする（試験用。デバッグ版でも起動時に確認する） |
| `SOUNDPEATS_THEME=light` / `dark` | Windows の設定に関係なく、ライト / ダークで表示する |
| `SOUNDPEATS_PAGE=about` など | 起動時に開くページ |
| `SOUNDPEATS_SCREENSHOT=out.png` | 読み込みが終わったらウィンドウを PNG に保存して終了する |
| `SOUNDPEATS_TRAY_MENU=<x>,<y>` | 起動の 1.5 秒後に、トレイのメニューを画面のその位置（画素）に開く。アイコンを右クリックせずに見るため |
| `SOUNDPEATS_SETTINGS=<ファイル>` | アプリの設定（常駐するか）を読み書きするファイル。デバッグ版の既定は `%APPDATA%\soundpeats-pc\settings-dev.ini` |
| `PEATS_TRACE=1` | 送受信したバイト列を表示する |

デバッグ版（`cargo run`）は、インストールしたものとは別に 1 つだけ動きます。閉じてもトレイに残るので、作り直す前にトレイの「終了」か `cargo run -- --quit` で終わらせてください（動いたままだと exe を上書きできません）。`SOUNDPEATS_SCREENSHOT` を付けたときは、トレイも出さず、ほかと並んで動きます。

## 参考にした資料

ほかの機種の応答やコマンドの意味は、次のプロジェクトが公開している情報でも確かめました。コードは使っていません。

[PairFree](https://github.com/Omega-Destroyer/PairFree)、[OpenPeats](https://github.com/Wasabules/OpenPeats)、[soundpeats-linux](https://github.com/realazizk/soundpeats-linux)、[MeuC30-iOS](https://github.com/G-Motta/MeuC30-iOS)、[Soundpeats-C30-Driver](https://github.com/AhmedSahbaoui69/Soundpeats-C30-Driver)、[cliptune](https://github.com/9600bits/cliptune)、[air5-control](https://github.com/ardacob/air5-control)、[peatsprobe](https://github.com/AazanM/peatsprobe)、[SoundpeatsANC](https://github.com/afkybnds/SoundpeatsANC)

## ライセンス

[MIT](LICENSE)

SOUNDPEATS は各権利者の商標です。
