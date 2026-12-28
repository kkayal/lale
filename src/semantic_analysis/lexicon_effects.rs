//! Interprocedural effect summaries for lexicon traversal safety (LDP-0005
//! §3.5).
//!
//! The traversal analysis asks two independent questions at every call inside
//! an active `loop over` traversal:
//!
//! - **Q1:** can the callee mutate a traversed lexicon passed through an
//!   explicit `ref` parameter? The summary records which `ref` parameter
//!   positions a function may structurally mutate, including mutations reached
//!   through transitive `ref` forwarding and recursive call graphs.
//! - **Q2:** can the callee or any reachable function mutate a traversed global
//!   lexicon through the global namespace? The summary records the global names
//!   a function may mutate and whether an opaque (imported) call makes the
//!   global effect unknown.
//!
//! Summaries are the least fixed point over the statically resolved call graph:
//! a recursive chain that never reaches a mutation is proven safe, while a
//! chain ending in a mutation propagates the effect back to its callers.

use std::collections::{HashMap, HashSet};

use crate::ast::Expr;
use crate::ast::Stmt;
use crate::ast::{
  AssignStmt, Condition, CtIfStmt, CtMatchStmt, CtSwitchStmt, CtWhenStmt, FnCall, GrowStmt,
  LexiconLiteral, MatchStmt, Range, ShrinkStmt, StringPart, SwitchPattern, SwitchStmt,
  TestSuiteItem, WhenStmt,
};
use crate::semantic_analysis::sqlite_symbol_management::SqliteSymbolManager;
use crate::semantic_analysis::type_compatibility::TypeInference;

/// One step of a storage path below a root variable: a field selection or an
/// array index. An index is `None` when its value is not a compile-time
/// constant; the freeze matching rule treats it conservatively (it matches any
/// index on the other side).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum PathStep {
  Field(String),
  Index(Option<u64>),
}

/// A storage path rooted at a variable: the receiver of a lexicon operation, or
/// a write target inside a function summary. Steps preserve the source order
/// of field selections and indices (`arr[i].field`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct StoragePath {
  pub(crate) root: String,
  pub(crate) steps: Vec<PathStep>,
}

impl StoragePath {
  /// The path an expression designates, when it is a stored lvalue (a
  /// variable, a member chain, or an index chain over one). `ref to x` unwraps
  /// to the origin path `x`; a reference value as an argument is resolved by
  /// the caller through its tracked origin.
  pub(crate) fn of_expr(expr: &Expr) -> Option<Self> {
    match expr {
      Expr::Identifier(id) => Some(Self {
        root: id.name().to_string(),
        steps: Vec::new(),
      }),
      Expr::Grouped(inner) => Self::of_expr(inner),
      Expr::Conversion(conv) => Self::of_expr(&conv.operand),
      Expr::Unary(un) if matches!(un.operator, crate::ast::UnaryOp::RefTo) => {
        Self::of_expr(&un.operand)
      }
      Expr::MemberAccess(member) => {
        let mut path = Self::of_expr(&member.object)?;
        path.steps.push(PathStep::Field(member.member.node.clone()));
        Some(path)
      }
      Expr::ArrayIndex(index) => {
        let mut path = Self::of_expr(&index.array)?;
        for subscript in &index.indices {
          path
            .steps
            .push(PathStep::Index(constant_index_value(subscript)));
        }
        Some(path)
      }
      _ => None,
    }
  }

  /// The path an assignment or resize target designates. The grammar places
  /// field selections before the trailing index chain, so the flattened AST
  /// fields preserve source order.
  pub(crate) fn of_target(target_node: &[String], indices: &[Expr]) -> Option<Self> {
    let root = target_node.first()?.clone();
    let mut steps: Vec<PathStep> = target_node[1..]
      .iter()
      .cloned()
      .map(PathStep::Field)
      .collect();
    steps.extend(
      indices
        .iter()
        .map(|index| PathStep::Index(constant_index_value(index))),
    );
    Some(Self { root, steps })
  }

  /// True when `self` (a write target) overwrites `frozen`: it is the frozen
  /// path itself or an ancestor of it. A known constant index matches the same
  /// constant; an unknown index matches any.
  pub(crate) fn overwrites(&self, frozen: &Self) -> bool {
    self.root == frozen.root && is_step_prefix(&self.steps, &frozen.steps)
  }

  /// Append a callee-relative path below this path.
  pub(crate) fn compose(&self, relative: &[PathStep]) -> Self {
    let mut steps = self.steps.clone();
    steps.extend_from_slice(relative);
    Self {
      root: self.root.clone(),
      steps,
    }
  }
}

/// True when `prefix` is a prefix of `whole` under the freeze matching rule.
fn is_step_prefix(prefix: &[PathStep], whole: &[PathStep]) -> bool {
  if prefix.len() > whole.len() {
    return false;
  }
  prefix.iter().zip(whole).all(
    |(prefix_step, whole_step)| match (prefix_step, whole_step) {
      (PathStep::Field(a), PathStep::Field(b)) => a == b,
      (PathStep::Index(a), PathStep::Index(b)) => a.is_none() || b.is_none() || a == b,
      _ => false,
    },
  )
}

/// The compile-time value of an index expression, when it has one.
fn constant_index_value(expr: &Expr) -> Option<u64> {
  match expr {
    Expr::UintLiteral(lit) => Some(lit.value),
    Expr::IntLiteral(lit) if lit.value >= 0 => Some(lit.value as u64),
    Expr::Grouped(inner) => constant_index_value(inner),
    _ => None,
  }
}

/// A **replacement write** through a `ref` parameter: an assignment or a
/// resize (`grow`/`shrink`) that replaces the value at a path below the
/// parameter. Lexicon content mutations (`k in l = v`, `remove k from l`) are
/// deliberately not recorded here - they keep the lexicon object alive and are
/// permitted side effects during operand evaluation (LDP-0005 §2.2.1).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ReplacedRefParam {
  pub(crate) param_index: usize,
  pub(crate) steps: Vec<PathStep>,
}

/// A replacement write to a module global.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ReplacedGlobal {
  pub(crate) root: String,
  pub(crate) steps: Vec<PathStep>,
}

