# -*- coding: utf-8 -*-
"""ShrikeLite_Analog_2ch: PCB generator (placement, nets, outline, autoroute, GND pours).

Run with KiCad's own Python (it provides the pcbnew module):

    "C:/Program Files/KiCad/10.0/bin/python.exe" tools/gen_pcb.py [--no-route]

Nets come from the PARTS table in gen_kicad.py (the same table the schematic is
checked against); footprints are linked to the schematic symbols by UUID, so
`kicad-cli pcb drc --schematic-parity` compares the board with the schematic.
Routing: Specctra DSN -> Freerouting -> SES. 2 layers, all parts on top.
"""
import math
import os
import subprocess
import sys

import pcbnew

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_kicad as gk                                   # noqa: E402  (PARTS, uid, LIB, ...)

PRJ_DIR = gk.PRJ_DIR
PCB_FILE = os.path.join(PRJ_DIR, gk.PRJ + ".kicad_pcb")
PRETTY = os.path.join(gk.LIB_DIR, gk.LIB + ".pretty")
FREEROUTING = os.environ.get("FREEROUTING", os.path.expanduser(r"~/AppData/Local/freerouting/freerouting.exe"))

OX, OY = 100.0, 50.0                                     # board origin on the KiCad page
W, H = 91.0, 55.0                                        # business-card size (JLCPCB <= 100 x 100)
MOD = (30.05, 27.5)                                      # Shrike centre, rotated 90: USB-C end at the left edge


def mm(v):
    return pcbnew.FromMM(v)


def pt(x, y):
    return pcbnew.VECTOR2I(mm(OX + x), mm(OY + y))


# ---------------------------------------------------------------------------
# Placement: ref -> (x, y, rotation deg). Board coords, mm, origin = top-left corner.
# Shrike rotated 90: B row (DIN B3..B11, DOUT B12..B18, left->right) at y 16.07, A row (MODE A3/A4,
# DOUT0/1 A11/A12, FPGA A14..A19) at y 38.93. Its courtyard is only the two socket strips + PMOD pads, so low SMD parts sit under it.
# ---------------------------------------------------------------------------
PLACE = {"MOD1": (MOD[0], MOD[1], 90)}

# DIN (top edge): J3 pin1 = DIN0 on the right (B11 side); 100R row, ESD option row under the module
PLACE["J3"] = (36.2, 3.2, 270)
for i in range(8):
    PLACE[f"R{11 + i}"] = (37.5 - 2.9 * i, 10.6, 90)
    PLACE[f"D{3 + i}"] = (37.5 - 2.9 * i, 21.5, 90)

# DOUT (top edge, right of J3, above B12..B18): J4 pin1 = DOUT0 on the right, like J3 (7..0 left->right);
# 33R row between J4 and the module. DOUT0/1 come from A11/A12 on the other socket row.
PLACE["J4"] = (58.78, 3.2, 270)
for i, ref in enumerate(gk.DOUT_RES):
    PLACE[ref] = (59.9 - 2.8 * i, 10.6, 90)

# reference text for the dense rows: ref -> (dx, dy) from the part centre (small, centred)
REF_AT = {f"R{11 + i}": (0, 3.35) for i in range(8)}
REF_AT.update({f"D{3 + i}": (0, 3.2) for i in range(8)})
REF_AT.update({ref: (0, 3.35) for ref in gk.DOUT_RES})

# under the module: U2 (DAC/ADC buffers), its decoupling and the DAC RC
# decoupling right at the supply pins: C12 next to U2 pin4 (VDD), C1 beside U1 pin8 (VCC). U1 GND is pin4
# (diagonally opposite, TLV3202 standard pinout): both GND pads go straight into the pour.
PLACE.update({"U2": (46.0, 28.5, 0), "C12": (40.0, 28.5, 270),
              "R3": (27.5, 28.5, 90), "C4": (30.5, 28.5, 90), "R4": (33.5, 28.5, 90), "C5": (36.5, 28.5, 90)})
REF_AT.update({"C12": (0, -3.3), "C1": (0, -3.3)})
REF_AT.update({r: (0, 3.25) for r in ("R3", "C4", "R4", "C5")})

