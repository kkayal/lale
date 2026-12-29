//! Exit-path analysis for the Lale compiler.
//!
//! Walks the AST and identifies every code location that can cause the
//! program to terminate, producing a report suitable for audit and debugging.
//!
//! # Exit sources
//!
//! | Source               | Example                | When it exits        | Tier |
//! |----------------------|------------------------|----------------------|------|
//! | `exit program`       | `exit program 1`       | Always (explicit)    | 1    |
//! | `assert`             | `assert x > 0`         | Condition false      | 1    |
//! | `value of`           | `value of opt`         | Optional is Nothing  | 1    |
//! | function call        | `validate(x)`          | Callee exits         | 2    |
//!
//! "function call" (Tier 2) means any call to a user-defined function whose
//! body (directly or transitively) reaches one of the Tier-1 sources above.
//! `validate(x)` is a placeholder for such a function; Lale has no built-in
//! `validate`.

use crate::ast::definitions::{
  Expr, FnDefStmt, Program, ReturnTypeKind, SourceLocation, Stmt, StringPart, SwitchPattern,
  TestSuiteItem, TypeName, UnaryOp,
};
use std::collections::{HashMap, HashSet};

/// Represents a single exit path found in the code.
#[derive(Debug, Clone)]
pub struct ExitPath {
  /// Location in source code.
  pub location: SourceLocation,
  /// Human-readable description of what exits and why.
  pub description: String,
  /// Category for grouping / filtering.
  pub kind: ExitKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitKind {
  /// `exit program <code>`
  Explicit,
  /// `assert <condition>`
  Assert,
  /// `value of <optional>` — unwrap fails on Nothing
  ValueOf,
  /// A function call that transitively leads to an exit
  Transitive,
}

impl std::fmt::Display for ExitKind {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      ExitKind::Explicit => write!(f, "explicit"),
      ExitKind::Assert => write!(f, "assert"),
      ExitKind::ValueOf => write!(f, "value-of"),
      ExitKind::Transitive => write!(f, "transitive"),
    }
  }
}

/// Collect all exit paths (Tier 1 + Tier 2 transitive) from a program.
///
/// When `is_debug` is false (release mode), assert statements are excluded
/// because they are not compiled in release builds.
pub fn find_exit_paths(program: &Program, is_debug: bool) -> Vec<ExitPath> {
  let mut paths = Vec::new();

  // ---- Tier 1: direct exit sites ----
  collect_from_statements(&program.statements, &mut paths, is_debug);

  // ---- Tier 2: transitive exits through function calls ----
  // Build call graph: fn_name → set of callee names
  let call_graph = build_call_graph(program);

  // Build map: fn_name → whether it has any direct exit path
  let mut fn_has_exit: HashMap<String, bool> = HashMap::new();
  for stmt in &program.statements {
    if let Stmt::FnDef(fn_def) = stmt {
      let mut direct = Vec::new();
      collect_from_statements(&fn_def.body, &mut direct, is_debug);
      fn_has_exit.insert(fn_def.name.node.clone(), !direct.is_empty());
    }
  }

  // Propagate transitively with cycle-safe DFS
  let mut propagating: HashSet<String> = HashSet::new();
  for fn_name in call_graph.keys() {
    let mut visited = HashSet::new();
    let exits = fn_exits_transitively(fn_name, &call_graph, &fn_has_exit, &mut visited);
    if exits {
      propagating.insert(fn_name.clone());
    }
  }

  // For each function that transitively exits, find all call sites in other
  // functions and report them. Skip top-level/external calls (we report
  // the caller's call site, not the callee's definition).
  let mut transitive: Vec<ExitPath> = Vec::new();
  for caller in call_graph.keys() {
    if !propagating.contains(caller) {
      continue;
    }
    // Find call sites inside this function's body
    if let Some(caller_fn) = find_fn_def(program, caller) {
      find_call_sites(
        &caller_fn.body,
        caller,
        &fn_has_exit,
        &propagating,
        &mut transitive,
        &call_graph,
      );
    }
  }

  // Also report call sites at top level
  for stmt in &program.statements {
    if !matches!(stmt, Stmt::FnDef(_)) {
      collect_transitive_from_stmt(
        stmt,
        &propagating,
        &fn_has_exit,
        &mut transitive,
        &call_graph,
      );
    }
  }

  paths.extend(transitive);

  // Sort by location for stable output
  paths.sort_by(|a, b| {
    a.location
      .line
      .cmp(&b.location.line)
      .then(a.location.col.cmp(&b.location.col))
  });
  paths
}

