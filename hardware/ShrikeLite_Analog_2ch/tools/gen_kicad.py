# -*- coding: utf-8 -*-
"""ShrikeLite_Analog_2ch: KiCad project generator (library, schematic, BOM).

    python tools/gen_kicad.py          (any Python 3.8+, KiCad 10 installed)

The schematic (one flat sheet, parts joined by drawn wires) and BOM.csv are
generated from the PARTS net table + the draw() layout below. After writing,
the netlist exported by kicad-cli is compared pin by pin with PARTS. The project library (lib/ShrikeAnalog.*) contains the Shrike
Lite module symbol + footprint, the TLV3202 (SOIC-8) comparator symbol and
copies of the KiCad standard parts that are used.

PCB generation is intentionally not part of this script yet: the board turned
into a Shrike Lite carrier (digital I/O + analog), so the layout is redone
after the schematic is reviewed.
"""
import csv
import math
import os
import re
import shutil
import sys
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
PRJ_DIR = os.path.dirname(HERE)
PRJ = "ShrikeLite_Analog_2ch"
LIB = "ShrikeAnalog"
LIB_DIR = os.path.join(PRJ_DIR, "lib")
KICAD_SHARE = os.environ.get("KICAD_SHARE", r"C:/Program Files/KiCad/10.0/share/kicad")
STD_SYM = os.path.join(KICAD_SHARE, "symbols")
STD_FP = os.path.join(KICAD_SHARE, "footprints")

NS = uuid.UUID("6b1d3a52-6f0e-4b8e-9a63-5a8e2c1f0b10")

def uid(*names):
    return str(uuid.uuid5(NS, "/".join(str(n) for n in names)))


# ---------------------------------------------------------------------------
# Library: symbols copied from KiCad standard libs + project-specific TLV3202
# ---------------------------------------------------------------------------
STD_SYMBOLS = [
    # (std lib, symbol name)
    ("Device", "R"),
    ("Device", "C"),
    ("Device", "FerriteBead_Small"),
    ("Device", "D_TVS"),
    ("Device", "D"),
    ("Connector_Generic", "Conn_01x08"),
    ("Connector_Generic", "Conn_02x08_Odd_Even"),
    ("Connector", "TestPoint"),
    ("Jumper", "SolderJumper_2_Open"),
    ("Switch", "SW_DIP_x02"),
]
POWER_SYMBOLS = ["GND", "+3V3", "PWR_FLAG"]

CMP_SYM = "TLV3202AIDR"
# TI TLV3202 dual comparator, SOIC-8 (D). Pinout = TI SBOS561C Figure 5-2 / Pin Functions table
# (standard dual pinout): 1 1OUT, 2 1IN-, 3 1IN+, 4 GND, 5 2IN+, 6 2IN-, 7 2OUT, 8 VCC.
# Units: A = ch0, B = ch1, C = supply. Replaced TLV3502AID (4.5ns, ~JPY1,091/pc at DigiKey) in rev0.5:
# 47ns is enough with C_INT = 1nF (tools/loop_sim.py) and it costs ~JPY381 (cut tape, qty 1).
CMP_SYMBOL = """\t(symbol "TLV3202AIDR"
\t\t(pin_names (offset 0.254))
\t\t(exclude_from_sim no)
\t\t(in_bom yes)
\t\t(on_board yes)
\t\t(property "Reference" "U" (at 0 7.62 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "TLV3202AIDR" (at 0 -7.62 0) (effects (font (size 1.27 1.27))))
\t\t(property "Footprint" "ShrikeAnalog:SOIC-8_3.9x4.9mm_P1.27mm" (at 0 -13.97 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Datasheet" "https://www.ti.com/lit/gpn/TLV3202" (at 0 -16.51 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Description" "Dual 40ns rail-to-rail push-pull comparator, 2.7-5.5V, SOIC-8. Pinout per TI SBOS561C (1 1OUT, 2 1IN-, 3 1IN+, 4 GND, 5 2IN+, 6 2IN-, 7 2OUT, 8 VCC)" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "ki_keywords" "comparator dual push-pull TLV3202" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(symbol "TLV3202AIDR_1_1"
\t\t\t(polyline (pts (xy -5.08 5.08) (xy 5.08 0) (xy -5.08 -5.08) (xy -5.08 5.08)) (stroke (width 0.254) (type default)) (fill (type background)))
\t\t\t(pin input line (at -7.62 2.54 0) (length 2.54) (name "-" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
\t\t\t(pin input line (at -7.62 -2.54 0) (length 2.54) (name "+" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27)))))
\t\t\t(pin output line (at 7.62 0 180) (length 2.54) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
\t\t)
\t\t(symbol "TLV3202AIDR_2_1"
\t\t\t(polyline (pts (xy -5.08 5.08) (xy 5.08 0) (xy -5.08 -5.08) (xy -5.08 5.08)) (stroke (width 0.254) (type default)) (fill (type background)))
\t\t\t(pin input line (at -7.62 2.54 0) (length 2.54) (name "+" (effects (font (size 1.27 1.27)))) (number "5" (effects (font (size 1.27 1.27)))))
\t\t\t(pin input line (at -7.62 -2.54 0) (length 2.54) (name "-" (effects (font (size 1.27 1.27)))) (number "6" (effects (font (size 1.27 1.27)))))
\t\t\t(pin output line (at 7.62 0 180) (length 2.54) (name "~" (effects (font (size 1.27 1.27)))) (number "7" (effects (font (size 1.27 1.27)))))
\t\t)
\t\t(symbol "TLV3202AIDR_3_1"
\t\t\t(rectangle (start -2.54 2.54) (end 2.54 -2.54) (stroke (width 0.254) (type default)) (fill (type background)))
\t\t\t(pin power_in line (at 0 5.08 270) (length 2.54) (name "V+" (effects (font (size 1.016 1.016)))) (number "8" (effects (font (size 1.27 1.27)))))
\t\t\t(pin power_in line (at 0 -5.08 90) (length 2.54) (name "V-" (effects (font (size 1.016 1.016)))) (number "4" (effects (font (size 1.27 1.27)))))
\t\t)
\t\t(embedded_fonts no)
\t)
"""

OPA_SYM = "MCP6004-I_SL"
# Microchip MCP6004 quad RRIO op amp, SOIC-14 (SL). Standard quad pinout (= KiCad Amplifier_Operational:MCP6004):
# 1 OUTA, 2 -INA, 3 +INA, 4 VDD, 5 +INB, 6 -INB, 7 OUTB, 8 OUTC, 9 -INC, 10 +INC, 11 VSS, 12 +IND, 13 -IND, 14 OUTD.
# Units: A = DAC0 buffer, B = ADC0 buffer, C = ADC1 buffer, D = DAC1 buffer, E = supply.
def opa_symbol():
    def amp(unit, plus, minus, out):
        return (f'\t\t(symbol "{OPA_SYM}_{unit}_1"\n'
                '\t\t\t(polyline (pts (xy -5.08 5.08) (xy 5.08 0) (xy -5.08 -5.08) (xy -5.08 5.08)) (stroke (width 0.254) (type default)) (fill (type background)))\n'
                f'\t\t\t(pin input line (at -7.62 2.54 0) (length 2.54) (name "+" (effects (font (size 1.27 1.27)))) (number "{plus}" (effects (font (size 1.27 1.27)))))\n'
                f'\t\t\t(pin input line (at -7.62 -2.54 0) (length 2.54) (name "-" (effects (font (size 1.27 1.27)))) (number "{minus}" (effects (font (size 1.27 1.27)))))\n'
                f'\t\t\t(pin output line (at 7.62 0 180) (length 2.54) (name "~" (effects (font (size 1.27 1.27)))) (number "{out}" (effects (font (size 1.27 1.27)))))\n'
                '\t\t)\n')
    units = "".join(amp(u, *OPA_UNITS[u]) for u in (1, 2, 3, 4))
    return f"""\t(symbol "{OPA_SYM}"
\t\t(pin_names (offset 0.254))
\t\t(exclude_from_sim no)
\t\t(in_bom yes)
\t\t(on_board yes)
\t\t(property "Reference" "U" (at 0 7.62 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "MCP6004-I/SL" (at 0 -7.62 0) (effects (font (size 1.27 1.27))))
\t\t(property "Footprint" "{LIB}:SOIC-14_3.9x8.7mm_P1.27mm" (at 0 -13.97 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Datasheet" "https://www.microchip.com/en-us/product/MCP6004" (at 0 -16.51 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Description" "Quad 1MHz rail-to-rail in/out op amp, 1.8-6V, SOIC-14. 1 OUTA, 2 -INA, 3 +INA, 4 VDD, 5 +INB, 6 -INB, 7 OUTB, 8 OUTC, 9 -INC, 10 +INC, 11 VSS, 12 +IND, 13 -IND, 14 OUTD" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "ki_keywords" "op amp quad rail-to-rail MCP6004" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
{units}\t\t(symbol "{OPA_SYM}_5_1"
\t\t\t(rectangle (start -2.54 2.54) (end 2.54 -2.54) (stroke (width 0.254) (type default)) (fill (type background)))
\t\t\t(pin power_in line (at 0 5.08 270) (length 2.54) (name "V+" (effects (font (size 1.016 1.016)))) (number "4" (effects (font (size 1.27 1.27)))))
\t\t\t(pin power_in line (at 0 -5.08 90) (length 2.54) (name "V-" (effects (font (size 1.016 1.016)))) (number "11" (effects (font (size 1.27 1.27)))))
\t\t)
\t\t(embedded_fonts no)
\t)
"""

# Footprints copied verbatim from the KiCad standard library
STD_FOOTPRINTS = [
    ("Resistor_SMD", "R_1206_3216Metric"),
    ("Capacitor_SMD", "C_1206_3216Metric"),
    ("Inductor_SMD", "L_1206_3216Metric"),
    ("Diode_SMD", "D_SOD-123"),
    ("Diode_SMD", "D_SOD-323_HandSoldering"),
    ("Package_SO", "SOIC-8_3.9x4.9mm_P1.27mm"),
    ("Package_SO", "SOIC-14_3.9x8.7mm_P1.27mm"),
    ("Connector_PinHeader_2.54mm", "PinHeader_1x08_P2.54mm_Vertical"),
    ("Connector_PinHeader_2.54mm", "PinHeader_2x08_P2.54mm_Vertical"),
    ("TestPoint", "TestPoint_Pad_D1.5mm"),
    ("TestPoint", "TestPoint_Pad_D1.0mm"),
    ("TestPoint", "TestPoint_THTPad_D2.0mm_Drill1.0mm"),
    ("Jumper", "SolderJumper-2_P1.3mm_Open_RoundedPad1.0x1.5mm"),
    ("Button_Switch_THT", "SW_DIP_SPSTx02_Slide_9.78x7.26mm_W7.62mm_P2.54mm"),
    ("MountingHole", "MountingHole_3.2mm_M3"),           # PCB only (tools/gen_pcb.py)
]