# right zone: 3 columns x 4.5 mm rows; ADC front end next to J2, comparator loop, VREF / supply
COL = {"A": 64.0, "B": 71.0, "C": 78.5}
ROW = [8.5 + 4.35 * k for k in range(11)]                # 8.5 .. 52.0
GRID = {
    "A": ["R5", "C6", "R6", "R10", "C8", "R9", None, None, None, "FB1", "R1"],
    "B": ["D11", "R28", "C10", "D12", "R29", "C11", "R7", None, None, None, "R2"],
    "C": ["R26", "R27", "R30", "D1", "R31", "D2", "JP1", "JP2", "R8", "C3", "C2"],
}
for c, refs in GRID.items():
    for k, ref in enumerate(refs):
        if ref:
            PLACE[ref] = (COL[c], ROW[k], 0)
PLACE.update({"J2": (86.0, 9.0, 0), "U1": (67.5, 41.5, 0), "C1": (73.0, 41.5, 270), "TP13": (61.5, 40.0, 0)})
DEFAULT_REF_AT = (0, -2.1)                               # small reference above 2-pin parts

# mode switch (bottom edge, left, below A3/A4 and outside the module so it can be operated) + pull-ups
PLACE.update({"SW1": (14.0, 49.2, 0), "R32": (17.5, 43.4, 90), "R33": (20.4, 43.4, 90)})
REF_AT.update({"SW1": (-3.4, 1.27), "R32": (0, -2.6), "R33": (0, -2.6)})

# test points: bottom middle strip (outside the module), GND pads bottom left
for row, refs in enumerate((("TP3", "TP4", "TP5", "TP6", "TP14", "TP15"), ("TP7", "TP8", "TP9", "TP10", "TP1", "TP2"))):
    for i, ref in enumerate(refs):
        PLACE[ref] = (39.0 + 4.0 * i, 43.5 + 6.0 * row, 0)
PLACE.update({"TP11": (7.0, 44.0, 0), "TP12": (11.5, 44.0, 0)})
TP_LABEL = {"TP1": "3V3A", "TP2": "VREF", "TP3": "DA0", "TP4": "DA1", "TP5": "AI0", "TP6": "AI1",
            "TP7": "FB0", "TP8": "FB1", "TP9": "CP0", "TP10": "CP1", "TP14": "VI0", "TP15": "VI1",
            "TP11": "GND", "TP12": "GND", "TP13": "GND"}

HOLES = [(3.5, 3.5), (W - 3.5, 3.5), (3.5, H - 3.5), (W - 3.5, H - 3.5)]


# ---------------------------------------------------------------------------
def first_unit_uuid(ref):
    return gk.uid("sym", ref, 1)


def schematic_nets():
    """(ref, pin) -> net name as KiCad names it (output/netlist.xml, written by gen_kicad.py).
    Label nets carry the sheet prefix ("/3V3_A"); the PARTS table was already checked against it."""
    import xml.etree.ElementTree as ET
    out = {}
    for net in ET.parse(os.path.join(PRJ_DIR, "output", "netlist.xml")).getroot().iter("net"):
        name = net.get("name")
        if name.startswith("unconnected-("):              # pin names inside are escaped in KiCad's own net names
            name = "unconnected-(" + name[len("unconnected-("):].replace("/", "{slash}")
        for n in net.iter("node"):
            out[(n.get("ref"), n.get("pin"))] = name
    return out


SCH_NETS = schematic_nets()


