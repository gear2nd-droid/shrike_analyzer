// First-order 16-bit sigma-delta / pulse-density modulator.
// Intended as a DC and low-bandwidth proof-of-concept, not a precision DAC.
module sigma_delta_dac (
    input  wire        clk,
    input  wire        rst_n,
    input  wire [15:0] code,
    output reg         bit_out
);
    reg [15:0] accumulator;
    wire [16:0] sum = {1'b0, accumulator} + {1'b0, code};

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            accumulator <= 16'd0;
            bit_out     <= 1'b0;
        end else begin
            accumulator <= sum[15:0];
            bit_out     <= sum[16];
        end
    end
endmodule