/// Effects of a function that matter to an enclosing lexicon traversal or to a
/// frozen lexicon receiver (LDP-0005 §3.5, §2.2.1).
#[derive(Debug, Clone, Default)]
pub(crate) struct FunctionSummary {
  /// Zero-based indices of writable reference parameters the function (or a
  /// reachable callee) may structurally mutate.
  pub(crate) mutated_ref_params: HashSet<usize>,
  /// Global variable names the function (or a reachable callee) may mutate.
  pub(crate) mutated_globals: HashSet<String>,
  /// True when a reachable call is opaque (an imported/extern function whose
  /// body is unavailable), so the function cannot be proven free of global
  /// mutation.
  pub(crate) opaque_global: bool,
  /// Replacement writes reachable through each writable reference parameter,
  /// relative to the parameter. Used by the receiver-freeze check; lexicon
  /// content mutations are not included.
  pub(crate) replaced_ref_params: Vec<ReplacedRefParam>,
  /// Replacement writes to globals reachable from the function.
  pub(crate) replaced_globals: Vec<ReplacedGlobal>,
  /// Writable reference parameter indices of this function (readonly reference
  /// parameters cannot mutate or replace their origin).
  pub(crate) writable_ref_params: HashSet<usize>,
}

/// The reference-typed parameters and local reference bindings of a scanned
/// function, plus the storage paths each local reference variable may address.
struct ScanContext<'a> {
  manager: &'a SqliteSymbolManager,
  /// Parameter name -> (zero-based index, readonly).
  reference_params: HashMap<String, (usize, bool)>,
  /// Every reference-typed parameter/local binding in the function.
  ref_vars: HashSet<String>,
  /// Possible origin paths for each reference variable. A reference parameter's
  /// own path is rooted at its parameter name; a local `var r = ref to x`
  /// carries `x`'s path, and a copy `r2 = r1` shares `r1`'s origins.
  ref_origins: HashMap<String, Vec<StoragePath>>,
  locals: HashSet<String>,
}

impl<'a> ScanContext<'a> {
  /// Collapse a module-qualified global path (`helper.g[1]`) to the defining
  /// module's global name (`g[1]`), matching the analyzer's canonicalization
  /// (LDP-0005 criterion 36).
  fn canonicalize_path(&self, path: &StoragePath) -> StoragePath {
    if let Some(PathStep::Field(member)) = path.steps.first()
      && self.manager.lookup_type(&path.root).is_none()
      && !self.manager.is_variable_defined(&path.root)
    {
      let module_filename = format!("{}.lale", path.root);
      if let Ok(exports) = self.manager.get_exports(&module_filename)
        && exports
          .get(member)
          .is_some_and(|symbol| matches!(symbol.kind, crate::ast::SymbolKind::Variable))
      {
        return StoragePath {
          root: member.clone(),
          steps: path.steps[1..].to_vec(),
        };
      }
    }
    path.clone()
  }

  /// Resolve a storage path through local reference-variable origins, keeping
  /// both the written path and every origin it may address.
  fn resolved_paths(&self, path: &StoragePath) -> Vec<StoragePath> {
    let canonical = self.canonicalize_path(path);
    let mut out = vec![canonical.clone()];
    if let Some(origins) = self.ref_origins.get(&path.root) {
      for origin in origins {
        let composed = self.canonicalize_path(&origin.compose(&path.steps));
        if !out.contains(&composed) {
          out.push(composed);
        }
      }
    }
    out
  }

  fn record_mutation(&self, path: &StoragePath, raw: &mut RawEffects) {
    for resolved in self.resolved_paths(path) {
      if let Some((index, readonly)) = self.reference_params.get(&resolved.root) {
        if !*readonly {
          raw.mutated_ref_params.insert(*index);
        }
      } else if !self.locals.contains(&resolved.root) {
        raw.mutated_globals.insert(resolved.root);
      }
    }
  }

  fn record_replacement_write(&self, path: &StoragePath, raw: &mut RawEffects) {
    for resolved in self.resolved_paths(path) {
      if let Some((index, readonly)) = self.reference_params.get(&resolved.root) {
        if !*readonly {
          push_unique_ref(
            &mut raw.replaced_ref_params,
            ReplacedRefParam {
              param_index: *index,
              steps: resolved.steps,
            },
          );
        }
      } else if !self.locals.contains(&resolved.root) {
        push_unique_global(
          &mut raw.replaced_globals,
          ReplacedGlobal {
            root: resolved.root,
            steps: resolved.steps,
          },
        );
      }
    }
  }

  fn classify_path(&self, path: &StoragePath) -> Vec<ArgRoot> {
    let mut out = Vec::new();
    for resolved in self.resolved_paths(path) {
      if let Some((index, readonly)) = self.reference_params.get(&resolved.root) {
        if *readonly {
          out.push(ArgRoot::Local);
        } else {
          out.push(ArgRoot::RefParam {
            index: *index,
            steps: resolved.steps,
          });
        }
      } else if self.locals.contains(&resolved.root) {
        out.push(ArgRoot::Local);
      } else {
        out.push(ArgRoot::Global {
          name: resolved.root,
          steps: resolved.steps,
        });
      }
    }
    out
  }

  /// Classify a call argument for a reference-typed callee parameter. `ref to x`
  /// yields `x`'s origin; an existing reference value resolves through its
  /// tracked origin; a copy aliases the same origin.
  fn classify_reference_argument(&self, expr: &Expr) -> Vec<ArgRoot> {
    let Some(path) = StoragePath::of_expr(expr) else {
      return vec![ArgRoot::Local];
    };
    let classified = self.classify_path(&path);
    if classified.is_empty() {
      vec![ArgRoot::Local]
    } else {
      classified
    }
  }
}

/// A call edge from one function body to a known callee.
#[derive(Debug, Clone)]
struct CallEdge {
  callee: String,
  /// For each `ref` parameter of the callee, how the argument maps back to the
  /// caller.
  ref_args: Vec<(usize, ArgRoot)>,
}

/// How a call argument maps back to the caller's storage.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ArgRoot {
  /// The argument is rooted at the caller's `ref` parameter with this index,
  /// at the given path below it.
  RefParam { index: usize, steps: Vec<PathStep> },
  /// The argument is rooted at a module global with this name, at the given
  /// path below it.
  Global { name: String, steps: Vec<PathStep> },
  /// The argument is rooted at a local or by-value parameter (no aliasing).
  Local,
}

