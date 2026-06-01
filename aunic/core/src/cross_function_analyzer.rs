use std::collections::{HashMap, HashSet};
use syn::{visit::Visit, Expr, Stmt, Local, ExprIf, ExprBinary, BinOp, Pat};
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AliasInfo {
    pub variable: String,
    pub alias_of: String,
    pub function_name: String,
    pub line_number: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionAnalysis {
    pub function_name: String,
    pub variables: HashMap<String, String>,
    pub aliases: Vec<AliasInfo>,
    pub inlined_functions: Vec<String>,
}

pub struct CrossFunctionAnalyzer {
    source: String,
}

impl CrossFunctionAnalyzer {
    pub fn new(source: String) -> Self {
        Self { source }
    }

    pub fn analyze(&self) -> Vec<FunctionAnalysis> {
        let syntax = match syn::parse_file(&self.source) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };

        let mut function_calls: HashMap<String, Vec<(String, usize)>> = HashMap::new();
        let mut function_defs: HashMap<String, (usize, usize)> = HashMap::new();

        for item in &syntax.items {
            if let syn::Item::Fn(func) = item {
                let name = func.sig.ident.to_string();
                let start = func.sig.fn_token.span.start().line;
                let end = self.find_function_end(func);
                function_defs.insert(name.clone(), (start, end));

                let mut visitor = FunctionCallVisitor::new();
                visitor.visit_block(&func.block);
                
                for call_name in visitor.calls {
                    function_calls.entry(call_name)
                        .or_insert_with(Vec::new)
                        .push((name.clone(), start));
                }
            }
        }

        let inline_candidates: HashSet<String> = function_calls
            .iter()
            .filter(|(_, callers)| callers.len() == 1)
            .map(|(name, _)| name.clone())
            .collect();

        let mut analyses = Vec::new();

        for item in &syntax.items {
            if let syn::Item::Fn(func) = item {
                let func_name = func.sig.ident.to_string();
                let mut analyzer = FunctionBodyAnalyzer::new(
                    func_name.clone(),
                    &inline_candidates,
                    &function_defs,
                    &self.source,
                );
                analyzer.visit_block(&func.block);
                
                analyses.push(FunctionAnalysis {
                    function_name: func_name,
                    variables: analyzer.variables,
                    aliases: analyzer.aliases,
                    inlined_functions: analyzer.inlined_functions,
                });
            }
        }

        analyses
    }

    fn find_function_end(&self, func: &syn::ItemFn) -> usize {
        let start_line = func.sig.fn_token.span.start().line;
        let source_lines: Vec<&str> = self.source.lines().collect();
        
        let mut brace_count = 0;
        let mut found_open_brace = false;
        
        for (idx, line) in source_lines.iter().enumerate() {
            let current_line = idx + 1;
            
            if current_line < start_line {
                continue;
            }
            
            for ch in line.chars() {
                if ch == '{' {
                    brace_count += 1;
                    found_open_brace = true;
                } else if ch == '}' {
                    brace_count -= 1;
                    if found_open_brace && brace_count == 0 {
                        return current_line;
                    }
                }
            }
        }
        
        start_line
    }
}

struct FunctionCallVisitor {
    calls: HashSet<String>,
}

impl FunctionCallVisitor {
    fn new() -> Self {
        Self {
            calls: HashSet::new(),
        }
    }
}

impl<'ast> Visit<'ast> for FunctionCallVisitor {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        if let Expr::Call(call_expr) = expr {
            if let Expr::Path(path_expr) = &*call_expr.func {
                if let Some(segment) = path_expr.path.segments.last() {
                    self.calls.insert(segment.ident.to_string());
                }
            }
        }
        syn::visit::visit_expr(self, expr);
    }
}

struct FunctionBodyAnalyzer<'a> {
    function_name: String,
    variables: HashMap<String, String>,
    aliases: Vec<AliasInfo>,
    inline_candidates: &'a HashSet<String>,
    function_defs: &'a HashMap<String, (usize, usize)>,
    source: &'a str,
    inlined_functions: Vec<String>,
    current_line: usize,
}

impl<'a> FunctionBodyAnalyzer<'a> {
    fn new(
        function_name: String,
        inline_candidates: &'a HashSet<String>,
        function_defs: &'a HashMap<String, (usize, usize)>,
        source: &'a str,
    ) -> Self {
        Self {
            function_name,
            variables: HashMap::new(),
            aliases: Vec::new(),
            inline_candidates,
            function_defs,
            source,
            inlined_functions: Vec::new(),
            current_line: 0,
        }
    }

    fn get_line_number(&self, span: &proc_macro2::Span) -> usize {
        span.start().line
    }

