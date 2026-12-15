// Shrike Lite / SLG47910: 2ch delta-sigma DAC + 2ch delta-sigma ADC.
// The RP2040 drives 64-bit SPI analog frames at a fixed period (20 us);
// each frame returns both ADC results and updates both DACs.
// Top-level ports are unchanged, so the I/O Planner mapping stays valid.
(* top *) module main (
    (* iopad_external_pin, clkbuf_inhibit *) input wire clk,
    (* iopad_external_pin *) output wire clk_en,
    (* iopad_external_pin *) input wire rst_n,
    (* iopad_external_pin *) input wire spi_ss_n,
    (* iopad_external_pin *) input wire spi_sck,
    (* iopad_external_pin *) input wire spi_mosi,
    (* iopad_external_pin *) output wire spi_miso,
    (* iopad_external_pin *) output wire spi_miso_en,
    (* iopad_external_pin *) output wire dac0_out,
    (* iopad_external_pin *) output wire dac0_out_en,
    (* iopad_external_pin *) output wire dac1_out,
    (* iopad_external_pin *) output wire dac1_out_en,
    (* iopad_external_pin *) input wire adc0_cmp,
    (* iopad_external_pin *) output wire adc0_feedback,
    (* iopad_external_pin *) output wire adc0_feedback_en,
    (* iopad_external_pin *) input wire adc1_cmp,
    (* iopad_external_pin *) output wire adc1_feedback,
    (* iopad_external_pin *) output wire adc1_feedback_en
);
    assign clk_en = 1'b1;
    assign dac0_out_en = 1'b1;
    assign dac1_out_en = 1'b1;
    assign adc0_feedback_en = 1'b1;
    assign adc1_feedback_en = 1'b1;

    wire [7:0]  opcode;
    wire        opcode_valid;
    wire [15:0] read_data;
    wire [15:0] dac0_active;
    wire [15:0] dac1_active;

    wire        frame_start;
    wire        frame_dac_valid;
    wire [15:0] frame_dac0;
    wire [15:0] frame_dac1;
    wire [21:0] adc0_tri;
    wire [21:0] adc1_tri;
    wire [11:0] adc0_len;
    wire [11:0] adc1_len;

    // Frame sequence number (increments at every CS falling edge).
    reg [3:0] frame_seq;
    always @(posedge clk or negedge rst_n) begin
        if (!rst_n)
            frame_seq <= 4'd0;
        else if (frame_start)
            frame_seq <= frame_seq + 4'd1;
    end

    // MISO frame: [seq 4][window_len 12][CMP1 CMP0][ADC0 22][0 0][ADC1 22]
    // CMP1/CMP0: raw comparator inputs at the frame snapshot (bring-up diagnostics only;
    // the decimated values do not use them).
    wire [63:0] frame_tx = {frame_seq, adc0_len, adc1_cmp, adc0_cmp, adc0_tri, 2'b00, adc1_tri};

    spi_mode0_slave u_spi (
        .clk(clk), .rst_n(rst_n),
        .spi_sck(spi_sck), .spi_cs_n(spi_ss_n),
        .spi_mosi(spi_mosi), .spi_miso(spi_miso),
        .spi_miso_en(spi_miso_en),
        .opcode(opcode), .opcode_valid(opcode_valid),
        .read_data(read_data),
        .frame_start(frame_start),
        .frame_tx(frame_tx),
        .frame_dac_valid(frame_dac_valid),
        .frame_dac0(frame_dac0), .frame_dac1(frame_dac1)
    );

    dac_adc_registers u_regs (
        .clk(clk), .rst_n(rst_n),
        .opcode(opcode), .opcode_valid(opcode_valid),
        .read_data(read_data),
        .dac0_active(dac0_active), .dac1_active(dac1_active),
        .frame_dac_valid(frame_dac_valid),
        .frame_dac0(frame_dac0), .frame_dac1(frame_dac1)
    );

    sigma_delta_dac u_dac0 (
        .clk(clk), .rst_n(rst_n),
        .code(dac0_active), .bit_out(dac0_out)
    );

    sigma_delta_dac u_dac1 (
        .clk(clk), .rst_n(rst_n),
        .code(dac1_active), .bit_out(dac1_out)
    );

    sigma_delta_adc u_adc0 (
        .clk(clk), .rst_n(rst_n),
        .cmp_in(adc0_cmp),
        .feedback(adc0_feedback),
        .frame_start(frame_start),
        .tri_value(adc0_tri),
        .window_len(adc0_len)
    );

    sigma_delta_adc u_adc1 (
        .clk(clk), .rst_n(rst_n),
        .cmp_in(adc1_cmp),
        .feedback(adc1_feedback),
        .frame_start(frame_start),
        .tri_value(adc1_tri),
        .window_len(adc1_len)
    );
endmodule