// ---- Call graph ----

type CallGraph = HashMap<String, HashSet<String>>;

/// Build a call graph: fn_name → {callee_names}.
fn build_call_graph(program: &Program) -> CallGraph {
  let mut graph: CallGraph = HashMap::new();
  for stmt in &program.statements {
    if let Stmt::FnDef(fn_def) = stmt {
      let mut callees = HashSet::new();
      collect_callees_from_stmts(&fn_def.body, &mut callees);
      graph.insert(fn_def.name.node.clone(), callees);
    }
  }
  // Also collect top-level call sites
  let mut top_callees = HashSet::new();
  for stmt in &program.statements {
    if !matches!(stmt, Stmt::FnDef(_)) {
      collect_callees_from_stmts(std::slice::from_ref(stmt), &mut top_callees);
    }
  }
  if !top_callees.is_empty() {
    graph.insert("<top-level>".to_string(), top_callees);
  }
  graph
}

/// An element visited by the shared AST walker: a statement or an expression.
enum WalkItem<'a> {
  Stmt(&'a Stmt),
  Expr(&'a Expr),
}

/// Walk every statement in `stmts` and every expression nested in those
/// statements, invoking `visit` in source order. Nested statement bodies
/// (branches, loops, switch/match cases, test cases, `on exit`) are visited
/// recursively.
fn walk_stmts<F: for<'a> FnMut(WalkItem<'a>)>(stmts: &[Stmt], visit: &mut F) {
  for stmt in stmts {
    walk_stmt(stmt, visit);
  }
}

fn walk_type_name<F: for<'a> FnMut(WalkItem<'a>)>(type_name: &TypeName, visit: &mut F) {
  for dim in &type_name.array_dimensions {
    walk_expr(dim, visit);
  }
  if let Some(fill) = &type_name.fill_value {
    walk_expr(fill, visit);
  }
  if let Some(element) = &type_name.array_element {
    walk_type_name(element, visit);
  }
  if let Some(key) = &type_name.lexicon_key {
    walk_type_name(key, visit);
  }
  if let Some(value) = &type_name.lexicon_value {
    walk_type_name(value, visit);
  }
  if let Some(signature) = &type_name.function_signature {
    for param in &signature.parameters {
      walk_type_name(&param.type_name, visit);
    }
    if let ReturnTypeKind::Type(ret) = &signature.return_type.kind {
      walk_type_name(ret, visit);
    }
  }
}