def add_footprint(board, nets, ref, part):
    lib, name = part["fp"].split(":", 1)
    fp = pcbnew.FootprintLoad(PRETTY, name)
    fp.SetFPID(pcbnew.LIB_ID(lib, name))
    fp.SetReference(ref)
    fp.SetValue(part["value"])
    x, y, rot = PLACE[ref]
    fp.SetPosition(pt(x, y))
    fp.SetOrientationDegrees(rot)
    fp.SetPath(pcbnew.KIID_PATH("/" + first_unit_uuid(ref)))
    attrs = fp.GetAttributes()
    if part["dnp"]:
        attrs |= pcbnew.FP_DNP
    if part["nobom"]:
        attrs |= pcbnew.FP_EXCLUDE_FROM_BOM
    fp.SetAttributes(attrs)
    for k, v in part["fields"].items():
        if k == "Datasheet":
            fp.GetField(pcbnew.FIELD_T_DATASHEET).SetText(v)
        else:
            f = pcbnew.PCB_FIELD(fp, pcbnew.FIELD_T_USER, k)
            f.SetText(v)
            f.SetVisible(False)
            f.SetLayer(pcbnew.F_Fab)
            fp.Add(f)
    board.Add(fp)
    for pad in fp.Pads():                                 # NC pins too: "unconnected-(...)" as in the schematic
        net = SCH_NETS.get((ref, pad.GetNumber()))
        if net:
            pad.SetNet(nets[net])
            if ref in ("C1", "C10", "C11", "C12", "TP11", "TP12", "TP13") and net == "GND":   # decoupling caps (low inductance)
                # and GND test pads (probe clips, nothing to solder): solid to the pour
                pad.SetLocalZoneConnection(pcbnew.ZONE_CONNECTION_FULL)
    two_pin = len(part["nets"]) == 2 and not ref.startswith(("J", "U"))
    if ref in REF_AT or two_pin or ref.startswith("TP"):
        dx, dy = REF_AT.get(ref, (0, -1.9) if ref.startswith("TP") else DEFAULT_REF_AT)
        r = fp.Reference()
        r.SetPosition(pt(x + dx, y + dy))
        r.SetTextAngleDegrees(0)
        r.SetTextSize(pcbnew.VECTOR2I(mm(0.7), mm(0.7)))
        r.SetTextThickness(mm(0.15))
    if ref in ("J3", "J4"):                               # named by the silk label beside the header
        fp.Reference().SetVisible(False)
    if ref == "J2":
        fp.Reference().SetPosition(pt(x, y + 20.6))
    return fp


def edge(board, pts):
    for a, b in zip(pts, pts[1:] + pts[:1]):
        s = pcbnew.PCB_SHAPE(board)
        s.SetShape(pcbnew.SHAPE_T_SEGMENT)
        s.SetStart(pt(*a))
        s.SetEnd(pt(*b))
        s.SetLayer(pcbnew.Edge_Cuts)
        s.SetWidth(mm(0.1))
        board.Add(s)


def text(board, s, x, y, size=1.0, layer=pcbnew.F_SilkS, rot=0, just=None, mirror=False):
    t = pcbnew.PCB_TEXT(board)
    t.SetMirrored(mirror)
    t.SetText(s)
    t.SetPosition(pt(x, y))
    t.SetLayer(layer)
    t.SetTextSize(pcbnew.VECTOR2I(mm(size), mm(size)))
    t.SetTextThickness(mm(max(0.15, size * 0.15)))
    t.SetTextAngleDegrees(rot)
    if just == "left":
        t.SetHorizJustify(pcbnew.GR_TEXT_H_ALIGN_LEFT)
    elif just == "right":
        t.SetHorizJustify(pcbnew.GR_TEXT_H_ALIGN_RIGHT)
    board.Add(t)


def build():
    board = pcbnew.NewBoard(PCB_FILE)
    board.SetCopperLayerCount(2)
    nets = {}
    for (ref, pin), n in SCH_NETS.items():
        if ref in gk.PARTS and n not in nets:
            nets[n] = pcbnew.NETINFO_ITEM(board, n)
            board.Add(nets[n])
    missing = sorted(set(gk.PARTS) - set(PLACE))
    assert not missing, ("not placed", missing)
    for ref, part in gk.PARTS.items():
        add_footprint(board, nets, ref, part)
    for i, (x, y) in enumerate(HOLES):
        fp = pcbnew.FootprintLoad(PRETTY, "MountingHole_3.2mm_M3")
        fp.SetFPID(pcbnew.LIB_ID(gk.LIB, "MountingHole_3.2mm_M3"))
        fp.SetReference(f"H{i + 1}")
        fp.SetPosition(pt(x, y))
        fp.SetAttributes(fp.GetAttributes() | pcbnew.FP_BOARD_ONLY | pcbnew.FP_EXCLUDE_FROM_BOM)
        fp.Reference().SetVisible(False)
        board.Add(fp)
    edge(board, [(0, 0), (W, 0), (W, H), (0, H)])
    return board, nets


