# soundpeats-pc

SOUNDPEATS Air6 Pro を Windows から操作する、**非公式**のアプリです（Rust / egui）。

> SOUNDPEATS とは関係のない個人の作品です。SOUNDPEATS 公式 Android アプリの通信を解析して作りました。動作は保証できません。使うときは自己責任でお願いします。

## できること

- バッテリー残量（左右・ケース）とファームウェアの表示
- ノイズキャンセリング / 外音取り込みの切り替えと、それぞれのシーン
- イコライザー（イヤホン本体にある Qualcomm 標準のもの）
- タッチ操作の割り当てと、タッチ操作の無効化
- ゲームモード、装着検出、Dolby
- マルチポイント、LDAC、LE Audio（マルチポイントと LDAC はイヤホンが再起動し、自動で再接続します）
- 通知音の音量と言語
- イヤホンを探す（左右を鳴らす）、フィット感検出、排水

## 動作環境

- Windows 11（Windows 10 では試していません）
- Bluetooth で Air6 Pro をペアリング済みであること。アプリはペアリング済みの機器から Air6 Pro を探して、BLE で接続します
- 確認したファームウェア: v0.2.5（S27）

## ビルド

最新の stable の Rust でビルドしてください（1.99 で確認）。

```powershell
cargo build --release
```

- `target\release\soundpeats-pc.exe`: GUI アプリ
- `target\release\peats-cli.exe`: 試験用のコマンドラインツール（`peats-cli devices` でペアリング済みの Air6 Pro を一覧、`peats-cli status` で状態の読み取り）

## 開発用の環境変数

| 変数 | 内容 |
|---|---|
| `SOUNDPEATS_DEMO=1` | イヤホンなしで、作り物の状態を表示する（`disconnected`、`busy`、`confirm` も指定できる） |
| `SOUNDPEATS_THEME=light` / `dark` | Windows の設定に関係なく、ライト / ダークで表示する |
| `SOUNDPEATS_PAGE=about` など | 起動時に開くページ |
| `SOUNDPEATS_SCREENSHOT=out.png` | 読み込みが終わったらウィンドウを PNG に保存して終了する |
| `PEATS_TRACE=1` | 送受信したバイト列を表示する |

## ライセンス

[MIT](LICENSE)

SOUNDPEATS は各権利者の商標です。
