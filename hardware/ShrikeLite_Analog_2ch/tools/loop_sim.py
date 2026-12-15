# -*- coding: utf-8 -*-
"""Behavioural time-step model of one ADC channel (NOT a SPICE simulation).

Models: R_IN / R_FB / C_INT node, ideal 0/3.3V FPGA feedback driver, comparator
with propagation delay, symmetric hysteresis and input offset, and the RTL in
fpga/.../sigma_delta_adc.v (cmp_meta -> cmp_sync -> feedback registers, 4096
clock window at 50MHz, value = (4096 - high_count) << 4).

Not modelled: output slew, FPGA pin resistance, supply/VREF ripple, resistor
mismatch, PCB parasitics, metastability. Use it to sanity-check loop polarity,
monotonicity, ripple and the response to steps / sine inputs only.

    python tools/loop_sim.py
"""
import math

VDD = 3.3
VREF = VDD / 2
R_IN = R_FB = 47e3
C_INT = 1e-9                 # 1 nF (was 220 pF with the 4.5 ns TLV3502)
F_CLK = 50e6                 # FPGA PLL output (.ffpga pllRequiredFout)
N_WIN = 4096
T_WIN = N_WIN / F_CLK        # 81.92 us -> 12.207 kS/s
SUB = 10                     # integration sub-steps per clock (2 ns)

# typical propagation delay at small overdrive / hysteresis, from the datasheets
COMPARATORS = {
    "TLV3202 (SOIC-8)": dict(t_pd=47e-9, v_hys=1.2e-3, v_os_max=5e-3),     # SBOS561C, 20mV overdrive
    # small-overdrive / ramp-input margin: the loop still works with 5x the datasheet delay
    "TLV3202, delay x5": dict(t_pd=250e-9, v_hys=1.2e-3, v_os_max=5e-3),
}


def run(vin_fn, windows, t_pd, v_hys, v_os=0.0, c_int=C_INT):
    """vin_fn(t) -> input voltage. Returns (codes per window, VINT p-p after the first window)."""
    dt = 1 / F_CLK / SUB
    v = VREF
    cmp_out = 1
    pending = []                     # (time, new_state) comparator transitions
    meta = sync = fb = 0
    t = 0.0
    codes = []
    vmin, vmax = 9, -9
    high = 0
    thr = VREF + v_os                # + input = VREF; offset moves the switching point
    for clk in range(N_WIN * windows):
        vin = vin_fn(t)
        for _ in range(SUB):
            v += ((vin - v) / R_IN + (fb * VDD - v) / R_FB) * dt / c_int
            t += dt
            # comparator: + = VREF, - = VINT, output high when VINT < VREF
            want = pending[-1][1] if pending else cmp_out
            if v < thr - v_hys / 2:
                want_new = 1
            elif v > thr + v_hys / 2:
                want_new = 0
            else:
                want_new = want
            if want_new != want:
                pending.append((t + t_pd, want_new))
            while pending and pending[0][0] <= t:
                cmp_out = pending.pop(0)[1]
        meta, sync, fb = cmp_out, meta, sync     # rising clock edge (non-blocking semantics)
        if clk >= N_WIN:
            vmin, vmax = min(vmin, v), max(vmax, v)
        high += fb
        if clk % N_WIN == N_WIN - 1:
            codes.append(0xFFFF if high == 0 else ((N_WIN - high) & 0xFFF) << 4)
            high = 0
    return codes, vmax - vmin


def to_v(code):
    return code / 65536 * VDD


def dc_test(name, p):
    print(f"\n[{name}] DC transfer (offset 0 / +max / -max), codes of windows 2-3")
    prev, mono = -1, True
    for vin in (0.1, 0.5, 1.0, 1.65, 2.3, 2.8, 3.2):
        row = []
        for os_ in (0.0, p["v_os_max"], -p["v_os_max"]):
            codes, rip = run(lambda t: vin, 3, p["t_pd"], p["v_hys"], os_)
            row.append((sum(codes[1:]) / 2, rip))
        mono &= row[0][0] > prev
        prev = row[0][0]
        err = [(to_v(c) - vin) * 1e3 for c, _ in row]
        print(f"  VIN {vin:4.2f}V  code {row[0][0]:7.0f} (ideal {vin / VDD * 65536:7.0f})  "
              f"err {err[0]:+6.1f} / {err[1]:+6.1f} / {err[2]:+6.1f} mV   VINT ripple {row[0][1] * 1e3:5.1f} mV p-p")
    print("  monotonic:", mono)


def step_test(name, p):
    print(f"\n[{name}] step 0.5V -> 2.8V at 30% of window 2 (window = {T_WIN * 1e6:.2f} us)")
    t_step = T_WIN * 2.3
    codes, _ = run(lambda t: 0.5 if t < t_step else 2.8, 6, p["t_pd"], p["v_hys"])
    for i, c in enumerate(codes):
        lo, hi = i * T_WIN, (i + 1) * T_WIN
        frac = min(max((hi - t_step) / T_WIN, 0), 1)      # ideal = window average of the input
        ideal = 0.5 + (2.8 - 0.5) * frac
        print(f"  window {i}: {to_v(c):5.3f} V   ideal window average {ideal:5.3f} V")


def sine_test(name, p):
    print(f"\n[{name}] sine 1.65V +- 1.2V: output vs ideal window average (fs = {1 / T_WIN / 1e3:.2f} kS/s)")
    a, w_n = 1.2, 14
    for f in (100, 1000, 3000, 5000):
        w = 2 * math.pi * f
        codes, _ = run(lambda t: VREF + a * math.sin(w * t), w_n, p["t_pd"], p["v_hys"])
        errs = []
        for i, c in enumerate(codes[1:], 1):
            lo, hi = i * T_WIN, (i + 1) * T_WIN
            ideal = VREF + a * (math.cos(w * lo) - math.cos(w * hi)) / (w * T_WIN)
            errs.append(to_v(c) - ideal)
        sinc = abs(math.sin(math.pi * f * T_WIN) / (math.pi * f * T_WIN))
        print(f"  {f:5d} Hz: window-average gain {sinc:5.3f} ({20 * math.log10(sinc):5.1f} dB), "
              f"model - ideal: max {max(abs(e) for e in errs) * 1e3:5.1f} mV")


if __name__ == "__main__":
    print(f"behavioural model, NOT SPICE. R_IN = R_FB = {R_IN / 1e3:.0f}k, C_INT = {C_INT * 1e12:.0f}pF, "
          f"{F_CLK / 1e6:.0f} MHz, {N_WIN}-clock window")
    for name, p in COMPARATORS.items():
        dc_test(name, p)
        step_test(name, p)
        sine_test(name, p)
