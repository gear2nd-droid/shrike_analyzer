# Licensing

[English](#english) | [日本語](#日本語)

<a id="english"></a>

## English

Copyright (c) 2026 gear, except for the third-party material listed below.

This repository contains firmware, gateware, hardware design files and documentation.
Each part has its own licence.

| Part | Licence | Licence text |
|---|---|---|
| `firmware/` (RP2040 firmware) | MIT OR Apache-2.0, at your option | [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE) |
| `fpga/` (Verilog RTL, ForgeFPGA project) and `firmware/data/FPGA_bitstream_MCU.bin` built from it | MIT OR Apache-2.0, at your option | [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE) |
| `hardware/` (KiCad schematic, PCB, BOM, fabrication files, generator scripts, design notes) | CERN-OHL-S-2.0 | [hardware/LICENSE](hardware/LICENSE) |
| `docs/` (procedures) | CC-BY-SA-4.0 | [docs/LICENSE](docs/LICENSE) |

SPDX identifiers: `MIT OR Apache-2.0`, `CERN-OHL-S-2.0`, `CC-BY-SA-4.0`.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in a part of this repository shall be licensed under that part's licence, without any
additional terms or conditions.

### Third-party material

- **Firmware project template** (rp-rs / Raspberry Pi), MIT OR Apache-2.0 — notices kept in
  [LICENSE-MIT](LICENSE-MIT) and in `firmware/.cargo/config.toml`.
- **FPGA configuration loader** `firmware/src/shrike.rs` is ported from
  [vicharak-in/shrike_arduino](https://github.com/vicharak-in/shrike_arduino),
  MIT, Copyright (c) 2025 Vicharak Computers Pvt. Ltd. — notice kept in [LICENSE-MIT](LICENSE-MIT).
- **Shrike Lite module symbol and footprint** (`hardware/ShrikeLite_Analog_2ch/lib/`): header
  pad positions were read from the Shrike Lite v1 r0.5 PCB in
  [vicharak-in/shrike](https://github.com/vicharak-in/shrike) (hardware under CERN-OHL v1.2,
  Copyright Vicharak Computers Pvt. Ltd.). The carrier board plugs into the module; it is not a
  modification of the module design.
- **KiCad library symbols and footprints** copied into `hardware/ShrikeLite_Analog_2ch/lib/`
  are from the KiCad libraries (CC-BY-SA-4.0 with an exception that allows their use in
  designs without affecting the design's licence).
- Rust crates used by the firmware keep their own licences (see each crate).

Datasheets and other third-party reference documents are not part of this repository.

### Names

"Shrike" and "Shrike Lite" are product names of Vicharak Computers Pvt. Ltd. They are used here
only to identify the module this project works with. The licences above do not grant any right
to use those names as a trademark.

---

<a id="日本語"></a>

## 日本語

この日本語訳は参考用です。英語の本文と食い違う場合は、英語の本文が優先します。

Copyright (c) 2026 gear（下に挙げる第三者の素材を除きます）。

このリポジトリには、ファームウェア、ゲートウェア、ハードウェアの設計データ、文書が入っています。
部分ごとにライセンスが異なります。

| 部分 | ライセンス | ライセンス本文 |
|---|---|---|
| `firmware/`（RP2040 のファームウェア） | MIT または Apache-2.0 のいずれかを選択 | [LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE) |
| `fpga/`（Verilog の RTL、ForgeFPGA のプロジェクト）と、そこから作った `firmware/data/FPGA_bitstream_MCU.bin` | MIT または Apache-2.0 のいずれかを選択 | [LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE) |
| `hardware/`（KiCad の回路図、PCB、部品表、製造データ、生成スクリプト、設計メモ） | CERN-OHL-S-2.0 | [hardware/LICENSE](hardware/LICENSE) |
| `docs/`（手順書） | CC-BY-SA-4.0 | [docs/LICENSE](docs/LICENSE) |

SPDX 識別子：`MIT OR Apache-2.0`、`CERN-OHL-S-2.0`、`CC-BY-SA-4.0`。

特に明示しない限り、このリポジトリのある部分に含めるために意図して提出された貢献は、
追加の条件なしに、その部分のライセンスで提供されるものとします。

### 第三者の素材

- **ファームウェアのプロジェクトテンプレート**（rp-rs / Raspberry Pi）、MIT または Apache-2.0。
  表示は [LICENSE-MIT](LICENSE-MIT) と `firmware/.cargo/config.toml` に残しています。
- **FPGA のコンフィギュレーションローダ** `firmware/src/shrike.rs` は
  [vicharak-in/shrike_arduino](https://github.com/vicharak-in/shrike_arduino) から移植したものです。
  MIT、Copyright (c) 2025 Vicharak Computers Pvt. Ltd.。表示は [LICENSE-MIT](LICENSE-MIT) に残しています。
- **Shrike Lite モジュールのシンボルとフットプリント**（`hardware/ShrikeLite_Analog_2ch/lib/`）：
  ヘッダのパッド位置は、[vicharak-in/shrike](https://github.com/vicharak-in/shrike) の
  Shrike Lite v1 r0.5 の PCB から読み取りました（ハードウェアは CERN-OHL v1.2、
  Copyright Vicharak Computers Pvt. Ltd.）。キャリア基板はモジュールに挿して使うもので、
  モジュールの設計を改変したものではありません。
- `hardware/ShrikeLite_Analog_2ch/lib/` にコピーした **KiCad ライブラリのシンボルとフットプリント**は
  KiCad ライブラリのものです（CC-BY-SA-4.0。ただし、設計に使っても設計のライセンスに影響しない
  という例外条項付き）。
- ファームウェアが使う Rust のクレートは、それぞれのライセンスに従います（各クレートを参照）。

データシートなど第三者の参考文書は、このリポジトリに含まれません。

### 名称

「Shrike」と「Shrike Lite」は Vicharak Computers Pvt. Ltd. の製品名です。ここでは、このプロジェクトが
使うモジュールを示すためだけに使っています。上記のライセンスは、これらの名称を商標として使う権利を
与えるものではありません。