# ---------------------------------------------------------------------------
# Minimal s-expression helpers (only what the generator needs)
# ---------------------------------------------------------------------------
def find_block(text, head):
    """Return (start, end) of the balanced block that begins with `head`."""
    i = text.find(head)
    if i < 0:
        raise KeyError(head)
    depth = 0
    in_str = False
    k = i
    while k < len(text):
        c = text[k]
        if in_str:
            if c == "\\":
                k += 1
            elif c == '"':
                in_str = False
        elif c == '"':
            in_str = True
        elif c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                return i, k + 1
        k += 1
    raise ValueError("unbalanced " + head)


def tokenize(s):
    return re.findall(r'"(?:\\.|[^"\\])*"|\(|\)|[^\s()]+', s)


def parse(s):
    toks = tokenize(s)
    pos = 0

    def rd():
        nonlocal pos
        t = toks[pos]
        pos += 1
        if t == "(":
            lst = []
            while toks[pos] != ")":
                lst.append(rd())
            pos += 1
            return lst
        if t.startswith('"'):
            return t[1:-1]
        return t
    return rd()


def symbol_block(lib, name):
    path = os.path.join(STD_SYM, lib + ".kicad_sym")
    text = open(path, encoding="utf-8").read()
    a, b = find_block(text, f'(symbol "{name}"\n')
    blk = text[a:b]
    if "(extends" in blk:
        raise RuntimeError(f"{lib}:{name} uses extends; flattening not implemented")
    return blk


def symbol_pins(blk):
    """Return {pin_number: (x, y, angle)} in library coordinates (y up)."""
    pins = {}
    for m in re.finditer(r"\(pin \w+ \w+\s*\(at ([-\d.]+) ([-\d.]+) ([-\d.]+)\).*?\(number \"([^\"]*)\"", blk, re.S):
        pins[m.group(4)] = (float(m.group(1)), float(m.group(2)), float(m.group(3)))
    return pins



# ---------------------------------------------------------------------------
# Shrike Lite module (Vicharak Shrike Lite v1 r0.5) as a library part
# ---------------------------------------------------------------------------
# Pad centres read from vicharak-in/shrike hardware/shrike-lite/kicad/v1_r0.5/
# Shrike-lite.kicad_pcb (top view, mm). Pin-number prefix = Shrike PCB header:
#   A = J2 (1x19, left, B-side male pins), B = J4 (1x19, right, B-side male pins),
#   P = J3 (2x6 PMOD, DNP on Shrike; named J5 in the Shrike PDF schematic).
SHRIKE_OUTLINE = (135.776, 75.729, 161.226, 134.279)
SHRIKE_ORIGIN = ((SHRIKE_OUTLINE[0] + SHRIKE_OUTLINE[2]) / 2, (SHRIKE_OUTLINE[1] + SHRIKE_OUTLINE[3]) / 2)
SHRIKE_USB_Y = 80.04
SHRIKE_A = ["VUSB", "3V3", "GP5", "GP6", "GP7", "GP8", "GP9", "GND", "GP10", "GP11",
            "GP14/F18", "GP15/F17", "GND", "F17", "F18", "F0", "F1", "F2", "F7"]
SHRIKE_B = ["VUSB", "3V3", "GP29", "GP28", "GP27", "GP26", "GND", "GP25", "GP24", "GP23",
            "GP22", "GP21", "GND", "GP20", "GP19", "GP18", "GP17", "GP16", "GND"]
SHRIKE_P = ["3V3", "3V3", "GND", "GND", "F9", "F8", "F11", "F10", "F13", "F12", "F15", "F14"]
SHRIKE_PAD_XY = {}
for i in range(19):
    SHRIKE_PAD_XY[f"A{i + 1}"] = (137.071, 86.849 + 2.54 * i)
    SHRIKE_PAD_XY[f"B{i + 1}"] = (159.931, 86.875 + 2.54 * i)
for i in range(6):
    SHRIKE_PAD_XY[f"P{2 * i + 1}"] = (141.95 + 2.54 * i, 132.567)
    SHRIKE_PAD_XY[f"P{2 * i + 2}"] = (141.95 + 2.54 * i, 130.027)

SHRIKE_SYM_NAME = "ShrikeLite_v1r0.5"
SHRIKE_FP_NAME = "Vicharak_ShrikeLite_v1r0.5_Socketed"


def shrike_symbol():
    def pin(num, name, x, y, ang):
        return (f'\t\t\t(pin passive line (at {x:g} {y:g} {ang}) (length 5.08) '
                f'(name "{name}" (effects (font (size 1.27 1.27)))) '
                f'(number "{num}" (effects (font (size 1.27 1.27)))))\n')
    pins = ""
    for i, n in enumerate(SHRIKE_A):
        pins += pin(f"A{i + 1}", n, -22.86, 22.86 - 2.54 * i, 0)
    for i, n in enumerate(SHRIKE_B):
        pins += pin(f"B{i + 1}", n, 22.86, 22.86 - 2.54 * i, 180)
    for i, n in enumerate(SHRIKE_P):
        pins += pin(f"P{i + 1}", n, -13.97 + 2.54 * i, -33.02, 90)
    return f"""\t(symbol "{SHRIKE_SYM_NAME}"
\t\t(pin_names (offset 1.016))
\t\t(exclude_from_sim no)
\t\t(in_bom yes)
\t\t(on_board yes)
\t\t(property "Reference" "MOD" (at -17.78 27.94 0) (effects (font (size 1.27 1.27)) (justify left)))
\t\t(property "Value" "Shrike Lite v1 r0.5" (at 0 27.94 0) (effects (font (size 1.27 1.27)) (justify left)))
\t\t(property "Footprint" "{LIB}:{SHRIKE_FP_NAME}" (at 0 -38.1 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Datasheet" "https://github.com/vicharak-in/shrike/tree/main/hardware/shrike-lite/kicad/v1_r0.5" (at 0 -40.64 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Description" "Vicharak Shrike Lite (RP2040 + Renesas SLG47910 FPGA) v1 r0.5. Pins: A=J2 1x19, B=J4 1x19, P=PMOD 2x6 (PCB J3 / schematic J5). GPn = RP2040 GPIOn, Fn = FPGA F_GPIOn" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "ki_keywords" "Shrike Lite RP2040 SLG47910 FPGA module" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(symbol "{SHRIKE_SYM_NAME}_0_1"
\t\t\t(rectangle (start -17.78 25.4) (end 17.78 -27.94) (stroke (width 0.254) (type default)) (fill (type background)))
\t\t\t(text "USB-C end" (at 0 22.86 0) (effects (font (size 1.27 1.27))))
\t\t\t(text "A = J2, B = J4" (at 0 17.78 0) (effects (font (size 1.016 1.016))))
\t\t\t(text "PMOD J3/J5 = F8-F15" (at 0 -20.32 0) (effects (font (size 1.016 1.016))))
\t\t)
\t\t(symbol "{SHRIKE_SYM_NAME}_1_1"
{pins}\t\t)
\t\t(embedded_fonts no)
\t)
"""


def shrike_footprint():
    ox, oy = SHRIKE_ORIGIN
    x1, y1 = SHRIKE_OUTLINE[0] - ox, SHRIKE_OUTLINE[1] - oy
    x2, y2 = SHRIKE_OUTLINE[2] - ox, SHRIKE_OUTLINE[3] - oy

    def ln(a, b, c, d, layer, w):
        return (f'\t(fp_line (start {a:.3f} {b:.3f}) (end {c:.3f} {d:.3f}) (stroke (width {w:g}) (type solid)) '
                f'(layer "{layer}") (uuid "{uid("shrl", a, b, c, d, layer)}"))\n')

    def rect(a, b, c, d, layer, w):
        return ln(a, b, c, b, layer, w) + ln(c, b, c, d, layer, w) + ln(c, d, a, d, layer, w) + ln(a, d, a, b, layer, w)

    g = rect(x1, y1, x2, y2, "F.Fab", 0.1)
    # Silk: corner marks only (low SMD parts may sit under the plugged-in module)
    s, k = 0.12, 3.0
    for cx, cy, dx, dy in ((x1 - s, y1 - s, 1, 1), (x2 + s, y1 - s, -1, 1), (x1 - s, y2 + s, 1, -1), (x2 + s, y2 + s, -1, -1)):
        g += ln(cx, cy, cx + dx * k, cy, "F.SilkS", 0.12) + ln(cx, cy, cx, cy + dy * k, "F.SilkS", 0.12)
    # Courtyard: the two 1x19 socket strips and the 2x6 PMOD socket; the module itself is ~8.5mm up
    def pad_box(prefix):
        xs = [p[0] - ox for n, p in SHRIKE_PAD_XY.items() if n[0] == prefix]
        ys = [p[1] - oy for n, p in SHRIKE_PAD_XY.items() if n[0] == prefix]
        return min(xs) - 1.5, min(ys) - 1.5, max(xs) + 1.5, max(ys) + 1.5
    for prefix in "ABP":
        g += rect(*pad_box(prefix), "F.CrtYd", 0.05)
    pads = ""
    for num, (px, py) in sorted(SHRIKE_PAD_XY.items(), key=lambda kv: (kv[0][0], int(kv[0][1:]))):
        shape = "rect" if num in ("A1", "B1", "P1") else "circle"
        pads += (f'\t(pad "{num}" thru_hole {shape} (at {px - ox:.3f} {py - oy:.3f}) (size 1.7 1.7) (drill 1) '
                 f'(layers "*.Cu" "*.Mask") (remove_unused_layers no) (uuid "{uid("shrp", num)}"))\n')
    usb = SHRIKE_USB_Y - oy
    return f"""(footprint "{SHRIKE_FP_NAME}"
\t(version 20241229)
\t(generator "shrike_gen")
\t(layer "F.Cu")
\t(descr "Vicharak Shrike Lite v1 r0.5 plugged on top of this board (same plan-view orientation, no mirroring). Pads at Shrike J2/J4 (1x19) and PMOD J3 (2x6) centres from the official KiCad PCB. Fit 2.54mm female sockets (about 8.5 mm high) at A/B (1x19) and at the PMOD (2x6); the Shrike needs a 2x6 male header on its PMOD footprint. Courtyard = socket strips only, so low SMD parts may be placed under the module; F.Fab = Shrike outline 25.45 x 58.55 mm.")
\t(tags "Shrike Lite Vicharak RP2040 SLG47910 module socket")
\t(property "Reference" "REF**" (at 0 {usb + 3:.3f} 0) (layer "F.SilkS") (uuid "{uid("shr", "ref")}") (effects (font (size 1 1) (thickness 0.15))))
\t(property "Value" "{SHRIKE_FP_NAME}" (at 0 0 0) (layer "F.Fab") (uuid "{uid("shr", "val")}") (effects (font (size 1 1) (thickness 0.15))))
\t(attr through_hole)
{g}\t(fp_text user "USB-C" (at 0 {usb:.3f} 0) (layer "F.SilkS") (uuid "{uid("shr", "usb")}") (effects (font (size 1 1) (thickness 0.15))))
\t(fp_text user "Shrike Lite" (at 0 {usb + 8:.3f} 0) (layer "F.Fab") (uuid "{uid("shr", "name")}") (effects (font (size 1 1) (thickness 0.15))))
{pads})
"""


