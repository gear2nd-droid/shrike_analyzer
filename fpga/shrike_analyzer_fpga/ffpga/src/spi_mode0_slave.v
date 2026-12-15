// SPI mode 0 slave, MSB first. Two transaction kinds share the bus:
//
// 1) Register read (24 SCK, boot-time version check):
//      MOSI: [opcode] [x] [x]
//      MISO: [don't care] [reply_hi] [reply_lo]
// 2) Analog frame (64 SCK, opcode 0xA5), issued periodically by the RP2040 PIO:
//      MOSI: [0xA5] [flags] [DAC0 hi lo] [DAC1 hi lo] [reserved x2]
//      MISO: frame_tx[63:0] captured just after CS falls
//    CS falling edge  -> frame_start pulse (ADC windows end here)
//    CS rising edge   -> frame_dac_valid pulse if exactly 64 bits were received
//
// SCK, CS and MOSI are resynchronized to clk (50 MHz), so SCK must stay
// at or below ~6 MHz with >= 80 ns high/low time. MISO changes on SCK falling
// edges; the master should sample it late in the SCK high phase.
module spi_mode0_slave (
    input  wire        clk,
    input  wire        rst_n,
    input  wire        spi_sck,
    input  wire        spi_cs_n,
    input  wire        spi_mosi,
    output reg         spi_miso,
    output wire        spi_miso_en,
    // register read interface
    output reg  [7:0]  opcode,
    output reg         opcode_valid,
    input  wire [15:0] read_data,
    // analog frame interface
    output reg         frame_start,
    input  wire [63:0] frame_tx,
    output reg         frame_dac_valid,
    output reg  [15:0] frame_dac0,
    output reg  [15:0] frame_dac1
);
    localparam [7:0] FRAME_OPCODE = 8'hA5;

    reg [1:0] sck_sync;
    reg [1:0] cs_sync;
    reg [1:0] mosi_sync;
    reg       sck_last;
    reg       cs_active_last;
    reg [6:0] bit_cnt;      // 0..64
    reg [63:0] rx;
    reg [63:0] tx;          // tx[63] is the bit currently on MISO
    reg       load_tx;      // frame_tx is valid one clock after frame_start
    reg       reg_pend;  // register bank latches read_data after opcode_valid
    reg       reg_load;

    wire cs_active = ~cs_sync[1];
    wire cs_begin  = cs_active && !cs_active_last;
    wire cs_end    = !cs_active && cs_active_last;
    wire sck_rise  = cs_active &&  sck_sync[1] && !sck_last;
    wire sck_fall  = cs_active && !sck_sync[1] &&  sck_last;
    wire [63:0] rx_next = {rx[62:0], mosi_sync[1]};

    // Disable FPGA MISO outside of its own selected transaction.
    assign spi_miso_en = ~spi_cs_n;

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            sck_sync        <= 2'b00;
            cs_sync         <= 2'b11;
            mosi_sync       <= 2'b00;
            sck_last        <= 1'b0;
            cs_active_last  <= 1'b0;
            bit_cnt         <= 7'd0;
            rx              <= 64'd0;
            tx              <= 64'd0;
            load_tx         <= 1'b0;
            reg_pend     <= 1'b0;
            reg_load     <= 1'b0;
            spi_miso        <= 1'b0;
            opcode          <= 8'd0;
            opcode_valid    <= 1'b0;
            frame_start     <= 1'b0;
            frame_dac_valid <= 1'b0;
            frame_dac0      <= 16'd0;
            frame_dac1      <= 16'd0;
        end else begin
            sck_sync       <= {sck_sync[0], spi_sck};
            cs_sync        <= {cs_sync[0], spi_cs_n};
            mosi_sync      <= {mosi_sync[0], spi_mosi};
            sck_last       <= sck_sync[1];
            cs_active_last <= cs_active;

            opcode_valid    <= 1'b0;
            frame_start     <= 1'b0;
            frame_dac_valid <= 1'b0;
            load_tx         <= frame_start;
            reg_pend     <= opcode_valid && (opcode != FRAME_OPCODE);
            reg_load     <= reg_pend;

            if (cs_begin) begin
                bit_cnt     <= 7'd0;
                frame_start <= 1'b1;
            end

            // MISO shift register: frame snapshot, register reply, or shift.
            if (load_tx) begin
                tx       <= frame_tx;
                spi_miso <= frame_tx[63];
            end else if (reg_load) begin
                // bits 8..23 of the transaction carry the register reply
                tx[62:47] <= read_data;
            end else if (sck_fall) begin
                tx       <= {tx[62:0], 1'b0};
                spi_miso <= tx[62];
            end

            if (sck_rise && bit_cnt != 7'd64) begin
                rx      <= rx_next;
                bit_cnt <= bit_cnt + 7'd1;
                if (bit_cnt == 7'd7) begin
                    opcode       <= rx_next[7:0];
                    opcode_valid <= 1'b1;
                end
            end

            if (cs_end && bit_cnt == 7'd64 && rx[63:56] == FRAME_OPCODE) begin
                frame_dac0      <= rx[47:32];
                frame_dac1      <= rx[31:16];
                frame_dac_valid <= 1'b1;
            end
        end
    end
endmodule