fn walk_expr<F: for<'a> FnMut(WalkItem<'a>)>(expr: &Expr, visit: &mut F) {
  visit(WalkItem::Expr(expr));
  match expr {
    Expr::Binary(bin) => {
      walk_expr(&bin.left, visit);
      walk_expr(&bin.right, visit);
    }
    Expr::Unary(un) => walk_expr(&un.operand, visit),
    Expr::Conversion(conv) => {
      walk_expr(&conv.operand, visit);
      walk_type_name(&conv.target_type, visit);
    }
    Expr::StringLiteral(sl) => {
      for part in &sl.parts {
        if let StringPart::EmbeddedValue(inner) = part {
          walk_expr(inner, visit);
        }
      }
    }
    Expr::ArrayLiteral(arr) => {
      for elem in &arr.elements {
        walk_expr(elem, visit);
      }
      if let Some(val) = &arr.fill {
        walk_expr(val, visit);
      }
      if let Some(count) = &arr.fill_count {
        walk_expr(count, visit);
      }
      for dim in &arr.fill_dims {
        walk_expr(dim, visit);
      }
    }
    Expr::LexiconLiteral(lit) => {
      for entry in &lit.entries {
        walk_expr(&entry.key, visit);
        walk_expr(&entry.value, visit);
      }
    }
    Expr::KeyIn(key_in) => {
      walk_expr(&key_in.key, visit);
      walk_expr(&key_in.container, visit);
    }
    Expr::Exists(inner)
    | Expr::Grouped(inner)
    | Expr::HasValue(inner)
    | Expr::HasNoValue(inner)
    | Expr::TryPropagate(inner) => walk_expr(inner, visit),
    Expr::FnCallExpr(fc) => {
      for arg in &fc.arguments {
        walk_expr(arg, visit);
      }
    }
    Expr::IndirectCall(call) => {
      walk_expr(&call.target, visit);
      for arg in &call.arguments {
        walk_expr(arg, visit);
      }
    }
    Expr::MemberAccess(ma) => walk_expr(&ma.object, visit),
    Expr::ArrayIndex(ai) => {
      walk_expr(&ai.array, visit);
      for idx in &ai.indices {
        walk_expr(idx, visit);
      }
    }
    Expr::Allocate(alloc) => walk_expr(&alloc.size, visit),
    Expr::Identifier(_)
    | Expr::IntLiteral(_)
    | Expr::UintLiteral(_)
    | Expr::FloatLiteral(_)
    | Expr::HexLiteral(_)
    | Expr::BinaryLiteral(_)
    | Expr::CharLiteral(_)
    | Expr::BoolLiteral(_)
    | Expr::CompilerConst(_)
    | Expr::NothingExpr
    | Expr::HasErrors
    | Expr::LastError => {}
  }
}