# ---------------------------------------------------------------------------
# Design data
# ---------------------------------------------------------------------------
FP = {
    "R": f"{LIB}:R_1206_3216Metric",
    "C": f"{LIB}:C_1206_3216Metric",
    "L": f"{LIB}:L_1206_3216Metric",
    "D": f"{LIB}:D_SOD-123",
    "D_ESD": f"{LIB}:D_SOD-323_HandSoldering",
    "J1x8": f"{LIB}:PinHeader_1x08_P2.54mm_Vertical",
    "J2x8": f"{LIB}:PinHeader_2x08_P2.54mm_Vertical",
    "TP": f"{LIB}:TestPoint_Pad_D1.5mm",
    "TPS": f"{LIB}:TestPoint_Pad_D1.0mm",
    "TPG": f"{LIB}:TestPoint_THTPad_D2.0mm_Drill1.0mm",
    "JP": f"{LIB}:SolderJumper-2_P1.3mm_Open_RoundedPad1.0x1.5mm",
    "U": f"{LIB}:SOIC-8_3.9x4.9mm_P1.27mm",
    "U14": f"{LIB}:SOIC-14_3.9x8.7mm_P1.27mm",
    "SW": f"{LIB}:SW_DIP_SPSTx02_Slide_9.78x7.26mm_W7.62mm_P2.54mm",
    "MOD": f"{LIB}:{SHRIKE_FP_NAME}",
}

SCH_FILE = PRJ + ".kicad_sch"
ROOT_UUID = uid("root")
TITLE = "Shrike Lite carrier: PIO digital I/O + 2ch DS-DAC / 2ch comparator DS-ADC"

PARTS = {}          # ref -> part; the reference for the BOM and for the netlist check


def part(ref, sym, value, fp, nets, fields=None, dnp=False, nobom=False):
    """nets: {pin: net}; net None = not connected (no-connect flag)."""
    PARTS[ref] = dict(ref=ref, sym=sym, value=value, fp=fp, nets=nets, fields=fields or {}, dnp=dnp, nobom=nobom)


# ----- Shrike Lite module
# PIO pin map = src/core0.rs: input0..7 = GPIO22..29, output0..7 = GPIO14..21
DIN_GPIO = [22, 23, 24, 25, 26, 27, 28, 29]
DOUT_GPIO = [14, 15, 16, 17, 18, 19, 20, 21]             # rev0.7: 8ch (was GPIO5..11, 7ch)
DOUT_RES = ["R19", "R20", "R21", "R22", "R23", "R24", "R25", "R34"]   # R26-R31 are taken by the analog part
MODE_GPIO = [5, 6]                                       # SW1-1 MODE0, SW1-2 MODE1 (Shrike A3 / A4)
# FPGA analog pins on the Shrike PMOD (rev0.6). F17/F18 (J2) are tied to RP2040 GPIO15/14 on the Shrike;
# since rev0.7 GPIO14/15 are DO0/DO1, so the FPGA must leave F17/F18 unassigned (inputs). F0/F1/F2/F7 are
# not used (F2 = GPIO2 could not be read as an input on hardware, see Design_Review.md). Order = PMOD pin
# order, so the schematic rows fan out to P5..P10 without crossings.
FPGA_NETS = {"F9": "DAC0_PDM", "F8": "DAC1_PDM", "F11": "ADC0_FB", "F10": "ADC0_CMP",
             "F13": "ADC1_CMP", "F12": "ADC1_FB"}
MOD_NETS = {}
for pre, names in (("A", SHRIKE_A), ("B", SHRIKE_B), ("P", SHRIKE_P)):
    for i, n in enumerate(names):
        k = f"{pre}{i + 1}"
        if pre == "P" and n == "3V3":
            MOD_NETS[k] = None                   # PMOD 3V3: the rail comes through A2/B2
        elif n == "3V3":
            MOD_NETS[k] = "+3V3"
        elif n == "GND":
            MOD_NETS[k] = "GND"
        elif n in FPGA_NETS:
            MOD_NETS[k] = FPGA_NETS[n]
        elif n.startswith("GP") and int(n[2:].split("/")[0]) in DIN_GPIO + DOUT_GPIO + MODE_GPIO:
            MOD_NETS[k] = "GPIO" + n[2:].split("/")[0]   # "GP14/F18" = GPIO14 (also F18 on the Shrike)
        else:
            MOD_NETS[k] = None                   # VUSB, GP7-11, the F17/F18 pins (A14/A15), F0/F1/F2/F7
part("MOD1", SHRIKE_SYM_NAME, "Shrike Lite v1 r0.5", FP["MOD"], MOD_NETS,
     {"MPN": "Vicharak Shrike Lite (user supplied) + sockets: 2x 1x19 female 2.54mm",
      "Note": "PMOD (J3/J5) carries the FPGA analog pins: 2x6 female socket here, 2x6 male header on the Shrike"})

# ----- digital I/O
for i, g in enumerate(DIN_GPIO):
    part(f"R{11 + i}", "R", "100", FP["R"], {"1": f"DIN{i}", "2": f"GPIO{g}"},
         {"MPN": "1% 1206", "Role": f"DIN{i} series (GPIO{g})"})
    part(f"D{3 + i}", "D_TVS", "ESDSLC3V3D3B", FP["D_ESD"], {"1": f"DIN{i}", "2": "GND"},
         {"MPN": "MCC ESDSLC3V3D3B-TP (SOD-323, bidirectional, DigiKey / LCSC C779170): VRWM 3.3V, IR 0.1uA max, Cj 1.5pF", "Note": "option, not in the kit"}, dnp=True)
DIN_CONN = {}
for i in range(8):
    DIN_CONN[str(2 * i + 1)] = f"DIN{i}"
    DIN_CONN[str(2 * i + 2)] = "GND"
part("J3", "Conn_02x08_Odd_Even", "DIN 8ch (PIO in)", FP["J2x8"], DIN_CONN,
     {"MPN": "2x8 pin header 2.54mm vertical (odd = signal, even = GND)"})
for i, g in enumerate(DOUT_GPIO):
    part(DOUT_RES[i], "R", "33", FP["R"], {"1": f"GPIO{g}", "2": f"DOUT{i}"},
         {"MPN": "1% 1206", "Role": f"DOUT{i} series (GPIO{g})"})
DOUT_CONN = {}
for i in range(8):
    DOUT_CONN[str(2 * i + 1)] = f"DOUT{i}"
    DOUT_CONN[str(2 * i + 2)] = "GND"
part("J4", "Conn_02x08_Odd_Even", "DOUT 8ch (PIO out)", FP["J2x8"], DOUT_CONN,
     {"MPN": "2x8 pin header 2.54mm vertical (odd = signal, even = GND)"})
# mode switch: ON shorts the GPIO to GND, 10k pull-up to +3V3 (state defined before the firmware runs)
part("SW1", "SW_DIP_x02", "MODE", FP["SW"], {"1": "GPIO5", "2": "GPIO6", "3": "GND", "4": "GND"},
     {"MPN": "2-position DIP switch, THT 2.54mm, 7.62mm row (e.g. slide type 9.78x7.26mm)",
      "Role": "SW1-1 MODE0 (OFF: DIO+ADC+DAC, ON: fast DI only), SW1-2 MODE1 (ON: sigrok-pico compatible)"})
for ref, g in (("R32", 5), ("R33", 6)):
    part(ref, "R", "10k", FP["R"], {"1": "+3V3", "2": f"GPIO{g}"}, {"MPN": "1% 1206", "Role": f"MODE pull-up (GPIO{g})"})

# ----- analog
part("FB1", "FerriteBead_Small", "BLM31PG391SN1L", FP["L"], {"1": "+3V3", "2": "3V3_A"},
     {"MPN": "Murata BLM31PG391SN1L (1206, 390R@100MHz, 2A, 0.05R)", "Alt": "0R 1206 jumper (no filtering)"})
part("C1", "C", "100nF", FP["C"], {"1": "3V3_A", "2": "GND"}, {"MPN": "X7R 16V 1206", "Role": "C_DEC1 (U1 pin8, closest)"})
part("C2", "C", "1uF", FP["C"], {"1": "3V3_A", "2": "GND"}, {"MPN": "X7R 10V 1206", "Role": "C_DEC2"})
part("R1", "R", "10k 0.1%", FP["R"], {"1": "3V3_A", "2": "VREF_1V65"},
     {"MPN": "Thin film 0.1% 25ppm 1206 (e.g. Susumu RG3216P series)", "Role": "R_REF_TOP"})
part("R2", "R", "10k 0.1%", FP["R"], {"1": "VREF_1V65", "2": "GND"},
     {"MPN": "Thin film 0.1% 25ppm 1206 (e.g. Susumu RG3216P series)", "Role": "R_REF_BOT"})
part("C3", "C", "100nF", FP["C"], {"1": "VREF_1V65", "2": "GND"}, {"MPN": "X7R 16V 1206", "Role": "C_REF"})
part("U1", CMP_SYM, "TLV3202AIDR", FP["U"],
     {"1": "ADC0_CMP_DRV", "2": "ADC0_VINT", "3": "VREF_1V65", "4": "GND",
      "5": "VREF_1V65", "6": "ADC1_VINT", "7": "ADC1_CMP_DRV", "8": "3V3_A"},
     {"MPN": "Texas Instruments TLV3202AIDR (SOIC-8, 40ns push-pull)", "Datasheet": "https://www.ti.com/lit/gpn/TLV3202"})
