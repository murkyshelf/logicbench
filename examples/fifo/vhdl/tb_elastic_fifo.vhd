-- Self-checking VHDL-2008 testbench for elastic_fifo_1entry
-- Phase 1: Replays shared examples/fifo/fifo_pass.vec via std.textio
-- Phase 2: Directed + LFSR stress tests (async clear, stalls, simultaneous read/write)

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.textio.all;

entity tb_elastic_fifo is
    generic (
        VEC_FILE : string := "fifo_pass.vec"
    );
end entity tb_elastic_fifo;

architecture sim of tb_elastic_fifo is
    signal clk       : std_logic := '0';
    signal rst       : std_logic := '1';
    signal in_valid  : std_logic := '0';
    signal in_data   : std_logic_vector(3 downto 0) := (others => '0');
    signal out_ready : std_logic := '0';
    signal in_ready  : std_logic;
    signal out_valid : std_logic;
    signal out_data  : std_logic_vector(3 downto 0);

    constant HALF_PERIOD : time := 5 ns;
begin
    dut : entity work.elastic_fifo_1entry
        port map (
            clk       => clk,
            rst       => rst,
            in_valid  => in_valid,
            in_data   => in_data,
            out_ready => out_ready,
            in_ready  => in_ready,
            out_valid => out_valid,
            out_data  => out_data
        );

    stim : process
        file vec_f : text;
        variable fstatus : file_open_status;
        variable l       : line;
        variable tok     : string(1 to 64);
        variable tok_len : natural;
        variable ok      : boolean;

        variable set_num   : integer;
        variable seq_num   : integer;
        variable prev_set  : integer := -1;
        variable v_clk     : std_logic;
        variable v_rst     : std_logic;
        variable v_in_v    : std_logic;
        variable v_in_d    : std_logic_vector(3 downto 0);
        variable v_out_r   : std_logic;
        variable e_in_r    : std_logic;
        variable e_out_v   : std_logic;
        variable e_out_d   : std_logic_vector(3 downto 0);
        variable e_out_dc  : boolean;

        variable vec_count : integer := 0;
        variable cyc_count : integer := 0;
        variable errors    : integer := 0;

        -- Reference model state for Phase 2
        variable ref_full : std_logic := '0';
        variable ref_data : std_logic_vector(3 downto 0) := (others => '0');
        variable lfsr     : std_logic_vector(15 downto 0) := x"ACE1";
        variable lfsr_bit : std_logic;

        procedure read_token (
            variable ln  : inout line;
            variable t   : out string;
            variable len : out natural;
            variable good_tok : out boolean
        ) is
            variable ch   : character;
            variable good : boolean;
            constant CR_C : character := character'val(13);
        begin
            t   := (t'range => ' ');
            len := 0;
            good_tok := false;

            loop
                if ln = null or ln'length = 0 then
                    return;
                end if;
                read(ln, ch, good);
                if not good then
                    return;
                end if;
                exit when ch /= ' ' and ch /= HT and ch /= CR_C;
            end loop;

            len := 1;
            t(1) := ch;

            while ln /= null and ln'length > 0 loop
                read(ln, ch, good);
                exit when (not good) or ch = ' ' or ch = HT or ch = CR_C;
                if len < t'length then
                    len := len + 1;
                    t(len) := ch;
                end if;
            end loop;

            good_tok := true;
        end procedure read_token;

        function parse_int (t : string; len : natural) return integer is
            variable acc : integer := 0;
        begin
            for i in 1 to len loop
                assert t(i) >= '0' and t(i) <= '9'
                    report "Invalid integer token: " & t(1 to len)
                    severity failure;
                acc := acc * 10 + (character'pos(t(i)) - character'pos('0'));
            end loop;
            return acc;
        end function parse_int;

        function parse_bit (t : string; len : natural) return std_logic is
        begin
            if len = 1 and t(1) = '0' then
                return '0';
            elsif len = 1 and t(1) = '1' then
                return '1';
            else
                report "Invalid bit token: " & t(1 to len)
                    severity failure;
                return 'X';
            end if;
        end function parse_bit;

        function parse_hex4 (t : string; len : natural) return std_logic_vector is
            variable nibble : integer;
        begin
            assert len = 3 and t(1) = '0' and (t(2) = 'x' or t(2) = 'X')
                report "Invalid hex4 token: " & t(1 to len)
                severity failure;
            case t(3) is
                when '0' to '9' => nibble := character'pos(t(3)) - character'pos('0');
                when 'a' to 'f' => nibble := 10 + character'pos(t(3)) - character'pos('a');
                when 'A' to 'F' => nibble := 10 + character'pos(t(3)) - character'pos('A');
                when others =>
                    report "Invalid hex digit in token: " & t(1 to len)
                        severity failure;
                    nibble := 0;
            end case;
            return std_logic_vector(to_unsigned(nibble, 4));
        end function parse_hex4;

        procedure step_cycle (
            t_rst       : in std_logic;
            t_in_valid  : in std_logic;
            t_in_data   : in std_logic_vector(3 downto 0);
            t_out_ready : in std_logic
        ) is
            variable exp_in_ready  : std_logic;
            variable exp_out_valid : std_logic;
            variable exp_out_data  : std_logic_vector(3 downto 0);
        begin
            clk       <= '0';
            rst       <= t_rst;
            in_valid  <= t_in_valid;
            in_data   <= t_in_data;
            out_ready <= t_out_ready;
            wait for 1 ns;

            if t_rst = '1' then
                exp_out_valid := '0';
                exp_in_ready  := '1';
                exp_out_data  := (others => '0');
            else
                exp_out_valid := ref_full;
                exp_in_ready  := (not ref_full) or t_out_ready;
                exp_out_data  := ref_data;
            end if;

            if in_ready /= exp_in_ready or
               out_valid /= exp_out_valid or
               out_data /= exp_out_data then
                report "FAIL phase2 cycle=" & integer'image(cyc_count) &
                       " rst=" & std_logic'image(t_rst) &
                       " in_v=" & std_logic'image(t_in_valid) &
                       " out_r=" & std_logic'image(t_out_ready) &
                       " got(in_r=" & std_logic'image(in_ready) &
                       " out_v=" & std_logic'image(out_valid) &
                       " out_d=" & integer'image(to_integer(unsigned(out_data))) & ")" &
                       " exp(in_r=" & std_logic'image(exp_in_ready) &
                       " out_v=" & std_logic'image(exp_out_valid) &
                       " out_d=" & integer'image(to_integer(unsigned(exp_out_data))) & ")"
                    severity error;
                errors := errors + 1;
            end if;

            wait for HALF_PERIOD - 1 ns;
            clk <= '1';

            if t_rst = '1' then
                ref_full := '0';
                ref_data := (others => '0');
            else
                if t_in_valid = '1' and exp_in_ready = '1' then
                    ref_data := t_in_data;
                    ref_full := '1';
                elsif ref_full = '1' and t_out_ready = '0' then
                    ref_full := '1';
                else
                    ref_full := '0';
                end if;
            end if;

            wait for HALF_PERIOD;
            cyc_count := cyc_count + 1;
        end procedure step_cycle;
    begin
        -- Phase 1: Shared fifo_pass.vec replay via textio
        file_open(fstatus, vec_f, VEC_FILE, read_mode);
        if fstatus /= open_ok then
            file_open(fstatus, vec_f, "../fifo_pass.vec", read_mode);
        end if;
        assert fstatus = open_ok
            report "Failed to open vector file: " & VEC_FILE & " or ../fifo_pass.vec"
            severity failure;

        while not endfile(vec_f) loop
            readline(vec_f, l);
            read_token(l, tok, tok_len, ok);
            if not ok then
                next;
            end if;
            if tok(1) = '#' or tok(1) = '<' then
                next;
            end if;

            set_num := parse_int(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing seq column" severity failure;
            seq_num := parse_int(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing clk column" severity failure;
            v_clk := parse_bit(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing rst column" severity failure;
            v_rst := parse_bit(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing in_valid column" severity failure;
            v_in_v := parse_bit(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing in_data column" severity failure;
            v_in_d := parse_hex4(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing out_ready column" severity failure;
            v_out_r := parse_bit(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing in_ready column" severity failure;
            e_in_r := parse_bit(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing out_valid column" severity failure;
            e_out_v := parse_bit(tok, tok_len);

            read_token(l, tok, tok_len, ok);
            assert ok report "Missing out_data column" severity failure;
            if tok_len = 4 and tok(1 to 4) = "<DC>" then
                e_out_dc := true;
                e_out_d  := (others => '0');
            else
                e_out_dc := false;
                e_out_d  := parse_hex4(tok, tok_len);
            end if;

            -- Each <set> in fifo_pass.vec begins from a clean reset state
            if set_num /= prev_set then
                clk       <= '0';
                rst       <= '1';
                in_valid  <= '0';
                in_data   <= (others => '0');
                out_ready <= '0';
                wait for HALF_PERIOD;
                prev_set := set_num;
            end if;

            clk       <= v_clk;
            rst       <= v_rst;
            in_valid  <= v_in_v;
            in_data   <= v_in_d;
            out_ready <= v_out_r;
            wait for HALF_PERIOD;

            if in_ready /= e_in_r or
               out_valid /= e_out_v or
               ((not e_out_dc) and (out_data /= e_out_d)) then
                report "FAIL vec set=" & integer'image(set_num) &
                       " seq=" & integer'image(seq_num) &
                       " got(in_r=" & std_logic'image(in_ready) &
                       " out_v=" & std_logic'image(out_valid) &
                       " out_d=" & integer'image(to_integer(unsigned(out_data))) & ")" &
                       " exp(in_r=" & std_logic'image(e_in_r) &
                       " out_v=" & std_logic'image(e_out_v) &
                       " out_d=" & integer'image(to_integer(unsigned(e_out_d))) & ")"
                    severity error;
                errors := errors + 1;
            end if;

            vec_count := vec_count + 1;
        end loop;
        file_close(vec_f);

        -- Phase 2: Directed & pseudo-random self-checking tests
        -- 1. Reset & idle
        step_cycle('1', '0', x"0", '0');
        step_cycle('1', '1', x"A", '1');
        step_cycle('0', '0', x"0", '0');

        -- 2. Single push with downstream stalled, hold, then pop
        step_cycle('0', '1', x"3", '0');
        step_cycle('0', '1', x"7", '0');
        step_cycle('0', '0', x"0", '0');
        step_cycle('0', '0', x"0", '1');

        -- 3. Back-to-back streaming (simultaneous read/write while full)
        step_cycle('0', '1', x"1", '1');
        step_cycle('0', '1', x"2", '1');
        step_cycle('0', '1', x"4", '1');
        step_cycle('0', '1', x"8", '1');
        step_cycle('0', '0', x"0", '1');
        step_cycle('0', '0', x"0", '0');

        -- 4. Mid-operation async clear while full (both clk=0 and clk=1)
        step_cycle('0', '1', x"F", '0');
        rst <= '1';
        wait for 1 ns;
        if out_valid /= '0' or in_ready /= '1' or out_data /= x"0" then
            report "FAIL async clear while clk=0" severity error;
            errors := errors + 1;
        end if;
        step_cycle('1', '0', x"0", '0');
        step_cycle('0', '0', x"0", '1');

        -- 5. Deterministic pseudo-random stress (64 cycles)
        for i in 0 to 63 loop
            lfsr_bit := lfsr(15) xor lfsr(13) xor lfsr(12) xor lfsr(10);
            lfsr := lfsr(14 downto 0) & lfsr_bit;
            step_cycle('0', lfsr(0), lfsr(7 downto 4), lfsr(1));
        end loop;

        if errors = 0 then
            report "PASS: " & integer'image(vec_count) & " vec rows + " &
                   integer'image(cyc_count) & " stress cycles verified, 0 errors"
                severity note;
        else
            report "FAIL: " & integer'image(errors) & " errors"
                severity failure;
        end if;

        wait;
    end process stim;
end architecture sim;
