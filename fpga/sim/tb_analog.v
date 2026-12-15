// Testbench for the analog frame path of main.v (FPGA protocol 0x0200).
//
// - RP2040 side: the SPI frame exactly as firmware/src/pio_spi_frame.pio drives it
//   (PIO at 50 MHz: 1000 cycles = 20 us per frame, SCK 5 MHz, MISO sampled late in SCK high),
//   plus one 24-bit register read (version check at boot).
// - Analog side, per ADC channel (hardware/ShrikeLite_Analog_2ch):
//   VIN --R_IN 47k--+--R_FB 47k-- feedback pin (0 / 3.3 V)
//                   |
//                 C_INT 1 nF          comparator: out = (VINT < VREF), VREF = 1.65 V,
//                   |                 47 ns delay, 1.2 mV hysteresis
//                  GND
// - FPGA clock is 50 MHz with a +200 ppm offset, so window lengths jitter like on hardware.
//
// Output (stdout), parsed by run_sim.py:
//   VER <hex>                          register read reply
//   F <t_ns> <seq> <len> <tri0> <tri1> <dac0_ones> <dac1_ones> <vin0> <vin1>
//     one line per frame; dac*_ones = DAC pin high clocks during the previous window
`timescale 1ns / 1ps

module tb_analog;
    // ---- FPGA ---------------------------------------------------------------
    reg clk = 0;
    reg rst_n = 0;
    always #9.998 clk = ~clk;          // 50 MHz + 200 ppm

    reg  cs_n = 1, sck = 0, mosi = 0;
    wire miso, miso_en;
    wire dac0, dac1, fb0, fb1;
    reg  cmp0 = 0, cmp1 = 0;

    main dut (
        .clk(clk), .clk_en(), .rst_n(rst_n),
        .spi_ss_n(cs_n), .spi_sck(sck), .spi_mosi(mosi), .spi_miso(miso), .spi_miso_en(miso_en),
        .dac0_out(dac0), .dac0_out_en(), .dac1_out(dac1), .dac1_out_en(),
        .adc0_cmp(cmp0), .adc0_feedback(fb0), .adc0_feedback_en(),
        .adc1_cmp(cmp1), .adc1_feedback(fb1), .adc1_feedback_en()
    );

    // ---- analog model -------------------------------------------------------
    real vin0 = 0.5, vin1 = 2.8;
    real vint0 = 1.65, vint1 = 1.65;
    reg  raw0 = 0, raw1 = 0;
    localparam real VREF = 1.65, HYST = 0.0012, TAU_STEP = 1.0 / 47000.0; // dt(1ns)/(R*C)
    integer sine = 0;
    real t_s;

    always #1 begin
        t_s = $realtime * 1e-9;
        if (sine) vin0 = 1.65 + 1.2 * $sin(2.0 * 3.14159265358979 * 500.0 * t_s);
        vint0 = vint0 + ((vin0 - vint0) + ((fb0 ? 3.3 : 0.0) - vint0)) * TAU_STEP;
        vint1 = vint1 + ((vin1 - vint1) + ((fb1 ? 3.3 : 0.0) - vint1)) * TAU_STEP;
        // comparator with hysteresis around VREF
        if (raw0 && vint0 > VREF + HYST / 2) raw0 = 0;
        else if (!raw0 && vint0 < VREF - HYST / 2) raw0 = 1;
        if (raw1 && vint1 > VREF + HYST / 2) raw1 = 0;
        else if (!raw1 && vint1 < VREF - HYST / 2) raw1 = 1;
    end
    // transport delay; +cmpdelay=<ns> overrides the typical 47 ns
    integer cmp_delay = 47;
    initial if ($value$plusargs("cmpdelay=%d", cmp_delay)) $display("CMPDELAY %0d", cmp_delay);
    always @(raw0) cmp0 <= #(cmp_delay) raw0;
    always @(raw1) cmp1 <= #(cmp_delay) raw1;

    // ---- DAC pulse counting (FPGA clocks with the pin high, per window) -----
    integer ones0 = 0, ones1 = 0, last0 = 0, last1 = 0;
    always @(posedge clk) begin
        ones0 = ones0 + (dac0 === 1'b1);
        ones1 = ones1 + (dac1 === 1'b1);
    end

    // ---- RP2040 PIO SPI frame -----------------------------------------------
    localparam real CYC = 20.0;        // PIO cycle (sysclk 100 MHz / clkdiv 2)
    reg [63:0] rx;
    reg [15:0] dac_code0 = 16'h0000, dac_code1 = 16'h0000;

    task pio_frame;
        reg [63:0] tx;
        integer i;
        begin
            tx = {8'hA5, 8'h00, dac_code0, dac_code1, 16'h0000};
            cs_n = 0; sck = 0;                    // set pins, 0
            last0 = ones0; last1 = ones1; ones0 = 0; ones1 = 0;
            #(CYC);
            #(CYC);                               // set y, 1
            for (i = 0; i < 64; i = i + 1) begin
                if (i % 32 == 0) #(CYC);          // set x, 31
                mosi = tx[63 - i]; sck = 0;       // out pins, 1  side 0 [4]
                #(5 * CYC);
                sck = 1;                          // nop side 1 [2]
                #(3 * CYC);
                rx = {rx[62:0], miso};            // in pins, 1 side 1
                #(CYC);
                #(CYC);                           // jmp x-- bit side 1
                sck = 0;
                if (i % 32 == 31) #(CYC);         // jmp y-- word side 0
            end
            cs_n = 1;                             // set pins, 1
            #(CYC);
            #(CYC);                               // set x, 21
            #(352 * CYC);                         // idle
        end
    endtask

    // Hardware SPI register read (24 SCK, 1 MHz, mode 0) as done once at boot.
    task reg_read(input [7:0] op, output [15:0] reply);
        reg [23:0] tx, r;
        integer i;
        begin
            tx = {op, 16'h0000};
            cs_n = 0;
            #500;
            for (i = 0; i < 24; i = i + 1) begin
                mosi = tx[23 - i];
                #500 sck = 1;
                r = {r[22:0], miso};
                #500 sck = 0;
            end
            #500 cs_n = 1;
            #2000;
            reply = r[15:0];
        end
    endtask

    task frame_report;
        begin
            $display("F %0d %0d %0d %0d %0d %0d %0d %f %f",
                     $rtoi($realtime), rx[63:60], rx[59:48], rx[45:24], rx[21:0],
                     last0, last1, vin0, vin1);
        end
    endtask

    reg [15:0] ver;
    integer n;
    initial begin
        #200 rst_n = 1;
        #1000;
        reg_read(8'hF0, ver);
        $display("VER %h", ver);

        // 1) DC: ADC0 0.5 V, ADC1 2.8 V; DAC 0x1000 / 0xC000
        dac_code0 = 16'h1000; dac_code1 = 16'hC000;
        for (n = 0; n < 40; n = n + 1) begin pio_frame; frame_report; end
        // 2) DC: 1.65 V / 0.05 V; DAC 0x8000 / 0xFFFF
        vin0 = 1.65; vin1 = 0.05;
        dac_code0 = 16'h8000; dac_code1 = 16'hFFFF;
        for (n = 0; n < 40; n = n + 1) begin pio_frame; frame_report; end
        // 3) 500 Hz sine on ADC0 (1.65 V +- 1.2 V), 3.25 V on ADC1; DAC 0x0001 / 0x0000
        sine = 1; vin1 = 3.25;
        dac_code0 = 16'h0001; dac_code1 = 16'h0000;
        for (n = 0; n < 120; n = n + 1) begin pio_frame; frame_report; end
        // 4) a register read between frames must not disturb the DAC or the frame stream
        reg_read(8'hF0, ver);
        $display("VER %h", ver);
        for (n = 0; n < 5; n = n + 1) begin pio_frame; frame_report; end
        $finish;
    end
endmodule