/// Directly observed effects of one function body, before interprocedural
/// propagation.
#[derive(Debug, Default)]
struct RawEffects {
  mutated_ref_params: HashSet<usize>,
  mutated_globals: HashSet<String>,
  replaced_ref_params: Vec<ReplacedRefParam>,
  replaced_globals: Vec<ReplacedGlobal>,
  call_edges: Vec<CallEdge>,
  writable_ref_params: HashSet<usize>,
}

/// Compute the effect summary for `function_name`, over all functions reachable
/// from it through statically resolved calls. Returns `None` when the function
/// is not registered.
pub(crate) fn summarize_function(
  manager: &SqliteSymbolManager,
  function_name: &str,
) -> Option<FunctionSummary> {
  let info = manager.lookup_function(function_name)?;
  if is_import(manager, function_name) {
    return Some(import_summary(&info));
  }

  let mut raw_map = HashMap::new();
  collect_reachable(manager, function_name, &mut raw_map);
  Some(solve_fixed_point(manager, function_name, &raw_map))
}

/// Summary of a call whose body cannot be inspected: every writable `ref`
/// parameter may be mutated or replaced and the global effect is unknown.
fn opaque_summary(writable_ref_params: HashSet<usize>) -> FunctionSummary {
  let mutated_ref_params = writable_ref_params.clone();
  let replaced_ref_params = writable_ref_params
    .iter()
    .map(|param_index| ReplacedRefParam {
      param_index: *param_index,
      steps: Vec::new(),
    })
    .collect();
  FunctionSummary {
    mutated_ref_params,
    mutated_globals: HashSet::new(),
    opaque_global: true,
    replaced_ref_params,
    replaced_globals: Vec::new(),
    writable_ref_params,
  }
}

/// Summary of an imported/extern function: its body is unavailable, so every
/// `ref` parameter may be mutated and the global effect is unknown.
fn import_summary(info: &crate::semantic_analysis::FnInfo) -> FunctionSummary {
  let writable_ref_params: HashSet<usize> = info
    .parameters
    .iter()
    .enumerate()
    .filter(|(_, param)| {
      let type_str = TypeInference::type_name_to_string(&param.type_annotation);
      matches!(
        TypeInference::strip_reference_prefix(&type_str),
        Some((false, _))
      )
    })
    .map(|(index, _)| index)
    .collect();
  opaque_summary(writable_ref_params)
}

/// Summary for a call edge whose callee has neither a solved summary nor a
/// function record. Every reference argument it receives may be mutated or
/// replaced and its global effect is unknown; treating it as effect-free would
/// let a traversal through an unresolvable call pass unchecked.
fn unknown_callee_summary(ref_args: &[(usize, ArgRoot)]) -> FunctionSummary {
  let writable_ref_params: HashSet<usize> = ref_args.iter().map(|(index, _)| *index).collect();
  opaque_summary(writable_ref_params)
}

fn is_import(manager: &SqliteSymbolManager, name: &str) -> bool {
  match manager.lookup_function_qualified_name_and_linkage(name) {
    Ok(Some((_, linkage))) => linkage == "import",
    Ok(None) => false,
    Err(e) => ice!(
      "lexicon effects: linkage lookup failed for '{}': {}",
      name,
      e
    ),
  }
}

fn collect_reachable(
  manager: &SqliteSymbolManager,
  name: &str,
  raw_map: &mut HashMap<String, RawEffects>,
) {
  if raw_map.contains_key(name) || is_import(manager, name) {
    return;
  }
  let Some(info) = manager.lookup_function(name) else {
    return;
  };
  let raw = scan_function(manager, &info);
  let callees: Vec<String> = raw
    .call_edges
    .iter()
    .map(|edge| edge.callee.clone())
    .collect();
  raw_map.insert(name.to_string(), raw);
  for callee in callees {
    if manager.lookup_function(&callee).is_some() {
      collect_reachable(manager, &callee, raw_map);
    }
  }
}

/// Least fixed point over the reachable call graph. Mutations only propagate
/// outwards, so the iteration terminates; a recursive cycle with no mutation
/// stays clean, while one that reaches a mutation propagates it to every
/// caller.
fn solve_fixed_point(
  manager: &SqliteSymbolManager,
  root: &str,
  raw_map: &HashMap<String, RawEffects>,
) -> FunctionSummary {
  let mut summaries: HashMap<String, FunctionSummary> = raw_map
    .iter()
    .map(|(name, raw)| {
      (
        name.clone(),
        FunctionSummary {
          mutated_ref_params: raw.mutated_ref_params.clone(),
          mutated_globals: raw.mutated_globals.clone(),
          opaque_global: false,
          replaced_ref_params: raw.replaced_ref_params.clone(),
          replaced_globals: raw.replaced_globals.clone(),
          writable_ref_params: raw.writable_ref_params.clone(),
        },
      )
    })
    .collect();

  loop {
    let mut changed = false;
    for (name, raw) in raw_map {
      let mut current = summaries.get(name).cloned().unwrap_or_default();
      let before = current.clone();

      for edge in &raw.call_edges {
        let callee_summary = if let Some(existing) = summaries.get(&edge.callee) {
          existing.clone()
        } else if is_import(manager, &edge.callee) {
          match manager.lookup_function(&edge.callee) {
            Some(info) => import_summary(&info),
            None => unknown_callee_summary(&edge.ref_args),
          }
        } else {
          // No summary and not an import: the callee's effects cannot be
          // proven safe, so propagate unknown effects instead of skipping it.
          unknown_callee_summary(&edge.ref_args)
        };

        if callee_summary.opaque_global {
          current.opaque_global = true;
        }
        current
          .mutated_globals
          .extend(callee_summary.mutated_globals.iter().cloned());
        for replaced in &callee_summary.replaced_globals {
          push_unique_global(&mut current.replaced_globals, replaced.clone());
        }
        for (param_index, arg_root) in &edge.ref_args {
          if callee_summary.mutated_ref_params.contains(param_index) {
            match arg_root {
              ArgRoot::RefParam { index, .. } => {
                if current.writable_ref_params.contains(index) {
                  current.mutated_ref_params.insert(*index);
                }
              }
              ArgRoot::Global { name, .. } => {
                current.mutated_globals.insert(name.clone());
              }
              ArgRoot::Local => {}
            }
          }
          for replaced in &callee_summary.replaced_ref_params {
            if replaced.param_index != *param_index {
              continue;
            }
            match arg_root {
              ArgRoot::RefParam { index, steps } => {
                if !current.writable_ref_params.contains(index) {
                  continue;
                }
                let mut composed = steps.clone();
                composed.extend(replaced.steps.iter().cloned());
                push_unique_ref(
                  &mut current.replaced_ref_params,
                  ReplacedRefParam {
                    param_index: *index,
                    steps: composed,
                  },
                );
              }
              ArgRoot::Global { name, steps } => {
                let mut composed = steps.clone();
                composed.extend(replaced.steps.iter().cloned());
                push_unique_global(
                  &mut current.replaced_globals,
                  ReplacedGlobal {
                    root: name.clone(),
                    steps: composed,
                  },
                );
              }
              ArgRoot::Local => {}
            }
          }
        }
      }

      if before.mutated_ref_params != current.mutated_ref_params
        || before.mutated_globals != current.mutated_globals
        || before.opaque_global != current.opaque_global
        || before.replaced_ref_params != current.replaced_ref_params
        || before.replaced_globals != current.replaced_globals
        || before.writable_ref_params != current.writable_ref_params
      {
        summaries.insert(name.clone(), current);
        changed = true;
      }
    }
    if !changed {
      break;
    }
  }

  let Some(summary) = summaries.get(root) else {
    ice!(
      "lexicon effects: summary missing for root function '{}' after \
       collect_reachable inserted every non-import reachable function",
      root
    );
  };
  summary.clone()
}

