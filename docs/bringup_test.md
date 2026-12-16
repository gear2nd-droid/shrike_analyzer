# Testing with the test CLI / 試験用 CLI での動作確認

[English](#english) | [日本語](#日本語)

<a id="english"></a>

## English

This procedure checks an assembled carrier board (rev0.7) with the PC test CLI `replyzer-test`.
The usual assembly check and calibration can be done with Replyzer's "Assembly check / calibration"
(Replyzer user manual §9). This page is for when you want to look in more detail, down to the behaviour
of the firmware and the FPGA.

Checks of the board itself (power, voltages, part orientation) are in
[hardware/ShrikeLite_Analog_2ch/Bringup.md](../hardware/ShrikeLite_Analog_2ch/Bringup.md).

### 1. Preparation

1. **Firmware**: build and flash it as described under "Building" in the README. Without a debug probe,
   hold BOOTSEL while plugging in USB, and run the following in `firmware/`:
   ```
   picotool load -x -t elf target/thumbv6m-none-eabi/release/dual_core
   ```
   Once flashed, later updates can be done with "Update firmware…" in Replyzer.
2. **Test CLI**: building [Replyzer](https://github.com/gear2nd-droid/replyzer) with `cargo build --release`
   produces `target/release/replyzer-test`.
3. Set both SW1 switches OFF (full mode).

### 2. Wiring

| Test | Wiring |
|---|---|
| Digital (§3) | Connect J4 (DO0–7) to J3 (DI0–7) with jumper wires. The mapping is detected automatically, so the numbers do not have to match |
| Analog (§4, §5) | Short JP1 and JP2 with solder (DA0 → AD0, DA1 → AD1). Open them again when done |

Do not apply 5 V to DI (3.3 V only).

### 3. Automatic tests

```
replyzer-test ports          # list ports (the Shrike is selected automatically; otherwise use --port COMx)
replyzer-test all            # info + loopback + trigger + proto + capture for 3 s. Exit code 0 if there are 0 FAILs
```

To run tests individually:

| Command | What it checks | Where to look if it fails |
|---|---|---|
| `info` | Protocol, firmware and FPGA versions, operating mode, SPI frame rate with the FPGA (about 50,000 /s), ADC window length (about 1000 clocks), current DI value | Version 0000 / FFFF: the FPGA was not configured. 0 frames: PIO or DMA. Wrong window length: FPGA clock |
| `loopback` | Raises each DO in turn to detect the wiring → compares 200 random patterns → delay from the scheduled DO time to the DI change (0–2 ticks) → DI changes with no cause | 0 connections: wiring or soldering. Mismatch: jumper contact |
| `trigger` | On one wire, runs the rule "DI rising → that DO Low after 500 µs" 50 times and checks firing and output times. With 2 wires, also checks masking | Missing firings / late outputs: the firmware is not keeping up |
| `proto` | On one wire, sends UART messages, decodes them on the DI side and checks they match, their start time, and message-trigger firing. With 3 or more wires, also SPI | Garbled text / time offsets: firmware message generation |
| `capture --secs 10` | Heartbeat, device vs. PC clock difference (ppm), DI timestamp order, AD sample count and timestamp gaps, dropped data | Dropped data: USB transfer is not keeping up |

### 4. Analog

With JP1 and JP2 shorted, the voltage output by DA is read back by AD. DA and AD errors cannot be
separated this way; to separate them, measure DA with a multimeter (between the DA pins of J2 = TP3 / TP4
and GND).

```
replyzer-test da 1.65              # keep 1.65 V on DA0 (--ch 1 for DA1)
replyzer-test da-steps --hold 5    # output 0 / 0.825 / 1.65 / 2.475 / 3.3 V for 5 s each and show the AD values
```

Characterization (`--ch 0` / `--ch 1` for one channel only; default is both):

| Command | What it measures | Duration |
|---|---|---|
| `freq` | Gain, phase and SINAD from 20 Hz to 4.5 kHz, difference from the design model, −3 dB point | about 15 s |
| `step` | Rise time (10→90 %), settling time and overshoot for a 0.5 ↔ 2.8 V step | about 2 s |
| `noise` | Noise (σ, p-p, ENOB) at 0.5 / 1.65 / 2.8 V | about 8 s |
| `xtalk` | Leakage into the other AD when a sine wave is output on one DA | about 10 s |
| `linearity` | Error from the set value and linearity, 0.1–3.2 V in 0.1 V steps | about 3 s |
| `resolution` | Whether AD can resolve small DA changes, noise for each AD output rate | about 45 s |
| `analog` | All six above in sequence | about 90 s |

If the board has calibration values, they are used for conversion. Add `--no-cal` to measure with
uncalibrated values.

### 5. Calibration (with the CLI)

Normally this is done with Replyzer's "Assembly check / calibration". To do it with the CLI, use a
multimeter as follows.

1. Run `replyzer-test cal-set 0.5`, and note the displayed AD0 / AD1 values and the DA0 / DA1 voltages
   measured with the multimeter.
2. Do the same with `replyzer-test cal-set 2.8`.
3. Create the calibration from the noted values and save it to the board.
   ```
   replyzer-test cal-save --v 0.5,2.8 --ad0 <two AD0 values> --ad1 <two AD1 values> --dmm0 <two DA0 measurements> --dmm1 <two DA1 measurements>
   ```

### 6. Checking without hardware

With `--demo`, the same tests run against a built-in demo device (DO0–7 connected to DI0–7).

```
replyzer-test --demo all
```

---

<a id="日本語"></a>

## 日本語

組み立てたキャリア基板（rev0.7）を、PC の試験用 CLI `replyzer-test` で確認する手順です。
ふつうの組立確認と校正は、Replyzer の「組立チェック・校正」でできます（Replyzer の取扱説明書 §9）。
このページは、それより細かく、ファームや FPGA の動作まで確かめたいとき向けです。

基板そのものの確認（電源、電圧、部品の向き）は
[hardware/ShrikeLite_Analog_2ch/Bringup.md](../hardware/ShrikeLite_Analog_2ch/Bringup.md) にあります。

### 1. 準備

1. **ファーム**：README の「ビルド」のとおりにビルドして書き込みます。デバッグプローブがない場合は、BOOTSEL を
   押しながら USB を挿し、`firmware/` で次を実行します。
   ```
   picotool load -x -t elf target/thumbv6m-none-eabi/release/dual_core
   ```
   一度書き込めば、あとは Replyzer の「ファーム更新…」で更新できます。
2. **試験用 CLI**：[Replyzer](https://github.com/gear2nd-droid/replyzer) を `cargo build --release` でビルドすると、
   `target/release/replyzer-test` ができます。
3. SW1 は両方 OFF（全機能モード）にします。

### 2. 配線

| 試験 | 配線 |
|---|---|
| デジタル（§3） | J4（DO0〜7）と J3（DI0〜7）を、ジャンパ線でつなぎます。対応は自動で検出するので、同じ番号どうしでなくてもかまいません |
| アナログ（§4、§5） | JP1・JP2 をはんだで短絡します（DA0 → AD0、DA1 → AD1）。終わったら開放に戻します |

DI に 5 V を入れないでください（3.3 V 専用です）。

### 3. 自動テスト

```
replyzer-test ports          # ポート一覧（Shrike は自動で選ばれます。違うときは --port COMx）
replyzer-test all            # info + loopback + trigger + proto + capture 3 秒。FAIL が 0 なら終了コード 0
```

個別に実行する場合：

| コマンド | 見ているもの | 失敗したときに疑う場所 |
|---|---|---|
| `info` | プロトコル・ファーム・FPGA の版、動作モード、FPGA との SPI フレームの回数（約 50,000 回/s）、ADC の窓長（約 1000 クロック）、DI の現在値 | 版が 0000 / FFFF：FPGA が書けていない。フレーム 0：PIO か DMA。窓長のずれ：FPGA のクロック |
| `loopback` | DO を 1 本ずつ立てて配線を検出 → ランダムな 200 パターンを照合 → DO の予定時刻から DI の変化までの遅れ（0〜2 tick）→ 原因のない DI の変化 | 接続 0 本：配線かはんだ。不一致：ジャンパの接触 |
| `trigger` | 配線 1 本で「DI 立ち上がり → 500 µs 後にその DO を Low」のルールを 50 回動かし、発火の時刻と出力の時刻を検査。配線が 2 本あればマスクの動作も確認 | 発火が足りない・出力が遅れる：ファームの処理が追いついていない |
| `proto` | 配線 1 本で UART の電文を送り、DI 側で解読して一致すること、開始の時刻、電文トリガの発火を検査。配線が 3 本以上なら SPI も | 文字化け・時刻のずれ：ファームの電文の生成 |
| `capture --secs 10` | ハートビート、デバイスと PC の時刻の差（ppm）、DI の時刻の順序、AD のサンプル数と時刻の飛び、取りこぼし | 取りこぼし：USB の転送が追いついていない |

### 4. アナログ

JP1・JP2 を短絡した状態で、DA から出した電圧を AD で読みます。DA と AD の誤差は分けられないので、分けたいときは
DA をテスターで測ります（J2 の DA ピン = TP3 / TP4 と GND の間）。

```
replyzer-test da 1.65              # DA0 に 1.65 V を出したままにする（--ch 1 で DA1）
replyzer-test da-steps --hold 5    # 0 / 0.825 / 1.65 / 2.475 / 3.3 V を 5 秒ずつ出し、AD の値も表示
```

特性の測定（`--ch 0` / `--ch 1` で片方だけ。既定は両方）：

| コマンド | 見るもの | 所要時間 |
|---|---|---|
| `freq` | 20 Hz〜4.5 kHz の利得・位相・SINAD と設計のモデルとの差、−3 dB 点 | 約 15 秒 |
| `step` | 0.5 ↔ 2.8 V のステップの立ち上がり（10→90 %）、整定時間、行き過ぎ | 約 2 秒 |
| `noise` | 0.5 / 1.65 / 2.8 V でのノイズ（σ・p-p・ENOB） | 約 8 秒 |
| `xtalk` | 片方の DA に正弦波を出したときの、もう片方の AD への漏れ | 約 10 秒 |
| `linearity` | 0.1〜3.2 V を 0.1 V 刻みで、設定値との誤差と直線性 | 約 3 秒 |
| `resolution` | DA の細かい変化を AD で見分けられるか、AD の出力レートごとのノイズ | 約 45 秒 |
| `analog` | 上の 6 つを続けて | 約 90 秒 |

基板に校正値があれば、それを使って換算します。`--no-cal` を付けると校正前の値で測ります。

### 5. 校正（CLI で行う場合）

ふつうは Replyzer の「組立チェック・校正」で行います。CLI で行う場合は、テスターを使って次のようにします。

1. `replyzer-test cal-set 0.5` を実行し、表示された AD0 / AD1 の値と、テスターで測った DA0 / DA1 の電圧を控えます。
2. `replyzer-test cal-set 2.8` で同じことをします。
3. 控えた値で校正値を作り、基板に保存します。
   ```
   replyzer-test cal-save --v 0.5,2.8 --ad0 <AD0の値2つ> --ad1 <AD1の値2つ> --dmm0 <DA0の実測2つ> --dmm1 <DA1の実測2つ>
   ```

### 6. ハードウェアなしでの確認

`--demo` を付けると、内蔵のデモ機（DO0〜7 を DI0〜7 につないだ状態）に対して同じテストを実行できます。

```
replyzer-test --demo all
```
