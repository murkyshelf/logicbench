use logisim_analyze::file::{export_csv, export_latex, export_text, import_csv, import_text};
use logisim_analyze::minimizer::{compute_kmap_groups, compute_minimal};
use logisim_analyze::model::{
    AnalyzerModel, Entry, Notation, OutputFormat, TruthTable, Var, VariableList,
};
use logisim_analyze::parser::{parse_expression, parse_maybe_assignment};
use std::collections::HashMap;

#[test]
fn parser_notations_and_precedence() {
    let (lhs, expr) = parse_maybe_assignment("y := a b + ~c d'").unwrap();
    assert_eq!(lhs.as_deref(), Some("y"));
    assert_eq!(expr.format(Notation::Mathematical), "a b + ~c ~d");
    assert_eq!(expr.format(Notation::ProgBools), "a && b || !c && !d");
    assert!(expr.format(Notation::LaTeX).starts_with('$'));

    let mut env = HashMap::new();
    env.insert("a".to_string(), true);
    env.insert("b".to_string(), false);
    env.insert("c".to_string(), false);
    env.insert("d".to_string(), false);
    assert!(expr.evaluate(&env)); // ~c && ~d is true

    let xor_expr = parse_expression("a ^ b & c").unwrap();
    // AND binds tighter than XOR: a ^ (b & c)
    env.insert("b".to_string(), true);
    env.insert("c".to_string(), false);
    assert!(xor_expr.evaluate(&env)); // true ^ (true & false) = true
}

#[test]
fn quine_mccluskey_and_petrick_minimizer() {
    // Cyclic 3-var core f(A,B,C) = sum(0, 1, 2, 5, 6, 7) -> minimal 3 terms (e.g. A'C' + AB + B'C or A'B' + BC' + AC)
    let mut tt = TruthTable::new(3, 1);
    for m in [0, 1, 2, 5, 6, 7] {
        tt.set(m, 0, Entry::One);
    }
    let vars = vec!["A".to_string(), "B".to_string(), "C".to_string()];
    let sop = compute_minimal(&tt, 0, &vars, OutputFormat::SumOfProducts);
    let pos = compute_minimal(&tt, 0, &vars, OutputFormat::ProductOfSums);

    let mut env = HashMap::new();
    for r in 0..8 {
        env.insert("A".to_string(), (r & 4) != 0);
        env.insert("B".to_string(), (r & 2) != 0);
        env.insert("C".to_string(), (r & 1) != 0);
        let expected = tt.get(r, 0) == Entry::One;
        assert_eq!(sop.evaluate(&env), expected, "SOP mismatch at row {r}: {sop:?}");
        assert_eq!(pos.evaluate(&env), expected, "POS mismatch at row {r}: {pos:?}");
    }

    // With don't-care minimization: f(A,B) = 1 at 2,3; DC at 0,1 -> simplifies to Constant(true)
    let mut tt_dc = TruthTable::new(2, 1);
    tt_dc.set(0, 0, Entry::DontCare);
    tt_dc.set(1, 0, Entry::DontCare);
    tt_dc.set(2, 0, Entry::One);
    tt_dc.set(3, 0, Entry::One);
    let expr_dc = compute_minimal(&tt_dc, 0, &["A".into(), "B".into()], OutputFormat::SumOfProducts);
    assert_eq!(expr_dc.format(Notation::Mathematical), "1");
}

#[test]
fn truth_table_txt_csv_tex_round_trip_and_kmap() {
    let mut model = AnalyzerModel::new();
    let mut ins = VariableList::default();
    ins.push(Var::new("a", 1)).unwrap();
    ins.push(Var::new("b", 1)).unwrap();
    let mut outs = VariableList::default();
    outs.push(Var::new("y", 1)).unwrap();
    model.reset_variables(ins, outs);
    model.table.set(1, 0, Entry::One);
    model.table.set(2, 0, Entry::One);
    model.table.compact_visible_rows();
    model.recompute_minimal_all();

    let txt = export_text(&model);
    let loaded_txt = import_text(&txt).unwrap();
    assert_eq!(loaded_txt.table.get(1, 0), Entry::One);
    assert_eq!(loaded_txt.table.get(3, 0), Entry::Zero);

    let csv = export_csv(&model);
    let loaded_csv = import_csv(&csv).unwrap();
    assert_eq!(loaded_csv.table.get(2, 0), Entry::One);

    let tex = export_latex(&model);
    assert!(tex.contains("\\documentclass{article}"));

    let groups = compute_kmap_groups(&model.table, 0, &["a".into(), "b".into()], OutputFormat::SumOfProducts);
    assert_eq!(groups.len(), 2);
}