/// Insert a replacement write unless an equal one is already present.
fn push_unique_ref(list: &mut Vec<ReplacedRefParam>, entry: ReplacedRefParam) {
  if !list.contains(&entry) {
    list.push(entry);
  }
}

/// Insert a global replacement write unless an equal one is already present.
fn push_unique_global(list: &mut Vec<ReplacedGlobal>, entry: ReplacedGlobal) {
  if !list.contains(&entry) {
    list.push(entry);
  }
}

fn is_reference_annotation(annotation: Option<&crate::ast::TypeName>) -> bool {
  annotation
    .map(TypeInference::type_name_to_string)
    .as_deref()
    .is_some_and(|type_str| TypeInference::strip_reference_prefix(type_str).is_some())
}

fn expr_is_reference_value(expr: &Expr, ref_vars: &HashSet<String>) -> bool {
  match expr {
    Expr::Grouped(inner) => expr_is_reference_value(inner, ref_vars),
    Expr::Unary(un) if matches!(un.operator, crate::ast::UnaryOp::RefTo) => true,
    Expr::Identifier(id) => ref_vars.contains(id.name()),
    _ => false,
  }
}

fn origins_of_reference_expr(
  expr: &Expr,
  origins: &HashMap<String, Vec<StoragePath>>,
) -> Vec<StoragePath> {
  match expr {
    Expr::Grouped(inner) => origins_of_reference_expr(inner, origins),
    Expr::Unary(un) if matches!(un.operator, crate::ast::UnaryOp::RefTo) => {
      let Some(path) = StoragePath::of_expr(&un.operand) else {
        return Vec::new();
      };
      let mut out = vec![path.clone()];
      if let Some(parent_origins) = origins.get(&path.root) {
        for parent in parent_origins {
          let composed = parent.compose(&path.steps);
          if !out.contains(&composed) {
            out.push(composed);
          }
        }
      }
      out
    }
    Expr::Identifier(id) => origins.get(id.name()).cloned().unwrap_or_default(),
    Expr::MemberAccess(_) | Expr::ArrayIndex(_) => StoragePath::of_expr(expr)
      .map(|p| vec![p])
      .unwrap_or_default(),
    _ => Vec::new(),
  }
}

fn merge_origins(
  origins: &mut HashMap<String, Vec<StoragePath>>,
  name: &str,
  new_origins: Vec<StoragePath>,
) {
  if new_origins.is_empty() {
    return;
  }
  let entry = origins.entry(name.to_string()).or_default();
  for origin in new_origins {
    if !entry.contains(&origin) {
      entry.push(origin);
    }
  }
}

fn collect_ref_bindings_stmts(
  stmts: &[Stmt],
  ref_vars: &mut HashSet<String>,
  origins: &mut HashMap<String, Vec<StoragePath>>,
) {
  for stmt in stmts {
    collect_ref_bindings_stmt(stmt, ref_vars, origins);
  }
}

