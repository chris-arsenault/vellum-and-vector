use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};

use crate::ast::comments::parse_comment_metadata;
use crate::ast::contract::LanguageExtractor;
use crate::domain::code_graph::{
    CallOrAttrSite, FileUnit, ImportEdge, Language, MethodDef, SuppressionComment, TypeDef,
    TypeKind, strip_generics,
};

pub struct RustExtractor;

impl LanguageExtractor for RustExtractor {
    fn supports(&self, path: &Path) -> bool {
        path.extension().and_then(|e| e.to_str()) == Some("rs")
    }

    fn extract(&self, rel_path: &str, source: &str) -> Result<FileUnit> {
        let mut parser = Parser::new();
        let language = tree_sitter_rust::LANGUAGE.into();
        parser
            .set_language(&language)
            .context("failed to load tree-sitter-rust grammar")?;
        let tree = parser
            .parse(source, None)
            .context("tree-sitter failed to parse Rust source")?;

        let bytes = source.as_bytes();
        let mut unit = FileUnit {
            rel_path: rel_path.to_string(),
            language: Language::Rust,
            module_path: Some(derive_rust_module(rel_path)),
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

        let root = tree.root_node();
        extract_rust_items(root, bytes, &mut unit);
        walk_rust_nodes(root, bytes, &mut unit);
        Ok(unit)
    }
}

fn derive_rust_module(rel_path: &str) -> String {
    let after_src = rel_path
        .rsplit_once("/src/")
        .map(|(_, rest)| rest)
        .or_else(|| rel_path.strip_prefix("src/"))
        .unwrap_or(rel_path);
    let without_ext = after_src.strip_suffix(".rs").unwrap_or(after_src);
    if matches!(without_ext, "lib" | "main" | "mod") {
        return "crate".to_string();
    }
    let clean = without_ext
        .strip_suffix("/mod")
        .or_else(|| without_ext.strip_suffix("/lib"))
        .unwrap_or(without_ext);
    format!("crate::{}", clean.replace('/', "::"))
}

fn parse_rust_use_targets(raw: &str) -> Vec<(String, Vec<String>)> {
    if let Some((prefix, rest)) = raw.split_once("::{") {
        let inner = rest.trim_end_matches('}');
        let names: Vec<String> = inner
            .split(',')
            .map(|s| s.split(" as ").next().unwrap_or(s).trim().to_string())
            .filter(|s| !s.is_empty() && s != "self")
            .collect();
        vec![(prefix.trim().to_string(), names)]
    } else if let Some((parent, item)) = raw.rsplit_once("::") {
        let clean_item = item.split(" as ").next().unwrap_or(item).trim();
        if clean_item == "*" {
            vec![(parent.trim().to_string(), Vec::new())]
        } else {
            vec![
                (raw.trim().to_string(), Vec::new()),
                (parent.trim().to_string(), vec![clean_item.to_string()]),
            ]
        }
    } else {
        vec![(raw.trim().to_string(), Vec::new())]
    }
}

fn node_text<'a>(node: Node<'_>, bytes: &'a [u8]) -> &'a str {
    node.utf8_text(bytes).unwrap_or("")
}

fn line_of(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

fn extract_rust_items(parent: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    let mut cursor = parent.walk();
    for child in parent.named_children(&mut cursor) {
        match child.kind() {
            "use_declaration" => extract_rust_use(child, bytes, &mut unit.imports),
            "struct_item" => extract_rust_struct(child, bytes, &mut unit.types),
            "enum_item" => extract_rust_enum(child, bytes, &mut unit.types),
            "trait_item" => extract_rust_trait(child, bytes, &mut unit.types),
            "impl_item" => attach_rust_impl(child, bytes, &mut unit.types),
            "function_item" => {
                if let Some(name_node) = child.child_by_field_name("name") {
                    unit.top_level_functions
                        .push(node_text(name_node, bytes).to_string());
                }
            }
            "attribute_item" | "inner_attribute_item" => {
                let txt = node_text(child, bytes).trim();
                if txt.contains("allow(") && txt.contains("clippy::") {
                    unit.inline_suppressions.push(SuppressionComment {
                        directive: txt.to_string(),
                        line: line_of(child),
                    });
                }
            }
            _ => {}
        }
    }
}

fn extract_rust_use(child: Node<'_>, bytes: &[u8], imports: &mut Vec<ImportEdge>) {
    let Some(arg) = child.child_by_field_name("argument") else {
        return;
    };
    let raw = node_text(arg, bytes).trim();
    for (resolved_module, imported_names) in parse_rust_use_targets(raw) {
        imports.push(ImportEdge {
            raw_target: raw.to_string(),
            resolved_module,
            imported_names,
            line: line_of(child),
            is_type_only: false,
        });
    }
}

fn extract_rust_struct(child: Node<'_>, bytes: &[u8], types: &mut Vec<TypeDef>) {
    let Some(name_node) = child.child_by_field_name("name") else {
        return;
    };
    let mut fields = Vec::new();
    if let Some(body) = child.child_by_field_name("body") {
        let mut fc = body.walk();
        for f in body.named_children(&mut fc) {
            if f.kind() == "field_declaration"
                && let Some(fname) = f.child_by_field_name("name")
            {
                fields.push(node_text(fname, bytes).to_string());
            }
        }
    }
    types.push(TypeDef {
        name: node_text(name_node, bytes).to_string(),
        kind: TypeKind::Struct,
        line: line_of(child),
        bases: Vec::new(),
        decorators: Vec::new(),
        is_explicit_frozen: true,
        is_dataclass: false,
        is_abstract: false,
        declared_fields: fields,
        mutable_default_fields: Vec::new(),
        methods: Vec::new(),
    });
}

fn extract_rust_enum(child: Node<'_>, bytes: &[u8], types: &mut Vec<TypeDef>) {
    let Some(name_node) = child.child_by_field_name("name") else {
        return;
    };
    types.push(TypeDef {
        name: node_text(name_node, bytes).to_string(),
        kind: TypeKind::Enum,
        line: line_of(child),
        bases: Vec::new(),
        decorators: Vec::new(),
        is_explicit_frozen: true,
        is_dataclass: false,
        is_abstract: false,
        declared_fields: Vec::new(),
        mutable_default_fields: Vec::new(),
        methods: Vec::new(),
    });
}

fn extract_rust_trait(child: Node<'_>, bytes: &[u8], types: &mut Vec<TypeDef>) {
    let Some(name_node) = child.child_by_field_name("name") else {
        return;
    };
    let mut methods = Vec::new();
    if let Some(body) = child.child_by_field_name("body") {
        let mut tc = body.walk();
        for item in body.named_children(&mut tc) {
            if matches!(item.kind(), "function_signature_item" | "function_item")
                && let Some(m) = extract_rust_fn_method(item, bytes)
            {
                methods.push(m);
            }
        }
    }
    types.push(TypeDef {
        name: node_text(name_node, bytes).to_string(),
        kind: TypeKind::Trait,
        line: line_of(child),
        bases: Vec::new(),
        decorators: Vec::new(),
        is_explicit_frozen: true,
        is_dataclass: false,
        is_abstract: true,
        declared_fields: Vec::new(),
        mutable_default_fields: Vec::new(),
        methods,
    });
}

fn attach_rust_impl(impl_node: Node<'_>, bytes: &[u8], types: &mut [TypeDef]) {
    let Some(type_node) = impl_node.child_by_field_name("type") else {
        return;
    };
    let target_name = strip_generics(node_text(type_node, bytes)).to_string();
    let trait_name = impl_node
        .child_by_field_name("trait")
        .map(|t| strip_generics(node_text(t, bytes)).to_string());

    if let Some(body) = impl_node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for item in body.named_children(&mut cursor) {
            if item.kind() == "function_item"
                && let Some(mut m) = extract_rust_fn_method(item, bytes)
                && let Some(ty) = types.iter_mut().find(|t| t.name == target_name)
            {
                if let Some(tr) = &trait_name
                    && !ty.bases.contains(tr)
                {
                    ty.bases.push(tr.clone());
                }
                if trait_name.is_some() {
                    m.has_override_marker = true;
                }
                ty.methods.push(m);
            }
        }
    }
}

fn extract_rust_fn_method(node: Node<'_>, bytes: &[u8]) -> Option<MethodDef> {
    let name = node_text(node.child_by_field_name("name")?, bytes).to_string();
    let mut has_self = false;
    let mut required_arity = 0usize;
    if let Some(params) = node.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for p in params.named_children(&mut cursor) {
            if p.kind() == "self_parameter" {
                has_self = true;
            } else if p.kind() == "parameter" {
                required_arity += 1;
            }
        }
    }
    Some(MethodDef {
        name,
        line: line_of(node),
        required_arity,
        has_varargs: false,
        has_override_marker: false,
        is_staticmethod_or_classmethod: !has_self,
        is_property: false,
        is_abstract_or_not_implemented: node.kind() == "function_signature_item",
        is_empty_stub: false,
        read_self_members: BTreeSet::new(),
        mutated_self_fields: BTreeSet::new(),
        called_self_methods: BTreeSet::new(),
    })
}

fn walk_rust_nodes(node: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    match node.kind() {
        "line_comment" | "block_comment" => {
            parse_comment_metadata(
                node_text(node, bytes),
                line_of(node),
                &mut unit.inline_suppressions,
                &mut unit.arconis_backlinks,
            );
            return;
        }
        "identifier" | "type_identifier" | "field_identifier" => {
            let txt = node_text(node, bytes);
            if !txt.is_empty() {
                unit.identifiers.insert(txt.to_string());
            }
        }
        "call_expression" => {
            if let Some(func) = node.child_by_field_name("function") {
                let raw = node_text(func, bytes);
                let txt = strip_generics(raw);
                if !txt.is_empty() {
                    unit.call_sites.push(CallOrAttrSite {
                        name: txt.to_string(),
                        is_attribute: raw.contains('.') || raw.contains("::"),
                        line: line_of(node),
                    });
                }
            }
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.is_named() || matches!(child.kind(), "line_comment" | "block_comment") {
            walk_rust_nodes(child, bytes, unit);
        }
    }
}
