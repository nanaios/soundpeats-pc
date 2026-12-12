# SOUNDPEATS Unofficial App

SOUNDPEATS Air6 Pro を Windows から操作する、**非公式**のアプリです（Rust / egui）。

> SOUNDPEATS とは関係のない個人の作品です。SOUNDPEATS 公式 Android アプリの通信を解析して作りました。動作は保証できません。使うときは自己責任でお願いします。

## できること

- バッテリー残量（左右・ケース）とファームウェアの表示
- ノイズキャンセリング / 外音取り込みの切り替えと、それぞれのシーン
- イコライザー（イヤホン本体にある Qualcomm 標準のもの）
- タッチ操作の割り当てと、タッチ操作の無効化
- ゲームモード、装着検出、Dolby
- マルチポイントと LDAC の切り替え、LE Audio
- 通知音の音量と言語
- イヤホンを探す（左右を鳴らす）、フィット感検出、排水

## 各機能について

- **マルチポイントと LDAC**: Air6 Pro では常にどちらか一方だけが有効です。切り替えるとイヤホンが再起動し、アプリは自動で接続し直します。LDAC の使用中はゲームモードを使えません。Windows は標準では LDAC に対応していないので、LDAC は対応する Android スマートフォンなどで使う設定です
- **LE Audio**: 設定を送る処理だけを実装していて、実機での動作は確かめていません
- **イコライザー**: イヤホン本体にある Qualcomm 標準のもので、公式アプリのイコライザーとは別の仕組みです。イヤホンはプリセットの名前を持っていないので、番号で表示します
- **シーン名**: ノイズキャンセリングは公式アプリの表示、外音取り込みは同じメーカーの別機種の設定に合わせています
- **音声ガイドの言語**: Air6 Pro で確かめた日本語と English から選べます

## 動作環境

- Windows 11（Windows 10 では試していません）
- Bluetooth で Air6 Pro をペアリング済みであること。アプリはペアリング済みの機器から Air6 Pro を探して、BLE で接続します
- 確認したファームウェア: v0.2.5（S27）

## インストール

[Releases](https://github.com/nanaios/soundpeats-pc/releases) から `soundpeats-pc-setup-<バージョン>.exe` をダウンロードして実行します。

- 自分のユーザーだけに入ります（`%LOCALAPPDATA%\Programs\soundpeats-pc`）。管理者権限は要りません
- コード署名をしていないので、「Windows によって PC が保護されました」と表示されます。「詳細情報」→「実行」で進めてください
- アンインストールは「設定」→「アプリ」→「インストールされているアプリ」から行います

## 更新

アプリは起動時に新しいバージョンがないか確認します（GitHub の Releases を見るだけで、ほかの情報は送りません）。新しいバージョンがあると上に表示が出るので、「更新する」を押してください。インストーラーをダウンロードし、公開されている SHA-256 と一致するか確かめてから実行します。更新が終わるとアプリは自動で起動し直します。「情報」ページの「更新を確認」でも確認できます。

## ビルド

最新の stable の Rust でビルドしてください（1.99 で確認）。exe にアイコンを埋め込むため、GNU ツールチェーンでは `windres`（MinGW）、MSVC ツールチェーンでは Windows SDK の `rc.exe` が必要です。

```powershell
cargo build --release
```

- `target\release\soundpeats-pc.exe`: GUI アプリ
- `target\release\peats-cli.exe`: 試験用のコマンドラインツール（`peats-cli devices` でペアリング済みの Air6 Pro を一覧、`peats-cli status` で状態の読み取り、`peats-cli update-check` で最新リリースの確認）

アプリ名は `Cargo.toml` の `display-name` で決まり、ウィンドウ、exe の情報、インストーラー、ショートカットがすべてこれを使います。リポジトリ、exe、インストール先のフォルダーの名前は `soundpeats-pc` です。

アイコン（`assets\app.ico`）はコードで描いたものです（`src\gui\app_icon.rs`）。描き方を変えたら `$env:SOUNDPEATS_WRITE_ICON=1; cargo test app_ico` で作り直します。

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
| `SOUNDPEATS_DEMO=1` | イヤホンなしで、作り物の状態を表示する（`disconnected`、`busy`、`confirm`、`update` も指定できる） |
| `SOUNDPEATS_UPDATE_URL=<URL>` | 更新の確認先を GitHub API の代わりにする（試験用。デバッグ版でも起動時に確認する） |
| `SOUNDPEATS_THEME=light` / `dark` | Windows の設定に関係なく、ライト / ダークで表示する |
| `SOUNDPEATS_PAGE=about` など | 起動時に開くページ |
| `SOUNDPEATS_SCREENSHOT=out.png` | 読み込みが終わったらウィンドウを PNG に保存して終了する |
| `PEATS_TRACE=1` | 送受信したバイト列を表示する |

## ライセンス

[MIT](LICENSE)

SOUNDPEATS は各権利者の商標です。