# U2: unity-gain buffers. DAC: low output impedance after the PDM RC. ADC: 1M input instead of 47k to VREF.
part("U2", OPA_SYM, "MCP6004-I/SL", FP["U14"],
     {"3": "DAC0_RC", "2": "DAC0_BUF", "1": "DAC0_BUF",
      "5": "ADC0_AA", "6": "ADC0_BUF", "7": "ADC0_BUF",
      "10": "ADC1_AA", "9": "ADC1_BUF", "8": "ADC1_BUF",
      "12": "DAC1_RC", "13": "DAC1_BUF", "14": "DAC1_BUF",
      "4": "3V3_A", "11": "GND"},
     {"MPN": "Microchip MCP6004-I/SL (SOIC-14)", "Datasheet": "https://www.microchip.com/en-us/product/MCP6004"})
part("C12", "C", "100nF", FP["C"], {"1": "3V3_A", "2": "GND"}, {"MPN": "X7R 16V 1206", "Role": "C_DEC (U2 pin4)"})
for ch, (raa, caa, rbias) in enumerate((("R28", "C10", "R30"), ("R29", "C11", "R31"))):
    part(rbias, "R", "1M", FP["R"], {"1": f"ADC{ch}_IN", "2": "GND"},
         {"MPN": "1% 1206", "Role": f"R_BIAS{ch} (defined 0V when open, 1M input)"})
    part(raa, "R", "10k", FP["R"], {"1": f"ADC{ch}_IN", "2": f"ADC{ch}_AA"},
         {"MPN": "1% 1206", "Role": f"R_AA{ch} (also limits overvoltage current into U2)"})
    part(caa, "C", "1nF C0G", FP["C"], {"1": f"ADC{ch}_AA", "2": "GND"},
         {"MPN": "C0G/NP0 50V 5% 1206", "Role": f"C_AA{ch} (fc 15.9kHz)"})
    # MCP6004 inputs: abs max VDD+1.0V and no internal clamp to VDD (DS20001733L 4.1.2, Fig. 4-2)
    part(f"D{11 + ch}", "D", "1N4148W", FP["D"], {"1": "+3V3", "2": f"ADC{ch}_AA"},
         {"MPN": "1N4148W (SOD-123)", "Role": f"D_CLAMP{ch} (U2 input above VDD; R_AA limits current)"})
for ch, (rfb, rin, cint, rser) in enumerate((("R6", "R5", "C6", "R7"), ("R9", "R10", "C8", "R8"))):
    part(rfb, "R", "47k 0.1%", FP["R"], {"1": f"ADC{ch}_FB", "2": f"ADC{ch}_VINT"},
         {"MPN": "Thin film 0.1% 25ppm 1206", "Role": f"R_FB{ch}"})
    part(rin, "R", "47k 0.1%", FP["R"], {"1": f"ADC{ch}_BUF", "2": f"ADC{ch}_VINT"},
         {"MPN": "Thin film 0.1% 25ppm 1206", "Role": f"R_IN{ch}"})
    # 1nF (was 220pF with the 4.5ns TLV3502): slower ramp keeps the 47ns TLV3202 delay error small
    part(cint, "C", "1nF C0G", FP["C"], {"1": f"ADC{ch}_VINT", "2": "GND"},
         {"MPN": "C0G/NP0 50V 5% 1206", "Role": f"C_INT{ch}"})
    part(rser, "R", "33", FP["R"], {"1": f"ADC{ch}_CMP_DRV", "2": f"ADC{ch}_CMP"},
         {"MPN": "1% 1206", "Role": f"R_SER{ch}"})
for ch, (r, c, riso) in enumerate((("R3", "C4", "R26"), ("R4", "C5", "R27"))):
    part(r, "R", "10k", FP["R"], {"1": f"DAC{ch}_PDM", "2": f"DAC{ch}_RC"}, {"MPN": "1% 1206", "Role": f"R_DAC{ch}"})
    part(c, "C", "10nF C0G", FP["C"], {"1": f"DAC{ch}_RC", "2": "GND"},
         {"MPN": "C0G/NP0 50V 5% 1206", "Role": f"C_DAC{ch} (tau 100us)"})
    part(riso, "R", "100", FP["R"], {"1": f"DAC{ch}_BUF", "2": f"DAC{ch}_OUT"},
         {"MPN": "1% 1206", "Role": f"R_ISO{ch} (cable capacitance / short protection)"})
part("J2", "Conn_01x08", "Analog_IO", FP["J1x8"],
     {"1": "DAC0_OUT", "2": "GND", "3": "DAC1_OUT", "4": "GND",
      "5": "ADC0_IN", "6": "GND", "7": "ADC1_IN", "8": "GND"},
     {"MPN": "1x8 pin header 2.54mm vertical"})
part("JP1", "SolderJumper_2_Open", "DAC0->ADC0", FP["JP"], {"1": "DAC0_OUT", "2": "ADC0_IN"}, nobom=True)
part("JP2", "SolderJumper_2_Open", "DAC1->ADC1", FP["JP"], {"1": "DAC1_OUT", "2": "ADC1_IN"}, nobom=True)
for ch in range(2):
    part(f"D{1 + ch}", "D_TVS", "ESDSLC3V3D3B", FP["D_ESD"], {"1": f"ADC{ch}_IN", "2": "GND"},
         {"MPN": "MCC ESDSLC3V3D3B-TP (SOD-323, bidirectional, DigiKey / LCSC C779170): VRWM 3.3V, IR 0.1uA max, Cj 1.5pF", "Note": "option, not in the kit; IR x source impedance = offset"}, dnp=True)
TPS = [
    ("TP1", "3V3_A", "TP"), ("TP2", "VREF_1V65", "TP"), ("TP3", "DAC0_OUT", "TP"),
    ("TP4", "DAC1_OUT", "TP"), ("TP5", "ADC0_IN", "TP"), ("TP6", "ADC1_IN", "TP"),
    ("TP7", "ADC0_FB", "TP"), ("TP8", "ADC1_FB", "TP"), ("TP9", "ADC0_CMP", "TP"),
    ("TP10", "ADC1_CMP", "TP"), ("TP11", "GND", "TPG"), ("TP12", "GND", "TPG"),
    ("TP13", "GND", "TPG"), ("TP14", "ADC0_VINT", "TPS"), ("TP15", "ADC1_VINT", "TPS"),
]
for ref, net, kind in TPS:
    part(ref, "TestPoint", net, FP[kind], {"1": net}, nobom=True)

# ----- sourcing (checked 2026-11-03/04 on digikey.jp / lcsc.com / jlcpcb.com; stock changes, re-check when ordering)
# refs: (manufacturer part number, DigiKey part # = the qty-1 packaging (cut tape / tube / bulk, never the
# reel-only TR number), LCSC part # for JLCPCB assembly, assembly)
# assembly: "smd" = JLCPCB can place it, "tht" = hand-soldered (kit), LCSC "" = not looked up / not needed.
# An LCSC entry that is a different but equivalent MPN is noted in LCSC_NOTE.
SOURCING = [
    ("R11 R12 R13 R14 R15 R16 R17 R18 R26 R27", "Yageo RC1206FR-07100RL", "311-100FRCT-ND", "C137392", "smd"),
    ("R7 R8 R19 R20 R21 R22 R23 R24 R25 R34", "Yageo RC1206FR-0733RL", "311-33.0FRCT-ND", "C137308", "smd"),
    ("R3 R4 R28 R29 R32 R33", "Yageo RC1206FR-0710KL", "311-10.0KFRCT-ND", "C132649", "smd"),
    ("R30 R31", "Yageo RC1206FR-071ML", "311-1.00MFRCT-ND", "C108083", "smd"),
    ("R5 R6 R9 R10", "Yageo RT1206BRD0747KL", "YAG5078CT-ND", "C870758", "smd"),
    ("R1 R2", "Yageo RT1206BRD0710KL", "YAG2329CT-ND", "C136889", "smd"),
    ("C1 C3 C12", "Samsung CL31B104KBCNNNC", "1276-1017-1-ND", "C24497", "smd"),
    ("C2", "Samsung CL31B105KBHSNNE", "1276-3093-1-ND", "C1848", "smd"),
    ("C6 C8 C10 C11", "Yageo CC1206JRNPO9BN102", "311-1163-1-ND", "C113881", "smd"),
    ("C4 C5", "Murata GRM3195C2A103JA01D", "490-6490-1-ND", "C97928", "smd"),
    ("U1", "Texas Instruments TLV3202AIDR", "296-34773-1-ND", "C129325", "smd"),
    ("U2", "Microchip MCP6004-I/SL", "MCP6004-I/SL-ND", "C1346056", "smd"),
    ("FB1", "Murata BLM31PG391SN1L", "490-5229-1-ND", "C397308", "smd"),
    ("D11 D12", "MCC 1N4148W-TP", "1N4148WTPMSCT-ND", "C83528", "smd"),
    ("D1 D2 D3 D4 D5 D6 D7 D8 D9 D10", "MCC ESDSLC3V3D3B-TP", "353-ESDSLC3V3D3B-TPCT-ND", "C779170", "smd"),
    ("SW1", "CTS 206-2ST", "CT2062ST-ND", "C5123700", "tht"),
    ("J3 J4", "Sullins PEC08DAAN", "35-PEC08DAAN-ND", "", "tht"),
    ("J2", "Sullins PEC08SAAN", "35-PEC08SAAN-ND", "", "tht"),
    ("MOD1", "Sullins PPTC191LFBN-RC x2 (1x19 female, 8.5mm)", "S7017-ND", "C7509529 x2", "tht"),
]
LCSC_NOTE = {
    "C2": "LCSC/JLC basic part is CL31B105KBHNNNE (same 1uF X7R 1206; DigiKey had 0 stock of it on 2026-11-04)",
    "C4 C5": "LCSC part is GRM3195C1H103JA01D (50V version; DigiKey marks it not-for-new-design); any 10nF C0G 50V+ 1206",
    "D11 D12": "LCSC part is Diodes 1N4148W-7-F (same 1N4148W SOD-123; DigiKey had 0 stock of it on 2026-11-04)",
    "D1 D2 D3 D4 D5 D6 D7 D8 D9 D10": "DigiKey stock 0 on 2026-11-04 (DNP option, not in the kit)",
    "FB1": "LCSC part is BLM31PG391SH1L (same 390R/2A 1206 rating, SH1 grade)",
    "SW1": "LCSC part is kangshen DS-02-R-T (same 2.54 x 7.62 mm DIP pin field)",
    "MOD1": "LCSC part is CONNFLY DS1023-1x19SF11 (8.5 mm)",
}
for refs, mpn, dk, lcsc, asm in SOURCING:
    for r in refs.split():
        f = PARTS[r]["fields"]
        f["MFR_PN"], f["DigiKey"], f["LCSC"], f["Assembly"] = mpn, dk, lcsc, asm
        note = next((v for k, v in LCSC_NOTE.items() if r in k.split()), "")
        if note:
            f["Sourcing_note"] = note
