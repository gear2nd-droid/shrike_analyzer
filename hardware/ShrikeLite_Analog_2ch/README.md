# ShrikeLite carrier

[English](#english) | [日本語](#日本語)

<a id="english"></a>

## English

A carrier board that the Vicharak Shrike Lite plugs onto. It provides:
- RP2040 PIO digital I/O (8 inputs = GPIO22–29, 8 outputs = GPIO14–21)
- 2-channel ΔΣ DAC from the FPGA (RC filter + MCP6004 buffer, fc 1.6 kHz, 100 Ω output)
- 2-channel comparator ΔΣ ADC with a TLV3202 (SOIC-8) (1 MΩ input, MCP6004 buffer, 10 kS/s per channel)
- Mode DIP switch SW1 (GPIO5 = MODE0: OFF for DIO + ADC + DAC, ON for fast DI only. GPIO6 = MODE1: OFF for the dedicated app, ON for sigrok-pico compatibility (PulseView, etc.))
- The FPGA analog signals are taken from the Shrike's PMOD (F8–F13). Solder a 2×6 pin header onto the Shrike's PMOD
- Board 91 × 55 mm (business-card size), 2 layers
- Hand-solderable parts for kit sales (resistors and capacitors 1206, diodes SOD-123, ICs SOIC-8 / SOIC-14)

**License**: the design data of this board (schematic, PCB, BOM, fabrication data, generator scripts, design notes) is licensed under CERN-OHL-S-2.0 ([../LICENSE](../LICENSE)). For third-party material (the source data of the Shrike Lite footprint, KiCad libraries), see [LICENSE.md](../../LICENSE.md) at the repository root. CERN-OHL-S requires products to show where the design data is published (the Source Location). It is not on the board silkscreen, so it is given in the kit instructions and the package contents.

| File | Contents |
|---|---|
| `ShrikeLite_Analog_2ch.kicad_pro` / `.kicad_sch` | KiCad 10 project and schematic (one A3 sheet. MOD1 in the center, DOUT top left, DIN right, analog bottom left. Parts are connected by wires) |
| `lib/ShrikeAnalog.kicad_sym`, `lib/ShrikeAnalog.pretty/` | Project library: **Shrike Lite module symbol and footprint** (all 50 pins, made from the coordinates of the official PCB), TLV3202 symbol (3 units: ch0 / ch1 / power), MCP6004 symbol (5 units: A–D / power), copies of the standard parts used |
| `sym-lib-table`, `fp-lib-table` | Registration of the libraries above (relative to `${KIPRJMOD}`) |
| `BOM.csv` | Bill of materials (with manufacturer part number, DigiKey part number (packaging available in single units), LCSC number, mounting type (smd / tht)) |
| `Bringup.md` | Step-by-step bring-up procedure |
| `output/` | Schematic PDF, netlist |
| `reports/erc.rpt` | ERC report |
| `tools/gen_kicad.py` | Generator script for the library, schematic and BOM. After generation it exports a netlist with kicad-cli and checks it pin by pin against the net definition table |
| `tools/loop_sim.py` | Behavioural model of the ADC loop (DC characteristics, step response, sine response. Not SPICE) |
| `ShrikeLite_Analog_2ch.kicad_pcb` | PCB (91 × 55 mm, 2 layers, 1.6 mm, GND pour on both sides. Autorouted with Freerouting) |
| `ShrikeLite_Analog_2ch.kicad_dru` | Custom DRC rules (relaxed thermal spoke count for the GND pins of J3/J4) |
| `output/ShrikeLite_Analog_2ch_gerbers.zip`, `output/fab/` | Fabrication data for JLCPCB (Gerbers, drill) |
| `output/jlcpcb/*_BOM_JLC.csv`, `*_CPL_JLC.csv` | BOM and placement for JLCPCB assembly (PCBA) (48 surface-mount parts. Through-hole parts and the unpopulated ESD parts are excluded) |
| `output/order/部品表.csv`, `DigiKey_BOM.csv`, `DigiKey_quickadd.txt` | Japanese parts list (for Excel) and DigiKey order lists. Made from BOM.csv with `python tools/order_list.py [--kits N] [--esd]` |
| `reports/drc.rpt` | DRC report (including the schematic parity check) |
| `tools/gen_pcb.py` | PCB generator script (placement, nets, outline, autorouting, GND pour, fabrication output). Run with the Python bundled with KiCad |
| `tools/dac_sim.py` | Behavioural model of the DAC output (ripple, step settling, frequency response, load error. Not SPICE) |

### Regenerating

```sh
python tools/gen_kicad.py
kicad-cli sch erc --severity-all -o reports/erc.rpt ShrikeLite_Analog_2ch.kicad_sch
```

PCB (run after regenerating the schematic. Autorouting takes about a minute):

```sh
"C:/Program Files/KiCad/10.0/bin/python.exe" tools/gen_pcb.py
kicad-cli pcb drc --schematic-parity --severity-all --refill-zones -o reports/drc.rpt ShrikeLite_Analog_2ch.kicad_pcb
```

Autorouting uses Freerouting (`%LOCALAPPDATA%/freerouting/freerouting.exe`; change it with the `FREEROUTING` environment variable).

Regenerating overwrites the schematic, libraries and PCB. Once you start editing by hand in KiCad, stop using the scripts.

---

<a id="日本語"></a>

## 日本語

Vicharak Shrike Lite を上に載せるキャリア基板です。次の機能を持ちます。
- RP2040 PIO のデジタル入出力（IN 8ch = GPIO22〜29、OUT 8ch = GPIO14〜21）
- FPGA の 2ch ΔΣ DAC（RC フィルタ + MCP6004 バッファ、fc 1.6kHz、出力 100Ω）
- TLV3202（SOIC-8）を使った 2ch 比較器 ΔΣ ADC（入力 1MΩ・MCP6004 バッファ、1ch あたり 10 kS/s）
- モード切替 DIP スイッチ SW1（GPIO5 = MODE0：OFF で DIO + ADC + DAC、ON で高速 DI のみ。GPIO6 = MODE1：OFF で専用アプリ、ON で sigrok-pico 互換（PulseView など））
- FPGA のアナログ信号は Shrike の PMOD（F8〜F13）から取ります。Shrike の PMOD に 2×6 のピンヘッダをはんだ付けしてください
- 基板 91 × 55mm（名刺サイズ）、2層
- キット販売向けに手はんだしやすい部品（抵抗・コンデンサ 1206、ダイオード SOD-123、IC は SOIC-8 / SOIC-14）

**ライセンス**：この基板の設計データ（回路図、PCB、BOM、製造データ、生成スクリプト、設計メモ）は CERN-OHL-S-2.0 です（[../LICENSE](../LICENSE)）。第三者の素材（Shrike Lite のフットプリントの元データ、KiCad のライブラリ）については、リポジトリ直下の [LICENSE.md](../../LICENSE.md) を参照してください。CERN-OHL-S では、製品に設計データの公開場所（Source Location）を表示することが求められます。基板のシルクには入れていないため、キットの説明書と同梱物に記載します。

| ファイル | 内容 |
|---|---|
| `ShrikeLite_Analog_2ch.kicad_pro` / `.kicad_sch` | KiCad 10 プロジェクトと回路図（A3 1枚。MOD1 を中央に置き、左上 DOUT、右 DIN、左下アナログ。部品どうしは配線で接続） |
| `lib/ShrikeAnalog.kicad_sym`, `lib/ShrikeAnalog.pretty/` | プロジェクト専用ライブラリ：**Shrike Lite モジュールのシンボルとフットプリント**（全50ピン、公式 PCB の座標から作成）、TLV3202 のシンボル（ch0／ch1／電源の3ユニット）、MCP6004 のシンボル（A〜D／電源の5ユニット）、使用する標準部品のコピー |
| `sym-lib-table`, `fp-lib-table` | 上記ライブラリの登録（`${KIPRJMOD}` 相対） |
| `BOM.csv` | 部品表（メーカー型番、DigiKey 品番（1個から買える包装）、LCSC 番号、実装区分（smd / tht）付き） |
| `Bringup.md` | 段階的な立ち上げ手順 |
| `output/` | 回路図 PDF、ネットリスト |
| `reports/erc.rpt` | ERC レポート |
| `tools/gen_kicad.py` | ライブラリ・回路図・BOM の生成スクリプト。生成後に kicad-cli でネットリストを出力し、ネット定義表と1ピンずつ照合する |
| `tools/loop_sim.py` | ADC ループの挙動モデル（DC 特性・ステップ応答・正弦波応答。SPICE ではありません） |
| `ShrikeLite_Analog_2ch.kicad_pcb` | PCB（91×55mm、2層、1.6mm、GND ベタ両面。Freerouting で自動配線） |
| `ShrikeLite_Analog_2ch.kicad_dru` | 独自の DRC ルール（J3/J4 の GND ピンのサーマルスポーク数の緩和） |
| `output/ShrikeLite_Analog_2ch_gerbers.zip`, `output/fab/` | JLCPCB 向けの製造データ（ガーバー、ドリル） |
| `output/jlcpcb/*_BOM_JLC.csv`, `*_CPL_JLC.csv` | JLCPCB の部品実装（PCBA）用 BOM と座標（表面実装部品 48 個。スルーホール部品と未実装の ESD は除外） |
| `output/order/部品表.csv`, `DigiKey_BOM.csv`, `DigiKey_quickadd.txt` | 日本語の部品表（Excel 用）と DigiKey 発注用リスト。`python tools/order_list.py [--kits N] [--esd]` で BOM.csv から作る |
| `reports/drc.rpt` | DRC レポート（回路図との整合チェック込み） |
| `tools/gen_pcb.py` | PCB の生成スクリプト（部品配置、ネット、外形、自動配線、GND ベタ、製造データの出力）。KiCad 付属の Python で実行する |
| `tools/dac_sim.py` | DAC 出力の挙動モデル（リップル・ステップ整定・周波数特性・負荷誤差。SPICE ではありません） |

### 再生成

```sh
python tools/gen_kicad.py
kicad-cli sch erc --severity-all -o reports/erc.rpt ShrikeLite_Analog_2ch.kicad_sch
```

PCB（回路図を作り直したあとに実行。自動配線に1分ほどかかります）：

```sh
"C:/Program Files/KiCad/10.0/bin/python.exe" tools/gen_pcb.py
kicad-cli pcb drc --schematic-parity --severity-all --refill-zones -o reports/drc.rpt ShrikeLite_Analog_2ch.kicad_pcb
```

自動配線には Freerouting（`%LOCALAPPDATA%/freerouting/freerouting.exe`、環境変数 `FREEROUTING` で変更可）を使います。

再生成すると、回路図・ライブラリ・PCB は上書きされます。KiCad 上で手修正を始めたら、それ以降はスクリプトを使わないでください。