fn collect_ref_bindings_stmt(
  stmt: &Stmt,
  ref_vars: &mut HashSet<String>,
  origins: &mut HashMap<String, Vec<StoragePath>>,
) {
  match stmt {
    Stmt::VarDef(var_def) => {
      let is_ref = is_reference_annotation(var_def.type_annotation.as_ref())
        || var_def
          .value
          .as_ref()
          .is_some_and(|value| expr_is_reference_value(value, ref_vars));
      if is_ref {
        ref_vars.insert(var_def.name.node.clone());
        if let Some(value) = &var_def.value {
          let new_origins = origins_of_reference_expr(value, origins);
          merge_origins(origins, &var_def.name.node, new_origins);
        }
      }
    }
    Stmt::Assign(assign) => {
      if assign.target.node.len() == 1 && assign.indices.is_empty() {
        let root = &assign.target.node[0];
        if ref_vars.contains(root) || expr_is_reference_value(&assign.value, ref_vars) {
          ref_vars.insert(root.clone());
          let new_origins = origins_of_reference_expr(&assign.value, origins);
          merge_origins(origins, root, new_origins);
        }
      }
    }
    Stmt::If(if_stmt) => {
      collect_ref_bindings_stmts(&if_stmt.then_branch, ref_vars, origins);
      for (_, body) in &if_stmt.else_if_branches {
        collect_ref_bindings_stmts(body, ref_vars, origins);
      }
      if let Some(body) = &if_stmt.else_branch {
        collect_ref_bindings_stmts(body, ref_vars, origins);
      }
    }
    Stmt::When(when_stmt) => {
      collect_ref_bindings_stmts(&when_stmt.body, ref_vars, origins);
      if let Some(body) = &when_stmt.else_branch {
        collect_ref_bindings_stmts(body, ref_vars, origins);
      }
    }
    Stmt::Match(match_stmt) => {
      for arm in &match_stmt.arms {
        collect_ref_bindings_stmts(&arm.body, ref_vars, origins);
      }
      collect_ref_bindings_stmts(&match_stmt.else_arm, ref_vars, origins);
    }
    Stmt::Switch(switch_stmt) => {
      for case in &switch_stmt.cases {
        collect_ref_bindings_stmts(&case.body, ref_vars, origins);
      }
      if let Some(body) = &switch_stmt.default_case {
        collect_ref_bindings_stmts(body, ref_vars, origins);
      }
    }
    Stmt::Loop(loop_stmt) => {
      collect_ref_bindings_stmts(&loop_stmt.body, ref_vars, origins);
    }
    Stmt::CtIf(ct_if) => {
      collect_ref_bindings_stmts(&ct_if.then_branch, ref_vars, origins);
      for (_, body) in &ct_if.else_if_branches {
        collect_ref_bindings_stmts(body, ref_vars, origins);
      }
      if let Some(body) = &ct_if.else_branch {
        collect_ref_bindings_stmts(body, ref_vars, origins);
      }
    }
    Stmt::CtWhen(ct_when) => {
      collect_ref_bindings_stmts(&ct_when.body, ref_vars, origins);
    }
    Stmt::CtMatch(ct_match) => {
      for arm in &ct_match.arms {
        collect_ref_bindings_stmts(&arm.body, ref_vars, origins);
      }
      collect_ref_bindings_stmts(&ct_match.else_arm, ref_vars, origins);
    }
    Stmt::CtSwitch(ct_switch) => {
      for case in &ct_switch.cases {
        collect_ref_bindings_stmts(&case.body, ref_vars, origins);
      }
      collect_ref_bindings_stmts(&ct_switch.default_case, ref_vars, origins);
    }
    Stmt::OnExit(on_exit) => collect_ref_bindings_stmt(&on_exit.body, ref_vars, origins),
    Stmt::TestSuite(test_suite) => {
      for item in &test_suite.items {
        match item {
          TestSuiteItem::Case(case) => {
            collect_ref_bindings_stmts(&case.body, ref_vars, origins);
          }
          TestSuiteItem::Declaration(decl) => {
            collect_ref_bindings_stmt(decl, ref_vars, origins);
          }
          TestSuiteItem::Comment(_) | TestSuiteItem::Doc(_) => {}
        }
      }
    }
    _ => {}
  }
}

/// Scan one function body for direct mutations and call edges.
fn scan_function(
  manager: &SqliteSymbolManager,
  info: &crate::semantic_analysis::FnInfo,
) -> RawEffects {
  let reference_params: HashMap<String, (usize, bool)> = info
    .parameters
    .iter()
    .enumerate()
    .filter_map(|(index, param)| {
      let type_str = TypeInference::type_name_to_string(&param.type_annotation);
      TypeInference::strip_reference_prefix(&type_str)
        .map(|(readonly, _)| (param.name.node.clone(), (index, readonly)))
    })
    .collect();
  let mut locals: HashSet<String> = info
    .parameters
    .iter()
    .map(|param| param.name.node.clone())
    .collect();
  for stmt in &info.body {
    collect_locals(stmt, &mut locals);
  }

  let mut ref_vars: HashSet<String> = reference_params.keys().cloned().collect();
  let mut ref_origins: HashMap<String, Vec<StoragePath>> = reference_params
    .keys()
    .map(|name| {
      (
        name.clone(),
        vec![StoragePath {
          root: name.clone(),
          steps: Vec::new(),
        }],
      )
    })
    .collect();
  collect_ref_bindings_stmts(&info.body, &mut ref_vars, &mut ref_origins);

  let writable_ref_params: HashSet<usize> = reference_params
    .values()
    .filter(|(_, readonly)| !*readonly)
    .map(|(index, _)| *index)
    .collect();
  let ctx = ScanContext {
    manager,
    reference_params,
    ref_vars,
    ref_origins,
    locals,
  };

  let mut raw = RawEffects {
    writable_ref_params,
    ..RawEffects::default()
  };
  for stmt in &info.body {
    scan_stmt(&ctx, &mut raw, stmt);
  }
  raw
}

/// Collect every function-scoped local binding name so a mutation of a local
/// is not mistaken for a mutation of a same-named global.
fn collect_locals(stmt: &Stmt, locals: &mut HashSet<String>) {
  match stmt {
    Stmt::VarDef(var_def) => {
      locals.insert(var_def.name.node.clone());
    }
    Stmt::Stdin(stdin) => {
      if let Some(root) = stdin.target.node.first() {
        locals.insert(root.clone());
      }
    }
    Stmt::If(if_stmt) => {
      for body_stmt in &if_stmt.then_branch {
        collect_locals(body_stmt, locals);
      }
      for (_, body) in &if_stmt.else_if_branches {
        for body_stmt in body {
          collect_locals(body_stmt, locals);
        }
      }
      if let Some(body) = &if_stmt.else_branch {
        for body_stmt in body {
          collect_locals(body_stmt, locals);
        }
      }
    }
    Stmt::When(when_stmt) => collect_locals_when(when_stmt, locals),
    Stmt::Match(match_stmt) => collect_locals_match(match_stmt, locals),
    Stmt::Switch(switch_stmt) => collect_locals_switch(switch_stmt, locals),
    Stmt::Loop(loop_stmt) => {
      if let Some(range) = &loop_stmt.range {
        locals.insert(range.variable.node.clone());
      }
      if let Some(traversal) = &loop_stmt.traversal {
        locals.insert(traversal.key_var.node.clone());
        locals.insert(traversal.value_var.node.clone());
      }
      for body_stmt in &loop_stmt.body {
        collect_locals(body_stmt, locals);
      }
    }
    Stmt::CtIf(ct_if) => collect_locals_ct_if(ct_if, locals),
    Stmt::CtWhen(ct_when) => {
      for body_stmt in &ct_when.body {
        collect_locals(body_stmt, locals);
      }
    }
    Stmt::CtMatch(ct_match) => {
      for arm in &ct_match.arms {
        for body_stmt in &arm.body {
          collect_locals(body_stmt, locals);
        }
      }
      for body_stmt in &ct_match.else_arm {
        collect_locals(body_stmt, locals);
      }
    }
    Stmt::CtSwitch(ct_switch) => {
      for case in &ct_switch.cases {
        for body_stmt in &case.body {
          collect_locals(body_stmt, locals);
        }
      }
      for body_stmt in &ct_switch.default_case {
        collect_locals(body_stmt, locals);
      }
    }
    Stmt::OnExit(on_exit) => collect_locals(&on_exit.body, locals),
    Stmt::TestSuite(test_suite) => {
      for item in &test_suite.items {
        match item {
          TestSuiteItem::Case(case) => {
            for body_stmt in &case.body {
              collect_locals(body_stmt, locals);
            }
          }
          TestSuiteItem::Declaration(decl) => collect_locals(decl, locals),
          TestSuiteItem::Comment(_) | TestSuiteItem::Doc(_) => {}
        }
      }
    }
    _ => {}
  }
}