assert all("MFR_PN" in p["fields"] for p in PARTS.values() if not p["nobom"]), "unsourced BOM part"


# ---------------------------------------------------------------------------
# Library writer
# ---------------------------------------------------------------------------
def write_library():
    os.makedirs(LIB_DIR, exist_ok=True)
    blocks = [symbol_block(lib, name) for lib, name in STD_SYMBOLS]
    blocks += [CMP_SYMBOL, opa_symbol(), shrike_symbol()]
    with open(os.path.join(LIB_DIR, LIB + ".kicad_sym"), "w", encoding="utf-8", newline="\n") as f:
        f.write('(kicad_symbol_lib\n\t(version 20241209)\n\t(generator "shrike_gen")\n\t(generator_version "10.0")\n')
        for b in blocks:
            f.write("\t" + b.strip() + "\n")
        f.write(")\n")
    pretty = os.path.join(LIB_DIR, LIB + ".pretty")
    if os.path.isdir(pretty):
        shutil.rmtree(pretty)
    os.makedirs(pretty)
    for lib, name in STD_FOOTPRINTS:
        shutil.copyfile(os.path.join(STD_FP, lib + ".pretty", name + ".kicad_mod"),
                        os.path.join(pretty, name + ".kicad_mod"))
    with open(os.path.join(pretty, SHRIKE_FP_NAME + ".kicad_mod"), "w", encoding="utf-8", newline="\n") as f:
        f.write(shrike_footprint())
    with open(os.path.join(PRJ_DIR, "sym-lib-table"), "w", encoding="utf-8", newline="\n") as f:
        f.write('(sym_lib_table\n\t(version 7)\n\t(lib (name "%s")(type "KiCad")(uri "${KIPRJMOD}/lib/%s.kicad_sym")(options "")(descr "ShrikeLite project symbols"))\n)\n' % (LIB, LIB))
    with open(os.path.join(PRJ_DIR, "fp-lib-table"), "w", encoding="utf-8", newline="\n") as f:
        f.write('(fp_lib_table\n\t(version 7)\n\t(lib (name "%s")(type "KiCad")(uri "${KIPRJMOD}/lib/%s.pretty")(options "")(descr "ShrikeLite project footprints"))\n)\n' % (LIB, LIB))


def lib_symbol_text(lib_prefix, name):
    """Symbol block for embedding in the schematic (top-level name prefixed)."""
    if lib_prefix == "power":
        blk = symbol_block("power", name)
    elif name == CMP_SYM:
        blk = CMP_SYMBOL.strip()
    elif name == OPA_SYM:
        blk = opa_symbol().strip()
    elif name == SHRIKE_SYM_NAME:
        blk = shrike_symbol().strip()
    else:
        src = dict((n, l) for l, n in STD_SYMBOLS)[name]
        blk = symbol_block(src, name)
    return blk.replace(f'(symbol "{name}"', f'(symbol "{lib_prefix}:{name}"', 1)


# ---------------------------------------------------------------------------
# Schematic: one flat A3 sheet, parts joined by real wires. Labels only name
# nets; they never replace a wire.
# ---------------------------------------------------------------------------
G = 2.54
CMP_UNITS = {1: ("3", "2", "1"), 2: ("5", "6", "7"), 3: ("4", "8")}
OPA_UNITS = {1: ("3", "2", "1"), 2: ("5", "6", "7"), 3: ("10", "9", "8"), 4: ("12", "13", "14"), 5: ("4", "11")}
UNITS = {CMP_SYM: CMP_UNITS, OPA_SYM: OPA_UNITS}       # (+, -, out) per amplifier unit
SYMS, WIRES, LABELS, TEXTS = [], [], [], []
_PIN_CACHE = {}


def r4(v):
    return round(v + 0.0, 4)


def lib_pins(sym):
    if sym not in _PIN_CACHE:
        _PIN_CACHE[sym] = symbol_pins(lib_symbol_text(LIB, sym))
    return _PIN_CACHE[sym]


def pin_offset(sym, pin, rot=0, mirror=None):
    """Screen offset (y down) of a pin from the symbol origin."""
    px, py, _ = lib_pins(sym)[pin]
    c, s = round(math.cos(math.radians(rot))), round(math.sin(math.radians(rot)))
    rx, ry = px * c - py * s, px * s + py * c           # library coords are y-up
    if mirror == "x":
        ry = -ry
    elif mirror == "y":
        rx = -rx
    return rx, -ry


def place(ref, x, y, rot=0, mirror=None, unit=1, ref_at=None, val_at=None, just="left", hide_val=False):
    """Place a symbol (unit) and return {pin: (x, y)} of its connection points (screen coords).
    rot: counter-clockwise degrees; mirror: "x" (flip vertically) or "y" (flip horizontally)."""
    p = PARTS[ref]
    pins = lib_pins(p["sym"])
    nums = UNITS[p["sym"]][unit] if p["sym"] in UNITS else list(pins)
    pts = {}
    for n in nums:
        dx, dy = pin_offset(p["sym"], n, rot, mirror)
        pts[n] = (r4(x + dx), r4(y + dy))
    if ref_at is None:
        ref_at, val_at = (x + G, y - 1.27), (x + G, y + 1.27)
    SYMS.append(dict(lib_id=f"{LIB}:{p['sym']}", ref=ref, value=p["value"], x=x, y=y, rot=rot, mirror=mirror,
                     unit=unit, pins=nums, fields=p["fields"], fp=p["fp"], dnp=p["dnp"], nobom=p["nobom"],
                     ref_at=ref_at, val_at=val_at, just=just, hide_ref=False, hide_val=hide_val, pts=pts,
                     nc=[pts[n] for n in nums if p["nets"][n] is None]))
    return pts


def place_h(ref, x, y, rot=90):
    """Horizontal 2-pin part on a signal row: reference above, value below, centred."""
    return place(ref, x, y, rot, ref_at=(x, y - 2.54), val_at=(x, y + 2.54), just=None)


def place_tp(ref, x, y):
    """Test point sitting on a wire at (x, y), reference above the pad."""
    return place(ref, x, y, ref_at=(x, y - 5.08), val_at=(x, y), just=None, hide_val=True)


PWR_COUNT = [0]


def pwr(name, x, y, outward=None):
    """Power symbol whose pin is at (x, y). outward: direction the body points (0=right, 90=up, ...)."""
    default = 270 if name == "GND" else 90
    outward = default if outward is None else outward
    rot = (outward - default) % 360
    PWR_COUNT[0] += 1
    up = name != "GND" and rot == 0
    SYMS.append(dict(lib_id=f"power:{name}", ref=f"#PWR{PWR_COUNT[0]:03d}", value=name, x=x, y=y, rot=rot,
                     mirror=None, unit=1, pins=["1"], fields={}, fp="", dnp=False, nobom=True,
                     ref_at=(x, y), val_at=(x, y - 3.81), just=None, hide_ref=True, hide_val=not up,
                     pts={"1": (r4(x), r4(y))}, nc=[]))


def flag(x, y):
    PWR_COUNT[0] += 1
    SYMS.append(dict(lib_id="power:PWR_FLAG", ref=f"#FLG{PWR_COUNT[0]:03d}", value="PWR_FLAG", x=x, y=y, rot=0,
                     mirror=None, unit=1, pins=["1"], fields={}, fp="", dnp=False, nobom=True,
                     ref_at=(x, y), val_at=(x, y - 3.81), just=None, hide_ref=True, hide_val=False,
                     pts={"1": (r4(x), r4(y))}, nc=[]))


def W(*pts):
    """Polyline wire through the given points (axis-aligned segments)."""
    for a, b in zip(pts, pts[1:]):
        a, b = (r4(a[0]), r4(a[1])), (r4(b[0]), r4(b[1]))
        if a != b:
            assert a[0] == b[0] or a[1] == b[1], ("diagonal wire", a, b)
            WIRES.append((a, b))


def LBL(name, x, y, ang=0):
    LABELS.append((name, r4(x), r4(y), ang))


def NOTE(x, y, text, size=1.5):
    TEXTS.append((x, y, size, text))


