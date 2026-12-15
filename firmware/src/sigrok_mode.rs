// sigrok-pico 互換モード（MODE1 スイッチ ON）。PulseView / sigrok-cli の raspberrypi-pico ドライバで使う。
//
// コマンドの解読とデータ形式は replyzer_protocol::sigrok（PC でテスト済み）。ここは取得との接続だけ:
// - 全機能版: DI 10MHz + AD 2ch（AD を使うときはサンプリング周波数を 50kHz の整数分の1に限る）
// - 高速DI版: DI 50MHz のみ
// USB は枠なし（COBS なし）。core1 は受信バイトを xcore::RXB に、送信バイトをそのまま USB に流す。
use replyzer_protocol::sigrok::{self, Cmd, Encoder, Parser, Sampler};

use crate::xcore;

/// AD の値: 0.25mV 単位、7bit × 2 バイト（0..13200 = 0..3.3V）。
const A_SIZE: u8 = 2;
const A_SCALE_UV: u32 = 250;
const A_FULL: u32 = 13_200;
/// AD のフレーム周期（50kS/s）。AD を使う取得のサンプリング周波数はこれの整数分の1。
const AD_FRAME_HZ: u64 = replyzer_protocol::analog::FRAME_HZ as u64;
const HIST: usize = 256;

/// 取得の開始・停止（呼び出し元のエンジンが実装する）。
pub trait Capture {
    /// `rate` で取得を開始し、DI の tick 周波数を返す。`analog`: AD も取る。
    fn sr_start(&mut self, rate: u64, analog: bool) -> u32;
    fn sr_stop(&mut self);
    /// 取得できる最高の DI サンプリング周波数。
    fn sr_max_rate(&self) -> u64;
}

/// core1 へ送るバイトを溜める。一杯になったら送り、入らなければ「落とした」印を付ける。
struct TxBuf {
    buf: [u8; 512],
    len: usize,
    lost: bool,
}

impl TxBuf {
    fn put(&mut self, b: u8) {
        if self.len == self.buf.len() {
            self.flush();
        }
        self.buf[self.len] = b;
        self.len += 1;
    }

    fn put_all(&mut self, s: &[u8]) {
        for &b in s {
            self.put(b);
        }
    }

    fn flush(&mut self) {
        if self.len > 0 {
            if !xcore::TX.push(&self.buf[..self.len]) {
                self.lost = true;
            }
            self.len = 0;
        }
    }
}

struct Run {
    enc: Encoder,
    fixed: bool,
    limit: u64,
    /// DI のみ: 変化の記録から一定周期のサンプルを作る
    sampler: Option<Sampler>,
    /// AD あり: AD のサンプルごとに1スライス。DI はその時刻の値を最近の変化の履歴から引く。
    hist: [(u64, u8); HIST],
    hist_len: usize,
    hist_head: usize,
    produced: u64,
}

impl Run {
    fn level_at(&self, tick: u64) -> u8 {
        // 新しい順に、tick 以前で最後の変化を探す（無ければ履歴で最も古い値）
        let mut oldest = 0;
        for i in 0..self.hist_len {
            let (t, l) = self.hist[(self.hist_head + HIST - 1 - i) % HIST];
            if t <= tick {
                return l;
            }
            oldest = l;
        }
        oldest
    }

    fn done(&self) -> bool {
        self.fixed && self.produced >= self.limit
    }
}

pub struct SigrokSession {
    parser: Parser,
    num_d: u8,
    num_a: u8,
    d_mask: u32,
    a_mask: u8,
    limit: u64,
    rate: u64,
    run: Option<Run>,
    tx: TxBuf,
}

impl SigrokSession {
    /// `num_a`: AD のチャンネル数（高速DI版は 0）
    pub fn new(num_a: u8) -> Self {
        Self {
            parser: Parser::new(),
            num_d: 8,
            num_a,
            d_mask: 0xFF,
            a_mask: ((1u16 << num_a) - 1) as u8,
            limit: 0,
            rate: 1_000_000,
            run: None,
            tx: TxBuf { buf: [0; 512], len: 0, lost: false },
        }
    }

    /// 受信バイト。コマンドがそろえば応答し、取得を開始・停止する。
    pub fn rx(&mut self, bytes: &[u8], cap: &mut impl Capture) {
        for &b in bytes {
            if let Some(cmd) = self.parser.feed(b) {
                self.command(cmd, cap);
            }
        }
        self.tx.flush();
    }

