-- VHDL-2008 equivalent of examples/fifo/rtl/elastic_fifo.v
-- Entities:
--   - fifo_ctrl: 1-entry elastic FIFO control logic
--   - elastic_fifo_1entry: 4-bit, 1-entry elastic FIFO

library ieee;
use ieee.std_logic_1164.all;

entity fifo_ctrl is
    port (
        clk       : in  std_logic;
        rst       : in  std_logic;
        in_valid  : in  std_logic;
        out_ready : in  std_logic;
        in_ready  : out std_logic;
        out_valid : out std_logic;
        wr_en     : out std_logic
    );
end entity fifo_ctrl;

architecture rtl of fifo_ctrl is
    signal full       : std_logic;
    signal in_ready_i : std_logic;
    signal wr_en_i    : std_logic;
    signal hold_full  : std_logic;
    signal next_full  : std_logic;
begin
    out_valid  <= full;
    in_ready_i <= (not full) or out_ready;
    in_ready   <= in_ready_i;
    wr_en_i    <= in_valid and in_ready_i;
    wr_en      <= wr_en_i;
    hold_full  <= full and (not out_ready);
    next_full  <= wr_en_i or hold_full;

    process (clk, rst)
    begin
        if rst = '1' then
            full <= '0';
        elsif rising_edge(clk) then
            full <= next_full;
        end if;
    end process;
end architecture rtl;

library ieee;
use ieee.std_logic_1164.all;

entity elastic_fifo_1entry is
    port (
        clk       : in  std_logic;
        rst       : in  std_logic;
        in_valid  : in  std_logic;
        in_data   : in  std_logic_vector(3 downto 0);
        out_ready : in  std_logic;
        in_ready  : out std_logic;
        out_valid : out std_logic;
        out_data  : out std_logic_vector(3 downto 0)
    );
end entity elastic_fifo_1entry;

architecture rtl of elastic_fifo_1entry is
    signal wr_en : std_logic;
begin
    u_ctrl : entity work.fifo_ctrl
        port map (
            clk       => clk,
            rst       => rst,
            in_valid  => in_valid,
            out_ready => out_ready,
            in_ready  => in_ready,
            out_valid => out_valid,
            wr_en     => wr_en
        );

    process (clk, rst)
    begin
        if rst = '1' then
            out_data <= (others => '0');
        elsif rising_edge(clk) then
            if wr_en = '1' then
                out_data <= in_data;
            end if;
        end if;
    end process;
end architecture rtl;