def silk(board):
    small = 0.7
    # J3 (DIN, top edge): signal row y 3.2 (pin1 = DIN0 on the right), GND row y 5.74.
    # The label sits at the DIN7 end, so it spells out the order.
    # Pin names under each header: the end pins spelled out (DI7 / DI0, DO7 / DO0), numbers in between.
    text(board, "J3 DIN 7..0", 16.4, 3.2, 0.9, just="right")
    text(board, "GND", 16.4, 5.74, small, just="right")
    for i in range(8):
        text(board, f"DI{i}" if i in (0, 7) else str(i), 36.2 - 2.54 * i, 7.65, 0.6)
    # J4 (DOUT, top edge right of J3): signal row y 3.2 (pin1 = DOUT0 on the right), GND row y 5.74
    text(board, "J4 DOUT 7..0", 60.6, 3.2, 0.9, just="left")
    text(board, "GND", 60.6, 5.74, small, just="left")
    for i in range(8):
        text(board, f"DO{i}" if i in (0, 7) else str(i), 58.78 - 2.54 * i, 7.65, 0.6)
    # J2 (analog, right edge)
    for i, s in enumerate(("DA0", "G", "DA1", "G", "AD0", "G", "AD1", "G")):
        text(board, s, 87.6, 9.0 + 2.54 * i, small, just="left")
    text(board, "0-3.3V", 86.0, 31.6, small)
    text(board, "MODE (ON = Low)", 23.6, 48.1, small, just="left")
    text(board, "1 ON: fast DI", 23.6, 49.6, small, just="left")
    text(board, "2 ON: sigrok", 23.6, 51.1, small, just="left")
    for ref, lab in TP_LABEL.items():
        x, y, _ = PLACE[ref]
        text(board, lab, x, y + (2.3 if ref in ("TP11", "TP12", "TP13") else 1.9), 0.6)
    # back side: title and connector map (nothing is mounted there)
    for i, line in enumerate(("Shrike Lite carrier rev0.7", "J3 DIN0-7 = GPIO22-29 (3.3V only)",
                              "J4 DOUT0-7 = GPIO14-21", "J2 DA0/DA1 out, AD0/AD1 in, 0-3.3V",
                              "JP1/JP2: DAC->ADC loopback (default open)",
                              "SW1-1 MODE0 = GPIO5, SW1-2 MODE1 = GPIO6 (ON = Low)",
                              "PMOD 2x6 = FPGA analog F8-F15: fit a 2x6 male",
                              "header on the Shrike PMOD (pins down)")):
        # between the B (y 16.1) and A (y 38.9) socket rows
        text(board, line, 28.0, 19.4 + 2.35 * i, 1.2 if i == 0 else 0.9, layer=pcbnew.B_SilkS, mirror=True)


def zones(board, nets):
    for layer in (pcbnew.F_Cu, pcbnew.B_Cu):
        z = pcbnew.ZONE(board)
        z.SetLayer(layer)
        z.SetNet(nets["GND"])
        o = z.Outline()
        o.NewOutline()
        for x, y in ((0.3, 0.3), (W - 0.3, 0.3), (W - 0.3, H - 0.3), (0.3, H - 0.3)):
            o.Append(mm(OX + x), mm(OY + y))
        z.SetMinThickness(mm(0.25))
        z.SetLocalClearance(mm(0.3))
        z.SetPadConnection(pcbnew.ZONE_CONNECTION_THERMAL)
        board.Add(z)
    pcbnew.ZONE_FILLER(board).Fill(board.Zones())


STITCH_PITCH = 4.5                                       # min spacing of GND stitching vias (mm)
STITCH_GRID = 1.25                                       # candidate grid (mm)
VIA_D, VIA_DRILL = 0.6, 0.3