fn collect_locals_when(when_stmt: &WhenStmt, locals: &mut HashSet<String>) {
  for body_stmt in &when_stmt.body {
    collect_locals(body_stmt, locals);
  }
  if let Some(body) = &when_stmt.else_branch {
    for body_stmt in body {
      collect_locals(body_stmt, locals);
    }
  }
}

fn collect_locals_match(match_stmt: &MatchStmt, locals: &mut HashSet<String>) {
  for arm in &match_stmt.arms {
    for body_stmt in &arm.body {
      collect_locals(body_stmt, locals);
    }
  }
  for body_stmt in &match_stmt.else_arm {
    collect_locals(body_stmt, locals);
  }
}

fn collect_locals_switch(switch_stmt: &SwitchStmt, locals: &mut HashSet<String>) {
  for case in &switch_stmt.cases {
    if let SwitchPattern::Enum { fields, .. } = &case.pattern {
      for field in fields {
        if let crate::ast::SwitchPatternField::Bind(name) = field {
          locals.insert(name.clone());
        }
      }
    }
    for body_stmt in &case.body {
      collect_locals(body_stmt, locals);
    }
  }
  if let Some(body) = &switch_stmt.default_case {
    for body_stmt in body {
      collect_locals(body_stmt, locals);
    }
  }
}

fn collect_locals_ct_if(ct_if: &CtIfStmt, locals: &mut HashSet<String>) {
  for body_stmt in &ct_if.then_branch {
    collect_locals(body_stmt, locals);
  }
  for (_, body) in &ct_if.else_if_branches {
    for body_stmt in body {
      collect_locals(body_stmt, locals);
    }
  }
  if let Some(body) = &ct_if.else_branch {
    for body_stmt in body {
      collect_locals(body_stmt, locals);
    }
  }
}

fn scan_call(ctx: &ScanContext, raw: &mut RawEffects, fn_call: &FnCall) {
  for arg in &fn_call.arguments {
    scan_expr(ctx, raw, arg);
  }
  // Prefer the overload resolved for this call site (T-007); fall back to the
  // simple name for calls analyzed before resolution was recorded.
  let callee_name = ctx
    .manager
    .call_resolution(&fn_call.location)
    .or_else(|| fn_call.target.node.last().cloned());
  let Some(callee_name) = callee_name else {
    return;
  };
  let Some(callee_info) = ctx.manager.lookup_function(&callee_name) else {
    return;
  };
  let mut ref_args = Vec::new();
  for (index, param) in callee_info.parameters.iter().enumerate() {
    let type_str = TypeInference::type_name_to_string(&param.type_annotation);
    if TypeInference::strip_reference_prefix(&type_str).is_none() {
      continue;
    }
    let Some(arg) = fn_call.arguments.get(index) else {
      continue;
    };
    for root in ctx.classify_reference_argument(arg) {
      if !ref_args
        .iter()
        .any(|(param_index, existing)| *param_index == index && existing == &root)
      {
        ref_args.push((index, root));
      }
    }
  }
  raw.call_edges.push(CallEdge {
    callee: callee_name,
    ref_args,
  });
}

