use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};

use crate::ast::comments::parse_comment_metadata;
use crate::ast::contract::LanguageExtractor;
use crate::domain::code_graph::{FileUnit, ImportEdge, Language, TypeDef, TypeKind};

pub struct TypeScriptExtractor;

impl LanguageExtractor for TypeScriptExtractor {
    fn supports(&self, path: &Path) -> bool {
        matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ts" | "tsx")
        )
    }

    fn extract(&self, rel_path: &str, source: &str) -> Result<FileUnit> {
        let mut parser = Parser::new();
        let language = if rel_path.ends_with(".tsx") {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        } else {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
        };
        parser
            .set_language(&language)
            .context("failed to load tree-sitter-typescript grammar")?;
        let tree = parser
            .parse(source, None)
            .context("tree-sitter failed to parse TypeScript source")?;

        let bytes = source.as_bytes();
        let mut unit = FileUnit {
            rel_path: rel_path.to_string(),
            language: Language::TypeScript,
            module_path: Some(
                rel_path
                    .trim_end_matches(".tsx")
                    .trim_end_matches(".ts")
                    .to_string(),
            ),
            line_count: source.lines().count(),
            imports: Vec::new(),
            types: Vec::new(),
            top_level_functions: Vec::new(),
            top_level_fn_param_types: Vec::new(),
            imported_aliases: BTreeSet::new(),
            inline_suppressions: Vec::new(),
            arconis_backlinks: Vec::new(),
            type_checks: Vec::new(),
            discriminator_branches: Vec::new(),
            tag_switches: Vec::new(),
            registry_lookups: Vec::new(),
            call_sites: Vec::new(),
            attribute_chains: Vec::new(),
            catalogue_instantiations: Vec::new(),
            stated_records: Vec::new(),
            identifiers: BTreeSet::new(),
        };

        walk_ts_nodes(tree.root_node(), bytes, &mut unit);
        Ok(unit)
    }
}

fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

fn line_of(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

fn walk_ts_nodes(node: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    match node.kind() {
        "comment" => {
            parse_comment_metadata(
                node_text(node, bytes),
                line_of(node),
                &mut unit.inline_suppressions,
                &mut unit.arconis_backlinks,
            );
            return;
        }
        "import_statement" => extract_ts_import(node, bytes, &mut unit.imports),
        "class_declaration" | "interface_declaration" | "enum_declaration" => {
            extract_ts_type(node, bytes, &mut unit.types);
        }
        "function_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                unit.top_level_functions
                    .push(node_text(name_node, bytes).to_string());
            }
        }
        "identifier" | "type_identifier" | "property_identifier" => {
            let txt = node_text(node, bytes);
            if !txt.is_empty() {
                unit.identifiers.insert(txt.to_string());
            }
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.is_named() || child.kind() == "comment" {
            walk_ts_nodes(child, bytes, unit);
        }
    }
}

fn extract_ts_import(node: Node<'_>, bytes: &[u8], imports: &mut Vec<ImportEdge>) {
    let full = node_text(node, bytes);
    let is_type_only = full.starts_with("import type ");
    if let Some(src) = node.child_by_field_name("source") {
        let raw = node_text(src, bytes)
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        imports.push(ImportEdge {
            raw_target: raw.clone(),
            resolved_module: raw,
            imported_names: Vec::new(),
            line: line_of(node),
            is_type_only,
        });
    }
}

fn extract_ts_type(node: Node<'_>, bytes: &[u8], types: &mut Vec<TypeDef>) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let kind = match node.kind() {
        "interface_declaration" => TypeKind::Protocol,
        "enum_declaration" => TypeKind::Enum,
        _ => TypeKind::Class,
    };
    types.push(TypeDef {
        name: node_text(name_node, bytes).to_string(),
        kind,
        line: line_of(node),
        bases: Vec::new(),
        decorators: Vec::new(),
        is_explicit_frozen: kind != TypeKind::Class,
        is_dataclass: false,
        is_abstract: kind == TypeKind::Protocol,
        declared_fields: Vec::new(),
        mutable_default_fields: Vec::new(),
        methods: Vec::new(),
    });
}