def stitch(board, nets):
    """GND stitching vias: a via goes wherever BOTH pours have copper all around the point (ring of
    0.6mm = via radius + clearance, so it cannot touch other copper), not on a pad, not on a
    through-hole part (headers, switch, test pads, mounting holes), and at least STITCH_PITCH
    from the vias already placed. Then every pour piece of >= 10 mm2 that still has none gets one."""
    for z in board.Zones():                               # keep islands for now: a via may connect them
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_NEVER)
    pcbnew.ZONE_FILLER(board).Fill(board.Zones())
    fills = [z.GetFilledPolysList(z.GetLayer()) for z in board.Zones()]
    keep_out = []
    for d in board.GetDrawings():                         # back-side text block
        if d.GetLayer() == pcbnew.B_SilkS and d.Type() == pcbnew.PCB_TEXT_T:
            bb = d.GetBoundingBox()
            keep_out.append((bb.GetLeft() - mm(0.5), bb.GetTop() - mm(0.5), bb.GetRight() + mm(0.5), bb.GetBottom() + mm(0.5)))
    for fp in board.Footprints():
        if fp.GetReference().startswith(("H", "J", "SW", "TP")):
            boxes = [fp.GetBoundingBox(False)]
        else:
            boxes = [p.GetBoundingBox() for p in fp.Pads()]
        for bb in boxes:
            keep_out.append((bb.GetLeft() - mm(0.35), bb.GetTop() - mm(0.35), bb.GetRight() + mm(0.35), bb.GetBottom() + mm(0.35)))
    for t in board.GetTracks():                           # vias the router placed (any net): keep the
        if t.Type() == pcbnew.PCB_VIA_T:                  # stitching vias clear of their holes
            bb = t.GetBoundingBox()
            keep_out.append((bb.GetLeft() - mm(0.5), bb.GetTop() - mm(0.5), bb.GetRight() + mm(0.5), bb.GetBottom() + mm(0.5)))
    ring = [(0, 0)] + [(0.6 * math.cos(a), 0.6 * math.sin(a)) for a in (k * math.pi / 4 for k in range(8))]

    def ok(x, y):
        p = pt(x, y)
        if any(l <= p.x <= r and t <= p.y <= b for l, t, r, b in keep_out):
            return False
        return all(f.Contains(pt(x + dx, y + dy)) for f in fills for dx, dy in ring)

    placed = []

    def add(x, y):
        v = pcbnew.PCB_VIA(board)
        v.SetPosition(pt(x, y))
        v.SetViaType(pcbnew.VIATYPE_THROUGH)
        v.SetWidth(mm(VIA_D))
        v.SetDrill(mm(VIA_DRILL))
        v.SetNet(nets["GND"])
        board.Add(v)
        placed.append((x, y))

    def grid(x0, x1, y0, y1, step):
        x = x0
        while x <= x1:
            y = y0
            while y <= y1:
                yield x, y
                y += step
            x += step

    for x, y in grid(STITCH_GRID, W - STITCH_GRID, STITCH_GRID, H - STITCH_GRID, STITCH_GRID):
        if all(math.hypot(x - a, y - b) >= STITCH_PITCH for a, b in placed) and ok(x, y):
            add(x, y)
    n_grid = len(placed)
    for f in fills:                                       # pieces the grid missed
        for i in range(f.OutlineCount()):
            o = f.Outline(i)
            if o.Area() / 1e12 < 10 or any(o.PointInside(pt(a, b)) for a, b in placed):
                continue
            bb = o.BBox()
            x0, y0 = pcbnew.ToMM(bb.GetLeft()) - OX, pcbnew.ToMM(bb.GetTop()) - OY
            x1, y1 = pcbnew.ToMM(bb.GetRight()) - OX, pcbnew.ToMM(bb.GetBottom()) - OY
            for x, y in grid(x0, x1, y0, y1, 0.25):
                if o.PointInside(pt(x, y)) and ok(x, y):
                    add(x, y)
                    break
    # final fill with islands removed; drop vias that ended up without pour on both layers
    for z in board.Zones():
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
    filler = pcbnew.ZONE_FILLER(board)
    filler.Fill(board.Zones())
    dropped = 0
    for v in [t for t in board.GetTracks() if t.Type() == pcbnew.PCB_VIA_T and t.GetNetname() == "GND"]:
        if not all(z.GetFilledPolysList(z.GetLayer()).Contains(v.GetPosition()) for z in board.Zones()):
            board.Remove(v)
            dropped += 1
    if dropped:
        filler.Fill(board.Zones())
    print(f"stitching vias: {n_grid} on the grid + {len(placed) - n_grid} for isolated pour pieces, "
          f"{dropped} dropped (pour removed as island)")


