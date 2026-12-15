# Licensing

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

## Third-party material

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

## Names

"Shrike" and "Shrike Lite" are product names of Vicharak Computers Pvt. Ltd. They are used here
only to identify the module this project works with. The licences above do not grant any right
to use those names as a trademark.
