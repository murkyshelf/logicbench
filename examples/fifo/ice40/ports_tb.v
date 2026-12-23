`timescale 1ns/1ps

module ports_tb;
    reg        clk;
    reg        rst;
    reg        in_valid;
    reg  [3:0] in_data;
    reg        out_ready;
    wire       in_ready;
    wire       out_valid;
    wire [3:0] out_data;

    // Reference model state
    reg        ref_full;
    reg  [3:0] ref_data;

    integer    cycle_cnt;
    integer    errors;
    integer    trace_fd;
    reg [1023:0] trace_path;
    reg        has_trace;

    integer    i;
    reg [15:0] lfsr;

    elastic_fifo_1entry dut (
        .clk       (clk),
        .rst       (rst),
        .in_valid  (in_valid),
        .in_data   (in_data),
        .out_ready (out_ready),
        .in_ready  (in_ready),
        .out_valid (out_valid),
        .out_data  (out_data)
    );

    initial begin
        clk = 1'b0;
        forever #5 clk = ~clk;
    end

    task step_cycle;
        input       t_rst;
        input       t_in_valid;
        input [3:0] t_in_data;
        input       t_out_ready;

        reg       exp_in_ready;
        reg       exp_out_valid;
        reg [3:0] exp_out_data;
        begin
            @(negedge clk);
            rst       = t_rst;
            in_valid  = t_in_valid;
            in_data   = t_in_data;
            out_ready = t_out_ready;
            #1;

            if (rst) begin
                exp_out_valid = 1'b0;
                exp_in_ready  = 1'b1;
                exp_out_data  = 4'b0000;
            end else begin
                exp_out_valid = ref_full;
                exp_in_ready  = (~ref_full) | out_ready;
                exp_out_data  = ref_data;
            end

            if (in_ready !== exp_in_ready ||
                out_valid !== exp_out_valid ||
                out_data !== exp_out_data) begin
                $display("FAIL cycle=%0d rst=%b in_v=%b in_d=%h out_r=%b | got(in_r=%b out_v=%b out_d=%h) exp(in_r=%b out_v=%b out_d=%h)",
                         cycle_cnt, rst, in_valid, in_data, out_ready,
                         in_ready, out_valid, out_data,
                         exp_in_ready, exp_out_valid, exp_out_data);
                errors = errors + 1;
            end

            if (has_trace) begin
                $fdisplay(trace_fd, "%0d %b %b %h %b -> %b %b %h",
                          cycle_cnt, rst, in_valid, in_data, out_ready,
                          in_ready, out_valid, out_data);
            end

            @(posedge clk);
            if (rst) begin
                ref_full = 1'b0;
                ref_data = 4'b0000;
            end else begin
                if (in_valid && exp_in_ready) begin
                    ref_data = in_data;
                    ref_full = 1'b1;
                end else if (ref_full && !out_ready) begin
                    ref_full = 1'b1;
                end else begin
                    ref_full = 1'b0;
                end
            end

            cycle_cnt = cycle_cnt + 1;
        end
    endtask

    initial begin
        rst       = 1'b1;
        in_valid  = 1'b0;
        in_data   = 4'h0;
        out_ready = 1'b0;
        ref_full  = 1'b0;
        ref_data  = 4'h0;
        cycle_cnt = 0;
        errors    = 0;
        trace_fd  = 0;
        has_trace = 1'b0;
        lfsr      = 16'hACE1;

        if ($value$plusargs("TRACE_FILE=%s", trace_path)) begin
            trace_fd = $fopen(trace_path, "w");
            if (trace_fd == 0)
                $fatal(1, "Failed to open TRACE_FILE");
            has_trace = 1'b1;
        end

        // 1. Reset & idle
        step_cycle(1'b1, 1'b0, 4'h0, 1'b0);
        step_cycle(1'b1, 1'b1, 4'hA, 1'b1);
        step_cycle(1'b0, 1'b0, 4'h0, 1'b0);

        // 2. Reference vectors from fifo_pass.vec: push 0xA, backpressure hold, simultaneous pop+push 0x5, drain
        step_cycle(1'b0, 1'b1, 4'hA, 1'b0);
        step_cycle(1'b0, 1'b1, 4'h5, 1'b0); // blocked: in_ready=0, data stays 0xA
        step_cycle(1'b0, 1'b1, 4'h5, 1'b1); // simultaneous pop 0xA + push 0x5
        step_cycle(1'b0, 1'b0, 4'h0, 1'b1); // drain 0x5

        // 3. Reference vectors from fifo_pass.vec: push 0xC then async reset while full
        step_cycle(1'b0, 1'b1, 4'hC, 1'b0);
        step_cycle(1'b1, 1'b0, 4'h0, 1'b0);
        step_cycle(1'b0, 1'b0, 4'h0, 1'b0);

        // 4. Single push with downstream stalled, then hold, then pop
        step_cycle(1'b0, 1'b1, 4'h3, 1'b0);
        step_cycle(1'b0, 1'b1, 4'h7, 1'b0); // blocked: in_ready=0, data stays 3
        step_cycle(1'b0, 1'b0, 4'h0, 1'b0); // still held
        step_cycle(1'b0, 1'b0, 4'h0, 1'b1); // drain

        // 5. Back-to-back streaming (simultaneous push & pop while full)
        step_cycle(1'b0, 1'b1, 4'h1, 1'b1);
        step_cycle(1'b0, 1'b1, 4'h2, 1'b1);
        step_cycle(1'b0, 1'b1, 4'h4, 1'b1);
        step_cycle(1'b0, 1'b1, 4'h8, 1'b1);
        step_cycle(1'b0, 1'b0, 4'h0, 1'b1); // drain last item
        step_cycle(1'b0, 1'b0, 4'h0, 1'b0); // empty idle

        // 6. Mid-operation async reset
        step_cycle(1'b0, 1'b1, 4'hF, 1'b0);
        step_cycle(1'b1, 1'b0, 4'h0, 1'b0);
        step_cycle(1'b0, 1'b0, 4'h0, 1'b1);

        // 7. Deterministic pseudo-random stress (64 cycles)
        for (i = 0; i < 64; i = i + 1) begin
            lfsr = {lfsr[14:0], lfsr[15] ^ lfsr[13] ^ lfsr[12] ^ lfsr[10]};
            step_cycle(1'b0, lfsr[0], lfsr[7:4], lfsr[1]);
        end

        if (has_trace)
            $fclose(trace_fd);

        if (errors == 0)
            $display("PASS: %0d cycles verified, 0 errors", cycle_cnt);
        else
            $fatal(1, "FAIL: %0d errors in %0d cycles", errors, cycle_cnt);

        $finish;
    end
endmodule
