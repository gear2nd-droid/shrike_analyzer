"""Runs tb_analog.v with Icarus Verilog and checks the results.

    python fpga/sim/run_sim.py

Needs `iverilog` / `vvp` on PATH. On Windows without them, it runs them in WSL
(`wsl iverilog ...`); IVERILOG_ROOT may point to an unpacked Debian package
(`apt-get download iverilog && dpkg -x iverilog_*.deb <dir>`, no root needed).

Decoding follows software/shrike-protocol/src/analog.rs (Normalizer).
"""
import math
import os
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SRC = HERE.parent / "shrike_analyzer_fpga" / "ffpga" / "src"
RTL = ["main.v", "spi_mode0_slave.v", "dac_adc_registers.v", "sigma_delta_dac.v", "sigma_delta_adc.v"]


def to_wsl(p: Path) -> str:
    s = str(p).replace("\\", "/")
    return f"/mnt/{s[0].lower()}{s[2:]}" if s[1] == ":" else s


def run(plusargs: str = "") -> str:
    files = [HERE / "tb_analog.v"] + [SRC / f for f in RTL]
    out = HERE / "tb_analog.vvp"
    if shutil.which("iverilog"):
        subprocess.run(["iverilog", "-g2012", "-o", str(out), *map(str, files)], check=True)
        return subprocess.run(["vvp", "-n", str(out), *plusargs.split()], check=True, capture_output=True, text=True).stdout
    root = os.environ.get("IVERILOG_ROOT", "~/tools/iv/root")
    iv = f"{root}/usr/bin/iverilog -B {root}/usr/lib/x86_64-linux-gnu/ivl"
    vvp = f"{root}/usr/bin/vvp -M {root}/usr/lib/x86_64-linux-gnu/ivl"
    if subprocess.run(["wsl", "bash", "-lc", "command -v iverilog"], capture_output=True).returncode == 0:
        iv, vvp = "iverilog", "vvp"
    cmd = f"{iv} -g2012 -o {to_wsl(out)} {' '.join(to_wsl(f) for f in files)} && {vvp} -n {to_wsl(out)} {plusargs}"
    return subprocess.run(["wsl", "bash", "-lc", cmd], check=True, capture_output=True, text=True).stdout


def decode(prev_len, f):
    a, b = prev_len, f["len"]
    w = a * (a + 1) // 2 + b * (b + 1) // 2
    recip = (65535 << 32) // w
    return [((w - min(t, w)) * recip >> 32) / 65535 * 3.3 for t in (f["tri0"], f["tri1"])]


def sine(t_s):
    return 1.65 + 1.2 * math.sin(2 * math.pi * 500 * t_s)


def tri_avg(t_end_ns, a_ns, b_ns, fn, steps=400):
    """Triangle-weighted mean of fn over [t_end - a - b, t_end] (peak at t_end - b)."""
    num = den = 0.0
    t0, peak = t_end_ns - a_ns - b_ns, t_end_ns - b_ns
    for i in range(steps):
        t = t0 + (i + 0.5) * (a_ns + b_ns) / steps
        wgt = (t - t0) / a_ns if t < peak else (t_end_ns - t) / b_ns
        num += wgt * fn(t * 1e-9)
        den += wgt
    return num / den


def main():
    fails = []
    for delay in (47, 250):
        print(f"== comparator delay {delay} ns" + (" (typical)" if delay == 47 else " (5x, slow crossing)"))
        fails += check_run(run(f"+cmpdelay={delay}"))
    print("PASS" if not fails else f"FAIL ({len(fails)})")
    sys.exit(1 if fails else 0)


def check_run(text):
    vers, frames = [], []
    for line in text.splitlines():
        p = line.split()
        if p and p[0] == "VER":
            vers.append(p[1])
        elif p and p[0] == "F":
            frames.append(dict(t=int(p[1]), seq=int(p[2]), len=int(p[3]), tri0=int(p[4]), tri1=int(p[5]),
                               ones0=int(p[6]), ones1=int(p[7]), vin0=float(p[8]), vin1=float(p[9])))
    fails = []

    def check(ok, msg):
        print(("  OK  " if ok else "  NG  ") + msg)
        if not ok:
            fails.append(msg)

    print(f"{len(frames)} frames")
    check(vers == ["0200", "0200"], f"register read version {vers}")
    # (the register read before frame 200 also pulls CS low, so the number skips one there)
    seq_ok = all((frames[k]["seq"] - frames[k - 1]["seq"]) % 16 == (2 if k == 200 else 1)
                 for k in range(1, len(frames)))
    check(seq_ok, "frame sequence number increments by 1")
    lens = sorted({f["len"] for f in frames[1:-5]})
    check(all(995 <= x <= 1005 for x in lens), f"window lengths {lens} (50 MHz x 20 us = 1000)")

    # phases: [0,40) DC 0.5/2.8, [40,80) DC 1.65/0.05, [80,200) sine/3.25, [200,205) after reg read
    phases = [
        ("DC", 0, 40, (0.5, 2.8), (0x1000, 0xC000)),
        ("DC", 40, 80, (1.65, 0.05), (0x8000, 0xFFFF)),
        ("sine", 80, 200, (None, 3.25), (0x0001, 0x0000)),
    ]
    for kind, lo, hi, vins, codes in phases:
        errs = [[], []]
        dac_err = [[], []]
        for k in range(lo + 4, hi):
            f, prev = frames[k], frames[k - 1]
            v = decode(prev["len"], f)
            t_fall = f["t"] - 20000  # CS falling edge of this frame ended the window
            for ch in range(2):
                if vins[ch] is None:
                    ideal = tri_avg(t_fall, prev["len"] * 19.996, f["len"] * 19.996, sine)
                else:
                    ideal = vins[ch]
                errs[ch].append(v[ch] - ideal)
                # DAC: high clocks in the window vs code / 65536
                ones = f["ones0" if ch == 0 else "ones1"]
                dac_err[ch].append(ones - codes[ch] / 65536 * f["len"])
        for ch in range(2):
            e = errs[ch]
            what = "500 Hz sine 1.65+-1.2 V" if vins[ch] is None else f"{vins[ch]:.2f} V"
            tol = 0.020 if 0.2 < (vins[ch] or 1.65) < 3.1 else 0.040
            worst = max(e, key=abs)
            check(abs(worst) < tol,
                  f"ADC{ch} {what}: mean {sum(e) / len(e) * 1000:+.1f} mV, worst {worst * 1000:+.1f} mV (limit {tol * 1000:.0f})")
            d = dac_err[ch]
            worst = max(d, key=abs)
            check(abs(worst) <= 2.0, f"DAC{ch} code 0x{codes[ch]:04X}: high clocks per window off by at most {worst:+.2f}")
    # after the register read the DAC codes must be unchanged
    tail = frames[-3:]
    check(all(abs(f["ones0"] - 0x0001 / 65536 * f["len"]) <= 2 and f["ones1"] == 0 for f in tail),
          "register read between frames leaves the DAC codes unchanged")
    return fails


if __name__ == "__main__":
    main()
