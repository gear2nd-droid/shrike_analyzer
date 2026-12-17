# Shrike Analyzer

[English](#english) | [日本語](#日本語)

<a id="english"></a>

## English

Firmware, FPGA design and a carrier board that turn the [Shrike Lite](https://github.com/vicharak-in/shrike)
(RP2040 + Renesas SLG47910 FPGA) into a low-cost mixed-signal instrument. It does not only observe:
it can also **respond** to its inputs. Trigger → action rules run inside the device and, a fixed time
after an input changes, drive digital outputs, analog outputs, or UART / SPI / I2C messages.

The PC software is **[Replyzer](https://github.com/gear2nd-droid/replyzer)**.

### Videos

- [Digital + Analog I/O Multi-Instrument | Replyzer app walkthrough](https://www.youtube.com/watch?v=Q_4f2zlK-og)
- [Just ask an AI to measure and control | Shrike Analyzer Kit, a hand-soldered multi-instrument](https://www.youtube.com/watch?v=KeZFhXtUkT0)

### Contents

| Location | Contents |
|---|---|
| `firmware/` | RP2040 firmware (Rust, RTIC). 100 MHz time base, USB CDC, PIO capture and output, trigger engine, sigrok-pico compatible mode. The FPGA bitstream is embedded. |
| `fpga/` | SLG47910 design (Verilog, ForgeFPGA Workshop project). A 2-channel ΔΣ DAC and a comparator-based ΔΣ ADC, linked to the RP2040 by SPI frames. Includes a co-simulation with Icarus Verilog (`fpga/sim/`). |
| `hardware/ShrikeLite_Analog_2ch/` | KiCad carrier board (91 × 55 mm, 2 layers, hand-solderable parts). Schematic, PCB, BOM, Gerbers, generator scripts, design review, bring-up procedure. |
| `docs/` | Bring-up and test procedure using the test CLI. |

### Specifications (targets)

- Digital: 8 inputs (3.3 V only), 8 outputs. In fast DI mode, the 8 inputs are sampled at 20 ns resolution.
- Analog: 2 inputs, 2 outputs, 0–3.3 V, 10 kS/s (comparator-based ΔΣ ADC, buffered PDM DAC).
- Operating modes: see the next section.

### Operating modes

Selected with the 2-position DIP switch SW1 on the carrier board (SW1-1 = MODE0 = GPIO5, SW1-2 = MODE1 =
GPIO6). The switch is read only once at startup, so replug USB after changing it. On a bare Shrike Lite
without the carrier board, tie GPIO5 / GPIO6 to GND for ON and leave them open for OFF (internal pull-ups).

| MODE0 | MODE1 | Mode | Software | Features |
|---|---|---|---|---|
| OFF | OFF | Full | Replyzer | 8 DI, 8 DO, 2 AD, 2 DA, trigger → action |
| ON | OFF | Fast DI | Replyzer | 8 DI sampled at 50 MHz (20 ns resolution). DO, AD, DA and triggers are not available |
| OFF | ON | sigrok compatible | PulseView, sigrok-cli | 8 DI (up to 10 MHz) + 2 AD |
| ON | ON | sigrok compatible, fast DI | PulseView, sigrok-cli | 8 DI (up to 50 MHz) |

In sigrok compatible mode, connect by choosing the "RaspberryPI PICO" driver and the serial port.
This needs a recent PulseView / sigrok-cli that includes the raspberrypi-pico driver (0.4.2 / 0.7.2
do not have it). Replyzer cannot be used in this mode.

### Building

Firmware (`thumbv6m-none-eabi`; flash with `probe-rs`, or update over USB from Replyzer):

```sh
cd firmware
cargo build --release
cargo run --release      # with a debug probe
```

The firmware uses `replyzer-protocol` from the Replyzer repository.

#### FPGA bitstream

The firmware embeds the FPGA bitstream at build time
(`include_bytes!("../data/FPGA_bitstream_MCU.bin")` in `firmware/src/shrike.rs`). Therefore
**the firmware cannot be built without `firmware/data/FPGA_bitstream_MCU.bin`**. A prebuilt one is
included. Its I/O pin assignment is **for carrier board rev0.7**. Rebuild it if you use a different board
revision or change the RTL.

1. Open `fpga/shrike_analyzer_fpga/shrike_analyzer_fpga.ffpga` in ForgeFPGA Workshop.
2. In the I/O Planner, assign the I/O pins as below. The tool places unassigned ports on arbitrary pins,
   so check that all six analog ports appear in `fpga/shrike_analyzer_fpga/ffpga/build/io_spec_in.txt`.
   F17/F18 (the I/O cells of GPIO17/18) are connected to DO0/DO1 of the RP2040, so leave them
   unassigned.

   | RTL port | I/O Planner selection |
   |---|---|
   | `dac0_out` / `dac0_out_en` | GPIO9 (PIN 24) |
   | `dac1_out` / `dac1_out_en` | GPIO8 (PIN 23) |
   | `adc0_feedback` / `adc0_feedback_en` | GPIO11 (PIN 2) |
   | `adc0_cmp` | GPIO10 (PIN 1) |
   | `adc1_cmp` | GPIO13 (PIN 4) |
   | `adc1_feedback` / `adc1_feedback_en` | GPIO12 (PIN 3) |

3. Synthesize and generate the bitstream. It is written to
   `fpga/shrike_analyzer_fpga/ffpga/build/bitstream/FPGA_bitstream_MCU.bin`.
4. Copy that file to `firmware/data/FPGA_bitstream_MCU.bin` (create `firmware/data/` if it does not
   exist) and rebuild the firmware.

The board files can be regenerated with the scripts in `hardware/ShrikeLite_Analog_2ch/tools/` (see the
README in that folder).

### License

| Part | License |
|---|---|
| `firmware/`, `fpga/` | MIT OR Apache-2.0 |
| `hardware/` | CERN-OHL-S-2.0 |
| `docs/` | CC-BY-SA-4.0 |

See [LICENSE.md](LICENSE.md) for details and third-party material.

"Shrike" and "Shrike Lite" are product names of Vicharak Computers Pvt. Ltd. and are used here as the
name of the module this project uses. This project is not affiliated with Vicharak.

---

<a id="日本語"></a>

## 日本語

[Shrike Lite](https://github.com/vicharak-in/shrike)（RP2040 + Renesas SLG47910 FPGA）を、低価格の
ミックスドシグナル計測器にするためのファームウェア、FPGA の設計、キャリア基板です。見るだけでなく、
入力に**応答**もできます。トリガ → アクションのルールをデバイスの中で動かし、入力の変化から決まった時間の
後に、デジタル出力、アナログ出力、UART / SPI / I2C の電文を出します。

PC のソフトは **[Replyzer](https://github.com/gear2nd-droid/replyzer)** です。

### 動画

- [デジタル×アナログ 入出力マルチ計測器｜PCアプリ Replyzer 操作ガイド](https://www.youtube.com/watch?v=L8s_fqruWTE)
- [AIに日本語で頼むだけで計測と制御｜手はんだで作るマルチ計測器「Shrike Analyzer キット」](https://www.youtube.com/watch?v=nj7uXMEer6Y)

### 中身

| 場所 | 内容 |
|---|---|
| `firmware/` | RP2040 のファームウェア（Rust、RTIC）。100 MHz の時間基準、USB CDC、PIO での取得と出力、トリガエンジン、sigrok-pico 互換モード。FPGA のビットストリームを内蔵しています。 |
| `fpga/` | SLG47910 の設計（Verilog、ForgeFPGA Workshop のプロジェクト）。2ch の ΔΣ DAC と、コンパレータを使った ΔΣ ADC を SPI のフレームでつなぎます。Icarus Verilog での協調シミュレーション（`fpga/sim/`）もあります。 |
| `hardware/ShrikeLite_Analog_2ch/` | KiCad のキャリア基板（91 × 55 mm、2 層、手はんだできる部品）。回路図、基板、部品表、ガーバー、生成スクリプト、設計レビュー、立ち上げ手順。 |
| `docs/` | 試験用 CLI を使った立ち上げ・試験の手順。 |

### 仕様（目標）

- デジタル：入力 8ch（3.3 V 専用）、出力 8ch。高速 DI モードでは入力 8ch を 20 ns 単位で取ります。
- アナログ：入力 2ch、出力 2ch、0〜3.3 V、10 kS/s（コンパレータを使った ΔΣ ADC、バッファ付きの PDM DAC）。
- 動作モード：次の節を見てください。

### 動作モード

キャリア基板の 2 極 DIP スイッチ SW1 で切り替えます（SW1-1 = MODE0 = GPIO5、SW1-2 = MODE1 =
GPIO6）。スイッチは起動時に 1 回だけ読むので、切り替えたら USB を挿し直してください。キャリア基板なしの
Shrike Lite では、GPIO5 / GPIO6 を GND につなぐと ON、開放で OFF です（内蔵プルアップ）。

| MODE0 | MODE1 | モード | 使うソフト | 機能 |
|---|---|---|---|---|
| OFF | OFF | 全機能 | Replyzer | DI 8ch、DO 8ch、AD 2ch、DA 2ch、トリガ → アクション |
| ON | OFF | 高速 DI | Replyzer | DI 8ch を 50 MHz（20 ns 単位）で取ります。DO・AD・DA・トリガは使えません |
| OFF | ON | sigrok 互換 | PulseView、sigrok-cli | DI 8ch（最高 10 MHz）+ AD 2ch |
| ON | ON | sigrok 互換・高速 DI | PulseView、sigrok-cli | DI 8ch（最高 50 MHz） |

sigrok 互換モードでは、ドライバ「RaspberryPI PICO」とシリアルポートを選んで接続します。
raspberrypi-pico ドライバの入った新しい PulseView / sigrok-cli が必要です（0.4.2 / 0.7.2 には
ありません）。このモードでは Replyzer は使えません。

### ビルド

ファームウェア（`thumbv6m-none-eabi`。書き込みは `probe-rs`。Replyzer から USB で更新することもできます）：

```sh
cd firmware
cargo build --release
cargo run --release      # デバッグプローブを使う場合
```

ファームウェアは、Replyzer のリポジトリにある `replyzer-protocol` を使います。

#### FPGA のビットストリーム

ファームウェアはビルドのときに FPGA のビットストリームを取り込みます
（`firmware/src/shrike.rs` の `include_bytes!("../data/FPGA_bitstream_MCU.bin")`）。そのため
**`firmware/data/FPGA_bitstream_MCU.bin` がないとファームウェアをビルドできません**。ビルド済みのものを
同梱しています。その I/O ピンの割り当ては**キャリア基板 rev0.7 用**です。ほかの版の基板を使う場合や、
RTL を変えた場合は作り直してください。

1. `fpga/shrike_analyzer_fpga/shrike_analyzer_fpga.ffpga` を ForgeFPGA Workshop で開きます。
2. I/O Planner で、I/O ピンを次のように割り当てます。割り当てていないポートはツールが適当なピンに置くので、
   アナログの 6 ポートがすべて `fpga/shrike_analyzer_fpga/ffpga/build/io_spec_in.txt` に出ていることを
   確認してください。F17/F18（GPIO17/18 の I/O セル）は RP2040 の DO0/DO1 とつながっているので、
   何も割り当てないでください。

   | RTL のポート | I/O Planner での選択 |
   |---|---|
   | `dac0_out` / `dac0_out_en` | GPIO9 (PIN 24) |
   | `dac1_out` / `dac1_out_en` | GPIO8 (PIN 23) |
   | `adc0_feedback` / `adc0_feedback_en` | GPIO11 (PIN 2) |
   | `adc0_cmp` | GPIO10 (PIN 1) |
   | `adc1_cmp` | GPIO13 (PIN 4) |
   | `adc1_feedback` / `adc1_feedback_en` | GPIO12 (PIN 3) |

3. 論理合成してビットストリームを作ります。出力先は
   `fpga/shrike_analyzer_fpga/ffpga/build/bitstream/FPGA_bitstream_MCU.bin` です。
4. そのファイルを `firmware/data/FPGA_bitstream_MCU.bin` にコピーし（`firmware/data/` がなければ作る）、
   ファームウェアをビルドし直します。

基板のファイルは `hardware/ShrikeLite_Analog_2ch/tools/` のスクリプトで作り直せます（そのフォルダの
README を見てください）。

### ライセンス

| 部分 | ライセンス |
|---|---|
| `firmware/`、`fpga/` | MIT OR Apache-2.0 |
| `hardware/` | CERN-OHL-S-2.0 |
| `docs/` | CC-BY-SA-4.0 |

詳細と、第三者の素材については [LICENSE.md](LICENSE.md) を見てください。

「Shrike」と「Shrike Lite」は Vicharak Computers Pvt. Ltd. の製品名で、このプロジェクトが使う
モジュールの名前として書いています。このプロジェクトは Vicharak とは関係ありません。
