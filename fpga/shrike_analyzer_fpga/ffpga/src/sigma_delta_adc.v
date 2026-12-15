// First-order delta-sigma ADC loop with a frame-synchronous sinc2 (triangle) decimator.
//
// The decimation windows are delimited by frame_start (SPI CS falling edge),
// so every ADC sample is aligned to the RP2040 PIO time base.
// Window lengths may differ by a clock or two (independent oscillators), so the
// triangle is built from two per-window sums that do not depend on absolute time:
//
//   R_k = sum x(p) * (p + 1)   rising weights 1..A over window k
//   F_k = sum x(p) * (B - p)   falling weights B..1 over window k
//                              (= sum of the running count, no multiplier needed)
//
// tri_value  = R_{k-1} + F_k        (triangle over the last two windows)
// window_len = B (length of window k); the firmware keeps A from the previous frame.
// Weight sum W = A(A+1)/2 + B(B+1)/2. Feedback density is inversely proportional
// to VIN, so VIN/3.3V = (W - tri_value) / W.
module sigma_delta_adc (
    input  wire        clk,
    input  wire        rst_n,

    // External comparator output
    input  wire        cmp_in,

    // 1-bit feedback to RC network
    output reg         feedback,

    // Window boundary (one clk pulse at SPI CS falling edge)
    input  wire        frame_start,

    // Result of the window that ended at the last frame_start
    output reg  [21:0] tri_value,
    output reg  [11:0] window_len
);

    reg cmp_meta;
    reg cmp_sync;

    reg [11:0] pos;     // samples so far in the current window
    reg [11:0] cnt;     // running count of feedback ones in the current window
    reg [21:0] r_acc;
    reg [21:0] f_acc;
    reg [21:0] r_prev;

    wire        x        = feedback;
    wire [11:0] cnt_next = cnt + {11'd0, x};

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            cmp_meta   <= 1'b0;
            cmp_sync   <= 1'b0;
            feedback   <= 1'b0;
            pos        <= 12'd0;
            cnt        <= 12'd0;
            r_acc      <= 22'd0;
            f_acc      <= 22'd0;
            r_prev     <= 22'd0;
            tri_value  <= 22'd0;
            window_len <= 12'd0;
        end else begin
            // Synchronize comparator output.
            cmp_meta <= cmp_in;
            cmp_sync <= cmp_meta;

            // Negative feedback:
            // VINT < VREF -> comparator HIGH -> feedback HIGH
            feedback <= cmp_sync;

            if (frame_start) begin
                tri_value  <= r_prev + f_acc;
                r_prev     <= r_acc;
                window_len <= pos;
                // The current sample is position 0 of the new window.
                pos   <= 12'd1;
                cnt   <= {11'd0, x};
                r_acc <= {21'd0, x};
                f_acc <= {21'd0, x};
            end else begin
                if (pos != 12'hFFF)
                    pos <= pos + 12'd1;
                cnt   <= cnt_next;
                r_acc <= r_acc + (x ? ({10'd0, pos} + 22'd1) : 22'd0);
                f_acc <= f_acc + {10'd0, cnt_next};
            end
        end
    end

endmodule
