use std::collections::{HashMap, HashSet};
use syn::{visit::Visit, Expr, Local, Pat};
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VariableId {
    pub file_uri: String,
    pub function_name: String,
    pub variable_name: String,
    pub line: usize,
    pub column: usize,
}

impl VariableId {
    pub fn new(file_uri: String, function_name: String, variable_name: String, line: usize, column: usize) -> Self {
        Self { file_uri, function_name, variable_name, line, column }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariableOccurrence {
    pub variable_id: VariableId,
    pub is_definition: bool,
}

struct UnionFind {
    parent: HashMap<VariableId, VariableId>,
    rank: HashMap<VariableId, usize>,
}

impl UnionFind {
    fn new() -> Self {
        Self { parent: HashMap::new(), rank: HashMap::new() }
    }

    fn add(&mut self, id: VariableId) {
        if !self.parent.contains_key(&id) {
            self.parent.insert(id.clone(), id.clone());
            self.rank.insert(id, 0);
        }
    }

    fn find(&mut self, id: &VariableId) -> VariableId {
        if !self.parent.contains_key(id) {
            return id.clone();
        }
        let parent = self.parent.get(id).cloned().unwrap();
        if parent == *id {
            return id.clone();
        }
        let root = self.find(&parent);
        self.parent.insert(id.clone(), root.clone());
        root
    }
    
    fn find_immutable(&self, id: &VariableId) -> VariableId {
        if !self.parent.contains_key(id) {
            return id.clone();
        }
        let parent = self.parent.get(id).cloned().unwrap();
        if parent == *id {
            return id.clone();
        }
        self.find_immutable(&parent)
    }

    fn union(&mut self, a: &VariableId, b: &VariableId) {
        self.add(a.clone());
        self.add(b.clone());
        let root_a = self.find(a);
        let root_b = self.find(b);
        if root_a == root_b {
            return;
        }
        let rank_a = *self.rank.get(&root_a).unwrap_or(&0);
        let rank_b = *self.rank.get(&root_b).unwrap_or(&0);
        if rank_a < rank_b {
            self.parent.insert(root_a, root_b);
        } else if rank_a > rank_b {
            self.parent.insert(root_b, root_a);
        } else {
            self.parent.insert(root_b.clone(), root_a.clone());
            *self.rank.get_mut(&root_a).unwrap() += 1;
        }
    }
}

struct ParsedFunction {
    name: String,
    parameters: Vec<VariableId>,
    return_vars: Vec<VariableId>,
    assignments: Vec<(VariableId, VariableId)>,
    calls: Vec<CallInfo>,
}

struct CallInfo {
    callee: String,
    arguments: Vec<VariableId>,
    result_var: Option<VariableId>,
}

struct ParsedFile {
    functions: Vec<ParsedFunction>,
    all_occurrences: Vec<VariableOccurrence>,
}

pub struct MultiFileAnalyzer {
    files: HashMap<String, String>,
    parsed: HashMap<String, ParsedFile>,
    uf: UnionFind,
}

impl MultiFileAnalyzer {
    pub fn new() -> Self {
        Self {
            files: HashMap::new(),
            parsed: HashMap::new(),
            uf: UnionFind::new(),
        }
    }

    pub fn add_file(&mut self, uri: String, content: String) {
        self.files.insert(uri.clone(), content);
        self.rebuild();
    }

    pub fn remove_file(&mut self, uri: &str) {
        self.files.remove(uri);
        self.parsed.remove(uri);
        self.rebuild();
    }

    pub fn update_file(&mut self, uri: String, content: String) {
        self.files.insert(uri.clone(), content);
        self.rebuild();
    }

    fn rebuild(&mut self) {
        log::info!(target: "aunic::analyzer", "=== Start Rebuild ===");
        self.uf = UnionFind::new();
        self.parsed.clear();

        for (uri, content) in &self.files {
            log::info!(target: "aunic::analyzer", "Parsing file: {}", uri);
            if let Some(pf) = Self::parse_file(uri, content) {
                log::info!(target: "aunic::analyzer", "Parsed file: {}, {} functions, {} occurrences", uri, pf.functions.len(), pf.all_occurrences.len());
                self.parsed.insert(uri.clone(), pf);
            }
        }

        log::info!(target: "aunic::analyzer", "=== Registering variables to Union-Find ===");
        for (_uri, pf) in &self.parsed {
            for (i, occ) in pf.all_occurrences.iter().enumerate() {
                log::debug!(target: "aunic::analyzer", "  {}. {} (def: {}) at {}:{}", i+1, occ.variable_id.variable_name, occ.is_definition, occ.variable_id.line, occ.variable_id.column);
                self.uf.add(occ.variable_id.clone());
            }
        }

        let call_counts = self.count_calls();
        log::info!(target: "aunic::analyzer", "Call counts: {:?}", call_counts);

        // Print parsed functions and variables
        log::info!(target: "aunic::analyzer", "=== Parsed Functions ===");
        for (uri, pf) in &self.parsed {
            log::info!(target: "aunic::analyzer", "File: {}", uri);
            for (i, func) in pf.functions.iter().enumerate() {
                log::info!(target: "aunic::analyzer", "  {}. Function '{}'", i+1, func.name);
                log::info!(target: "aunic::analyzer", "    Parameters: {:?}", func.parameters.iter().map(|p| p.variable_name.clone()).collect::<Vec<_>>());
                log::info!(target: "aunic::analyzer", "    Return vars: {:?}", func.return_vars.iter().map(|v| v.variable_name.clone()).collect::<Vec<_>>());
                log::info!(target: "aunic::analyzer", "    Assignments: {:?}", func.assignments.iter().map(|(t, s)| (t.variable_name.clone(), s.variable_name.clone())).collect::<Vec<_>>());
                log::info!(target: "aunic::analyzer", "    Calls: {:?}", func.calls.iter().map(|c| c.callee.clone()).collect::<Vec<_>>());
            }
        }

        log::info!(target: "aunic::analyzer", "=== Union on Assignments ===");
        for pf in self.parsed.values() {
            for (target, source) in pf.functions.iter().flat_map(|f| &f.assignments) {
                log::info!(target: "aunic::analyzer", "  Union: {} = {}", target.variable_name, source.variable_name);
                self.uf.union(target, source);
            }
        }

        log::info!(target: "aunic::analyzer", "=== Union on Function Calls (Inline) ===");
        let mut pending_unions: Vec<(VariableId, VariableId)> = Vec::new();

        for (uri, pf) in &self.parsed {
            for func in &pf.functions {
                for call in &func.calls {
                    let count = call_counts.get(&call.callee).copied().unwrap_or(0);
                    if count != 1 {
                        log::info!(target: "aunic::analyzer", "  Skip call to '{}' (called {} times)", call.callee, count);
                        continue;
                    }
                    let callee = self.find_function(&call.callee, uri);
                    if callee.is_none() {
                        log::info!(target: "aunic::analyzer", "  Skip call to '{}' (not found)", call.callee);
                        continue;
                    }
                    let callee = callee.unwrap();
                    log::info!(target: "aunic::analyzer", "  Inline call: {} -> {}", call.callee, callee.name);

                    for (i, arg) in call.arguments.iter().enumerate() {
                        if i < callee.parameters.len() {
                            log::info!(target: "aunic::analyzer", "    Union arg '{}' <-> param '{}'", arg.variable_name, callee.parameters[i].variable_name);
                            pending_unions.push((arg.clone(), callee.parameters[i].clone()));
                        }
                    }
                    if let Some(ref result) = call.result_var {
                        for rv in &callee.return_vars {
                            log::info!(target: "aunic::analyzer", "    Union result '{}' <-> return '{}'", result.variable_name, rv.variable_name);
                            pending_unions.push((result.clone(), rv.clone()));
                        }
                    }
                }
            }
        }
        
        // 处理函数返回值的传递性
        // 例如，g 返回 f(z)，那么 g 的返回值应该与 f 的返回值等价
        for (uri, pf) in &self.parsed {
            for func in &pf.functions {
                for call in &func.calls {
                    let count = call_counts.get(&call.callee).copied().unwrap_or(0);
                    if count != 1 {
                        continue;
                    }
                    let callee = self.find_function(&call.callee, uri);
                    if callee.is_none() {
                        continue;
                    }
                    let callee = callee.unwrap();
                    
                    // 检查这个调用是否是函数的返回值
                    for rv in &func.return_vars {
                        if let Some(ref result) = call.result_var {
                            if rv.variable_name == result.variable_name {
                                // 这个调用是函数的返回值，所以函数的返回值应该与被调用函数的返回值等价
                                for callee_rv in &callee.return_vars {
                                    log::info!(target: "aunic::analyzer", "    Union function return '{}' <-> callee return '{}'", rv.variable_name, callee_rv.variable_name);
                                    pending_unions.push((rv.clone(), callee_rv.clone()));
                                }
                            }
                        }
                    }
                }
            }
        }

        log::info!(target: "aunic::analyzer", "=== Applying pending unions ===");
        for (a, b) in &pending_unions {
            log::info!(target: "aunic::analyzer", "  Union: {} <-> {}", a.variable_name, b.variable_name);
            self.uf.union(a, b);
        }

        log::info!(target: "aunic::analyzer", "=== Rebuild complete ===");
        log::info!(target: "aunic::analyzer", "Files: {}", self.files.len());
        log::info!(target: "aunic::analyzer", "Union-Find entries: {}", self.uf.parent.len());
        
        // Print all equivalence classes
        self.print_equivalence_classes();
    }

    fn print_equivalence_classes(&self) {
        // 收集所有变量名称
        let mut all_vars: HashSet<String> = HashSet::new();
        for (_uri, pf) in &self.parsed {
            for occ in &pf.all_occurrences {
                all_vars.insert(occ.variable_id.variable_name.clone());
            }
        }
        
        // 构建等价类
        let mut equivalence_classes: Vec<HashSet<String>> = Vec::new();
        let mut processed: HashSet<String> = HashSet::new();
        
        for var in &all_vars {
            if !processed.contains(var) {
                let mut class: HashSet<String> = HashSet::new();
                class.insert(var.clone());
                processed.insert(var.clone());
                
                // 使用广度优先搜索来找到所有与当前变量等价的变量
                let mut queue: Vec<String> = vec![var.clone()];
                while !queue.is_empty() {
                    let current = queue.pop().unwrap();
                    for other_var in &all_vars {
                        if !processed.contains(other_var) {
                            if self.are_variables_equivalent(&current, other_var) {
                                class.insert(other_var.clone());
                                processed.insert(other_var.clone());
                                queue.push(other_var.clone());
                            }
                        }
                    }
                }
                
                equivalence_classes.push(class);
            }
        }
        
        // 排序等价类以便于查看
        equivalence_classes.sort_by(|a, b| {
            let a_min = a.iter().min().unwrap();
            let b_min = b.iter().min().unwrap();
            a_min.cmp(b_min)
        });
        
        log::info!(target: "aunic::analyzer", "=== Equivalence Classes ===");
        for (i, class) in equivalence_classes.iter().enumerate() {
            let mut sorted: Vec<&String> = class.iter().collect();
            sorted.sort();
            log::info!(target: "aunic::analyzer", "  Class {}: {:?}", i+1, sorted);
        }
    }
    
    fn are_variables_equivalent(&self, var1: &str, var2: &str) -> bool {
        // 查找两个变量的所有实例
        let mut var1_instances: Vec<VariableId> = Vec::new();
        let mut var2_instances: Vec<VariableId> = Vec::new();
        
        for (_uri, pf) in &self.parsed {
            for occ in &pf.all_occurrences {
                if occ.variable_id.variable_name == var1 {
                    var1_instances.push(occ.variable_id.clone());
                } else if occ.variable_id.variable_name == var2 {
                    var2_instances.push(occ.variable_id.clone());
                }
            }
        }
        
        // 检查是否有任何实例对是等价的
        for v1 in &var1_instances {
            for v2 in &var2_instances {
                let root1 = self.uf.find_immutable(v1);
                let root2 = self.uf.find_immutable(v2);
                if root1 == root2 {
                    return true;
                }
            }
        }
        
        // 检查传递性
        // 例如，a 和 y 等价，y 和 z 等价，z 和 x 等价，x 和 b 等价，那么 a 和 b 也应该等价
        for v1 in &var1_instances {
            let root1 = self.uf.find_immutable(v1);
            for (_uri, pf) in &self.parsed {
                for occ in &pf.all_occurrences {
                    if occ.variable_id.variable_name == var2 {
                        let root2 = self.uf.find_immutable(&occ.variable_id);
                        if root1 == root2 {
                            return true;
                        }
                    }
                }
            }
        }
        
        false
    }

    fn count_calls(&self) -> HashMap<String, usize> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for pf in self.parsed.values() {
            for func in &pf.functions {
                for call in &func.calls {
                    *counts.entry(call.callee.clone()).or_insert(0) += 1;
                }
            }
        }
        counts
    }

    fn find_function(&self, name: &str, prefer_file: &str) -> Option<&ParsedFunction> {
        if let Some(pf) = self.parsed.get(prefer_file) {
            if let Some(f) = pf.functions.iter().find(|f| f.name == name) {
                return Some(f);
            }
        }
        for (uri, pf) in &self.parsed {
            if uri == prefer_file {
                continue;
            }
            if let Some(f) = pf.functions.iter().find(|f| f.name == name) {
                return Some(f);
            }
        }
        None
    }

    fn parse_file(uri: &str, content: &str) -> Option<ParsedFile> {
        let syntax = syn::parse_file(content).ok()?;
        let mut pf = ParsedFile {
            functions: Vec::new(),
            all_occurrences: Vec::new(),
        };

        for item in &syntax.items {
            if let syn::Item::Fn(func) = item {
                let func_name = func.sig.ident.to_string();
                let mut visitor = FuncVisitor::new(uri.to_string(), func_name.clone());
                visitor.visit_block(&func.block);

                let params: Vec<VariableId> = func.sig.inputs
                    .iter()
                    .filter_map(|arg| {
                        if let syn::FnArg::Typed(pat_type) = arg {
                            if let Pat::Ident(pi) = &*pat_type.pat {
                                let line = pi.ident.span().start().line;
                                let col = pi.ident.span().start().column;
                                return Some(VariableId::new(uri.to_string(), func_name.clone(), pi.ident.to_string(), line, col));
                            }
                        }
                        None
                    })
                    .collect();

                for p in &params {
                    pf.all_occurrences.push(VariableOccurrence { variable_id: p.clone(), is_definition: true });
                }
                pf.all_occurrences.extend(visitor.occurrences);

                pf.functions.push(ParsedFunction {
                    name: func_name,
                    parameters: params,
                    return_vars: visitor.return_vars,
                    assignments: visitor.assignments,
                    calls: visitor.calls,
                });
            }
        }

        log::info!(target: "aunic::analyzer", "Parsed file: {}, {} functions, {} occurrences", uri, pf.functions.len(), pf.all_occurrences.len());
        Some(pf)
    }

    pub fn get_references(&mut self, uri: &str, line: usize, column: usize) -> Vec<VariableOccurrence> {
        log::info!(target: "aunic::analyzer", "Looking for variable at {}:{}:{}", uri, line, column);
        let target = self.find_occurrence_at(uri, line, column);
        if target.is_none() {
            log::info!(target: "aunic::analyzer", "No variable at {}:{}:{}", uri, line, column);
            // 打印所有变量，看看它们的位置
            log::info!(target: "aunic::analyzer", "All variables:");
            if let Some(pf) = self.parsed.get(uri) {
                for occ in &pf.all_occurrences {
                    log::info!(target: "aunic::analyzer", "  {} at {}:{}", occ.variable_id.variable_name, occ.variable_id.line, occ.variable_id.column);
                }
            }
            return Vec::new();
        }
        let target = target.unwrap();
        log::info!(target: "aunic::analyzer", "Found variable: {} at {}:{}", target.variable_name, target.line, target.column);

        // 构建等价类，使用与 print_equivalence_classes 方法相同的方式
        let mut all_vars: HashSet<String> = HashSet::new();
        for (_uri, pf) in &self.parsed {
            for occ in &pf.all_occurrences {
                all_vars.insert(occ.variable_id.variable_name.clone());
            }
        }
        
        // 找到与目标变量等价的所有变量名称
        let mut equivalent_vars: HashSet<String> = HashSet::new();
        equivalent_vars.insert(target.variable_name.clone());
        
        // 使用广度优先搜索来找到所有与目标变量等价的变量
        let mut queue: Vec<String> = vec![target.variable_name.clone()];
        while !queue.is_empty() {
            let current = queue.pop().unwrap();
            for other_var in &all_vars {
                if !equivalent_vars.contains(other_var) {
                    if self.are_variables_equivalent(&current, other_var) {
                        equivalent_vars.insert(other_var.clone());
                        queue.push(other_var.clone());
                    }
                }
            }
        }
        
        // 收集所有等价变量的出现，确保不重复
        let mut result = Vec::new();
        let mut seen: std::collections::HashSet<(String, String, usize, usize)> = std::collections::HashSet::new();
        for pf in self.parsed.values() {
            for occ in &pf.all_occurrences {
                let key = (occ.variable_id.file_uri.clone(), occ.variable_id.function_name.clone(), occ.variable_id.line, occ.variable_id.column);
                if equivalent_vars.contains(&occ.variable_id.variable_name) && !seen.contains(&key) {
                    log::info!(target: "aunic::analyzer", "  Found ref: {} at {}:{}", occ.variable_id.variable_name, occ.variable_id.line, occ.variable_id.column);
                    result.push(occ.clone());
                    seen.insert(key);
                }
            }
        }
        
        log::info!(target: "aunic::analyzer", "Found {} refs for '{}' in union-find class", result.len(), target.variable_name);
        result
    }

    fn find_occurrence_at(&self, uri: &str, line: usize, column: usize) -> Option<VariableId> {
        let pf = self.parsed.get(uri)?;
        for occ in &pf.all_occurrences {
            let vid = &occ.variable_id;
            if vid.line == line && vid.column <= column && column <= vid.column + vid.variable_name.len() {
                return Some(vid.clone());
            }
        }
        None
    }

    pub fn get_inline_candidates(&self) -> HashSet<String> {
        self.count_calls()
            .into_iter()
            .filter(|(_, count)| *count == 1)
            .map(|(name, _)| name)
            .collect()
    }

    pub fn get_file_symbols(&self) -> Vec<FileSymbolInfo> {
        let mut result: Vec<FileSymbolInfo> = Vec::new();
        
        for (uri, pf) in &self.parsed {
            let mut functions: Vec<FunctionSymbolInfo> = Vec::new();
            
            for func in &pf.functions {
                let mut variables: Vec<VariableInfo> = Vec::new();
                let mut seen_vars: HashSet<(String, usize, usize)> = HashSet::new();
                
                for param in &func.parameters {
                    let key = (param.variable_name.clone(), param.line, param.column);
                    if !seen_vars.contains(&key) {
                        variables.push(VariableInfo {
                            name: param.variable_name.clone(),
                            line: param.line,
                            column: param.column,
                            is_definition: true,
                            kind: "parameter".to_string(),
                        });
                        seen_vars.insert(key);
                    }
                }
                
                for occ in &pf.all_occurrences {
                    if occ.variable_id.function_name == func.name {
                        let key = (occ.variable_id.variable_name.clone(), occ.variable_id.line, occ.variable_id.column);
                        if !seen_vars.contains(&key) {
                            let is_param = func.parameters.iter().any(|p| p.variable_name == occ.variable_id.variable_name);
                            variables.push(VariableInfo {
                                name: occ.variable_id.variable_name.clone(),
                                line: occ.variable_id.line,
                                column: occ.variable_id.column,
                                is_definition: occ.is_definition,
                                kind: if is_param { "parameter".to_string() } else { "local".to_string() },
                            });
                            seen_vars.insert(key);
                        }
                    }
                }
                
                variables.sort_by(|a, b| {
                    a.line.cmp(&b.line)
                        .then_with(|| a.column.cmp(&b.column))
                });
                
                functions.push(FunctionSymbolInfo {
                    name: func.name.clone(),
                    parameters: func.parameters.iter().map(|p| p.variable_name.clone()).collect(),
                    variables,
                });
            }
            
            functions.sort_by(|a, b| a.name.cmp(&b.name));
            
            result.push(FileSymbolInfo {
                uri: uri.clone(),
                functions,
            });
        }
        
        result.sort_by(|a, b| a.uri.cmp(&b.uri));
        result
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSymbolInfo {
    pub uri: String,
    pub functions: Vec<FunctionSymbolInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionSymbolInfo {
    pub name: String,
    pub parameters: Vec<String>,
    pub variables: Vec<VariableInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariableInfo {
    pub name: String,
    pub line: usize,
    pub column: usize,
    pub is_definition: bool,
    pub kind: String,
}

struct FuncVisitor {
    file_uri: String,
    function_name: String,
    occurrences: Vec<VariableOccurrence>,
    return_vars: Vec<VariableId>,
    assignments: Vec<(VariableId, VariableId)>,
    calls: Vec<CallInfo>,
}

impl FuncVisitor {
    fn new(file_uri: String, function_name: String) -> Self {
        Self {
            file_uri,
            function_name,
            occurrences: Vec::new(),
            return_vars: Vec::new(),
            assignments: Vec::new(),
            calls: Vec::new(),
        }
    }

    fn make_id(&self, name: &str, line: usize, column: usize) -> VariableId {
        VariableId::new(self.file_uri.clone(), self.function_name.clone(), name.to_string(), line, column)
    }

    fn add_def(&mut self, name: &str, line: usize, column: usize) -> VariableId {
        let id = self.make_id(name, line, column);
        self.occurrences.push(VariableOccurrence { variable_id: id.clone(), is_definition: true });
        id
    }

    fn add_use(&mut self, name: &str, line: usize, column: usize) -> VariableId {
        let id = self.make_id(name, line, column);
        self.occurrences.push(VariableOccurrence { variable_id: id.clone(), is_definition: false });
        id
    }

    fn extract_path_ident(expr: &Expr) -> Option<(&syn::Ident, usize, usize)> {
        if let Expr::Path(p) = expr {
            p.path.segments.last().map(|s| {
                (&s.ident, s.ident.span().start().line, s.ident.span().start().column)
            })
        } else {
            None
        }
    }

    fn collect_used_vars(&mut self, expr: &Expr) {
        match expr {
            Expr::Path(p) => {
                if let Some(seg) = p.path.segments.last() {
                    self.add_use(&seg.ident.to_string(), seg.ident.span().start().line, seg.ident.span().start().column);
                }
            }
            Expr::Binary(b) => {
                self.collect_used_vars(&b.left);
                self.collect_used_vars(&b.right);
            }
            Expr::Unary(u) => self.collect_used_vars(&u.expr),
            Expr::Paren(p) => self.collect_used_vars(&p.expr),
            Expr::Call(c) => {
                for arg in &c.args {
                    self.collect_used_vars(arg);
                }
            }
            Expr::If(i) => self.collect_used_vars(&i.cond),
            Expr::Assign(a) => {
                self.collect_used_vars(&a.left);
                self.collect_used_vars(&a.right);
            }
            _ => {}
        }
    }
    
    fn capture_return_value<'ast>(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::Path(p) => {
                if let Some(seg) = p.path.segments.last() {
                    let id = self.add_use(&seg.ident.to_string(), seg.ident.span().start().line, seg.ident.span().start().column);
                    self.return_vars.push(id);
                }
            }
            Expr::Call(call_expr) => {
                // 捕获函数调用的参数作为使用的变量
                for arg in &call_expr.args {
                    self.collect_used_vars(arg);
                }
                // 对于函数调用作为返回值，我们需要特殊处理
                // 我们需要将这个函数调用的信息记录下来，以便在 rebuild 中处理
                if let Expr::Path(fp) = &*call_expr.func {
                    if let Some(seg) = fp.path.segments.last() {
                        let callee = seg.ident.to_string();
                        let args: Vec<VariableId> = call_expr.args
                            .iter()
                            .filter_map(|a| {
                                if let Expr::Path(p) = a {
                                    p.path.segments.last().map(|s| {
                                        self.add_use(&s.ident.to_string(), s.ident.span().start().line, s.ident.span().start().column)
                                    })
                                } else {
                                    None
                                }
                            })
                            .collect();

                        // 为函数调用创建一个临时的返回值变量
                        let temp_return_id = self.make_id("__return__", 0, 0);
                        self.return_vars.push(temp_return_id.clone());

                        // 将函数调用的信息记录下来，以便在 rebuild 中处理
                        self.calls.push(CallInfo {
                            callee,
                            arguments: args,
                            result_var: Some(temp_return_id),
                        });
                    }
                }
            }
            _ => {
                // 其他类型的表达式，如算术表达式等
                // 我们可以收集其中使用的变量
                self.collect_used_vars(expr);
            }
        }
    }
}

impl<'ast> Visit<'ast> for FuncVisitor {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        syn::visit::visit_block(self, block);
        
        // Capture implicit return value (last expression without semicolon)
        if let Some(last_stmt) = block.stmts.last() {
            if let syn::Stmt::Expr(expr, None) = last_stmt {
                self.capture_return_value(expr);
            }
        }
    }

    fn visit_local(&mut self, local: &'ast Local) {
        if let Some(init) = &local.init {
            if let Pat::Ident(pi) = &local.pat {
                let name = pi.ident.to_string();
                let line = pi.ident.span().start().line;
                let col = pi.ident.span().start().column;
                let target_id = self.add_def(&name, line, col);

                if let Some((ident, _, _)) = Self::extract_path_ident(&init.expr) {
                    let source_name = ident.to_string();
                    let source_id = self.add_use(&source_name, ident.span().start().line, ident.span().start().column);
                    self.assignments.push((target_id, source_id));
                } else if let Expr::Call(call_expr) = &*init.expr {
                    if let Expr::Path(fp) = &*call_expr.func {
                        if let Some(seg) = fp.path.segments.last() {
                            let callee = seg.ident.to_string();
                            let args: Vec<VariableId> = call_expr.args
                                .iter()
                                .filter_map(|a| {
                                    if let Expr::Path(p) = a {
                                        p.path.segments.last().map(|s| {
                                            self.add_use(&s.ident.to_string(), s.ident.span().start().line, s.ident.span().start().column)
                                        })
                                    } else {
                                        None
                                    }
                                })
                                .collect();

                            self.calls.push(CallInfo {
                                callee,
                                arguments: args,
                                result_var: Some(target_id),
                            });
                            // 不再调用 syn::visit::visit_local，避免重复处理
                            return;
                        }
                    }
                } else {
                    self.collect_used_vars(&init.expr);
                }
            }
        }
        syn::visit::visit_local(self, local);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if let Expr::Return(ret) = expr {
            if let Some(ret_val) = &ret.expr {
                self.capture_return_value(ret_val);
            }
        }
        syn::visit::visit_expr(self, expr);
    }
}