def route(board, clearance_um=150, passes=40):
    dsn = os.path.join(PRJ_DIR, "output", "route.dsn")
    ses = os.path.join(PRJ_DIR, "output", "route.ses")
    os.makedirs(os.path.dirname(dsn), exist_ok=True)
    for f in (dsn, ses):
        if os.path.exists(f):
            os.remove(f)
    assert pcbnew.ExportSpecctraDSN(board, dsn), "DSN export failed"
    with open(dsn, encoding="utf-8") as f:                # optional routing margin over the 0.15mm rule
        text_dsn = f.read()
    with open(dsn, "w", encoding="utf-8") as f:
        f.write(text_dsn.replace("(clearance 150)", f"(clearance {clearance_um})"))
    for attempt in range(3):                              # Freerouting now and then exits with an empty SES
        subprocess.run([FREEROUTING, "-de", dsn, "-do", ses, "-mp", str(passes), "--gui.enabled=false",
                        "--api_server.enabled=false", "--feature_flags.save_jobs=false"],
                       check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=1800)
        if os.path.exists(ses) and os.path.getsize(ses) > 0:
            break
        print("Freerouting produced no SES, retrying")
    assert os.path.exists(ses) and os.path.getsize(ses) > 0, "Freerouting produced no SES"
    assert pcbnew.ImportSpecctraSES(board, ses), "SES import failed"


def drc_counts():
    """Full DRC (schematic parity, zone refill) with kicad-cli -> (violations + parity issues, unconnected)."""
    import re as _re
    cli = os.path.normpath(os.path.join(gk.KICAD_SHARE, "..", "..", "bin", "kicad-cli.exe"))
    rpt = os.path.join(PRJ_DIR, "reports", "drc.rpt")
    subprocess.run([cli, "pcb", "drc", "--schematic-parity", "--severity-all", "--refill-zones", "-o", rpt, PCB_FILE],
                   check=False, capture_output=True)
    text_rpt = open(rpt, encoding="utf-8").read()
    n = lambda pat: int((_re.search(pat, text_rpt) or [0, 0])[1])
    return n(r"Found (\d+) DRC violations") + n(r"Found (\d+) Footprint errors"), n(r"Found (\d+) unconnected")


def export_fab():
    """Gerber + Excellon drill for JLCPCB, zipped: output/fab/ShrikeLite_Analog_2ch_gerbers.zip"""
    import glob
    import zipfile
    cli = os.path.normpath(os.path.join(gk.KICAD_SHARE, "..", "..", "bin", "kicad-cli.exe"))
    fab = os.path.join(PRJ_DIR, "output", "fab")
    os.makedirs(fab, exist_ok=True)
    for f in glob.glob(os.path.join(fab, "*")):
        os.remove(f)
    layers = "F.Cu,B.Cu,F.Mask,B.Mask,F.Silkscreen,B.Silkscreen,Edge.Cuts"
    subprocess.run([cli, "pcb", "export", "gerbers", "--layers", layers, "--subtract-soldermask",
                    "-o", fab + os.sep, PCB_FILE], check=True, capture_output=True)
    subprocess.run([cli, "pcb", "export", "drill", "--format", "excellon", "--excellon-separate-th",
                    "--generate-map", "--map-format", "gerberx2", "-o", fab + os.sep, PCB_FILE],
                   check=True, capture_output=True)
    files = sorted(glob.glob(os.path.join(fab, "*")))
    zpath = os.path.join(PRJ_DIR, "output", gk.PRJ + "_gerbers.zip")
    with zipfile.ZipFile(zpath, "w", zipfile.ZIP_DEFLATED) as z:
        for f in files:
            z.write(f, os.path.basename(f))
    print("fab:", len(files), "files ->", zpath)
    export_jlc(cli)