fn walk_stmt<F: for<'a> FnMut(WalkItem<'a>)>(stmt: &Stmt, visit: &mut F) {
  visit(WalkItem::Stmt(stmt));
  match stmt {
    Stmt::Use(_)
    | Stmt::ExitProgram(_)
    | Stmt::ExitLoop(_)
    | Stmt::Rewind(_)
    | Stmt::Stdin(_)
    | Stmt::CtFail(_)
    | Stmt::CtWarn(_)
    | Stmt::Doc(_)
    | Stmt::Comment(_)
    | Stmt::AlertErrors(_)
    | Stmt::MoveOn(_)
    | Stmt::MissingCode(_) => {}
    Stmt::TypeDef(td) => {
      for field in &td.fields {
        walk_type_name(&field.field_type, visit);
      }
    }
    Stmt::EnumDef(ed) => {
      for variant in &ed.variants {
        for param in &variant.fields {
          walk_type_name(&param.type_annotation, visit);
        }
      }
    }
    Stmt::VarDef(def) => {
      if let Some(ty) = &def.type_annotation {
        walk_type_name(ty, visit);
      }
      if let Some(value) = &def.value {
        walk_expr(value, visit);
      }
    }
    Stmt::UnsafeDecl(decl) => {
      if let Some(ty) = &decl.type_annotation {
        walk_type_name(ty, visit);
      }
    }
    Stmt::Assign(assign) => {
      for idx in &assign.indices {
        walk_expr(idx, visit);
      }
      walk_expr(&assign.value, visit);
    }
    Stmt::LexiconAssign(la) => {
      walk_expr(&la.container, visit);
      walk_expr(&la.key, visit);
      walk_expr(&la.value, visit);
    }
    Stmt::LexiconRemove(lr) => {
      walk_expr(&lr.container, visit);
      walk_expr(&lr.key, visit);
    }
    Stmt::Grow(grow) => {
      for idx in &grow.indices {
        walk_expr(idx, visit);
      }
      walk_expr(&grow.amount, visit);
      walk_expr(&grow.value, visit);
    }
    Stmt::Shrink(shrink) => {
      for idx in &shrink.indices {
        walk_expr(idx, visit);
      }
      walk_expr(&shrink.amount, visit);
    }
    Stmt::CompoundAssign(ca) => {
      for idx in &ca.indices {
        walk_expr(idx, visit);
      }
      walk_expr(&ca.value, visit);
    }
    Stmt::ValueAtAssign(va) => {
      walk_expr(&va.pointer, visit);
      walk_expr(&va.value, visit);
    }
    Stmt::FnDef(fn_def) => {
      for param in &fn_def.parameters {
        walk_type_name(&param.type_annotation, visit);
      }
      if let ReturnTypeKind::Type(ty) = &fn_def.return_type.kind {
        walk_type_name(ty, visit);
      }
      walk_stmts(&fn_def.body, visit);
    }
    Stmt::FnSignature(sig) => {
      for param in &sig.parameters {
        walk_type_name(&param.type_annotation, visit);
      }
      if let ReturnTypeKind::Type(ty) = &sig.return_type.kind {
        walk_type_name(ty, visit);
      }
      for extent in &sig.return_extents {
        walk_expr(extent, visit);
      }
    }
    Stmt::FnCall(fc) => {
      for arg in &fc.arguments {
        walk_expr(arg, visit);
      }
    }
    Stmt::IndirectCall(call) => {
      walk_expr(&call.target, visit);
      for arg in &call.arguments {
        walk_expr(arg, visit);
      }
    }
    Stmt::If(if_stmt) => {
      walk_expr(&if_stmt.condition.expr, visit);
      walk_stmts(&if_stmt.then_branch, visit);
      for (cond, body) in &if_stmt.else_if_branches {
        walk_expr(&cond.expr, visit);
        walk_stmts(body, visit);
      }
      if let Some(else_body) = &if_stmt.else_branch {
        walk_stmts(else_body, visit);
      }
    }
    Stmt::Switch(sw) => {
      walk_expr(&sw.value, visit);
      for case in &sw.cases {
        if let SwitchPattern::Literal { value, .. } = &case.pattern {
          walk_expr(value, visit);
        }
        walk_stmts(&case.body, visit);
      }
      if let Some(default_case) = &sw.default_case {
        walk_stmts(default_case, visit);
      }
    }
    Stmt::Loop(loop_stmt) => {
      if let Some(range) = &loop_stmt.range {
        walk_expr(&range.from, visit);
        walk_expr(&range.to, visit);
        if let Some(step) = &range.step {
          walk_expr(step, visit);
        }
      }
      if let Some(traversal) = &loop_stmt.traversal {
        walk_expr(&traversal.container, visit);
      }
      if let Some(cond) = &loop_stmt.pre_condition {
        walk_expr(&cond.expr, visit);
      }
      walk_stmts(&loop_stmt.body, visit);
      if let Some(cond) = &loop_stmt.post_condition {
        walk_expr(&cond.expr, visit);
      }
    }
    Stmt::Return(ret) => {
      if let Some(val) = &ret.value {
        walk_expr(val, visit);
      }
    }
    Stmt::Stdout(out) => walk_expr(&out.value, visit),
    Stmt::Stderr(err) => walk_expr(&err.value, visit),
    Stmt::Log(log) => walk_expr(&log.value, visit),
    Stmt::Debug(debug) => walk_expr(&debug.value, visit),
    Stmt::CtIf(ct) => {
      walk_expr(&ct.condition.expr, visit);
      walk_stmts(&ct.then_branch, visit);
      for (cond, body) in &ct.else_if_branches {
        walk_expr(&cond.expr, visit);
        walk_stmts(body, visit);
      }
      if let Some(else_body) = &ct.else_branch {
        walk_stmts(else_body, visit);
      }
    }
    Stmt::CtWhen(ct) => {
      walk_expr(&ct.condition.expr, visit);
      walk_stmts(&ct.body, visit);
      if let Some(else_body) = &ct.else_branch {
        walk_stmts(else_body, visit);
      }
    }
    Stmt::CtMatch(ct) => {
      for arm in &ct.arms {
        walk_expr(&arm.guard.expr, visit);
        walk_stmts(&arm.body, visit);
      }
      walk_stmts(&ct.else_arm, visit);
    }
    Stmt::CtSwitch(ct) => {
      walk_expr(&ct.value, visit);
      for case in &ct.cases {
        walk_expr(&case.value, visit);
        walk_stmts(&case.body, visit);
      }
      walk_stmts(&ct.default_case, visit);
    }
    Stmt::Assert(assert_stmt) => walk_expr(&assert_stmt.condition, visit),
    Stmt::AddError(ae) => walk_expr(&ae.value, visit),
    Stmt::Alert(alert) => walk_expr(&alert.value, visit),
    Stmt::When(when_stmt) => {
      walk_expr(&when_stmt.condition.expr, visit);
      walk_stmts(&when_stmt.body, visit);
      if let Some(else_body) = &when_stmt.else_branch {
        walk_stmts(else_body, visit);
      }
    }
    Stmt::Match(match_stmt) => {
      for arm in &match_stmt.arms {
        walk_expr(&arm.guard.expr, visit);
        walk_stmts(&arm.body, visit);
      }
      walk_stmts(&match_stmt.else_arm, visit);
    }
    Stmt::Release(release) => walk_expr(&release.pointer, visit),
    Stmt::OnExit(on_exit) => walk_stmt(on_exit.body.as_ref(), visit),
    Stmt::TestSuite(suite) => {
      for item in &suite.items {
        match item {
          TestSuiteItem::Case(case) => walk_stmts(&case.body, visit),
          TestSuiteItem::Declaration(decl) => walk_stmt(decl.as_ref(), visit),
          TestSuiteItem::Comment(_) | TestSuiteItem::Doc(_) => {}
        }
      }
    }
  }
}