fn scan_stmt(ctx: &ScanContext, raw: &mut RawEffects, stmt: &Stmt) {
  match stmt {
    Stmt::VarDef(var_def) => {
      if let Some(value) = &var_def.value {
        scan_expr(ctx, raw, value);
      }
    }
    Stmt::Assign(assign) => scan_assign(ctx, raw, assign),
    Stmt::LexiconAssign(assign) => {
      scan_expr(ctx, raw, &assign.container);
      scan_expr(ctx, raw, &assign.key);
      scan_expr(ctx, raw, &assign.value);
      if let Some(path) = StoragePath::of_expr(&assign.container) {
        ctx.record_mutation(&path, raw);
      } else if let Some(root) = lvalue_root_name(&assign.container) {
        ctx.record_mutation(
          &StoragePath {
            root,
            steps: Vec::new(),
          },
          raw,
        );
      }
      // A lexicon content mutation keeps the lexicon object alive; it is not
      // a replacement write and is permitted during operand evaluation.
    }
    Stmt::LexiconRemove(remove) => {
      scan_expr(ctx, raw, &remove.container);
      scan_expr(ctx, raw, &remove.key);
      if let Some(path) = StoragePath::of_expr(&remove.container) {
        ctx.record_mutation(&path, raw);
      } else if let Some(root) = lvalue_root_name(&remove.container) {
        ctx.record_mutation(
          &StoragePath {
            root,
            steps: Vec::new(),
          },
          raw,
        );
      }
    }
    Stmt::Stdin(stdin) => {
      if let Some(path) = StoragePath::of_target(&stdin.target.node, &[]) {
        ctx.record_mutation(&path, raw);
        ctx.record_replacement_write(&path, raw);
      }
    }
    Stmt::Grow(grow) => scan_grow(ctx, raw, grow),
    Stmt::Shrink(shrink) => scan_shrink(ctx, raw, shrink),
    Stmt::CompoundAssign(compound) => {
      for index in &compound.indices {
        scan_expr(ctx, raw, index);
      }
      scan_expr(ctx, raw, &compound.value);
      if let Some(path) = StoragePath::of_target(&compound.target.node, &compound.indices) {
        ctx.record_mutation(&path, raw);
        ctx.record_replacement_write(&path, raw);
      }
    }
    Stmt::ValueAtAssign(value_at) => {
      scan_expr(ctx, raw, &value_at.pointer);
      scan_expr(ctx, raw, &value_at.value);
      if !value_at.is_unsafe
        && let Some(path) = StoragePath::of_expr(&value_at.pointer)
      {
        ctx.record_replacement_write(&path, raw);
      }
    }
    Stmt::FnCall(fn_call) => scan_call(ctx, raw, fn_call),
    Stmt::If(if_stmt) => scan_if(ctx, raw, if_stmt),
    Stmt::When(when_stmt) => scan_when(ctx, raw, when_stmt),
    Stmt::Match(match_stmt) => scan_match(ctx, raw, match_stmt),
    Stmt::Switch(switch_stmt) => scan_switch(ctx, raw, switch_stmt),
    Stmt::Loop(loop_stmt) => {
      if let Some(range) = &loop_stmt.range {
        scan_range(ctx, raw, range);
      }
      if let Some(traversal) = &loop_stmt.traversal {
        scan_expr(ctx, raw, &traversal.container);
      }
      if let Some(cond) = &loop_stmt.pre_condition {
        scan_condition(ctx, raw, cond);
      }
      for body_stmt in &loop_stmt.body {
        scan_stmt(ctx, raw, body_stmt);
      }
      if let Some(cond) = &loop_stmt.post_condition {
        scan_condition(ctx, raw, cond);
      }
    }
    Stmt::Return(ret) => {
      if let Some(value) = &ret.value {
        scan_expr(ctx, raw, value);
      }
    }
    Stmt::Stdout(stdout) => scan_expr(ctx, raw, &stdout.value),
    Stmt::Stderr(stderr) => scan_expr(ctx, raw, &stderr.value),
    Stmt::Log(log) => scan_expr(ctx, raw, &log.value),
    Stmt::Debug(debug) => scan_expr(ctx, raw, &debug.value),
    Stmt::Alert(alert) => scan_expr(ctx, raw, &alert.value),
    Stmt::AddError(add_error) => scan_expr(ctx, raw, &add_error.value),
    Stmt::Assert(assert) => scan_expr(ctx, raw, &assert.condition),
    Stmt::CtIf(ct_if) => scan_ct_if(ctx, raw, ct_if),
    Stmt::CtWhen(ct_when) => scan_ct_when(ctx, raw, ct_when),
    Stmt::CtMatch(ct_match) => scan_ct_match(ctx, raw, ct_match),
    Stmt::CtSwitch(ct_switch) => scan_ct_switch(ctx, raw, ct_switch),
    Stmt::Release(release) => scan_expr(ctx, raw, &release.pointer),
    Stmt::OnExit(on_exit) => scan_stmt(ctx, raw, &on_exit.body),
    Stmt::TestSuite(test_suite) => {
      for item in &test_suite.items {
        match item {
          TestSuiteItem::Case(case) => {
            for body_stmt in &case.body {
              scan_stmt(ctx, raw, body_stmt);
            }
          }
          TestSuiteItem::Declaration(decl) => {
            scan_stmt(ctx, raw, decl);
          }
          TestSuiteItem::Comment(_) | TestSuiteItem::Doc(_) => {}
        }
      }
    }
    _ => {}
  }
}

fn scan_assign(ctx: &ScanContext, raw: &mut RawEffects, assign: &AssignStmt) {
  for index in &assign.indices {
    scan_expr(ctx, raw, index);
  }
  scan_expr(ctx, raw, &assign.value);
  let rebinding_reference = assign.indices.is_empty()
    && assign.target.node.len() == 1
    && assign
      .target
      .node
      .first()
      .is_some_and(|root| ctx.ref_vars.contains(root));
  if rebinding_reference {
    // Rebinding a reference variable changes only the local reference value,
    // not the origin storage.
    return;
  }
  if let Some(path) = StoragePath::of_target(&assign.target.node, &assign.indices) {
    ctx.record_mutation(&path, raw);
    ctx.record_replacement_write(&path, raw);
  }
}

fn scan_grow(ctx: &ScanContext, raw: &mut RawEffects, grow: &GrowStmt) {
  for index in &grow.indices {
    scan_expr(ctx, raw, index);
  }
  scan_expr(ctx, raw, &grow.amount);
  scan_expr(ctx, raw, &grow.value);
  if let Some(path) = StoragePath::of_target(&grow.target.node, &grow.indices) {
    ctx.record_mutation(&path, raw);
    ctx.record_replacement_write(&path, raw);
  }
}

fn scan_shrink(ctx: &ScanContext, raw: &mut RawEffects, shrink: &ShrinkStmt) {
  for index in &shrink.indices {
    scan_expr(ctx, raw, index);
  }
  scan_expr(ctx, raw, &shrink.amount);
  if let Some(path) = StoragePath::of_target(&shrink.target.node, &shrink.indices) {
    ctx.record_mutation(&path, raw);
    ctx.record_replacement_write(&path, raw);
  }
}

fn scan_condition(ctx: &ScanContext, raw: &mut RawEffects, cond: &Condition) {
  scan_expr(ctx, raw, &cond.expr);
}

fn scan_range(ctx: &ScanContext, raw: &mut RawEffects, range: &Range) {
  scan_expr(ctx, raw, &range.from);
  scan_expr(ctx, raw, &range.to);
  if let Some(step) = &range.step {
    scan_expr(ctx, raw, step);
  }
}

