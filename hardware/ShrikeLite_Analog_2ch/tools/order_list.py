"""Parts list (Japanese, Excel) and DigiKey order files from BOM.csv.

    python tools/order_list.py [--kits N] [--esd]

  output/order/部品表.csv              1 board, Excel-friendly (UTF-8 with BOM)
  output/order/DigiKey_BOM.csv         upload to DigiKey myLists (BOM Manager), then "add to cart"
  output/order/DigiKey_quickadd.txt    paste into the cart's bulk add box ("qty, part number, reference")

The DigiKey part numbers are the qty-1 packagings (cut tape / tube / bulk), so no reel minimums apply.
BOM.csv is written by gen_kicad.py; rerun this after regenerating it.
D1-D10 (ESD, DNP) are left out unless --esd. The Shrike Lite module itself is not a DigiKey part.
"""
import argparse
import csv
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
PROJ = os.path.dirname(HERE)
OUT = os.path.join(PROJ, "output", "order")

# "Maker MPN", "Maker MPN x2", "Maker MPN x2 (comment)"
ORDER_RE = re.compile(r"^(?P<mfr>.+?)\s+(?P<mpn>\S+)(?:\s+x(?P<mult>\d+))?(?:\s*\(.*\))?$")

ROLE_JA = {  # first word of the Refs column -> what it is, for the Japanese list
    "C": "コンデンサ", "R": "抵抗", "D": "ダイオード", "FB": "フェライトビーズ", "U": "IC",
    "J": "ピンヘッダ", "SW": "DIP スイッチ", "MOD": "Shrike Lite 用ソケット",
}


def kind(ref):
    return ROLE_JA[re.match(r"[A-Z]+", ref).group()]


def read_bom():
    with open(os.path.join(PROJ, "BOM.csv"), newline="", encoding="utf-8-sig") as f:
        return [r for r in csv.DictReader(f) if r["Refs"] and not r["Refs"].startswith("#")]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kits", type=int, default=1, help="number of boards to buy for")
    ap.add_argument("--esd", action="store_true", help="also buy the optional D1-D10 ESD diodes")
    args = ap.parse_args()
    os.makedirs(OUT, exist_ok=True)

    rows = read_bom()
    order = {}  # mpn -> line, merges rows that share a part (J3/J4)
    for r in rows:
        if r["DNP"] and not args.esd:
            continue
        m = ORDER_RE.match(r["Order MPN (DigiKey)"])
        assert m, r["Order MPN (DigiKey)"]
        qty = int(r["Qty"]) * int(m["mult"] or 1)
        line = order.setdefault(m["mpn"], {"mfr": m["mfr"], "mpn": m["mpn"], "dk": r["DigiKey #"],
                                           "qty": 0, "refs": [], "value": []})
        line["qty"] += qty
        line["refs"] += r["Refs"].split()
        line["value"].append(r["Value"])

    with open(os.path.join(OUT, "部品表.csv"), "w", newline="", encoding="utf-8-sig") as f:
        w = csv.writer(f)
        w.writerow(["部品番号", "数量(1枚)", "種類", "値", "パッケージ", "メーカー", "メーカー型番",
                    "DigiKey 品番", "LCSC 番号", "実装", "備考"])
        for r in rows:
            m = ORDER_RE.match(r["Order MPN (DigiKey)"])
            note = "未実装オプション（キットに含めない）" if r["DNP"] else r["Sourcing note"]
            w.writerow([r["Refs"], int(r["Qty"]) * int(m["mult"] or 1), kind(r["Refs"]), r["Value"],
                        r["Footprint"].split(":")[-1], m["mfr"], m["mpn"], r["DigiKey #"], r["LCSC #"],
                        "表面実装" if r["Assembly"] == "smd" else "スルーホール", note])
        w.writerow([])
        w.writerow(["MOD1", 1, "モジュール", "Vicharak Shrike Lite", "", "Vicharak", "", "", "", "",
                    "DigiKey では扱いなし。別途入手"])

    lines = sorted(order.values(), key=lambda l: l["refs"][0])
    with open(os.path.join(OUT, "DigiKey_BOM.csv"), "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["Quantity", "DigiKey Part Number", "Manufacturer Part Number", "Manufacturer",
                    "Customer Reference"])
        for l in lines:
            w.writerow([l["qty"] * args.kits, l["dk"], l["mpn"], l["mfr"], " ".join(l["refs"])])
    with open(os.path.join(OUT, "DigiKey_quickadd.txt"), "w", encoding="utf-8") as f:
        for l in lines:
            # customer reference is limited to 48 chars in the cart
            f.write(f"{l['qty'] * args.kits}, {l['dk']}, {' '.join(l['refs'])[:48]}\n")

    print(f"{len(lines)} DigiKey lines, {sum(l['qty'] for l in lines) * args.kits} pcs "
          f"for {args.kits} board(s) -> {OUT}")


if __name__ == "__main__":
    main()
