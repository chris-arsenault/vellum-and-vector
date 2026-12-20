use tree_sitter::Node;

use crate::domain::code_graph::{FileUnit, StatedRecord};

/// Syntax that computes a value. A record holding any of it is more than stated data.
const LOGIC: [&str; 9] = [
    "lambda",
    "conditional_expression",
    "binary_operator",
    "boolean_operator",
    "comparison_operator",
    "list_comprehension",
    "set_comprehension",
    "dictionary_comprehension",
    "generator_expression",
];

/// Records a constructor call which spreads stated values over several lines.
pub fn collect_stated_record(call: Node<'_>, bytes: &[u8], unit: &mut FileUnit) {
    let (start, end) = (call.start_position().row, call.end_position().row);
    if start == end || computes(call) {
        return;
    }
    let callee = call
        .child_by_field_name("function")
        .and_then(|f| f.utf8_text(bytes).ok());
    if let Some(builds) = callee {
        unit.stated_records.push(StatedRecord {
            builds: builds.to_string(),
            lines: (start + 1, end + 1),
        });
    }
}

fn computes(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    LOGIC.contains(&node.kind()) || node.children(&mut cursor).any(computes)
}
