use tree_sitter::{Parser, Node};

use super::{
    BasicBlock, FunctionCfg, Instruction, InstructionKind, Terminator, CfgBuilderContext,
};
use aunic::location::{FileId, FilePosition, TextRange, TextPosition};
use std::collections::HashMap;

pub struct CCfgBuilder {
    c_parser: Parser,
    cpp_parser: Parser,
}

impl CCfgBuilder {
    pub fn new() -> Self {
        let mut c_parser = Parser::new();
        c_parser
            .set_language(&tree_sitter_c::LANGUAGE.into())
            .expect("Error loading C grammar");

        let mut cpp_parser = Parser::new();
        cpp_parser
            .set_language(&tree_sitter_cpp::LANGUAGE.into())
            .expect("Error loading C++ grammar");

        Self { c_parser, cpp_parser }
    }

    pub fn build_cfg_from_c(&mut self, source: &str, file_id: FileId, source_file: Option<&str>) -> Result<Vec<FunctionCfg>, String> {
        let tree = self.c_parser
            .parse(source, None)
            .ok_or_else(|| "Failed to parse C source code".to_string())?;

        let mut ctx = CfgBuilderContext::new();
        let mut results = Vec::new();
        let root = tree.root_node();

        let jni_return_types = build_jni_return_type_map(root, source);
        let mut cursor = root.walk();
        for child in root.children(&mut cursor) {
            if child.kind() == "function_definition" {
                if let Some(cfg) = Self::build_function_cfg(child, source, file_id, &mut ctx, &jni_return_types, source_file) {
                    results.push(cfg);
                }
            }
        }

        Ok(results)
    }

    pub fn build_cfg_from_cpp(&mut self, source: &str, file_id: FileId, source_file: Option<&str>) -> Result<Vec<FunctionCfg>, String> {
        let tree = self.cpp_parser
            .parse(source, None)
            .ok_or_else(|| "Failed to parse C++ source code".to_string())?;

        let mut ctx = CfgBuilderContext::new();
        let mut results = Vec::new();
        let root = tree.root_node();

        let jni_return_types = build_jni_return_type_map(root, source);
        let mut cursor = root.walk();
        for child in root.children(&mut cursor) {
            if child.kind() == "function_definition" {
                if let Some(cfg) = Self::build_function_cfg(child, source, file_id, &mut ctx, &jni_return_types, source_file) {
                    results.push(cfg);
                }
            }
        }

        Ok(results)
    }

    fn build_function_cfg(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        _jni_return_types: &HashMap<usize, String>,
        source_file: Option<&str>,
    ) -> Option<FunctionCfg> {
        let func_name = extract_function_name(node, source)?;
        let func_sig = build_function_signature(node, source, &func_name);

        let body_node = find_compound_statement(node)?;
        let func_location = node_location(node, file_id);

        let entry_bb_id = ctx.next_bb_id(&func_sig, "entry");
        let mut blocks: HashMap<String, BasicBlock> = HashMap::new();

        let mut current_bb = BasicBlock {
            id: entry_bb_id.clone(),
            label: "entry".to_string(),
            parent_function: func_sig.clone(),
            instructions: Vec::new(),
            terminator: Terminator::Unreachable,
        };

        Self::process_statement_list(body_node, source, file_id, ctx, &func_sig, &mut current_bb, &mut blocks);

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Return(None);
        }
        blocks.insert(current_bb.id.clone(), current_bb);

