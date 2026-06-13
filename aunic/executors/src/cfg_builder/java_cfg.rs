use tree_sitter::{Parser, Node};

use super::{
    BasicBlock, FunctionCfg, Instruction, InstructionKind, Terminator, CfgBuilderContext,
};
use aunic::location::{FileId, FilePosition, TextRange, TextPosition};
use std::collections::HashMap;

pub struct JavaCfgBuilder {
    parser: Parser,
}

impl JavaCfgBuilder {
    pub fn new() -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_java_orchard::LANGUAGE.into())
            .expect("Error loading Java grammar");
        Self { parser }
    }

    pub fn build_cfg(&mut self, source: &str, file_id: FileId, source_file: Option<&str>) -> Result<Vec<FunctionCfg>, String> {
        let tree = self.parser
            .parse(source, None)
            .ok_or_else(|| "Failed to parse Java source code".to_string())?;

        let mut ctx = CfgBuilderContext::new();
        let mut results = Vec::new();
        let root = tree.root_node();

        Self::collect_method_cfgs(root, source, file_id, &mut ctx, &mut results, source_file);

        Ok(results)
    }

    fn collect_method_cfgs(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        results: &mut Vec<FunctionCfg>,
        source_file: Option<&str>,
    ) {
        if node.kind() == "method_declaration" {
            if let Some(cfg) = Self::build_method_cfg(node, source, file_id, ctx, source_file) {
                results.push(cfg);
            }
            return;
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            Self::collect_method_cfgs(child, source, file_id, ctx, results, source_file);
        }
    }

    fn build_method_cfg(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        source_file: Option<&str>,
    ) -> Option<FunctionCfg> {
        let method_name = Self::extract_method_name(node, source)?;
        let method_sig = Self::build_method_signature(node, source, &method_name);

        let body_node = {
            let mut c = node.walk();
            node.children(&mut c).find(|n| n.kind() == "block" || n.kind() == "constructor_body")
        }?;

        let func_location = node_location(node, file_id);

        let entry_bb_id = ctx.next_bb_id(&method_sig, "entry");
        let mut blocks: HashMap<String, BasicBlock> = HashMap::new();

        let mut current_bb = BasicBlock {
            id: entry_bb_id.clone(),
            label: "entry".to_string(),
            parent_function: method_sig.clone(),
            instructions: Vec::new(),
            terminator: Terminator::Unreachable,
        };

        Self::process_block(body_node, source, file_id, ctx, &method_sig, &mut current_bb, &mut blocks);

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Return(None);
        }
        blocks.insert(current_bb.id.clone(), current_bb);

        Some(FunctionCfg {
            function_name: method_name,
            function_signature: method_sig,
            entry_bb: entry_bb_id,
            blocks,
            location: Some(func_location),
            source_file: source_file.map(|s| s.to_string()),
        })
    }

    fn extract_method_name(node: Node, source: &str) -> Option<String> {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "identifier" {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return Some(text.to_string());
                }
            }
        }
        None
    }

    fn build_method_signature(node: Node, source: &str, name: &str) -> String {
        let mut return_type = String::new();
        let mut params = Vec::new();

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "type" | "void_type" | "integral_type" | "floating_point_type" | "boolean_type" => {
                    if let Ok(text) = child.utf8_text(source.as_bytes()) {
                        return_type = text.to_string();
                    }
                }
                "formal_parameters" => {
                    params = Self::extract_param_types(child, source);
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
            if child.kind() == "formal_parameter" {
                let mut pc = child.walk();
                for pchild in child.children(&mut pc) {
                    match pchild.kind() {
                        "type" | "type_identifier" | "integral_type" | "floating_point_type" | "boolean_type" => {
                            if let Ok(text) = pchild.utf8_text(source.as_bytes()) {
                                params.push(text.to_string());
                                break;
                            }
                        }
                        "array_type" => {
                            if let Ok(text) = pchild.utf8_text(source.as_bytes()) {
                                params.push(text.to_string());
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        params
    }

    fn process_block(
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
                "{" => {}
                "local_variable_declaration" => {
                    Self::extract_nested_calls(child, source, file_id, ctx, func_sig, &mut current_bb.instructions);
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
                "enhanced_for_statement" => {
                    Self::process_enhanced_for(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "return_statement" => {
                    Self::extract_nested_calls(child, source, file_id, ctx, func_sig, &mut current_bb.instructions);
                    let text = node_text(child, source);
                    let instr_id = ctx.next_instr_id(func_sig, "ret");
                    let ret_expr = {
                        let mut c = child.walk();
                        child.children(&mut c)
                            .find(|n| n.kind() != "return")
                            .map(|n| node_text(n, source))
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
                "throw_statement" => {
                    Self::extract_nested_calls(child, source, file_id, ctx, func_sig, &mut current_bb.instructions);
                    let text = node_text(child, source);
                    let instr_id = ctx.next_instr_id(func_sig, "throw");
                    current_bb.instructions.push(Instruction::new(
                        instr_id,
                        InstructionKind::Other,
                        text,
                        Some(node_location(child, file_id)),
                    ));
                    let exception_type = {
                        let mut c = child.walk();
                        child.children(&mut c)
                            .find(|n| n.kind() == "object_creation_expression" || n.kind() == "identifier" || n.kind() == "field_access" || n.kind() == "method_invocation")
                            .map(|n| node_text(n, source))
                            .unwrap_or_else(|| "Unknown".to_string())
                    };
                    current_bb.terminator = Terminator::Throw { exception_type };
                    let bb_id = current_bb.id.clone();
                    blocks.insert(bb_id, std::mem::replace(current_bb, Self::new_bb(ctx, func_sig, "after_throw")));
                }
                "block" => {
                    Self::process_block(child, source, file_id, ctx, func_sig, current_bb, blocks);
                }
                "break_statement" => {
                    let after_id = ctx.next_bb_id(func_sig, "after_break");
                    current_bb.terminator = Terminator::Jump(after_id);
                    let bb_id = current_bb.id.clone();
                    blocks.insert(bb_id, std::mem::replace(current_bb, Self::new_bb(ctx, func_sig, "after_break")));
                }
                "continue_statement" => {
                    let after_id = ctx.next_bb_id(func_sig, "after_continue");
                    current_bb.terminator = Terminator::Jump(after_id);
                    let bb_id = current_bb.id.clone();
                    blocks.insert(bb_id, std::mem::replace(current_bb, Self::new_bb(ctx, func_sig, "after_continue")));
                }
                _ => {
                    Self::extract_nested_calls(child, source, file_id, ctx, func_sig, &mut current_bb.instructions);
                    let text = node_text(child, source);
                    if !text.trim().is_empty() && text.trim() != "}" {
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
            if child.kind() == "method_invocation" {
                let target = Self::extract_java_call_target(child, source);
                let instr_id = ctx.next_instr_id(func_sig, "call");
                current_bb.instructions.push(Instruction::new(
                    instr_id,
                    InstructionKind::Call,
                    target.clone(),
                    Some(node_location(child, file_id)),
                ).with_property("callee", &target));
            } else if child.kind() == "assignment_expression" {
                Self::extract_nested_calls(child, source, file_id, ctx, func_sig, &mut current_bb.instructions);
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
            } else if child.kind() == "update_expression" {
                let text = node_text(child, source);
                let instr_id = ctx.next_instr_id(func_sig, "update");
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
                Self::extract_nested_calls(child, source, file_id, ctx, func_sig, &mut current_bb.instructions);
                let text = node_text(child, source);
                if !text.trim().is_empty() {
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
    }

    fn extract_java_call_target(node: Node, source: &str) -> String {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();

        let mut last_identifier = None;
        for child in &children {
            if child.kind() == "identifier" {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    last_identifier = Some(text.to_string());
                }
            }
        }

        if let Some(name) = last_identifier {
            return name;
        }

        for child in &children {
            if child.kind() == "field_access" {
                if let Ok(text) = child.utf8_text(source.as_bytes()) {
                    return text.to_string();
                }
            }
        }

        node_text(node, source)
    }

    fn extract_nested_calls(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        instructions: &mut Vec<Instruction>,
    ) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "method_invocation" {
                let target = Self::extract_java_call_target(child, source);
                let instr_id = ctx.next_instr_id(func_sig, "call");
                instructions.push(Instruction::new(
                    instr_id,
                    InstructionKind::Call,
                    target.clone(),
                    Some(node_location(child, file_id)),
                ).with_property("callee", &target));
            } else {
                Self::extract_nested_calls(child, source, file_id, ctx, func_sig, instructions);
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
        let condition = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "parenthesized_expression")
        };
        let condition_text = condition
            .map(|n| node_text(n, source))
            .unwrap_or_else(|| "true".to_string());

        let cond_instr_id = ctx.next_instr_id(func_sig, "cond");
        current_bb.instructions.push(Instruction::new(
            cond_instr_id,
            InstructionKind::Condition,
            condition_text.clone(),
            condition.map(|n| node_location(n, file_id)),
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
        blocks.insert(branch_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "if_true", &true_bb_id)));

        let then_block = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "block" || n.kind() == "expression_statement" || n.kind() == "if_statement")
        };

        if let Some(then_node) = then_block {
            if then_node.kind() == "block" {
                Self::process_block(then_node, source, file_id, ctx, func_sig, current_bb, blocks);
            } else if then_node.kind() == "if_statement" {
                Self::process_if(then_node, source, file_id, ctx, func_sig, current_bb, blocks);
            } else {
                Self::process_expression_stmt(then_node, source, file_id, ctx, func_sig, current_bb);
            }
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(merge_bb_id.clone());
        }
        let true_end_id = current_bb.id.clone();
        blocks.insert(true_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "if_false", &false_bb_id)));

        let else_block = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "else" || n.kind() == "block")
                .and_then(|else_node| {
                    if else_node.kind() == "else" {
                        let mut ec = else_node.walk();
                        else_node.children(&mut ec)
                            .find(|n| n.kind() == "block" || n.kind() == "if_statement")
                    } else {
                        None
                    }
                })
        };

        let has_else = {
            let mut c = node.walk();
            node.children(&mut c).any(|n| n.kind() == "else")
        };

        if let Some(else_node) = else_block {
            if else_node.kind() == "if_statement" {
                Self::process_if(else_node, source, file_id, ctx, func_sig, current_bb, blocks);
            } else {
                Self::process_block(else_node, source, file_id, ctx, func_sig, current_bb, blocks);
            }
        } else if has_else {
            let mut c = node.walk();
            if let Some(else_kw) = node.children(&mut c).find(|n| n.kind() == "else") {
                let mut ec = else_kw.walk();
                for echild in else_kw.children(&mut ec) {
                    if echild.kind() == "if_statement" {
                        Self::process_if(echild, source, file_id, ctx, func_sig, current_bb, blocks);
                    } else if echild.kind() == "block" {
                        Self::process_block(echild, source, file_id, ctx, func_sig, current_bb, blocks);
                    }
                }
            }
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(merge_bb_id.clone());
        }
        let false_end_id = current_bb.id.clone();
        blocks.insert(false_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "if_merge", &merge_bb_id)));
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
            n.kind() == "local_variable_declaration" || n.kind() == "expression_statement"
        });
        let condition = children.iter().find(|n| {
            n.kind() == "parenthesized_expression"
        });
        let body = children.iter().find(|n| {
            n.kind() == "block" || n.kind() == "expression_statement"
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
        let exit_bb_id = ctx.next_bb_id(func_sig, "for_exit");

        let cond_text = condition
            .map(|n| node_text(*n, source))
            .unwrap_or_else(|| "true".to_string());

        current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "for_header", &header_bb_id)));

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
        blocks.insert(header_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "for_body", &body_bb_id)));

        Self::process_block(body, source, file_id, ctx, func_sig, current_bb, blocks);

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "for_exit", &exit_bb_id)));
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
        let condition = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "parenthesized_expression")
        };
        let body = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "block" || n.kind() == "expression_statement")
        };

        let cond_text = condition
            .map(|n| node_text(n, source))
            .unwrap_or_else(|| "true".to_string());

        let header_bb_id = ctx.next_bb_id(func_sig, "while_header");
        let body_bb_id = ctx.next_bb_id(func_sig, "while_body");
        let exit_bb_id = ctx.next_bb_id(func_sig, "while_exit");

        current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "while_header", &header_bb_id)));

        current_bb.instructions.push(Instruction::new(
            ctx.next_instr_id(func_sig, "while_cond"),
            InstructionKind::Condition,
            cond_text.clone(),
            condition.map(|n| node_location(n, file_id)),
        ));
        current_bb.terminator = Terminator::Branch {
            condition: cond_text,
            true_bb: body_bb_id.clone(),
            false_bb: exit_bb_id.clone(),
        };
        let header_id = current_bb.id.clone();
        blocks.insert(header_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "while_body", &body_bb_id)));

        if let Some(body_node) = body {
            Self::process_block(body_node, source, file_id, ctx, func_sig, current_bb, blocks);
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "while_exit", &exit_bb_id)));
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
        let body = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "block" || n.kind() == "expression_statement")
        };
        let condition = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "parenthesized_expression")
        };
        let cond_text = condition
            .map(|n| node_text(n, source))
            .unwrap_or_else(|| "true".to_string());

        let body_bb_id = ctx.next_bb_id(func_sig, "do_body");
        let cond_bb_id = ctx.next_bb_id(func_sig, "do_cond");
        let exit_bb_id = ctx.next_bb_id(func_sig, "do_exit");

        current_bb.terminator = Terminator::Jump(body_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "do_body", &body_bb_id)));

        if let Some(body_node) = body {
            Self::process_block(body_node, source, file_id, ctx, func_sig, current_bb, blocks);
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(cond_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "do_cond", &cond_bb_id)));

        current_bb.instructions.push(Instruction::new(
            ctx.next_instr_id(func_sig, "do_cond"),
            InstructionKind::Condition,
            cond_text.clone(),
            condition.map(|n| node_location(n, file_id)),
        ));
        current_bb.terminator = Terminator::Branch {
            condition: cond_text,
            true_bb: body_bb_id.clone(),
            false_bb: exit_bb_id.clone(),
        };
        let cond_id = current_bb.id.clone();
        blocks.insert(cond_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "do_exit", &exit_bb_id)));
    }

    fn process_enhanced_for(
        node: Node,
        source: &str,
        file_id: FileId,
        ctx: &mut CfgBuilderContext,
        func_sig: &str,
        current_bb: &mut BasicBlock,
        blocks: &mut HashMap<String, BasicBlock>,
    ) {
        let text = node_text(node, source);
        let full_text = format!("/* enhanced for */ {}", text);
        let instr_id = ctx.next_instr_id(func_sig, "foreach_init");
        let mut instr = Instruction::new(
            instr_id,
            InstructionKind::Assign,
            full_text,
            Some(node_location(node, file_id)),
        );
        if let Some(lv) = Instruction::extract_lhs_var(&text) {
            instr = instr.with_property("lhs_var", lv);
        }
        current_bb.instructions.push(instr);

        let header_bb_id = ctx.next_bb_id(func_sig, "foreach_header");
        let body_bb_id = ctx.next_bb_id(func_sig, "foreach_body");
        let exit_bb_id = ctx.next_bb_id(func_sig, "foreach_exit");

        current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        let pre_bb_id = current_bb.id.clone();
        blocks.insert(pre_bb_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "foreach_header", &header_bb_id)));

        current_bb.instructions.push(Instruction::new(
            ctx.next_instr_id(func_sig, "foreach_cond"),
            InstructionKind::Condition,
            "hasNext()".to_string(),
            Some(node_location(node, file_id)),
        ));
        current_bb.terminator = Terminator::Branch {
            condition: "hasNext()".to_string(),
            true_bb: body_bb_id.clone(),
            false_bb: exit_bb_id.clone(),
        };
        let header_id = current_bb.id.clone();
        blocks.insert(header_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "foreach_body", &body_bb_id)));

        let body = {
            let mut c = node.walk();
            node.children(&mut c)
                .find(|n| n.kind() == "block" || n.kind() == "expression_statement")
        };
        if let Some(body_node) = body {
            Self::process_block(body_node, source, file_id, ctx, func_sig, current_bb, blocks);
        }

        if matches!(current_bb.terminator, Terminator::Unreachable) {
            current_bb.terminator = Terminator::Jump(header_bb_id.clone());
        }
        let body_end_id = current_bb.id.clone();
        blocks.insert(body_end_id, std::mem::replace(current_bb, Self::new_bb_with_id(func_sig, "foreach_exit", &exit_bb_id)));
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

    fn new_bb_with_id(func_sig: &str, hint: &str, id: &str) -> BasicBlock {
        BasicBlock {
            id: id.to_string(),
            label: hint.to_string(),
            parent_function: func_sig.to_string(),
            instructions: Vec::new(),
            terminator: Terminator::Unreachable,
        }
    }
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

impl Default for JavaCfgBuilder {
    fn default() -> Self {
        Self::new()
    }
}