fn collect_callees_from_stmts(stmts: &[Stmt], callees: &mut HashSet<String>) {
  walk_stmts(stmts, &mut |item| {
    let fc = match item {
      WalkItem::Stmt(Stmt::FnCall(fc)) | WalkItem::Expr(Expr::FnCallExpr(fc)) => fc,
      _ => return,
    };
    // Target path is always non-empty for a function call; default is unreachable.
    let name = fc.target.node.last().cloned().unwrap_or_default();
    callees.insert(name);
  });
}

// ---- Transitive analysis ----

/// DFS with cycle detection: does function `fn_name` transitively lead to an exit?
fn fn_exits_transitively(
  fn_name: &str,
  graph: &CallGraph,
  direct_exits: &HashMap<String, bool>,
  visited: &mut HashSet<String>,
) -> bool {
  if !visited.insert(fn_name.to_string()) {
    // Already visited in this DFS path → cycle, no new information
    return false;
  }
  if direct_exits.get(fn_name).copied().unwrap_or(false) {
    return true;
  }
  if let Some(callees) = graph.get(fn_name) {
    for callee in callees {
      if fn_exits_transitively(callee, graph, direct_exits, visited) {
        return true;
      }
    }
  }
  false
}

/// Find all call sites in `stmts` where the called function transitively exits.
fn find_call_sites(
  stmts: &[Stmt],
  caller_name: &str,
  direct_exits: &HashMap<String, bool>,
  propagating: &HashSet<String>,
  paths: &mut Vec<ExitPath>,
  graph: &CallGraph,
) {
  walk_stmts(stmts, &mut |item| {
    let fc = match item {
      WalkItem::Stmt(Stmt::FnCall(fc)) | WalkItem::Expr(Expr::FnCallExpr(fc)) => fc,
      _ => return,
    };
    // Target path is always non-empty for a function call; default is unreachable.
    let callee = fc.target.node.last().cloned().unwrap_or_default();
    if direct_exits.get(&callee).copied().unwrap_or(false) {
      paths.push(ExitPath {
        location: fc.location.clone(),
        description: format!("{}(...) → has direct exit path", callee),
        kind: ExitKind::Transitive,
      });
    } else if propagating.contains(&callee) && callee != caller_name {
      let chain = describe_chain(&callee, graph, direct_exits, propagating);
      paths.push(ExitPath {
        location: fc.location.clone(),
        description: format!("{}(...) → {}", callee, chain),
        kind: ExitKind::Transitive,
      });
    }
  });
}