def draw():
    # ===================== Shrike Lite module =====================
    MX, MY = 228.6, 139.7
    m = place("MOD1", MX, MY, ref_at=(MX - 17.78, MY - 27.94), val_at=(MX - 5.08, MY - 27.94))
    for pin, outward in (("A2", 180), ("A8", 180), ("A13", 180), ("B2", 0), ("B7", 0), ("B13", 0), ("B19", 0)):
        x, y = m[pin]
        dx = -G if outward == 180 else G
        W((x, y), (x + dx, y))
        pwr(MOD_NETS[pin], x + dx, y, outward)
    # MOD1 pins are passive: flag the rails it supplies
    for i, name in enumerate(("+3V3", "GND")):
        x, y = 381.0 + 12.7 * i, 33.02
        flag(x, y)
        W((x, y), (x, y + 5.08))
        pwr(name, x, y + 5.08, 270)
    NOTE(370.84, 25.4, "Rails supplied by MOD1 (Shrike Lite)", 1.27)

    # ===================== MODE switch: SW1 on GPIO5 (A3) / GPIO6 (A4), ON = Low =====================
    # A3/A4 go up on the left of the module (A3 inner) and turn left to SW1; R32 hangs above the GPIO5 row,
    # R33 below the GPIO6 row (its +3V3 end turns right, so neither pull-up crosses the other row).
    y5, y6 = 106.68, 109.22
    W(m["A3"], (198.12, m["A3"][1]), (198.12, y5))
    W(m["A4"], (195.58, m["A4"][1]), (195.58, y6))
    sw = place("SW1", 170.18, y6, mirror="y", ref_at=(170.18, 101.6), val_at=(170.18, 114.3), just=None)
    W((198.12, y5), sw["1"])
    W((195.58, y6), sw["2"])
    LBL("GPIO5", 179.07, y5)
    LBL("GPIO6", 179.07, y6)
    r32 = place("R32", 190.5, y5 - 3.81)                  # pin2 on the GPIO5 row, pin1 up to +3V3
    pwr("+3V3", *r32["1"])
    r33 = place("R33", 185.42, y6 + 3.81, rot=180, ref_at=(182.88, y6 + 2.54), val_at=(182.88, y6 + 5.08),
                just="left")                              # rot 180 flips the justification: text ends at x 182.88                             # pin2 on the GPIO6 row, pin1 down
    W(r33["1"], (190.5, r33["1"][1]))
    pwr("+3V3", 190.5, r33["1"][1])
    xg = sw["3"][0] - G
    W(sw["4"], (xg, sw["4"][1]), (xg, y6 + 2.54))
    W(sw["3"], (xg, y6))
    pwr("GND", xg, y6 + 2.54)
    NOTE(60.96, 99.06, "MODE SWITCH  (SW1, ON = Low; 10k pull-up)", 2)
    NOTE(60.96, 102.87, "SW1-1 = MODE0 (GPIO5): OFF = DIO + ADC + DAC, ON = fast DI only")
    NOTE(60.96, 106.68, "SW1-2 = MODE1 (GPIO6): ON = sigrok-pico compatible")
    NOTE(60.96, 110.49, "Firmware reads both at boot (internal pull-ups too). GPIO7-11 unused.")

    # GPIO14/15 (DO0/DO1) are on the module's left row: joined to the DOUT block by net label, because a wire
    # around the module would have to cross the MODE lines.
    for pin, g in (("A11", 14), ("A12", 15)):
        x, y = m[pin]
        W((x, y), (x - 15.24, y))
        LBL(f"GPIO{g}", x - 15.24, y)                     # label on the wire end (no dangling end)

    # ===================== DIN: J3 -> 100R -> GPIO22..29 =====================
    xb = m["B3"][0]
    yb = [m[p][1] for p in ("B11", "B10", "B9", "B8", "B6", "B5", "B4", "B3")]   # DIN0..DIN7
    DX = 15.24                                            # DIN block shifted right: the DOUT lines run down at 259..272
    j3 = place("J3", 340.36 + DX, 134.62, mirror="x", ref_at=(340.36 + DX, 119.38), val_at=(340.36 + DX, 147.32),
               just=None)
    for i, g in enumerate(DIN_GPIO):
        y = 96.52 + 10.16 * (7 - i)
        xt = 259.08 + DX + G * ((7 - i) if i >= 4 else i)
        r = place_h(f"R{11 + i}", 279.4 + DX, y, rot=270)  # pin1 (DIN) right, pin2 (GPIO) left
        W((xb, yb[i]), (xt, yb[i]), (xt, y), r["2"])
        LBL(f"GPIO{g}", 267.97 + DX, y)
        d = place(f"D{3 + i}", 294.64 + DX, y + 3.81, rot=270)
        pin = j3[str(2 * i + 1)]
        xc = 317.5 + DX + G * ((i - 4) if i >= 4 else (3 - i))
        W(r["1"], d["1"], (xc, y), (xc, pin[1]), pin)
        pwr("GND", *d["2"])
        LBL(f"DIN{i}", 299.72 + DX, y)
    ev = [j3[str(2 * k + 2)] for k in range(8)]
    W(*ev)
    W(ev[0], (ev[0][0] + G, ev[0][1]))
    pwr("GND", ev[0][0] + G, ev[0][1])
    NOTE(271.78 + DX, 86.36, "DIGITAL IN  (RP2040 PIO, 8ch)", 2)
    NOTE(271.78 + DX, 90.17, "100R limits clamp current into RP2040. D3-D10 ESD option (DNP)")

    # ===================== DOUT: GPIO14..21 -> 33R -> J4 (right of the module, below DIN) =====================
    # DO2..DO7 come straight from the B row (B18..B14, B12) and run down at x 259..272 (DO7 outermost),
    # left of the DIN verticals. DO0/DO1 (GPIO14/15, A11/A12) start with a net label.
    DOUT_PIN = {2: "B18", 3: "B17", 4: "B16", 5: "B15", 6: "B14", 7: "B12"}
    j4 = place("J4", 340.36, 210.82, mirror="x", ref_at=(340.36, 195.58), val_at=(340.36, 223.52), just=None)
    xc0 = 312.42
    for n, g in enumerate(DOUT_GPIO):
        y = 182.88 + 7.62 * (7 - n)
        r = place_h(DOUT_RES[n], 294.64, y, rot=90)       # pin1 (GPIO) left, pin2 (DOUT) right
        if n in DOUT_PIN:
            xv = 259.08 + G * (n - 2)
            pm = m[DOUT_PIN[n]]
            W(pm, (xv, pm[1]), (xv, y), r["1"])
        else:
            W((276.86, y), r["1"])
        LBL(f"GPIO{g}", 279.4 if n in DOUT_PIN else 276.86, y)
        pin = j4[str(2 * n + 1)]
        xc = xc0 + G * ((n - 4) if n >= 4 else (3 - n))   # outer rows turn closest to J4
        W(r["2"], (xc, y), (xc, pin[1]), pin)
        LBL(f"DOUT{n}", 300.99, y)
    ev = [j4[str(2 * k + 2)] for k in range(8)]
    W(*ev)
    W(ev[0], (ev[0][0] + G, ev[0][1]))
    pwr("GND", ev[0][0] + G, ev[0][1])
    NOTE(355.6, 195.58, "DIGITAL OUT  (RP2040 PIO, 8ch)", 2)
    NOTE(355.6, 199.39, "33R source termination", 1.27)
    NOTE(355.6, 201.93, "J4: odd = signal, even = GND", 1.27)
    NOTE(355.6, 204.47, "DO0/DO1 = GPIO14/15 from MOD1 A11/A12 (net label)", 1.27)
    NOTE(355.6, 207.01, "GPIO14/15 = F18/F17 on the Shrike:", 1.27)
    NOTE(355.6, 209.55, "the FPGA keeps F17/F18 as inputs", 1.27)

    # ===================== Analog =====================
    # Drawn at the rev0.5 coordinates, then moved down by AY so every FPGA row runs below the module
    # and can go straight right to its PMOD pin (P pins are on the bottom edge of MOD1).
    mark = (len(SYMS), len(WIRES), len(LABELS), len(TEXTS))
    rows = {}                                             # FPGA net -> row end point (before the move)
    j2 = place("J2", 22.86, 180.34, mirror="y", ref_at=(22.86, 167.64), val_at=(22.86, 195.58), just=None)
    for k in ("2", "4", "6", "8"):
        x, y = j2[k]
        W((x, y), (x + G, y))
        pwr("GND", x + G, y, 0)

    def follower(unit, px, py, rot=0, mirror=None, text_dx=0.0, ref_inside=False):
        """U2 unit wired as a voltage follower, + input at (px, py) on the signal row.
        - is tied to the output by a loop on the - side; returns the output junction point."""
        plus, minus, out = OPA_UNITS[unit]
        dx, dy = pin_offset(OPA_SYM, plus, rot, mirror)
        cx, cy = r4(px - dx), r4(py - dy)
        sy = 1 if pin_offset(OPA_SYM, minus, rot, mirror)[1] > dy else -1   # side the - input is on
        sx = 1 if pin_offset(OPA_SYM, out, rot, mirror)[0] > dx else -1     # signal flow direction
        ty, tx = cy - sy * 7.62, cx + text_dx                                # text on the + side
        ref_at = (cx - sx * 1.27, cy) if ref_inside else (tx, ty)            # inside: wide end of the triangle
        u = place("U2", cx, cy, rot, mirror, unit, ref_at=ref_at, val_at=(tx, ty - sy * 2.54),
                  just=None, hide_val=unit != 2)
        j = (u[out][0] + sx * G, u[out][1])
        ly, lx = cy + sy * 7.62, u[minus][0] - sx * G
        W(u[out], j, (j[0], ly), (lx, ly), (lx, u[minus][1]), u[minus])
        return j

    # --- DAC0 / DAC1: PDM -> 10k / 10nF -> U2 follower -> 100R -> J2
    dac_rows = (("R3", "C4", 1, 180, None, "R26", "TP3", "1", 35.56),
                ("R4", "C5", 4, 0, "y", "R27", "TP4", "3", 38.1))
    for ch, (r, c, unit, rot, mir, riso, tp, jpin, xc) in enumerate(dac_rows):
        y = 149.86 + 12.7 * ch
        rr = place_h(r, 172.72, y, rot=270)               # pin1 (PDM) right
        rows[f"DAC{ch}_PDM"] = rr["1"]
        LBL(f"DAC{ch}_PDM", rr["1"][0] + 1.27, y)
        cc = place(c, 162.56, y + 3.81)
        pwr("GND", *cc["2"])
        W(rr["2"], (154.94, y))
        j = follower(unit, 154.94, y, rot, mir, ref_inside=True)   # no room between the two DAC rows
        ro = place_h(riso, 129.54, y, rot=270)            # pin1 (buffer) right
        W(j, (j[0], y), ro["1"])
        place_tp(tp, 119.38, y)
        W(ro["2"], (xc, y), (xc, j2[jpin][1]), j2[jpin])
        LBL(f"DAC{ch}_OUT", 101.6, y)

    # --- ADC channels. ch0: comparator - input on top; ch1 drawn mirrored (- input at the bottom)
    VR_X = 152.4                                          # VREF_1V65 vertical
    XV = 134.62                                           # VINT node column (R_FB joins here)
    chans = (
        # ch, unit, comparator y, VINT row, FB row, R_IN, R_FB, C_INT, R_SER, TP(in, fb, cmp, vint), D, J2 pin,
        #     in-pin, out-pin, vref-pin, (U2 unit, R_AA, C_AA, R_BIAS)
        (0, 1, 185.42, 182.88, 175.26, "R5", "R6", "C6", "R7", ("TP5", "TP7", "TP9", "TP14"), "D1", "5",
         "2", "1", "3", (2, "R28", "C10", "R30")),
        (1, 2, 226.06, 228.6, 236.22, "R10", "R9", "C8", "R8", ("TP6", "TP8", "TP10", "TP15"), "D2", "7",
         "6", "7", "5", (3, "R29", "C11", "R31")),
    )
    for (ch, unit, yc, yv, yf, rin, rfb, cint, rser, tps, dref, jpin,
         pin_in, pin_out, pin_ref, (bunit, raa, caa, rbias)) in chans:
        u = place("U1", 165.1, yc, unit=unit, ref_at=(165.1, yc - 7.62),
                  val_at=(165.1, yc + 7.62), just=None, hide_val=ch == 1)
        # input: J2 -> (1M, D, TP) -> 10k / 1nF -> U2 follower -> R_IN -> VINT -> comparator - input
        ra = place_h(raa, 88.9, yv)                       # pin1 (IN) left
        jp = j2[jpin]
        if jp[1] == yv:
            W(jp, ra["1"])
        else:
            W(jp, (35.56, jp[1]), (35.56, yv), ra["1"])
        LBL(f"ADC{ch}_IN", 40.64, yv)
        rb = place(rbias, 55.88, yv + 3.81)
        pwr("GND", *rb["2"])
        d = place(dref, 71.12, yv + 3.81, rot=270)
        pwr("GND", *d["2"])
        place_tp(tps[0], 81.28, yv)
        ca = place(caa, 95.25, yv + 3.81)
        pwr("GND", *ca["2"])
        dc = place(f"D{11 + ch}", ra["2"][0], yv - 3.81, rot=270,      # clamp: anode on the row, cathode up
                   ref_at=(ra["2"][0] - 2.54, yv - 6.35), val_at=(ra["2"][0], yv - 3.81), just="right",
                   hide_val=True)
        pwr("+3V3", *dc["1"])
        W(ra["2"], (101.6, yv))
        j = follower(bunit, 101.6, yv, 0, "x", 5.08)      # - input and loop above the row
        ri = place_h(rin, 123.19, yv)                     # pin1 (buffer) left, at the output column
        W(j, ri["1"])
        W(ri["2"], u[pin_in])
        cc = place(cint, 133.35, yv + 3.81)
        pwr("GND", *cc["2"])
        place_tp(tps[3], 139.7, yv)
        LBL(f"ADC{ch}_VINT", 142.24, yv)
        # feedback: FPGA -> R_FB -> VINT
        rf = place(rfb, 149.86, yf, rot=270, ref_at=(146.05, yf + 2.54), val_at=(149.86, yf + 2.54))  # pin1 (FB) right
        rows[f"ADC{ch}_FB"] = rf["1"]
        xv = XV if ch == 0 else rf["2"][0]                # ch1: FB row below, join right of C_INT
        W(rf["2"], (xv, yf), (xv, yv))
        place_tp(tps[1], 185.42, yf)
        LBL(f"ADC{ch}_FB", 160.02, yf)
        # comparator output -> R_SER -> FPGA
        rs = place_h(rser, 180.34, yc)                    # pin1 (driver) left
        W(u[pin_out], rs["1"])
        rows[f"ADC{ch}_CMP"] = rs["2"]
        place_tp(tps[2], 189.23, yc)
        LBL(f"ADC{ch}_CMP", 193.04, yc)
        # + input from VREF
        W(u[pin_ref], (VR_X, u[pin_ref][1]))
    W((VR_X, 187.96), (VR_X, 223.52))
    LBL("VREF_1V65", VR_X, 200.66, 90)

    # --- loopback jumpers (open) cross over the neighbouring row
    jp1 = place("JP1", 66.04, 172.72, rot=270, ref_at=(68.58, 171.45), val_at=(68.58, 173.99))
    W((66.04, 149.86), jp1["1"])
    W(jp1["2"], (66.04, 182.88))
    jp2 = place("JP2", 50.8, 205.74, rot=270, ref_at=(53.34, 204.47), val_at=(53.34, 207.01))
    W((50.8, 162.56), jp2["1"])
    W(jp2["2"], (50.8, 228.6))

    # --- analog supply and VREF: +3V3 -> FB1 -> 3V3_A ; VREF = 3V3_A / 2
    ya3, yr = 203.2, 210.82
    pwr("+3V3", 76.2, ya3)
    fb = place("FB1", 81.28, ya3, rot=90, ref_at=(81.28, ya3 + 2.54), val_at=(81.28, ya3 + 5.08), just=None)
    W((76.2, ya3), fb["1"])
    place_tp("TP1", 86.36, ya3)
    for ref, x in (("C1", 91.44), ("C2", 101.6)):
        cc = place(ref, x, ya3 + 3.81)
        pwr("GND", *cc["2"])
    uc = place("U1", 111.76, ya3 + 5.08, unit=3, ref_at=(115.57, ya3 + 7.62), val_at=(115.57, ya3 + 7.62),
               hide_val=True)
    pwr("GND", *uc["4"])
    flag(119.38, ya3)
    r1 = place("R1", 127.0, ya3 + 3.81)
    W(fb["2"], r1["1"])
    LBL("3V3_A", 93.98, ya3)
    r2 = place("R2", 127.0, yr + 3.81)
    pwr("GND", *r2["2"])
    c3 = place("C3", 142.24, yr + 3.81)
    pwr("GND", *c3["2"])
    place_tp("TP2", 149.86, yr)
    W(r1["2"], (VR_X, yr))
    # U2 supply: 3V3_A carried right, past the VREF column
    c12 = place("C12", 162.56, ya3 + 3.81)
    pwr("GND", *c12["2"])
    ue = place("U2", 175.26, ya3 + 5.08, unit=5, ref_at=(179.07, ya3 + 7.62), val_at=(179.07, ya3 + 7.62),
               hide_val=True)
    pwr("GND", *ue["11"])
    W(r1["1"], ue["4"])

    # --- move the analog block down, then run each FPGA row straight right to its PMOD pin
    AY = 27.94
    for sy in SYMS[mark[0]:]:
        sy["y"] = r4(sy["y"] + AY)
        sy["ref_at"] = (sy["ref_at"][0], sy["ref_at"][1] + AY)
        sy["val_at"] = (sy["val_at"][0], sy["val_at"][1] + AY)
        sy["pts"] = {k: (v[0], r4(v[1] + AY)) for k, v in sy["pts"].items()}
        sy["nc"] = [(v[0], r4(v[1] + AY)) for v in sy["nc"]]
    WIRES[mark[1]:] = [((a[0], r4(a[1] + AY)), (b[0], r4(b[1] + AY))) for a, b in WIRES[mark[1]:]]
    LABELS[mark[2]:] = [(n, x, r4(y + AY), a) for n, x, y, a in LABELS[mark[2]:]]
    TEXTS[mark[3]:] = [(x, y + AY, sz, t) for x, y, sz, t in TEXTS[mark[3]:]]
    pmod = {name: f"P{i + 1}" for i, name in enumerate(SHRIKE_P)}
    fan = sorted((m[pmod[f]][0], net) for f, net in FPGA_NETS.items())
    depth = [rows[net][1] for _, net in fan]
    assert depth == sorted(depth), "PMOD order must follow the row order (no crossings)"
    for px, net in fan:
        x0, y0 = rows[net]
        W((x0, r4(y0 + AY)), (px, r4(y0 + AY)), (px, m[pmod[[f for f, n in FPGA_NETS.items() if n == net][0]]][1]))
    for pin in ("P3", "P4"):                              # PMOD GND (return path next to the analog pins)
        pwr("GND", *m[pin])

    # --- GND test points
    for i, ref in enumerate(("TP11", "TP12", "TP13")):
        x, y = 30.48 + 10.16 * i, 162.56
        place_tp(ref, x, y)
        pwr("GND", x, y)

    NOTE(25.4, 132.08, "ANALOG  (FPGA 2ch DS-DAC + 2ch comparator DS-ADC)", 2)
    NOTE(25.4, 135.89, "FPGA pins on the Shrike PMOD: F9 = DAC0, F8 = DAC1, F11 = ADC0_FB, F10 = ADC0_CMP, F13 = ADC1_CMP, F12 = ADC1_FB (F14/F15 spare)", 1.27)
    NOTE(25.4, 140.97, "J2: external analog I/O, 0..3.3V. ADC in: 1M, 10k series limits overvoltage current.", 1.27)
    NOTE(25.4, 143.51, "JP1/JP2: DAC->ADC loopback, default OPEN. D1/D2: ESD option (DNP)", 1.27)
    NOTE(25.4, 146.05, "U1 = TI TLV3202AIDR (SOIC-8, 40ns). Pinout per SBOS561C: 1 1OUT, 2 1IN-, 3 1IN+, 4 GND, 5 2IN+, 6 2IN-, 7 2OUT, 8 VCC", 1.27)
    NOTE(25.4, 148.59, "C_INT = 1nF C0G (sized for the comparator delay). ADC: 50 kS/s, 20 us windows framed by the RP2040 SPI frames (sinc2).", 1.27)
    NOTE(25.4, 151.13, "U2 = MCP6004 followers. DAC: 10k/10nF (fc 1.6kHz) -> buffer -> 100R. ADC: 10k/1nF (fc 15.9kHz) -> buffer -> R_IN", 1.27)
    NOTE(25.4, 153.67, "ADC: VINT = integrator node, keep short at U1 - input. D11/D12 = 1N4148W: U2 has no input clamp to VDD", 1.27)
    NOTE(25.4, 156.21, "VREF_1V65 = 3V3_A / 2 (ratiometric to FPGA VDDIO 3.3V)", 1.27)

    NOTE(25.4, 25.4, TITLE + "  (rev 0.7, schematic)", 3)
    NOTE(25.4, 33.02, "MOD1 = Vicharak Shrike Lite v1 r0.5 plugged on top via two 1x19 + one 2x6 2.54mm female sockets (Shrike J2 = A1-A19, J4 = B1-B19, PMOD = P1-P12).")
    NOTE(25.4, 38.1, "The Shrike needs a 2x6 male header soldered on its PMOD footprint (pins down, like J2/J4).")
    NOTE(25.4, 43.18, "GPIO14/15 = DO0/DO1. They are also F18/F17 on the Shrike (0R): the FPGA leaves F17/F18 unassigned (inputs); A14/A15 not wired here.")
    NOTE(25.4, 48.26, "Power: Shrike 3.3V LDO (AP2112K, 600mA) via A2/B2. All I/O is 3.3V LVCMOS (RP2040 is NOT 5V tolerant).")