        Some(FunctionCfg {
            function_name: func_name,
            function_signature: func_sig,
            entry_bb: entry_bb_id,
            blocks,
            location: Some(func_location),
            source_file: source_file.map(|s| s.to_string()),
        })
    }

    fn process_statement_list(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
        blocks: &mut HashMap<String, BasicBlock>,
    ) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "{" | "compound_statement" => {
                    Self::process_statement_list(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "declaration" => {
                    let text = node_text(child, source);
                    let instr_id = ctx.next_instr_id(func_sig, "decl");
                    let mut instr = Instruction::new(
                        instr_id,
                        InstructionKind::Assign,
                        text.clone(),
                        Some(node_location(child, file_id)),
                    );
                    if let Some(lv) = Instruction::extract_lhs_var(&text) {
                        instr = instr.with_property("lhs_var", lv);
                    }
                    current_bb.instructions.push(instr);
                }
                "expression_statement" => {
                    Self::process_expression_stmt(child, source, file_id, ctx, func_sig, current_bb);
                }
                "if_statement" => {
                    Self::process_if(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "for_statement" => {
                    Self::process_for(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "while_statement" => {
                    Self::process_while(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "do_statement" => {
                    Self::process_do_while(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "return_statement" => {
                    let text = node_text(child, source);
                    let instr_id = ctx.next_instr_id(func_sig, "ret");
                    let ret_expr = if child.child_count() > 1usize {
                        let mut c = child.walk();
                        child.children(&mut c)
                            .find(|n| n.kind() != "return")
                            .map(|n| node_text(n, source))
                    } else {
                        None
                    };
                    let mut instr = Instruction::new(
                        instr_id,
                        InstructionKind::Return,
                        text,
                        Some(node_location(child, file_id)),
                    );
                    if let Some(ref rv) = ret_expr {
                        instr = instr.with_property("return_value", rv.as_str());
                    }
                    current_bb.instructions.push(instr);
                    current_bb.terminator = Terminator::Return(ret_expr);
                    let bb_id = current_bb.id.clone();
                    blocks.insert(bb_id, std::mem::replace(current_bb, Self::new_bb(ctx, func_sig, "after_return")));
                }
                "break_statement" => {
                    let after_id = ctx.next_bb_id(func_sig, "after_break");
                    current_bb.terminator = Terminator::Jump(after_id.clone());
                    let bb_id = current_bb.id.clone();
                    blocks.insert(bb_id, std::mem::replace(current_bb, Self::new_bb(ctx, func_sig, "after_break")));
                }
                "continue_statement" => {
                    let after_id = ctx.next_bb_id(func_sig, "after_continue");
                    current_bb.terminator = Terminator::Jump(after_id.clone());
                    let bb_id = current_bb.id.clone();
                    blocks.insert(bb_id, std::mem::replace(current_bb, Self::new_bb(ctx, func_sig, "after_continue")));
                }
                _ => {
                    let text = node_text(child, source);
                    if !text.trim().is_empty() {
                        let instr_id = ctx.next_instr_id(func_sig, "other");
                        current_bb.instructions.push(Instruction::new(
                            instr_id,
                            InstructionKind::Other,
                            text,
                            Some(node_location(child, file_id)),
                        ));
                    }
                }
            }
        }
    }

    fn process_expression_stmt(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
    ) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "call_expression" {
                let callee = extract_call_target(child, source);
                let instr_id = ctx.next_instr_id(func_sig, "call");
                current_bb.instructions.push(Instruction::new(
                    instr_id,
                    InstructionKind::Call,
                    callee.clone(),
                    Some(node_location(child, file_id)),
                ).with_property("callee", &callee));
            } else if child.kind() == "assignment_expression" {
                let text = node_text(child, source);
                let instr_id = ctx.next_instr_id(func_sig, "assign");
                let mut instr = Instruction::new(
                    instr_id,
                    InstructionKind::Assign,
                    text.clone(),
                    Some(node_location(child, file_id)),
                );
                if let Some(lv) = Instruction::extract_lhs_var(&text) {
                    instr = instr.with_property("lhs_var", lv);
                }
                current_bb.instructions.push(instr);
            } else if !child.kind().is_empty() && child.kind() != ";" {
                let text = node_text(child, source);
                let instr_id = ctx.next_instr_id(func_sig, "expr");
                current_bb.instructions.push(Instruction::new(
                    instr_id,
                    InstructionKind::Other,
                    text,
                    Some(node_location(child, file_id)),
                ));
            }
        }
    }

    fn process_if(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
        blocks: &mut HashMap<String, BasicBlock>,
    ) {
        let condition_node = node.child_by_field_name("condition")
            .unwrap_or_else(|| {
                let mut c = node.walk();
                node.children(&mut c)
                    .find(|n| n.kind() == "parenthesized_expression")
                    .unwrap_or(node)
            });
        let condition_text = node_text(condition_node, source);

        let cond_instr_id = ctx.next_instr_id(func_sig, "cond");
        current_bb.instructions.push(Instruction::new(
            cond_instr_id,
            InstructionKind::Condition,
            condition_text.clone(),
            Some(node_location(condition_node, file_id)),
        ));

        let true_bb_id = ctx.next_bb_id(func_sig, "if_true");
        let false_bb_id = ctx.next_bb_id(func_sig, "if_false");
        let merge_bb_id = ctx.next_bb_id(func_sig, "if_merge");

        current_bb.terminator = Terminator::Branch {
            condition: condition_text,
            true_bb: true_bb_id.clone(),
            false_bb: false_bb_id.clone(),
        };
        let branch_bb_id = current_bb.id.clone();
        blocks.insert(branch_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "if_true", &true_bb_id)));

        let consequence = node.child_by_field_name("consequence")
            .unwrap_or_else(|| {
                let mut c = node.walk();
                node.children(&mut c)
                    .find(|n| n.kind() == "compound_statement" || n.kind() == "expression_statement")
                    .unwrap_or(node)
            });
        Self::process_statement_list(consequence, source, file_id, ctx, func_sig, current_bb, blocks);

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(merge_bb_id.clone());
        }
        let true_end_id = current_bb.id.clone();
        blocks.insert(true_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "if_false", &false_bb_id)));

        let alternative = node.child_by_field_name("alternative");
        if let Some(alt_node) = alternative {
            if alt_node.kind() == "else" {
                let mut c = alt_node.walk();
                if let Some(inner) = alt_node.children(&mut c).find(|n| {
                    n.kind() == "compound_statement" || n.kind() == "if_statement"
                        || n.kind() == "expression_statement"
                }) {
                    if inner.kind() == "if_statement" {
                        Self::process_if(inner, source, file_id, ctx, func_sig, current_bb, blocks);
                    } else {
                        Self::process_statement_list(inner, source, file_id, ctx, func_sig, current_bb, blocks);
                    }
                }
            } else if alt_node.kind() == "if_statement" {
                Self::process_if(alt_node, source, file_id, ctx, func_sig, current_bb, blocks);
            } else {
                Self::process_statement_list(alt_node, source, file_id, ctx, func_sig, current_bb, blocks);
            }
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(merge_bb_id.clone());
        }
        let false_end_id = current_bb.id.clone();
        blocks.insert(false_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "if_merge", &merge_bb_id)));
    }

    fn process_for(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
        blocks: &mut HashMap<String, BasicBlock>,
    ) {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();

        let initializer = children.iter().find(|n| {
            n.kind() == "declaration" || n.kind() == "expression_statement"
        });
        let condition = children.iter().find(|n| {
            n.kind() == "parenthesized_expression"
        });
        let update = children.iter().rev().find(|n| {
            n.kind() == "expression_statement" && *n != initializer.unwrap_or(&node)
        });
        let body = children.iter().find(|n| {
            n.kind() == "compound_statement" || n.kind() == "expression_statement"
                || n.kind() == "break_statement" || n.kind() == "continue_statement"
        }).copied().unwrap_or(node);

        if let Some(init_node) = initializer {
            let text = node_text(*init_node, source);
            let instr_id = ctx.next_instr_id(func_sig, "for_init");
            let mut instr = Instruction::new(
                instr_id,
                InstructionKind::Assign,
                text.clone(),
                Some(node_location(*init_node, file_id)),
            );
            if let Some(lv) = Instruction::extract_lhs_var(&text) {
                instr = instr.with_property("lhs_var", lv);
            }
            current_bb.instructions.push(instr);
        }

        let header_bb_id = ctx.next_bb_id(func_sig, "for_header");
        let body_bb_id = ctx.next_bb_id(func_sig, "for_body");
        let update_bb_id = ctx.next_bb_id(func_sig, "for_update");
        let exit_bb_id = ctx.next_bb_id(func_sig, "for_exit");

        let cond_text = condition
            .map(|n| node_text(*n, source))
            .unwrap_or_else(|| "true".to_string());

        let cond_instr_id = ctx.next_instr_id(func_sig, "for_cond");
        current_bb.instructions.push(Instruction::new(
            cond_instr_id,
            InstructionKind::Condition,
            cond_text.clone(),
            condition.map(|n| node_location(*n, file_id)),
        ));

        current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "for_header", &header_bb_id)));

        current_bb.instructions.push(Instruction::new(
            ctx.next_instr_id(func_sig, "for_cond"),
            InstructionKind::Condition,
            cond_text.clone(),
            condition.map(|n| node_location(*n, file_id)),
        ));
        current_bb.terminator = Terminator::Branch {
            condition: cond_text,
            true_bb: body_bb_id.clone(),
            false_bb: exit_bb_id.clone(),
        };
        let header_id = current_bb.id.clone();
        blocks.insert(header_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "for_body", &body_bb_id)));

        if body.kind() == "compound_statement" {
            Self::process_statement_list(body, source, file_id, ctx, func_sig, current_bb, blocks);
        } else {
            Self::process_statement_list(body, source, file_id, ctx, func_sig, current_bb, blocks);
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(update_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "for_update", &update_bb_id)));

        if let Some(update_node) = update {
            let text = node_text(*update_node, source);
            let instr_id = ctx.next_instr_id(func_sig, "for_update");
            let mut instr = Instruction::new(
                instr_id,
                InstructionKind::Assign,
                text.clone(),
                Some(node_location(*update_node, file_id)),
            );
            if let Some(lv) = Instruction::extract_lhs_var(&text) {
                instr = instr.with_property("lhs_var", lv);
            }
            current_bb.instructions.push(instr);
        }
        current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        let update_id = current_bb.id.clone();
        blocks.insert(update_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "for_exit", &exit_bb_id)));
    }

    fn process_while(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
        blocks: &mut HashMap<String, BasicBlock>,
    ) {
        let condition = node.child_by_field_name("condition")
            .unwrap_or_else(|| {
                let mut c = node.walk();
                node.children(&mut c)
                    .find(|n| n.kind() == "parenthesized_expression")
                    .unwrap_or(node)
            });
        let body = node.child_by_field_name("body")
            .unwrap_or(node);

        let cond_text = node_text(condition, source);

        let header_bb_id = ctx.next_bb_id(func_sig, "while_header");
        let body_bb_id = ctx.next_bb_id(func_sig, "while_body");
        let exit_bb_id = ctx.next_bb_id(func_sig, "while_exit");

        current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "while_header", &header_bb_id)));

        current_bb.instructions.push(Instruction::new(
            ctx.next_instr_id(func_sig, "while_cond"),
            InstructionKind::Condition,
            cond_text.clone(),
            Some(node_location(condition, file_id)),
        ));
        current_bb.terminator = Terminator::Branch {
            condition: cond_text,
            true_bb: body_bb_id.clone(),
            false_bb: exit_bb_id.clone(),
        };
        let header_id = current_bb.id.clone();
        blocks.insert(header_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "while_body", &body_bb_id)));

        Self::process_statement_list(body, source, file_id, ctx, func_sig, current_bb, blocks);

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "while_exit", &exit_bb_id)));
    }

    fn process_do_while(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
        blocks: &mut HashMap<String, BasicBlock>,
    ) {
        let body = node.child_by_field_name("body")
            .unwrap_or(node);
        let condition = node.child_by_field_name("condition")
            .unwrap_or_else(|| {
                let mut c = node.walk();
                node.children(&mut c)
                    .find(|n| n.kind() == "parenthesized_expression")
                    .unwrap_or(node)
            });
        let cond_text = node_text(condition, source);

        let body_bb_id = ctx.next_bb_id(func_sig, "do_body");
        let cond_bb_id = ctx.next_bb_id(func_sig, "do_cond");
        let exit_bb_id = ctx.next_bb_id(func_sig, "do_exit");

        current_bb.terminator = Terminator::Jump(body_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "do_body", &body_bb_id)));

        Self::process_statement_list(body, source, file_id, ctx, func_sig, current_bb, blocks);

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(cond_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "do_cond", &cond_bb_id)));

        current_bb.instructions.push(Instruction::new(
            ctx.next_instr_id(func_sig, "do_cond"),
            InstructionKind::Condition,
            cond_text.clone(),
            Some(node_location(condition, file_id)),
        ));
        current_bb.terminator = Terminator::Branch {
            condition: cond_text,
            true_bb: body_bb_id.clone(),
            false_bb: exit_bb_id.clone(),
        };
        let cond_id = current_bb.id.clone();
        blocks.insert(cond_id, std::mem::replace(current_bb, Self::new_bb_with_id(ctx, func_sig, "do_exit", &exit_bb_id)));
    }

    fn new_bb(ctx: &mut CfgBuilderContext, func_sig: &str, hint: &str) -> BasicBlock {
        let id = ctx.next_bb_id(func_sig, hint);
        BasicBlock {
            id,
            label: hint.to_string(),
            parent_function: func_sig.to_string(),
            instructions: Vec::new(),
            terminator: Terminator::Unreachable,
        }
    }

    fn new_bb_with_id(_ctx: &mut CfgBuilderContext, func_sig: &str, hint: &str, id: &str) -> BasicBlock {
        BasicBlock {
            id: id.to_string(),
            label: hint.to_string(),
            parent_function: func_sig.to_string(),
            instructions: Vec::new(),
            terminator: Terminator::Unreachable,
        }
    }
}