def export_jlc(cli):
    """JLCPCB assembly files for the SMD parts (Assembly = smd, not DNP, LCSC # known):
    output/jlcpcb/*_BOM_JLC.csv (Comment, Designator, Footprint, LCSC Part #) and *_CPL_JLC.csv.
    Through-hole parts (headers, sockets, SW1) stay hand-soldered; DNP ESD diodes are left out."""
    import csv
    out = os.path.join(PRJ_DIR, "output", "jlcpcb")
    os.makedirs(out, exist_ok=True)
    smd = {r: p for r, p in gk.PARTS.items()
           if p["fields"].get("Assembly") == "smd" and not p["dnp"] and p["fields"].get("LCSC")}
    pos = os.path.join(out, "pos_all.csv")
    subprocess.run([cli, "pcb", "export", "pos", "--format", "csv", "--units", "mm", "--side", "front",
                    "--exclude-dnp", "-o", pos, PCB_FILE], check=True, capture_output=True)
    with open(pos, encoding="utf-8") as f:
        rows = [r for r in csv.DictReader(f) if r["Ref"] in smd]
    os.remove(pos)
    assert {r["Ref"] for r in rows} == set(smd), "CPL / BOM mismatch"
    with open(os.path.join(out, gk.PRJ + "_CPL_JLC.csv"), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f)
        w.writerow(["Designator", "Mid X", "Mid Y", "Layer", "Rotation"])
        for r in sorted(rows, key=lambda r: (r["Ref"].rstrip("0123456789"), int(r["Ref"].lstrip("ABCDEFGHIJKLMNOPQRSTUVWXYZ")))):
            w.writerow([r["Ref"], f'{float(r["PosX"]):.4f}mm', f'{float(r["PosY"]):.4f}mm', "Top", r["Rot"]])
    groups = {}
    for ref, p in smd.items():
        groups.setdefault((p["value"], p["fp"].split(":")[1], p["fields"]["LCSC"]), []).append(ref)
    with open(os.path.join(out, gk.PRJ + "_BOM_JLC.csv"), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f)
        w.writerow(["Comment", "Designator", "Footprint", "LCSC Part #"])
        for (value, fp, lcsc), refs in sorted(groups.items()):
            w.writerow([value, ",".join(sorted(refs, key=lambda r: (r.rstrip("0123456789"), int(r.lstrip("ABCDEFGHIJKLMNOPQRSTUVWXYZ"))))), fp, lcsc])
    print(f"jlcpcb: {len(rows)} SMD placements, {len(groups)} BOM lines -> {out}")


if __name__ == "__main__":
    if "--fab-only" in sys.argv:                          # re-export from the saved board, no re-route
        export_fab()
        sys.exit(0)
    if "--no-route" in sys.argv:
        board, nets = build()
        silk(board)
        pcbnew.SaveBoard(PCB_FILE, board)
        print("saved", PCB_FILE)
        sys.exit(0)
    # Freerouting's result depends on its settings; keep the first one that passes the full DRC
    # (Freerouting rounding can leave a track a hair under 0.15mm, or give up on one connection).
    for clearance_um, passes in ((151, 40), (152, 40), (151, 60), (150, 40), (153, 80)):
        board, nets = build()
        silk(board)
        route(board, clearance_um, passes)
        zones(board, nets)
        stitch(board, nets)
        pcbnew.SaveBoard(PCB_FILE, board)
        violations, unconnected = drc_counts()
        print(f"routing clearance {clearance_um}um, {passes} passes: {violations} DRC violations, {unconnected} unconnected")
        if violations == 0 and unconnected == 0:
            break
    else:
        print("WARNING: no routing attempt passed DRC; check reports/drc.rpt")
    print("saved", PCB_FILE)
    export_fab()