def sch_symbol(s):
    lib_id, ref, x, y, rot = s["lib_id"], s["ref"], s["x"], s["y"], s["rot"]
    fa = 90 if rot in (90, 270) else 0
    just = f' (justify {s["just"]})' if s["just"] else ""
    rp, vp = s["ref_at"], s["val_at"]
    mir = f' (mirror {s["mirror"]})' if s["mirror"] else ""
    out = [f'\t(symbol (lib_id "{lib_id}") (at {x:g} {y:g} {rot}){mir} (unit {s["unit"]})',
           f'\t\t(exclude_from_sim no) (in_bom {"no" if s["nobom"] else "yes"}) (on_board yes) (dnp {"yes" if s["dnp"] else "no"})',
           f'\t\t(uuid "{uid("sym", ref, s["unit"])}")',
           f'\t\t(property "Reference" "{ref}" (at {rp[0]:g} {rp[1]:g} {fa}) (effects (font (size 1.27 1.27)){just}{" (hide yes)" if s["hide_ref"] else ""}))',
           f'\t\t(property "Value" "{s["value"]}" (at {vp[0]:g} {vp[1]:g} {fa}) (effects (font (size 1.27 1.27)){just}{" (hide yes)" if s["hide_val"] else ""}))',
           f'\t\t(property "Footprint" "{s["fp"]}" (at {x:g} {y:g} 0) (effects (font (size 1.27 1.27)) (hide yes)))',
           f'\t\t(property "Datasheet" "{s["fields"].get("Datasheet", "")}" (at {x:g} {y:g} 0) (effects (font (size 1.27 1.27)) (hide yes)))']
    for k, v in s["fields"].items():
        if k != "Datasheet":
            out.append(f'\t\t(property "{k}" "{v}" (at {x:g} {y:g} 0) (effects (font (size 1.27 1.27)) (hide yes)))')
    for p in s["pins"]:
        out.append(f'\t\t(pin "{p}" (uuid "{uid("pin", ref, p)}"))')
    out.append(f'\t\t(instances (project "{PRJ}" (path "/{ROOT_UUID}" (reference "{ref}") (unit {s["unit"]}))))')
    out.append("\t)")
    return "\n".join(out)


