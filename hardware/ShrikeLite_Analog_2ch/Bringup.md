# Bring-up procedure — ShrikeLite carrier / 立ち上げ手順

[English](#english) | [日本語](#日本語)

<a id="english"></a>

## English

Check the assembled carrier board from the outside in. If a step deviates from the expected value, stop there and find the cause.
For a normal assembly check and calibration, A and B followed by Replyzer's "Assembly check / calibration" (D) are enough.
C and E are for when problems appear or when you want to check in more detail.

Assumed instruments: a DMM (multimeter). Parts of C and E use an oscilloscope (≥100 MHz, 10:1 probe, short GND spring) and an adjustable voltage source.
GND points: TP11/TP12 (bottom left), TP13 (left of U1), even pins of J2/J3/J4. Each test point has a short name on the silkscreen next to it (DA0, AI0, VI0, FB0, CP0, 3V3A, VREF, etc.).

**Assembly order**: solder the parts that sit under the Shrike (U2, C12, R3/R4/C4/C5, D3–D10) first, finish the checks in A, and then fit the 1×19 sockets. Once the sockets are on, these parts are hard to reach.

**The PMOD is also used**: fit a 2×6 female socket (8.5 mm high) on this board, and solder a 2×6 male pin header facing down onto the Shrike's PMOD. The FPGA analog signals pass through the PMOD.

### A. Power off (after assembly, before plugging in the Shrike. MOD1 An / Bn = pin n of the J2 / J4 socket (left / right row of the Shrike), PMOD Pn = pin n of the 2×6 socket (same numbering as the Shrike's PMOD))

1. **Short check**: MOD1 A2/B2 (+3V3) ↔ A8/B7 (GND), TP1 (3V3_A) ↔ GND, TP2 (VREF) ↔ GND. None of them may be shorted (a resistance that rises slowly as capacitors charge is normal).
2. **Resistance check** (DMM, approximate):
   - TP1 ↔ TP2 ≈ 10 kΩ (R1), TP2 ↔ GND ≈ 10 kΩ (R2)
   - PMOD P7 (ADC0_FB) ↔ TP14 (VINT0) ≈ 47 kΩ, U2-7 ↔ TP14 ≈ 47 kΩ
   - PMOD P10 (ADC1_FB) ↔ TP15 ≈ 47 kΩ, U2-8 ↔ TP15 ≈ 47 kΩ
   - J2-5 (ADC0_IN) ↔ GND ≈ 1 MΩ, J2-5 ↔ U2-5 ≈ 10 kΩ. J2-7 ↔ GND ≈ 1 MΩ, J2-7 ↔ U2-10 ≈ 10 kΩ
   - PMOD P5 (DAC0) ↔ U2-3 ≈ 10 kΩ, U2-1 ↔ J2-1 ≈ 100 Ω. PMOD P6 (DAC1) ↔ U2-12 ≈ 10 kΩ, U2-14 ↔ J2-3 ≈ 100 Ω
   - U2-1 ↔ U2-2, U2-6 ↔ U2-7, U2-8 ↔ U2-9, U2-13 ↔ U2-14 have continuity (follower feedback)
   - PMOD P8 (ADC0_CMP) ↔ U1-1 (OUT A) ≈ 33 Ω, PMOD P9 (ADC1_CMP) ↔ U1-7 (OUT B) ≈ 33 Ω. U1-6 is a comparator input (VINT of ADC1), so it reads a high value in the 47 kΩ range
   - PMOD P3/P4 ↔ GND have continuity. P1/P2 (3V3), P11/P12 (F15/F14) and MOD1 A14–A19 are not connected to anything
3. **Swap check**: the pairs PMOD P8 / P7 and P9 / P10 are as listed above (if CMP and FB are swapped, the FPGA outputs fight the comparator outputs).
4. The pin 1 mark of U1 (TLV3202, SOIC-8) matches the pin 1 dot of the part. Check the pin 1 orientation of U2 (MCP6004, SOIC-14) too.
5. Orientation of D11/D12 (1N4148W): cathode (band) toward +3V3. On the DMM diode range, U2-5 → +3V3 conducts forward (about 0.6 V) and the reverse is open. If fitted backwards, the U2 input is pulled up from +3V3 through 10 kΩ to about 2.7 V or more, and low voltages cannot be read.
6. **Mode switch**: with SW1-1 ON, MOD1 A3 (GPIO5) ↔ GND has continuity; with it OFF, A3 ↔ +3V3 ≈ 10 kΩ. Same for SW1-2 and A4 (GPIO6).
7. **Digital I/O**: the odd pins of J3 ↔ MOD1 B11, B10, B9, B8, B6, B5, B4, B3 are each about 100 Ω (DIN0..7). The odd pins of J4 (1, 3, … 15) ↔ A11, A12, B18, B17, B16, B15, B14, B12 are each about 33 Ω (DOUT0..7). No shorts between neighbouring pins or to GND.

### B. Power on

Plug in the Shrike, flash the firmware, set both SW1 switches OFF (full mode) and connect USB.

1. TP1 (3V3_A) = 3.3 V ±3%, TP2 (VREF) = 1/2 of TP1 ±0.2% (with 0.1% resistors).
2. U1 and U2 do not get hot (U1 typ 3.2 mA, U2 about 0.4 mA).
3. **Buffer check**: apply 1.0 V to J2-5 and U2-7 ≈ 1.0 V; leave J2-5 open and U2-7 ≈ 0 V (pulled to GND by 1 MΩ). Check ADC1 the same way with J2-7 → U2-8.

### C. ADC closed loop (for detailed checks)

Read with `replyzer-test` on the PC (`docs/bringup_test.md`). The values shown are **uncalibrated**.

```
replyzer-test info        # current ADC0/ADC1 values (V), SPI frame count, ADC window length
replyzer-test capture     # capture and show ADC mean / min / max
```

First check the following with `info`. If these are off, suspect the FPGA and SPI before the ADC.
- FPGA version 0200, about 50,000 SPI frames/s, ADC window length about 1000 clocks (50 MHz × 20 µs).
- "Comparator input as read by the FPGA": with VIN0/VIN1 at 0 V, CMP is on the High side (around 50% if the loop is running), and it does not stick at 0% / 100% when open or faulty. If voltage reaches the pin but this value is wrong, suspect the I/O Planner assignment (check that all six appear in `build/io_spec_in.txt`).

| VIN0 | Expected (uncalibrated) | RTL simulation prediction (comparator delay 47 ns / 250 ns) | Pass criterion |
|---:|---:|---:|---|
| 0.50 V | 0.50 V | +5 mV / +15 mV | OK if monotonic and within ±30 mV |
| 1.65 V | 1.65 V | 0 mV / 0 mV | |
| 2.80 V | 2.80 V | −5 mV / −15 mV | |

- The predictions are results of `fpga/sim/run_sim.py`. It is a gain error that pulls both ends toward the center, larger for a slower comparator. The offsets of the comparator and U2 (up to about ±10 mV in total) add a constant shift. Both are corrected by the calibration in D.
- If the shrink is well beyond ±30 mV, the effective comparator delay is long. Also look at the VINT ripple at TP14 (predicted about 8.5 mVp-p; about 23 mVp-p at 250 ns delay).
- **Things to observe**:
  - Pulse density at TP7 (FB0, F11): about 50% at VIN0 = 1.65 V, about 85% High at 0.5 V (feedback density = 1 − VIN/3.3 V).
  - Ripple at TP14 (VINT0): around the predicted values above. Hundreds of mV means oscillation or wrong polarity.
  - Ringing at U1-1. Heating of U1.
- If the polarity is reversed (the value moves opposite to the input, or VINT sticks to a rail), suspect swapped CMP/FB wiring.
- Check ADC1 the same way (J2-7, TP8 = FB1, TP15 = VINT1, U1-7).

### D. Assembly check / calibration (Replyzer)

Connect with Replyzer and open "Assembly check / calibration…" in the toolbar. Follow §9 of the Replyzer user manual.

- **DIO check**: connect J4 → J3 with jumper wires, same number to same number. Open, swapped and shorted channels are shown per channel.
- **Analog check**: short JP1 and JP2 with solder (DAC0 → ADC0, DAC1 → ADC1); DA outputs 0.5 / 1.65 / 2.8 V and AD reads them back. OK if the difference is within 0.1 V.
- **Calibration**: measure the DA outputs (TP3/TP4) with a DMM and enter them; a two-point DA and AD calibration is made and saved to the flash of the board (Shrike).

When finished, always return JP1/JP2 to OPEN.

To check DA alone (JP OPEN), use `replyzer-test da-steps --hold 5` to output 0 / 0.825 / 1.65 / 2.475 / 3.3 V for 5 s each, and measure TP3/TP4 with a DMM. OK if 0.825 / 1.650 / 2.475 V are within ±1% (the ends are excluded because the U2 output cannot swing closer than 25 mV to the supply rails).

### E. Digital I/O (for detailed checks)

1. **Loopback**: connect J4 (DOUTn) → J3 (DINn) with jumper wires and run `replyzer-test all` (info, loopback, trigger, proto, capture). OK if there are 0 FAILs. J3 and J4 are side by side on the top edge, both numbered 7..0 from the left (silkscreen DI7/DI0, DO7/DO0). See `docs/bringup_test.md` for what each test does.
2. **Waveforms**: look at DOUTn on J4 with an oscilloscope and check overshoot and ringing with the 33 Ω series resistor. Use a short GND lead (even pin) when measuring.
3. **Inputs**: feed an external 3.3 V signal into DINn and check the waveform in Replyzer. **Do not apply 5 V signals**. Power the Shrike before the signal source.
4. **Mode switch**: the mode is read only once at startup, so replug USB after changing it. `replyzer-test info` shows the operating mode.
   - Fast DI mode (SW1-1 ON): feed an external 3.3 V signal into DIN and check that Replyzer shows the waveform at 20 ns resolution. DO, AD and DA are not available.
   - sigrok compatible mode (SW1-2 ON): check that PulseView / sigrok-cli can connect. See "Operating modes" in the repository README.

### F. Isolating faults when AD/DA cannot be read

The AD/DA loop is "DA output → J2 → input protection and filter → U2 buffer → R_IN → integration node ← R_FB ← FPGA FB output, integration node → comparator → FPGA CMP input". Where it stops can roughly be told from the combination of the AD value and the comparator value ("Comparator input as read by the FPGA" in `replyzer-test info`).

#### 1. First decide whether DA or AD is at fault

1. Check DA alone: keep an output with `replyzer-test da 2.5 --ch C` and measure TP3 (DA0) / TP4 (DA1) or the DA pins of J2 with a multimeter. If it matches the setting, DA is fine.
2. Check by swapping: connect DA0 → AD1 and DA1 → AD0 and run `replyzer-test da-steps --ch C --levels 0,0.8,1.65,2.5,3.3` for both channels. Each step shows AD0/AD1 and the comparator values. **If the same AD fails whichever DA is connected, the fault is on the AD side; if the same DA fails whichever AD it is connected to, the fault is on the DA side.**
3. When using JP1/JP2 (solder jumpers for DA → AD loopback), do not also connect jumper wires in parallel.

#### 2. Likely causes from AD symptoms

| Symptom | Likely state | Where to measure |
|---|---|---|
| **AD stays at about 1.65 V**. CMP swings around 50% | The loop runs, but no current comes from the input side (the input looks like 1.65 V). **Open between U2 output → R_IN (R5/R10)**, R_IN lifted, or a solder bridge on R_IN | Compare ADC_AA (C10/D11 or C11/D12) with the BUF side of R_IN. If AA follows the input and the BUF side is about 1.6 V, U2 pin 7 (ch0) / pin 8 (ch1) ↔ R5/R10 is open |
| AD stays at about 0 V, CMP 100% | The input is 0 V (with nothing connected, R30/R31 1 MΩ pull it to 0 V). Or an open between ADC_IN → R_AA, or C10/C11 shorted | TP5/TP6 (ADC_IN), both ends of R28/R29, C10/C11 |
| AD stays at about 3.3 V, CMP 0% | The input is 3.3 V or more, or ADC_AA is shorted to 3V3 (D11/D12 shorted or reversed) | ADC_AA voltage, orientation of D11/D12 (cathode toward +3V3) |
| AD jumps randomly regardless of the input. TP9/TP10 (comparator outputs) follow the input, but the CMP ratio read by the FPGA does not match | The FPGA cannot read the CMP pin. Missing I/O Planner assignment, PMOD P8/P9 soldering | The assignment under "FPGA bitstream" in the repository README and `ffpga/build/io_spec_in.txt`, continuity of PMOD P8 (F10) / P9 (F13) ↔ R7/R8 |
| CMP sticks at 0% / 100% and TP7/TP8 (FB) do not move (stay at 0 V or 3.3 V) | The FPGA is not driving FB. Missing I/O Planner assignment, PMOD P7/P10 soldering | adc_feedback in `io_spec_in.txt`, continuity of PMOD P7 (F11) / P10 (F12) ↔ R6/R9 |
| TP14/TP15 (integration node) stick at 0 V or 3.3 V | The integrator loop is broken. R_FB (R6/R9) lifted, C_INT (C6/C8) shorted | Both ends of R6/R9, C6/C8 |
| Low voltages read correctly, but high voltages read near 0 V | DA may not be outputting on the high side. Measure DA alone first (§1-1) | Measure TP3/TP4 for each DA setting |

Multimeter guide (2.5 V input, normal operation): ADC_IN, ADC_AA and ADC_BUF are about 2.5 V, the integration node (TP14/TP15) is about 1.65 V, and FB and CMP both show their average on a multimeter (FB about 0.8 V at 2.5 V input). If FB and CMP average 1.65 V, the loop is balanced with no input (first row of the table above).

#### 3. Likely causes from DA symptoms

| Symptom | Likely state | Where to measure |
|---|---|---|
| DA stays at 0 V | The FPGA is not driving the DAC pin (I/O Planner, PMOD P5/P6 soldering), or R3/R4 lifted | PMOD P5 (F9) / P6 (F8), both ends of R3/R4, C4/C5 |
| DA is a constant value different from the setting | The U2A/U2D output does not reach R26/R27, or an open on the U2 input side | Compare DAC_RC (C4/C5) with DAC_BUF (U2 side of R26/R27) |
| DA almost matches but clips at the ends | The U2 output only swings to within 25 mV of the supply (by specification) | OK if 0.825 / 1.65 / 2.475 V are within ±1% (§D) |

#### 4. U2 is under the Shrike

With the Shrike plugged in, a multimeter cannot reach the U2 pins. The same signals can be measured at these pads.

| Signal | ch0 | ch1 |
|---|---|---|
| ADC_IN | TP5, J2 side of R28 | TP6, J2 side of R29 |
| ADC_AA (U2 + input) | C10, anode of D11 | C11, anode of D12 |
| ADC_BUF (U2 output) | U2 side of R5 | U2 side of R10 |
| VINT (integration node) | TP14, integration-node side of R5/R6 | TP15, integration-node side of R9/R10 |
| DAC_BUF (U2 output) | U2 side of R26 | U2 side of R27 |

If ADC_AA and ADC_BUF differ, the cause is around U2. To check continuity of the U2 pins themselves or to rework the soldering, remove the Shrike (power also comes from the Shrike, so the board cannot be powered then).

---

<a id="日本語"></a>

## 日本語

組み立てたキャリア基板を、外側から順に確認します。各段で期待値から外れたら、そこで止めて原因を調べてください。
ふつうの組立確認と校正だけなら、A・B の後に Replyzer の「組立チェック・校正」（D）を行えば十分です。
C と E は、問題が出たときや、もっと細かく確かめたいとき向けです。

測定器の想定：DMM（テスター）。C と E の一部はオシロスコープ（≥100MHz、10:1 プローブ、短い GND スプリング）と可変電圧源を使います。
GND の取り所：TP11/TP12（左下）、TP13（U1 の左）、J2/J3/J4 の偶数ピン。テストポイントの横に短い名前（DA0, AI0, VI0, FB0, CP0, 3V3A, VREF など）をシルクで入れています。

**組立順**：Shrike の下に入る部品（U2、C12、R3/R4/C4/C5、D3〜D10）を先にはんだ付けし、A のチェックを済ませてから 1×19 ソケットを付けてください。ソケットを付けた後は、これらの部品に手が届きにくくなります。

**PMOD も使います**：本基板に 2×6 のメスソケット（高さ 8.5mm）を付け、Shrike の PMOD には 2×6 のオスピンヘッダを下向きにはんだ付けします。FPGA のアナログの信号は PMOD を通ります。

### A. 電源 OFF（部品実装後、Shrike を挿す前。MOD1 An / Bn = J2 / J4 ソケット（Shrike の左列 / 右列）の n 番、PMOD Pn = 2×6 ソケットの n 番（Shrike の PMOD と同じ番号））

1. **ショート確認**：MOD1 A2/B2（+3V3）↔ A8/B7（GND）、TP1（3V3_A）↔ GND、TP2（VREF）↔ GND。いずれもショートしていないこと（コンデンサ充電で抵抗値が徐々に上がるのは正常）。
2. **抵抗値確認**（DMM、目安）：
   - TP1 ↔ TP2 ≈ 10kΩ（R1）、TP2 ↔ GND ≈ 10kΩ（R2）
   - PMOD P7（ADC0_FB）↔ TP14（VINT0）≈ 47kΩ、U2-7 ↔ TP14 ≈ 47kΩ
   - PMOD P10（ADC1_FB）↔ TP15 ≈ 47kΩ、U2-8 ↔ TP15 ≈ 47kΩ
   - J2-5（ADC0_IN）↔ GND ≈ 1MΩ、J2-5 ↔ U2-5 ≈ 10kΩ。J2-7 ↔ GND ≈ 1MΩ、J2-7 ↔ U2-10 ≈ 10kΩ
   - PMOD P5（DAC0）↔ U2-3 ≈ 10kΩ、U2-1 ↔ J2-1 ≈ 100Ω。PMOD P6（DAC1）↔ U2-12 ≈ 10kΩ、U2-14 ↔ J2-3 ≈ 100Ω
   - U2-1 ↔ U2-2、U2-6 ↔ U2-7、U2-8 ↔ U2-9、U2-13 ↔ U2-14 が導通（フォロワの帰還）
   - PMOD P8（ADC0_CMP）↔ U1-1（OUT A）≈ 33Ω、PMOD P9（ADC1_CMP）↔ U1-7（OUT B）≈ 33Ω。U1-6 は比較器の入力（ADC1 の VINT）なので、ここは 47kΩ 系の高い値になります
   - PMOD P3/P4 ↔ GND が導通。P1/P2（3V3）、P11/P12（F15/F14）、MOD1 A14〜A19 はどこにもつながっていないこと
3. **取り違え確認**：PMOD P8 と P7、P9 と P10 の組み合わせが上の通りであること（CMP と FB が逆だと、FPGA 出力と比較器出力がぶつかります）。
4. U1（TLV3202、SOIC-8）の pin1 マークと実物の pin1 ドットの向きが合っていること。U2（MCP6004、SOIC-14）も pin1 の向きを確認します。
5. D11/D12（1N4148W）の向き：カソード（帯）が +3V3 側。DMM のダイオードレンジで U2-5 → +3V3 が順方向（約 0.6V）、逆は開放。逆に付けると、U2 の入力が +3V3 から 10kΩ 経由で約 2.7V 以上に引き上げられ、低い電圧が読めません。
6. **モードスイッチ**：SW1-1 ON のとき MOD1 A3（GPIO5）↔ GND が導通、OFF のとき A3 ↔ +3V3 ≈ 10kΩ。SW1-2 と A4（GPIO6）も同様。
7. **デジタル I/O**：J3 の奇数ピン ↔ MOD1 の B11, B10, B9, B8, B6, B5, B4, B3 が、それぞれ 約100Ω であること（DIN0..7）。J4 の奇数ピン（1, 3, … 15）↔ A11, A12, B18, B17, B16, B15, B14, B12 が、それぞれ 約33Ω であること（DOUT0..7）。隣のピン同士や GND とショートしていないこと。

### B. 通電

Shrike を挿してファームを書き込み、SW1 は両方 OFF（全機能モード）にして USB をつなぎます。

1. TP1（3V3_A）= 3.3V ±3%、TP2（VREF）= TP1 の 1/2 ±0.2%（0.1% 抵抗の場合）。
2. U1・U2 が発熱していないこと（U1 は typ 3.2mA、U2 は 約 0.4mA）。
3. **バッファの確認**：J2-5 に 1.0V を入れて U2-7 ≈ 1.0V、J2-5 を開放して U2-7 ≈ 0V（1MΩ で GND）。ADC1 は J2-7 → U2-8 で同様に確認します。

### C. ADC の閉ループ（細かく確かめるとき）

PC の `replyzer-test`（`docs/bringup_test.md`）で読みます。表示は**校正前の値**です。

```
replyzer-test info        # ADC0/ADC1 の現在値（V）、SPI フレームの回数、ADC の窓長
replyzer-test capture     # 取得して ADC の平均・最小・最大
```

まず `info` で次を確認します。ここが外れていたら、ADC より先に FPGA と SPI を疑ってください。
- FPGA 版 0200、SPI フレーム 約 50,000 回/s、ADC の窓長 約 1000 クロック（50MHz × 20µs）。
- 「比較器の入力を FPGA が読んだ値」：VIN0/VIN1 を 0V にすると CMP が High 側（ループが動いていれば 50% 前後の値）、開放や異常で 0% / 100% に張り付かないこと。ピンに電圧が来ているのにここがおかしいときは、I/O Planner の割り当てを疑ってください（`build/io_spec_in.txt` に 6 本とも載っているか）。

| VIN0 | 期待値（校正前） | RTL シミュレーションの予想（比較器遅延 47ns / 250ns） | 判定 |
|---:|---:|---:|---|
| 0.50V | 0.50V | +5mV / +15mV | 単調増加で、差が ±30mV 以内なら OK |
| 1.65V | 1.65V | 0mV / 0mV | |
| 2.80V | 2.80V | −5mV / −15mV | |

- 予想は `fpga/sim/run_sim.py` の結果です。両端が中央に向かって縮むゲイン誤差で、比較器が遅いほど大きくなります。比較器と U2 のオフセット（合計 最大 約 ±10mV）が一定のずれとして加わります。どちらも D の校正で補正します。
- 縮みが ±30mV を大きく超えるときは、比較器の実効遅延が長いということです。TP14 の VINT リップル（予想 約 8.5mVp-p、遅延 250ns で 約 23mVp-p）も見てください。
- **観測項目**：
  - TP7（FB0、F11）のパルス密度：VIN0 = 1.65V で約 50%、0.5V で約 85% High（帰還の密度 = 1 − VIN/3.3V）。
  - TP14（VINT0）のリップル：上の予想値程度。数百mV あるなら発振か極性の誤りです。
  - U1-1 のリンギング。U1 の発熱。
- 極性が逆の場合（値が入力と逆に動く、または VINT がレールに張り付く）は、CMP/FB の配線取り違えを疑ってください。
- ADC1 も同じ手順で確認します（J2-7、TP8 = FB1、TP15 = VINT1、U1-7）。

### D. 組立チェック・校正（Replyzer）

Replyzer で接続し、ツールバーの「組立チェック・校正…」を開きます。手順は Replyzer の取扱説明書 §9 のとおりです。

- **DIO チェック**：J4 → J3 を同じ番号どうしジャンパ線でつなぎます。未接続・取り違え・ショートを ch ごとに表示します。
- **アナログチェック**：JP1・JP2 をはんだでショートし（DAC0 → ADC0、DAC1 → ADC1）、DA に 0.5 / 1.65 / 2.8V を出して AD で読み戻します。差が 0.1V 以内なら OK です。
- **校正**：DA の出力（TP3/TP4）を DMM で測って入力すると、DA と AD の 2 点校正をして、校正値を基板（Shrike）のフラッシュに保存します。

確認が終わったら JP1/JP2 を必ず OPEN に戻してください。

DA を単体で確かめるときは（JP は OPEN）、`replyzer-test da-steps --hold 5` で 0 / 0.825 / 1.65 / 2.475 / 3.3V を 5 秒ずつ出し、TP3/TP4 を DMM で測ります。0.825 / 1.650 / 2.475V で ±1% 以内なら OK です（両端は U2 の出力が電源から 25mV 以内まで振れないので外します）。

### E. デジタル I/O（細かく確かめるとき）

1. **ループバック**：J4（DOUTn）→ J3（DINn）をジャンパ線でつなぎ、`replyzer-test all` を実行します（info・loopback・trigger・proto・capture）。FAIL が 0 なら OK です。J3 と J4 は上辺に並んでいて、どちらも左から 7..0 です（シルクの DI7/DI0、DO7/DO0）。各テストの内容は `docs/bringup_test.md` を見てください。
2. **波形**：J4 の DOUTn をオシロで見て、33Ω 直列でのオーバーシュートとリンギングを確認します。測るときは、短い GND リード（偶数ピン）を使ってください。
3. **入力**：外部の 3.3V 信号源から DINn に入れて、Replyzer で波形を確認します。**5V 信号は入れないでください**。信号源より先に Shrike を通電してください。
4. **モードスイッチ**：モードは起動時に 1 回だけ読むので、切り替えたら USB を挿し直します。`replyzer-test info` に動作モードが出ます。
   - 高速 DI モード（SW1-1 ON）：外部の 3.3V 信号を DIN に入れ、Replyzer で 20ns 単位の波形が見えること。DO・AD・DA は使えません。
   - sigrok 互換モード（SW1-2 ON）：PulseView / sigrok-cli で接続できること。手順はリポジトリの README の「動作モード」。

### F. AD/DA が読めないときの切り分け

AD/DA のループは「DA の出力 → J2 → 入力保護・フィルタ → U2 バッファ → R_IN → 積分点 ← R_FB ← FPGA の FB 出力、積分点 → 比較器 → FPGA の CMP 入力」です。どこで止まっているかは、AD の値と比較器の値（`replyzer-test info` の「比較器の入力を FPGA が読んだ値」）の組み合わせで、おおよそ分かります。

#### 1. まず DA と AD のどちらが悪いかを分ける

1. DA を単体で確かめる：`replyzer-test da 2.5 --ch C` で出したまま、TP3（DA0）/ TP4（DA1）または J2 の DA ピンをテスターで測ります。設定どおりなら DA は正常です。
2. 入れ替えて確かめる：DA0 → AD1、DA1 → AD0 とつなぎ替えて `replyzer-test da-steps --ch C --levels 0,0.8,1.65,2.5,3.3` を両チャンネルで実行します。各段で AD0/AD1 と比較器の値が出ます。**つなぐ DA を替えても同じ AD が読めなければ AD 側、つなぐ AD を替えても同じ DA が読めなければ DA 側**です。
3. JP1/JP2（DA → AD のループバック用はんだジャンパ）を使う場合は、ジャンパ線と二重につながないようにします。

#### 2. AD の症状からの予想

| 症状 | 考えられる状態 | 測る場所 |
|---|---|---|
| **AD が約 1.65 V のまま動かない**。CMP は 50% 前後で揺れる | ループは回っているが、入力側から電流が入っていない（入力が 1.65 V 相当）。**U2 の出力 → R_IN（R5/R10）の断線**、R_IN の浮き、R_IN のはんだブリッジ | ADC_AA（C10/D11 または C11/D12）と R_IN の BUF 側を比べる。AA が入力どおりで BUF 側が約 1.6 V なら、U2 の 7 番（ch0）/ 8 番（ch1）ピン ↔ R5/R10 の断線 |
| AD が約 0 V のまま、CMP 100% | 入力が 0 V（何もつながっていないと R30/R31 の 1 MΩ で 0 V）。または ADC_IN → R_AA の途中で断線、C10/C11 のショート | TP5/TP6（ADC_IN）、R28/R29 の両端、C10/C11 |
| AD が約 3.3 V のまま、CMP 0% | 入力が 3.3 V 以上、または ADC_AA が 3V3 側にショート（D11/D12 のショート・向き違い） | ADC_AA の電圧、D11/D12 の向き（カソードが +3V3 側） |
| AD が入力に関係なくでたらめに揺れる。TP9/TP10（比較器の出力）は入力に応じて変わるのに、FPGA が読んだ CMP の割合が合わない | FPGA が CMP ピンを読めていない。I/O Planner の割り当て漏れ、PMOD P8/P9 のはんだ | リポジトリの README の「FPGA のビットストリーム」の割り当てと `ffpga/build/io_spec_in.txt`、PMOD P8（F10）/ P9（F13）↔ R7/R8 の導通 |
| CMP が 0% / 100% に張り付き、TP7/TP8（FB）が動かない（0 V か 3.3 V のまま） | FPGA が FB を出力していない。I/O Planner の割り当て漏れ、PMOD P7/P10 のはんだ | `io_spec_in.txt` の adc_feedback、PMOD P7（F11）/ P10（F12）↔ R6/R9 の導通 |
| TP14/TP15（積分点）が 0 V や 3.3 V に張り付く | 積分のループが切れている。R_FB（R6/R9）の浮き、C_INT（C6/C8）のショート | R6/R9 の両端、C6/C8 |
| 低い電圧は読めるが、高い電圧で 0 V 付近になる | DA の出力が高い側で出ていない可能性。まず DA を単体で測る（§1-1） | TP3/TP4 を DA の設定ごとに測る |

テスターで測るときの目安（入力 2.5 V、正常時）：ADC_IN・ADC_AA・ADC_BUF は 約 2.5 V、積分点（TP14/TP15）は 約 1.65 V、FB と CMP はどちらもテスターでは平均値（入力 2.5 V で FB 約 0.8 V）に見えます。FB と CMP が平均 1.65 V なら、ループが入力なしで釣り合っています（上の表の 1 行目）。

#### 3. DA の症状からの予想

| 症状 | 考えられる状態 | 測る場所 |
|---|---|---|
| DA が 0 V のまま | FPGA が DAC ピンを出力していない（I/O Planner、PMOD P5/P6 のはんだ）、または R3/R4 の浮き | PMOD P5（F9）/ P6（F8）、R3/R4 の両端、C4/C5 |
| DA が設定と違う一定値 | U2A/U2D の出力が R26/R27 に届いていない、または U2 の入力側の断線 | DAC_RC（C4/C5）と DAC_BUF（R26/R27 の U2 側）を比べる |
| DA がほぼ合うが端で頭打ち | U2 の出力は電源から 25 mV 以内までしか振れない（仕様） | 0.825 / 1.65 / 2.475 V で ±1% 以内なら OK（§D） |

#### 4. U2 は Shrike の下にある

U2 のピンには、Shrike を挿したままではテスターが当たりません。同じ信号は次のパッドで測れます。

| 信号 | ch0 | ch1 |
|---|---|---|
| ADC_IN | TP5、R28 の J2 側 | TP6、R29 の J2 側 |
| ADC_AA（U2 の + 入力） | C10、D11 のアノード | C11、D12 のアノード |
| ADC_BUF（U2 の出力） | R5 の U2 側 | R10 の U2 側 |
| VINT（積分点） | TP14、R5/R6 の積分点側 | TP15、R9/R10 の積分点側 |
| DAC_BUF（U2 の出力） | R26 の U2 側 | R27 の U2 側 |

ADC_AA と ADC_BUF の電圧が違えば U2 周りが原因です。U2 のピン自体の導通を見るときやはんだを直すときは、Shrike を外します（電源も Shrike から来るので、そのときは通電できません）。
