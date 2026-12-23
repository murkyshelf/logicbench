`timescale 1ns/1ps
module selftest_tb;
  reg clk = 0;
  integer received = 0;
  always @(posedge clk) if (top.out_valid && top.out_ready) received <= received + 1;
  always #5 clk = !clk;
  wire pass, fault;
  selftest top(.clki(clk), .led2(pass), .led3(fault));
  initial begin
    repeat (256) @(negedge clk);
    if (fault !== 0 || pass !== 1 || received < 64)
      $fatal(1, "FIFO self-check failed");
    force top.out_data = 4'b1111;
    repeat (16) @(negedge clk);
    if (fault !== 1 || pass !== 0) $fatal(1, "Missed injected fault");
    $display("PASS: clean traffic and injected fault");
    $finish;
  end
endmodule