def connect_wires():
    """Split wires wherever a pin, label or other wire end touches them, and add junction dots."""
    pin_pts = [pt for s in SYMS for pt in s["pts"].values()]
    ends = {pt for seg in WIRES for pt in seg}
    cuts = set(pin_pts) | ends | {(x, y) for _, x, y, _ in LABELS}
    segs = []
    for a, b in WIRES:
        k = 0 if a[1] == b[1] else 1                     # varying coordinate
        lo, hi = sorted((a[k], b[k]))
        inner = sorted(p[k] for p in cuts if p[1 - k] == a[1 - k] and lo < p[k] < hi)
        vals = [lo] + inner + [hi]
        for v1, v2 in zip(vals, vals[1:]):
            p1 = (v1, a[1]) if k == 0 else (a[0], v1)
            p2 = (v2, a[1]) if k == 0 else (a[0], v2)
            segs.append((p1, p2))
    count = {}
    for a, b in segs:
        count[a] = count.get(a, 0) + 1
        count[b] = count.get(b, 0) + 1
    for pt in pin_pts:
        if pt in count:
            count[pt] += 1
    return segs, sorted(pt for pt, c in count.items() if c >= 3)


def write_schematic():
    for f in ("analog.kicad_sch", "digital_io.kicad_sch"):    # rev0.2 hierarchical sheets
        if os.path.exists(os.path.join(PRJ_DIR, f)):
            os.remove(os.path.join(PRJ_DIR, f))
    draw()
    placed = {(s["ref"], p) for s in SYMS for p in s["pins"]}
    missing = [(r, p) for r, q in PARTS.items() for p in q["nets"] if (r, p) not in placed]
    assert not missing, ("pins not placed", missing)
    segs, junctions = connect_wires()
    used = sorted({tuple(s["lib_id"].split(":", 1)) for s in SYMS})
    libsyms = ["\t\t" + lib_symbol_text(lp, name).replace("\n", "\n\t") for lp, name in used]
    items = [sch_symbol(s) for s in SYMS]
    for a, b in segs:
        items.append(f'\t(wire (pts (xy {a[0]:g} {a[1]:g}) (xy {b[0]:g} {b[1]:g})) (stroke (width 0) (type default)) (uuid "{uid("w", a, b)}"))')
    for x, y in junctions:
        items.append(f'\t(junction (at {x:g} {y:g}) (diameter 0) (color 0 0 0 0) (uuid "{uid("j", x, y)}"))')
    for s in SYMS:
        for x, y in s["nc"]:
            items.append(f'\t(no_connect (at {x:g} {y:g}) (uuid "{uid("nc", x, y)}"))')
    for name, x, y, ang in LABELS:
        items.append(f'\t(label "{name}" (at {x:g} {y:g} {ang}) (effects (font (size 1.27 1.27)) (justify left bottom)) (uuid "{uid("lbl", name, x, y)}"))')
    for x, y, sz, t in TEXTS:
        items.append(f'\t(text "{t}" (exclude_from_sim no) (at {x:g} {y:g} 0) (effects (font (size {sz} {sz})) (justify left bottom)) (uuid "{uid("txt", t)}"))')
    out = [
        "(kicad_sch",
        "\t(version 20250114)",
        '\t(generator "eeschema")',
        '\t(generator_version "9.0")',
        f'\t(uuid "{ROOT_UUID}")',
        '\t(paper "A3")',
        "\t(title_block",
        '\t\t(title "Shrike Lite carrier - PIO digital I/O + 2ch DS-DAC/ADC")',
        '\t\t(date "2026-11-14")',
        '\t\t(rev "0.7")',
        '\t\t(comment 1 "Generated by tools/gen_kicad.py - prototype, NOT verified on hardware")',
        '\t\t(comment 2 "See Design_Review.md for confirmed facts / assumptions / open items")',
        "\t)",
        "\t(lib_symbols",
        "\n".join(libsyms),
        "\t)",
        "\n".join(items),
        '\t(sheet_instances (path "/" (page "1")))',
        "\t(embedded_fonts no)",
        ")",
    ]
    with open(os.path.join(PRJ_DIR, SCH_FILE), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out) + "\n")


def check_netlist():
    """Export the netlist with kicad-cli and compare it, pin by pin, with the PARTS net table."""
    import subprocess
    import xml.etree.ElementTree as ET
    cli = os.path.normpath(os.path.join(KICAD_SHARE, "..", "..", "bin", "kicad-cli.exe"))
    if not os.path.exists(cli):
        print("kicad-cli not found: netlist check skipped")
        return True
    out = os.path.join(PRJ_DIR, "output", "netlist.xml")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    subprocess.run([cli, "sch", "export", "netlist", "--format", "kicadxml", "-o", out,
                    os.path.join(PRJ_DIR, SCH_FILE)], check=True, capture_output=True)
    got = {}
    for net in ET.parse(out).getroot().iter("net"):
        nodes = frozenset((n.get("ref"), n.get("pin")) for n in net.iter("node") if not n.get("ref").startswith("#"))
        for k in nodes:
            got[k] = (net.get("name"), nodes)
    want = {}
    for r, p in PARTS.items():
        for pin, net in p["nets"].items():
            if net:
                want.setdefault(net, set()).add((r, pin))
    errors = []
    for net, nodes in sorted(want.items()):
        g = got.get(next(iter(nodes)))
        if g is None or g[1] != frozenset(nodes):
            errors.append(f"{net}: want {sorted(nodes)} got {g and (g[0], sorted(g[1]))}")
    for r, p in PARTS.items():
        for pin, net in p["nets"].items():
            if net is None and (r, pin) in got and len(got[(r, pin)][1]) > 1:
                errors.append(f"{r}.{pin} should be NC, is on {got[(r, pin)][0]}")
    for e in errors:
        print("NETLIST MISMATCH", e)
    print(f"netlist check: {len(want)} nets, {'OK' if not errors else str(len(errors)) + ' mismatches'}")
    return not errors


# ---------------------------------------------------------------------------
# BOM
# ---------------------------------------------------------------------------
# Mechanical items without a schematic symbol (columns as in write_bom)
MECH_BOM = [
    ["MOD1", 1, "PMOD socket 2x6", "Shrike PMOD -> FPGA analog pins", "(MOD1 P1-P12)",
     "2x6 female 2.54mm, 8.5 mm high (same height as the 1x19 sockets)", "Sullins PPTC062LFBN-RC",
     "S7074-ND", "", "tht", "", "", "", "soldered on this board"],
    ["MOD1", 1, "Header 2x6 male", "soldered on the Shrike PMOD footprint (pins down)", "(Shrike J3/J5)",
     "2x6 male pin header 2.54mm vertical", "Sullins PEC06DAAN", "S2012E-06-ND", "", "tht", "", "", "",
     "soldered on the Shrike Lite"],
]

def write_bom():
    rows = {}
    for p in PARTS.values():
        if p["nobom"]:
            continue
        key = (p["value"], p["fp"], p["fields"].get("MPN", ""), p["dnp"])
        rows.setdefault(key, []).append(p)

    def refkey(r):
        return (re.sub(r"\d", "", r), int(re.sub(r"\D", "", r)))
    with open(os.path.join(PRJ_DIR, "BOM.csv"), "w", encoding="utf-8-sig", newline="") as f:
        w = csv.writer(f)
        w.writerow(["Refs", "Qty", "Value", "Role", "Footprint", "MPN / spec", "Order MPN (DigiKey)", "DigiKey #",
                    "LCSC #", "Assembly", "Sourcing note", "Alternative", "DNP", "Note"])
        for (value, fp, mpn, dnp), ps in sorted(rows.items(), key=lambda kv: refkey(kv[1][0]["ref"])):
            refs = " ".join(sorted((q["ref"] for q in ps), key=refkey))
            roles = " / ".join(q["fields"].get("Role", "") for q in ps if q["fields"].get("Role"))
            f0 = ps[0]["fields"]
            w.writerow([refs, len(ps), value, roles, fp, mpn, f0["MFR_PN"], f0["DigiKey"], f0["LCSC"], f0["Assembly"],
                        f0.get("Sourcing_note", ""), f0.get("Alt", ""), "DNP" if dnp else "", f0.get("Note", "")])
        for row in MECH_BOM:
            w.writerow(row)
        w.writerow([])
        w.writerow(["# PCB-only items (not purchased): JP1 JP2 solder jumpers (default OPEN), TP1-TP15 test pads"])
        w.writerow(["# DigiKey # = qty-1 packaging (cut tape / tube / bulk)"])


if __name__ == "__main__":
    write_library()
    write_schematic()
    write_bom()
    print("generated library, schematic (1 flat sheet), BOM")
    sys.exit(0 if check_netlist() else 1)
