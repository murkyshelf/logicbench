`timescale 1ns/1ps
// The counter advances on accepted writes. The checker advances on accepted reads.
module selftest(input wire clki, output wire led1, led2, led3, led4, led5);
  reg [23:0] cycles = 0;
  reg [3:0] sent = 0, expected = 0;
  reg fault = 0, running = 0;
  wire in_ready, out_valid;
  wire [3:0] out_data;
  wire out_ready = cycles[2] | cycles[0];
  wire in_valid = running & ~cycles[3];
  elastic_fifo_1entry dut(
    .clk(clki), .rst(~running),
    .in_valid(in_valid), .in_data(sent), .in_ready(in_ready),
    .out_ready(out_ready), .out_valid(out_valid), .out_data(out_data)
  );
  always @(posedge clki) begin
    running <= 1;
    cycles <= cycles + 1;
    if (in_ready && in_valid) sent <= sent + 1;
    if (running && out_valid && out_ready) begin
      if (out_data != expected) fault <= 1;
      expected <= expected + 1;
    end
    if (running && (out_valid != (expected != sent))) fault <= 1;
  end
  assign led1 = cycles[23];
  assign led2 = running & ~fault;
  assign led3 = fault;
  assign led4 = out_valid;
  assign led5 = in_ready;
endmodule