fn find_compound_statement(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "compound_statement" {
            return Some(child);
        }
    }
    None
}

fn extract_function_name(node: Node, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "function_declarator" => {
                return extract_declarator_name(child, source);
            }
            "pointer_declarator" => {
                let mut pc = child.walk();
                for pchild in child.children(&mut pc) {
                    if pchild.kind() == "function_declarator" {
                        return extract_declarator_name(pchild, source);
                    }
                    if pchild.kind() == "identifier" || pchild.kind() == "field_identifier" {
                        if let Ok(text) = pchild.utf8_text(source.as_bytes()) {
                            return Some(text.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_declarator_name(node: Node, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "identifier" | "field_identifier" => {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return Some(text.to_string());
                }
            }
            "qualified_identifier" => {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return Some(text.to_string());
                }
            }
            "pointer_declarator" => {
                return extract_declarator_name(child, source);
            }
            _ => {}
        }
    }
    None
}

fn build_function_signature(node: Node, source: &str, name: &str) -> String {
    let mut return_type = String::new();
    let mut params = Vec::new();

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "primitive_type" | "type_identifier" | "sized_type_specifier" | "void" => {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return_type = text.to_string();
                }
            }
            "function_declarator" | "pointer_declarator" => {
                params = extract_param_types(child, source);
            }
            _ => {}
        }
    }

    format!("{}({}):{}", name, params.join(","), return_type)
}