fn scan_if(ctx: &ScanContext, raw: &mut RawEffects, if_stmt: &crate::ast::IfStmt) {
  scan_condition(ctx, raw, &if_stmt.condition);
  for body_stmt in &if_stmt.then_branch {
    scan_stmt(ctx, raw, body_stmt);
  }
  for (cond, body) in &if_stmt.else_if_branches {
    scan_condition(ctx, raw, cond);
    for body_stmt in body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
  if let Some(body) = &if_stmt.else_branch {
    for body_stmt in body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
}

fn scan_when(ctx: &ScanContext, raw: &mut RawEffects, when_stmt: &WhenStmt) {
  scan_condition(ctx, raw, &when_stmt.condition);
  for body_stmt in &when_stmt.body {
    scan_stmt(ctx, raw, body_stmt);
  }
  if let Some(body) = &when_stmt.else_branch {
    for body_stmt in body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
}

fn scan_match(ctx: &ScanContext, raw: &mut RawEffects, match_stmt: &MatchStmt) {
  for arm in &match_stmt.arms {
    scan_condition(ctx, raw, &arm.guard);
    for body_stmt in &arm.body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
  for body_stmt in &match_stmt.else_arm {
    scan_stmt(ctx, raw, body_stmt);
  }
}

fn scan_switch(ctx: &ScanContext, raw: &mut RawEffects, switch_stmt: &SwitchStmt) {
  scan_expr(ctx, raw, &switch_stmt.value);
  for case in &switch_stmt.cases {
    if let SwitchPattern::Literal { value, .. } = &case.pattern {
      scan_expr(ctx, raw, value);
    }
    for body_stmt in &case.body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
  if let Some(body) = &switch_stmt.default_case {
    for body_stmt in body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
}

fn scan_ct_if(ctx: &ScanContext, raw: &mut RawEffects, ct_if: &CtIfStmt) {
  scan_condition(ctx, raw, &ct_if.condition);
  for body_stmt in &ct_if.then_branch {
    scan_stmt(ctx, raw, body_stmt);
  }
  for (cond, body) in &ct_if.else_if_branches {
    scan_condition(ctx, raw, cond);
    for body_stmt in body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
  if let Some(body) = &ct_if.else_branch {
    for body_stmt in body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
}

fn scan_ct_when(ctx: &ScanContext, raw: &mut RawEffects, ct_when: &CtWhenStmt) {
  scan_condition(ctx, raw, &ct_when.condition);
  for body_stmt in &ct_when.body {
    scan_stmt(ctx, raw, body_stmt);
  }
}

fn scan_ct_match(ctx: &ScanContext, raw: &mut RawEffects, ct_match: &CtMatchStmt) {
  for arm in &ct_match.arms {
    scan_condition(ctx, raw, &arm.guard);
    for body_stmt in &arm.body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
  for body_stmt in &ct_match.else_arm {
    scan_stmt(ctx, raw, body_stmt);
  }
}

fn scan_ct_switch(ctx: &ScanContext, raw: &mut RawEffects, ct_switch: &CtSwitchStmt) {
  scan_expr(ctx, raw, &ct_switch.value);
  for case in &ct_switch.cases {
    scan_expr(ctx, raw, &case.value);
    for body_stmt in &case.body {
      scan_stmt(ctx, raw, body_stmt);
    }
  }
  for body_stmt in &ct_switch.default_case {
    scan_stmt(ctx, raw, body_stmt);
  }
}

fn scan_expr(ctx: &ScanContext, raw: &mut RawEffects, expr: &Expr) {
  match expr {
    Expr::Binary(bin) => {
      scan_expr(ctx, raw, &bin.left);
      scan_expr(ctx, raw, &bin.right);
    }
    Expr::Unary(unary) => scan_expr(ctx, raw, &unary.operand),
    Expr::Conversion(conv) => scan_expr(ctx, raw, &conv.operand),
    Expr::StringLiteral(lit) => {
      for part in &lit.parts {
        if let StringPart::EmbeddedValue(inner) = part {
          scan_expr(ctx, raw, inner);
        }
      }
    }
    Expr::ArrayLiteral(lit) => {
      for element in &lit.elements {
        scan_expr(ctx, raw, element);
      }
      if let Some(fill) = &lit.fill {
        scan_expr(ctx, raw, fill);
      }
      if let Some(count) = &lit.fill_count {
        scan_expr(ctx, raw, count);
      }
      for dim in &lit.fill_dims {
        scan_expr(ctx, raw, dim);
      }
    }
    Expr::LexiconLiteral(lit) => scan_lexicon_literal(ctx, raw, lit),
    Expr::KeyIn(key_in) => {
      scan_expr(ctx, raw, &key_in.container);
      scan_expr(ctx, raw, &key_in.key);
    }
    Expr::Exists(inner) => scan_expr(ctx, raw, inner),
    Expr::FnCallExpr(fn_call) => scan_call(ctx, raw, fn_call),
    Expr::MemberAccess(acc) => scan_expr(ctx, raw, &acc.object),
    Expr::ArrayIndex(index) => {
      scan_expr(ctx, raw, &index.array);
      for subscript in &index.indices {
        scan_expr(ctx, raw, subscript);
      }
    }
    Expr::Grouped(inner) => scan_expr(ctx, raw, inner),
    Expr::HasValue(inner) | Expr::HasNoValue(inner) | Expr::TryPropagate(inner) => {
      scan_expr(ctx, raw, inner);
    }
    Expr::Allocate(alloc) => scan_expr(ctx, raw, &alloc.size),
    _ => {}
  }
}

fn scan_lexicon_literal(ctx: &ScanContext, raw: &mut RawEffects, lit: &LexiconLiteral) {
  for entry in &lit.entries {
    scan_expr(ctx, raw, &entry.key);
    scan_expr(ctx, raw, &entry.value);
  }
}

/// Root variable name of an lvalue-shaped expression, matching the analyzer's
/// `lvalue_root_name` for the forms a `ref` argument can take.
fn lvalue_root_name(expr: &Expr) -> Option<String> {
  match expr {
    Expr::Identifier(id) => Some(id.name().to_string()),
    Expr::Grouped(inner) => lvalue_root_name(inner),
    Expr::Conversion(conv) => lvalue_root_name(&conv.operand),
    Expr::ArrayIndex(index) => lvalue_root_name(&index.array),
    Expr::MemberAccess(member) => lvalue_root_name(&member.object),
    Expr::Unary(un) if matches!(un.operator, crate::ast::UnaryOp::RefTo) => {
      lvalue_root_name(&un.operand)
    }
    _ => None,
  }
}
