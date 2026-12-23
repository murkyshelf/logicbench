`timescale 1ns/1ps
// Verilog equivalent of examples/fifo/elastic_fifo.circ
// Modules:
//   - fifo_ctrl: 1-entry elastic FIFO control logic
//   - elastic_fifo_1entry: 4-bit, 1-entry elastic FIFO

module fifo_ctrl (
    input  wire clk,
    input  wire rst,
    input  wire in_valid,
    input  wire out_ready,
    output wire in_ready,
    output wire out_valid,
    output wire wr_en
);
    reg  full;
    wire hold_full;
    wire next_full;

    assign out_valid = full;
    assign in_ready  = (~full) | out_ready;
    assign wr_en     = in_valid & in_ready;
    assign hold_full = full & (~out_ready);
    assign next_full = wr_en | hold_full;

    always @(posedge clk or posedge rst) begin
        if (rst)
            full <= 1'b0;
        else
            full <= next_full;
    end
endmodule

module elastic_fifo_1entry (
    input  wire       clk,
    input  wire       rst,
    input  wire       in_valid,
    input  wire [3:0] in_data,
    input  wire       out_ready,
    output wire       in_ready,
    output wire       out_valid,
    output reg  [3:0] out_data
);
    wire wr_en;

    fifo_ctrl u_ctrl (
        .clk       (clk),
        .rst       (rst),
        .in_valid  (in_valid),
        .out_ready (out_ready),
        .in_ready  (in_ready),
        .out_valid (out_valid),
        .wr_en     (wr_en)
    );

    always @(posedge clk or posedge rst) begin
        if (rst)
            out_data <= 4'b0000;
        else if (wr_en)
            out_data <= in_data;
    end
endmodule
