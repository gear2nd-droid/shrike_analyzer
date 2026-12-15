"""Behavioural model of the DS-DAC output (RTL sigma_delta_dac.v + R 10k / C 10nF + U2 follower + 100R).

Not SPICE: the FPGA pin is an ideal 0 / 3.3V switch, the RC is solved exactly
per 50MHz clock with lfilter, the follower is ideal. Shows ripple vs code, step
settling, the output bandwidth and the error from R_ISO into a load.
"""
import numpy as np
from scipy.signal import lfilter

F_CLK = 50e6
VDD = 3.3
R, C = 10e3, 10e-9
R_ISO = 100.0
TAU = R * C
ALPHA = 1 - np.exp(-1 / (F_CLK * TAU))
LSB16 = VDD / 65536
LSB12 = VDD / 4096


def bitstream(code, n, acc0=0):
    """First-order DS exactly as the RTL: carry of a 16-bit accumulator."""
    k = np.arange(1, n + 1, dtype=np.int64)
    total = acc0 + k * code
    return np.diff(np.concatenate(([acc0 >> 16], total >> 16))).astype(float), int(total[-1] & 0xFFFF)


def rc(x, y0):
    y, _ = lfilter([ALPHA], [1, -(1 - ALPHA)], x, zi=[(1 - ALPHA) * y0])
    return y


def ripple_scan():
    n_settle = int(12 * TAU * F_CLK)          # 12 tau: settled far below 1 LSB16
    n_meas = int(2.7e-3 * F_CLK)              # >= 2 idle-tone periods for code >= 1
    codes = sorted(set([1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 4096,
                        0x4000, 0x7FFF, 0x8000, 0x8001, 0x8010, 0xC000,
                        0xFFFF - 255, 0xFFFF - 15, 0xFFFF - 1, 0xFFFF]
                       + list(np.linspace(1, 0xFFFF, 40).astype(int))))
    rows = []
    for code in codes:
        x, _ = bitstream(code, n_settle + n_meas)
        y = rc(VDD * x, VDD * code / 65536)[n_settle:]
        rows.append((code, y.mean(), y.max() - y.min()))
    return rows


def step_settle(c0, c1, tol):
    n0 = int(12 * TAU * F_CLK)
    x0, acc = bitstream(c0, n0)
    y0 = rc(VDD * x0, VDD * c0 / 65536)[-1]
    n1 = int(15 * TAU * F_CLK)
    x1, _ = bitstream(c1, n1, acc)
    y = rc(VDD * x1, y0)
    target = VDD * c1 / 65536
    out = np.nonzero(np.abs(y - target) > tol)[0]
    return (out[-1] + 1) / F_CLK if len(out) else 0.0


def main():
    print(f"R={R:.0f} C={C*1e9:.0f}nF tau={TAU*1e6:.0f}us fc={1/(2*np.pi*TAU):.0f}Hz "
          f"LSB16={LSB16*1e6:.1f}uV LSB12={LSB12*1e3:.2f}mV")

    print("\n== ripple vs code (after 12 tau) ==")
    rows = ripple_scan()
    worst = max(rows, key=lambda r: r[2])
    for code, mean, pp in rows:
        if code in (1, 16, 256, 4096, 0x4000, 0x8000, 0x8001, 0xC000, 0xFFFF) or code == worst[0]:
            err = mean - VDD * code / 65536
            print(f"code=0x{code:04X} mean={mean:.5f}V err={err*1e6:+6.1f}uV ripple={pp*1e3:7.3f}mVpp "
                  f"({pp/LSB12:5.2f} LSB12)")
    print(f"worst ripple: code=0x{worst[0]:04X} {worst[2]*1e3:.3f}mVpp")
    print(f"analytic: single 20ns pulse step = {VDD/(F_CLK*TAU)*1e3:.3f}mV; "
          f"0x8000 (25MHz square) = {VDD*0.25*2/(F_CLK*TAU)*1e3:.3f}mVpp")
    print("idle tone: a code k away from 0 / 0x8000 / 0xFFFF repeats every 65536/k clk "
          f"(k=1: {65536/F_CLK*1e3:.2f}ms = {F_CLK/65536:.0f}Hz, inside the RC passband)")

    print("\n== step settling (0x1000 -> 0xF000 and back) ==")
    for name, tol in (("1 LSB12 (0.8mV)", LSB12), ("1 LSB16 (50uV)", LSB16), ("1% of step", 0.01 * VDD * 0xE000 / 65536)):
        up = step_settle(0x1000, 0xF000, tol)
        dn = step_settle(0xF000, 0x1000, tol)
        print(f"{name:18s} up={up*1e3:.3f}ms down={dn*1e3:.3f}ms (= {up/TAU:.1f} tau)")

    print("\n== output bandwidth (1st-order RC, code updated at f_upd) ==")
    f_upd = 1e6 / 100                         # 3 SPI frames (72 bit) at 1MHz + CS gaps ~ 100us
    for f in (10, 100, 500, 1000, 1592, 2000, 5000):
        h_rc = 1 / np.sqrt(1 + (2 * np.pi * f * TAU) ** 2)
        h_zoh = abs(np.sinc(f / f_upd))
        print(f"f={f:5d}Hz RC={20*np.log10(h_rc):6.2f}dB  RC+ZOH@{f_upd/1e3:.0f}kS/s={20*np.log10(h_rc*h_zoh):6.2f}dB "
              f"phase={-np.degrees(np.arctan(2*np.pi*f*TAU)):6.1f}deg")

    print("\n== load error through R_ISO = 100R (buffer output is low impedance) ==")
    for name, r_load, v_ref in (("ADC input via JP1/JP2 (1M to GND)", 1e6, 0.0),
                                ("10k to GND", 10e3, 0.0), ("1k to 1.65V", 1e3, 1.65)):
        errs = []
        for code in (0x1000, 0x8000, 0xF000):
            v = VDD * code / 65536
            errs.append((v * r_load + v_ref * R_ISO) / (r_load + R_ISO) - v)
        print(f"{name:34s} err @0x1000/0x8000/0xF000 = " + " / ".join(f"{e*1e3:+.2f}mV" for e in errs))
    print("old circuit (1k / 100nF, no buffer) into the 47k ADC input: about +-30mV at 0x1000/0xF000")
    print(f"FPGA pin current into R: max {VDD/R*1e3:.2f}mA (was 3.3mA with 1k)")


if __name__ == "__main__":
    main()
