// Register bank.
//   3-byte register read (boot-time check only):
//     0xF0 READ protocol version (0x0200)
//   Analog frames (opcode 0xA5, 64 bits) update both DACs at once on CS rising edge.
//   ADC data is only available through analog frames.
module dac_adc_registers (
    input  wire        clk,
    input  wire        rst_n,
    input  wire [7:0]  opcode,
    input  wire        opcode_valid,
    output reg  [15:0] read_data,
    output reg  [15:0] dac0_active,
    output reg  [15:0] dac1_active,
    input  wire        frame_dac_valid,
    input  wire [15:0] frame_dac0,
    input  wire [15:0] frame_dac1
);
    localparam [15:0] VERSION = 16'h0200;

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            dac0_active <= 16'h0000;
            dac1_active <= 16'h0000;
            read_data   <= 16'h0000;
        end else begin
            if (opcode_valid)
                read_data <= (opcode == 8'hF0) ? VERSION : 16'h0000;
            if (frame_dac_valid) begin
                dac0_active <= frame_dac0;
                dac1_active <= frame_dac1;
            end
        end
    end
endmodule