fn extract_param_types(node: Node, source: &str) -> Vec<String> {
    let mut params = Vec::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "parameter_list" {
            let mut pc = child.walk();
            for pchild in child.children(&mut pc) {
                if pchild.kind() == "parameter_declaration" {
                    let mut ppc = pchild.walk();
                    for ppchild in pchild.children(&mut ppc) {
                        match ppchild.kind() {
                            "primitive_type" | "type_identifier" | "sized_type_specifier" | "void" => {
                                if let Ok(text) = ppchild.utf8_text(source.as_bytes()) {
                                    params.push(text.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if child.kind() == "pointer_declarator" {
            params = extract_param_types(child, source);
        }
    }
    params
}

fn extract_call_target(node: Node, source: &str) -> String {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "identifier" | "field_identifier" => {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return text.to_string();
                }
            }
            "qualified_identifier" | "field_expression" => {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return text.to_string();
                }
            }
            "pointer_expression" => {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    let cleaned = text.trim_start_matches("(*").trim_end_matches(")");
                    return cleaned.to_string();
                }
            }
            _ => {}
        }
    }
    node_text(node, source)
}

fn node_text(node: Node, source: &str) -> String {
    node.utf8_text(source.as_bytes())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn node_location(node: Node, file_id: FileId) -> FilePosition {
    let start_pos = node.start_position();
    let end_pos = node.end_position();
    FilePosition {
        file_id,
        range: TextRange {
            start: TextPosition::new(
                start_pos.row as u32,
                start_pos.column as u32,
                node.start_byte(),
            ),
            end: TextPosition::new(
                end_pos.row as u32,
                end_pos.column as u32,
                node.end_byte(),
            ),
        },
    }
}

fn build_jni_return_type_map(root: Node, source: &str) -> HashMap<usize, String> {
    let mut jni_return_types = HashMap::new();
    let mut prev_declaration_end: Option<usize> = None;
    let mut prev_declaration_return_type: Option<String> = None;

    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "declaration" {
            let mut type_parts: Vec<String> = Vec::new();
            let mut has_identifier = false;
            let mut identifier_text = String::new();
            let mut decl_cursor = child.walk();
            for decl_child in child.children(&mut decl_cursor) {
                match decl_child.kind() {
                    "type_identifier" | "primitive_type" | "sized_type_specifier" => {
                        if let Ok(text) = decl_child.utf8_text(source.as_bytes()) {
                            type_parts.push(text.to_string());
                        }
                    }
                    "identifier" => {
                        if let Ok(text) = decl_child.utf8_text(source.as_bytes()) {
                            has_identifier = true;
                            identifier_text = text.to_string();
                        }
                    }
                    _ => {}
                }
            }
            if has_identifier {
                prev_declaration_end = Some(child.end_byte());
                prev_declaration_return_type = Some(identifier_text);
            }
        } else if child.kind() == "function_definition" {
            if let (Some(_), Some(return_type)) = (prev_declaration_end, &prev_declaration_return_type) {
                jni_return_types.insert(child.start_byte(), return_type.clone());
            }
            prev_declaration_end = None;
            prev_declaration_return_type = None;
        }
    }

    jni_return_types
}

impl Default for CCfgBuilder {
    fn default() -> Self {
        Self::new()
    }
}