/// Describe the chain: callee → next callee → ... → exit
fn describe_chain(
  start: &str,
  graph: &CallGraph,
  direct_exits: &HashMap<String, bool>,
  propagating: &HashSet<String>,
) -> String {
  if direct_exits.get(start).copied().unwrap_or(false) {
    return "has direct exit path".to_string();
  }
  if let Some(callees) = graph.get(start) {
    for callee in callees {
      if direct_exits.get(callee).copied().unwrap_or(false) {
        return format!("{}(...) (which has direct exit path)", callee);
      }
      if propagating.contains(callee) {
        let deeper = describe_chain(callee, graph, direct_exits, propagating);
        return format!("{}(...) → {}", callee, deeper);
      }
    }
  }
  "unknown chain".to_string()
}

fn collect_transitive_from_stmt(
  stmt: &Stmt,
  propagating: &HashSet<String>,
  direct_exits: &HashMap<String, bool>,
  paths: &mut Vec<ExitPath>,
  graph: &CallGraph,
) {
  find_call_sites(
    std::slice::from_ref(stmt),
    "<top-level>",
    direct_exits,
    propagating,
    paths,
    graph,
  );
}

// ---- Tier 1: direct exit sites ----

fn collect_from_statements(stmts: &[Stmt], paths: &mut Vec<ExitPath>, is_debug: bool) {
  walk_stmts(stmts, &mut |item| match item {
    WalkItem::Stmt(Stmt::ExitProgram(exit)) => {
      let code = exit
        .code
        .map_or_else(|| "unspecified".to_string(), |c| c.to_string());
      paths.push(ExitPath {
        location: exit.location.clone(),
        description: format!("exit program {}", code),
        kind: ExitKind::Explicit,
      });
    }
    WalkItem::Stmt(Stmt::Assert(a)) => {
      if is_debug {
        let cond_text = expr_snippet(&a.condition);
        paths.push(ExitPath {
          location: a.location.clone(),
          description: format!("assert {} (exits if condition is false)", cond_text),
          kind: ExitKind::Assert,
        });
      }
    }
    WalkItem::Expr(expr) => {
      if let Expr::Unary(un) = expr
        && matches!(un.operator, UnaryOp::ValueOf)
      {
        let inner_text = expr_snippet(&un.operand);
        paths.push(ExitPath {
          location: un.location.clone(),
          description: format!("value of {} (exits if the value is Nothing)", inner_text),
          kind: ExitKind::ValueOf,
        });
      }
    }
    _ => {}
  });
}

// ---- Helpers ----

fn find_fn_def<'a>(program: &'a Program, name: &str) -> Option<&'a FnDefStmt> {
  for stmt in &program.statements {
    if let Stmt::FnDef(fn_def) = stmt
      && fn_def.name.node == name
    {
      return Some(fn_def);
    }
  }
  None
}