    fn command(&mut self, cmd: Cmd, cap: &mut impl Capture) {
        match cmd {
            Cmd::Reset => {
                if self.run.take().is_some() {
                    cap.sr_stop();
                }
                self.tx.len = 0;
                self.tx.lost = false;
            }
            Cmd::Stop => self.finish(cap),
            Cmd::Identify => {
                let id = sigrok::id_string(self.num_a, A_SIZE, self.num_d);
                self.tx.put_all(&id);
            }
            Cmd::AnalogScale(_) => {
                // "<scale µV>x<offset µV>"
                let mut buf = [0u8; 10];
                let n = fmt_u32(A_SCALE_UV, &mut buf);
                self.tx.put_all(&buf[..n]);
                self.tx.put_all(b"x0");
            }
            Cmd::EnableAnalog { ch, on } => {
                if ch < self.num_a {
                    self.a_mask = if on { self.a_mask | 1 << ch } else { self.a_mask & !(1 << ch) };
                }
                self.tx.put(b'*');
            }
            Cmd::EnableDigital { ch, on } => {
                if ch < self.num_d {
                    self.d_mask = if on { self.d_mask | 1 << ch } else { self.d_mask & !(1 << ch) };
                }
                self.tx.put(b'*');
            }
            Cmd::Limit(n) => {
                self.limit = n;
                self.tx.put(b'*');
            }
            Cmd::Rate(r) => {
                // 先頭が '*' 以外だとホストは開始しない（その文字列がエラーとして表示される）
                if r == 0 || r > cap.sr_max_rate() {
                    self.tx.put_all(b"E: sample rate too high for this mode");
                } else if self.a_mask != 0 && (r > AD_FRAME_HZ || AD_FRAME_HZ % r != 0) {
                    self.tx.put_all(b"E: with analog channels the rate must be 50 kHz / n");
                } else {
                    self.rate = r;
                    self.tx.put(b'*');
                }
            }
            Cmd::TriggerCfg => self.tx.put(b'*'),
            Cmd::Fixed | Cmd::Continuous => {
                if self.run.is_some() {
                    return;
                }
                let analog = self.a_mask != 0;
                let tick_hz = cap.sr_start(self.rate, analog);
                let fixed = cmd == Cmd::Fixed;
                let limit = if fixed { self.limit } else { u64::MAX };
                self.tx.lost = false;
                self.run = Some(Run {
                    enc: Encoder::new(self.num_d, self.d_mask, self.a_mask, A_SIZE),
                    fixed,
                    limit,
                    sampler: (!analog).then(|| Sampler::new(self.rate, tick_hz as u64, fixed.then_some(limit), 0)),
                    hist: [(0, 0); HIST],
                    hist_len: 0,
                    hist_head: 0,
                    produced: 0,
                });
            }
            Cmd::Unknown => {}
        }
    }

    /// 終了マーカーを送り、取得を止める。
    fn finish(&mut self, cap: &mut impl Capture) {
        let Some(mut run) = self.run.take() else { return };
        cap.sr_stop();
        let tx = &mut self.tx;
        run.enc.finish(&mut |b| tx.put(b));
        tx.flush();
    }

    /// DI の変化（全機能版・高速DI版の DI 処理から呼ばれる）。
    pub fn di(&mut self, tick: u64, levels: u8) {
        let Some(run) = self.run.as_mut() else { return };
        if let Some(s) = run.sampler.as_mut() {
            let tx = &mut self.tx;
            s.change(tick, levels as u32, &mut run.enc, &mut |b| tx.put(b));
            run.produced = s.produced();
        } else {
            run.hist[run.hist_head] = (tick, levels);
            run.hist_head = (run.hist_head + 1) % HIST;
            run.hist_len = (run.hist_len + 1).min(HIST);
        }
    }

    /// AD のサンプル（全機能版。取得開始時に要求したサンプリング周波数で来る）。
    pub fn ad(&mut self, tick: u64, v: [u16; 2]) {
        let Some(run) = self.run.as_mut() else { return };
        if run.sampler.is_some() || run.done() {
            return;
        }
        let d = run.level_at(tick) as u32;
        let mut vals = [0u32; 2];
        let mut k = 0;
        for (ch, &raw) in v.iter().enumerate() {
            if self.a_mask >> ch & 1 != 0 {
                vals[k] = raw as u32 * A_FULL / 65535;
                k += 1;
            }
        }
        let tx = &mut self.tx;
        run.enc.sample(d, &vals[..k], &mut |b| tx.put(b));
        run.produced += 1;
    }

    /// `tick` までの DI は全部届いた（ハートビート相当）。同じ値が続く分を送り、
    /// 固定数の取得が終わっていれば終了する。メインループから毎回呼ぶ。
    pub fn progress(&mut self, tick: u64, cap: &mut impl Capture) {
        if self.tx.lost {
            // データを落とした: ホストを中断させる（'!' はデータに使わない文字）
            if self.run.take().is_some() {
                cap.sr_stop();
            }
            self.tx.lost = false;
            self.tx.len = 0;
            let _ = xcore::TX.push(b"!");
            return;
        }
        let Some(run) = self.run.as_mut() else { return };
        let tx = &mut self.tx;
        if let Some(s) = run.sampler.as_mut() {
            s.advance(tick, &mut run.enc, &mut |b| tx.put(b));
            run.produced = s.produced();
        }
        run.enc.flush(&mut |b| tx.put(b));
        if run.done() {
            self.finish(cap);
        }
        self.tx.flush();
    }
}

fn fmt_u32(mut v: u32, buf: &mut [u8; 10]) -> usize {
    let mut tmp = [0u8; 10];
    let mut n = 0;
    loop {
        tmp[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in 0..n {
        buf[i] = tmp[n - 1 - i];
    }
    n
}