    fn analyze_assignment(&mut self, local: &Local) {
        if let Some(init) = &local.init {
            let var_name = match &local.pat {
                Pat::Ident(pat_ident) => pat_ident.ident.to_string(),
                _ => return,
            };

            let line = self.get_line_number(&local.let_token.span);

            if let Expr::Path(path_expr) = &*init.expr {
                if let Some(segment) = path_expr.path.segments.last() {
                    let alias_of = segment.ident.to_string();
                    
                    self.aliases.push(AliasInfo {
                        variable: var_name.clone(),
                        alias_of: alias_of.clone(),
                        function_name: self.function_name.clone(),
                        line_number: line,
                    });
                    
                    self.variables.insert(var_name, alias_of);
                }
            } else if let Expr::Binary(bin_expr) = &*init.expr {
                let result = self.evaluate_binary(bin_expr);
                self.variables.insert(var_name, result);
            } else if let Expr::Call(call_expr) = &*init.expr {
                if let Expr::Path(path_expr) = &*call_expr.func {
                    if let Some(segment) = path_expr.path.segments.last() {
                        let called_func = segment.ident.to_string();
                        
                        if self.inline_candidates.contains(&called_func) {
                            self.inlined_functions.push(called_func.clone());
                            
                            if let Some(&(_start_line, _)) = self.function_defs.get(&called_func) {
                                self.aliases.push(AliasInfo {
                                    variable: var_name.clone(),
                                    alias_of: format!("inlined:{}", called_func),
                                    function_name: self.function_name.clone(),
                                    line_number: line,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn evaluate_binary(&self, bin_expr: &ExprBinary) -> String {
        let left = self.evaluate_expr(&bin_expr.left);
        let right = self.evaluate_expr(&bin_expr.right);
        
        match bin_expr.op {
            BinOp::Add(_) => format!("({} + {})", left, right),
            BinOp::Sub(_) => format!("({} - {})", left, right),
            BinOp::Mul(_) => format!("({} * {})", left, right),
            BinOp::Div(_) => format!("({} / {})", left, right),
            _ => format!("{} ? {}", left, right),
        }
    }

    fn evaluate_expr(&self, expr: &Expr) -> String {
        match expr {
            Expr::Path(path_expr) => {
                if let Some(segment) = path_expr.path.segments.last() {
                    let name = segment.ident.to_string();
                    self.variables.get(&name).cloned().unwrap_or(name)
                } else {
                    "?".to_string()
                }
            }
            Expr::Lit(lit) => {
                format!("{:?}", lit.lit)
            }
            Expr::Binary(bin_expr) => self.evaluate_binary(bin_expr),
            _ => "?".to_string(),
        }
    }

    fn analyze_if(&mut self, if_expr: &ExprIf) {
        for stmt in &if_expr.then_branch.stmts {
            match stmt {
                Stmt::Local(local) => {
                    self.analyze_assignment(local);
                }
                Stmt::Expr(expr, _) => {
                    if let Expr::Assign(assign_expr) = expr {
                        if let Expr::Path(path_expr) = &*assign_expr.left {
                            if let Some(segment) = path_expr.path.segments.last() {
                                let var_name = segment.ident.to_string();
                                let value = self.evaluate_expr(&assign_expr.right);
                                self.variables.insert(var_name, value);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        
        if let Some((_, else_block)) = &if_expr.else_branch {
            match &**else_block {
                Expr::Block(block) => {
                    for stmt in &block.block.stmts {
                        match stmt {
                            Stmt::Local(local) => {
                                self.analyze_assignment(local);
                            }
                            Stmt::Expr(expr, _) => {
                                if let Expr::Assign(assign_expr) = expr {
                                    if let Expr::Path(path_expr) = &*assign_expr.left {
                                        if let Some(segment) = path_expr.path.segments.last() {
                                            let var_name = segment.ident.to_string();
                                            let value = self.evaluate_expr(&assign_expr.right);
                                            self.variables.insert(var_name, value);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Expr::If(else_if) => {
                    self.analyze_if(else_if);
                }
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for FunctionBodyAnalyzer<'ast> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::Local(local) => {
                self.analyze_assignment(local);
            }
            Stmt::Expr(expr, _) => {
                self.visit_expr(expr);
            }
            _ => {}
        }
        syn::visit::visit_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::If(if_expr) => {
                self.analyze_if(if_expr);
            }
            Expr::Assign(assign_expr) => {
                if let Expr::Path(path_expr) = &*assign_expr.left {
                    if let Some(segment) = path_expr.path.segments.last() {
                        let var_name = segment.ident.to_string();
                        let value = self.evaluate_expr(&assign_expr.right);
                        self.variables.insert(var_name, value);
                    }
                }
            }
            _ => {}
        }
        syn::visit::visit_expr(self, expr);
    }
}

pub fn analyze_cross_function(source: &str) -> Vec<FunctionAnalysis> {
    let analyzer = CrossFunctionAnalyzer::new(source.to_string());
    analyzer.analyze()
}