fn expr_snippet(expr: &Expr) -> String {
  match expr {
    Expr::Identifier(id) => id.name().to_string(),
    Expr::Binary(bin) => {
      let op = match bin.operator {
        crate::ast::definitions::BinaryOp::Eq => "==",
        crate::ast::definitions::BinaryOp::NotEq => "!=",
        crate::ast::definitions::BinaryOp::Lt => "<",
        crate::ast::definitions::BinaryOp::Gt => ">",
        crate::ast::definitions::BinaryOp::LtEq => "<=",
        crate::ast::definitions::BinaryOp::GtEq => ">=",
        crate::ast::definitions::BinaryOp::Add => "+",
        crate::ast::definitions::BinaryOp::Sub => "-",
        crate::ast::definitions::BinaryOp::Mul => "*",
        crate::ast::definitions::BinaryOp::Div => "/",
        crate::ast::definitions::BinaryOp::Pow => "^",
        crate::ast::definitions::BinaryOp::And => "and",
        crate::ast::definitions::BinaryOp::Or => "or",
        crate::ast::definitions::BinaryOp::Xor => "xor",
        _ => "·",
      };
      format!(
        "{} {} {}",
        expr_snippet(&bin.left),
        op,
        expr_snippet(&bin.right)
      )
    }
    Expr::Unary(un) => match un.operator {
      UnaryOp::Neg => format!("-{}", expr_snippet(&un.operand)),
      UnaryOp::Not => format!("not {}", expr_snippet(&un.operand)),
      UnaryOp::ValueOf => format!("value of {}", expr_snippet(&un.operand)),
      _ => "...".to_string(),
    },
    Expr::FnCallExpr(fc) => {
      let name = fc.target.node.join(".");
      let args: Vec<_> = fc.arguments.iter().map(expr_snippet).collect();
      format!("{}({})", name, args.join(", "))
    }
    Expr::IntLiteral(l) => l.value.to_string(),
    Expr::UintLiteral(l) => l.value.to_string(),
    Expr::FloatLiteral(l) => l.value.to_string(),
    Expr::StringLiteral(sl) => {
      for part in &sl.parts {
        if let crate::ast::definitions::StringPart::EmbeddedValue(inner) = part {
          return format!("\"...{{{}}}...\"", expr_snippet(inner));
        }
      }
      "\"...\"".to_string()
    }
    Expr::BoolLiteral(b) => b.value.to_string(),
    _ => "...".to_string(),
  }
}

/// Format exit paths for terminal output.
pub fn format_exit_paths(paths: &[ExitPath], source_file: &str) -> String {
  if paths.is_empty() {
    return format!("No exit paths found in {}", source_file);
  }

  let mut report = format!("Exit paths in {}:\n\n", source_file);
  for path in paths {
    report.push_str(&format!(
      "  {}:{}:{}  {:<12}  {}\n",
      path.location.source_file,
      path.location.line,
      path.location.col,
      path.kind.to_string(),
      path.description,
    ));
  }
  report.push('\n');
  report.push_str(&format!("Total: {} exit path(s)\n", paths.len()));
  report
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::ast::builder::build_program;
  use crate::{LaleParser, Rule};
  use pest::Parser;

  fn parse_program(source: &str) -> Program {
    let pairs = LaleParser::parse(Rule::program, source).expect("program should parse");
    build_program(pairs, "<test>").expect("program should build")
  }

  #[test]
  fn test_exit_paths_reaches_match_body() {
    let program =
      parse_program("match\nwhen true:\n  exit program 1\nelse:\n  exit program 2\nend match\n");
    let paths = find_exit_paths(&program, true);
    assert_eq!(paths.len(), 2, "paths: {:?}", paths);
    assert!(paths.iter().all(|p| p.kind == ExitKind::Explicit));
  }

  #[test]
  fn test_exit_paths_reaches_switch_cases() {
    let program = parse_program(
      "switch 1\ncase 1:\n  exit program 3\ndefault:\n  exit program 4\nend switch\n",
    );
    let paths = find_exit_paths(&program, true);
    assert_eq!(paths.len(), 2, "paths: {:?}", paths);
    assert!(paths.iter().all(|p| p.kind == ExitKind::Explicit));
  }

  #[test]
  fn test_transitive_call_inside_match() {
    let program = parse_program(
      "fn boom() returns nothing\n  exit program 1\nend fn\n\nfn caller() returns nothing\n  match\n  when true:\n    boom()\n  end match\nend fn\n",
    );
    let paths = find_exit_paths(&program, true);
    assert!(
      paths
        .iter()
        .any(|p| p.kind == ExitKind::Transitive && p.description.contains("boom")),
      "paths: {:?}",
      paths
    );
  }
}
