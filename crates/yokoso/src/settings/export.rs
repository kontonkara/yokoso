//! What was changed here, to take into the config Nix writes: as TOML for
//! the file it is made from, or as Nix for `programs.yokoso.settings`.

/// `table` as TOML, as the config file has it.
pub fn toml(table: &toml::Table) -> String {
    toml::to_string(table).unwrap_or_default()
}

/// `table` as a Nix attribute set.
pub fn nix(table: &toml::Table) -> String {
    let mut out = String::new();
    attrs(table, 0, &mut out);
    out.push('\n');
    out
}

fn attrs(table: &toml::Table, depth: usize, out: &mut String) {
    if table.is_empty() {
        out.push_str("{ }");
        return;
    }
    out.push_str("{\n");
    for (key, value) in table {
        indent(depth + 1, out);
        out.push_str(&name(key));
        out.push_str(" = ");
        val(value, depth + 1, out);
        out.push_str(";\n");
    }
    indent(depth, out);
    out.push('}');
}

fn val(value: &toml::Value, depth: usize, out: &mut String) {
    match value {
        toml::Value::String(text) => out.push_str(&string(text)),
        toml::Value::Integer(number) => out.push_str(&number.to_string()),
        toml::Value::Float(number) => {
            // Nix reads 2 as a whole number: a float keeps its point.
            let text = number.to_string();
            out.push_str(&text);
            if !text.contains(['.', 'e', 'E']) {
                out.push_str(".0");
            }
        }
        toml::Value::Boolean(on) => out.push_str(if *on { "true" } else { "false" }),
        toml::Value::Datetime(when) => out.push_str(&string(&when.to_string())),
        toml::Value::Array(items) if items.iter().all(|item| !item.is_table()) => {
            out.push('[');
            for item in items {
                out.push(' ');
                val(item, depth, out);
            }
            out.push_str(if items.is_empty() { "]" } else { " ]" });
        }
        toml::Value::Array(items) => {
            out.push_str("[\n");
            for item in items {
                indent(depth + 1, out);
                val(item, depth + 1, out);
                out.push('\n');
            }
            indent(depth, out);
            out.push(']');
        }
        toml::Value::Table(table) => attrs(table, depth, out),
    }
}

fn indent(depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

/// A key as Nix takes it: bare where it can be, else quoted.
fn name(key: &str) -> String {
    let bare = key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '\''));
    let reserved = matches!(
        key,
        "if" | "then" | "else" | "assert" | "with" | "let" | "in" | "rec" | "inherit" | "or"
    );
    if bare && !reserved { key.to_owned() } else { string(key) }
}

/// A Nix string: quotes, backslashes and `${` kept as they are.
fn string(text: &str) -> String {
    let mut out = String::from("\"");
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '$' if chars.peek() == Some(&'{') => out.push_str("\\$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_nix_as_a_hand_would_write_it() {
        let table: toml::Table = toml::from_str(
            "[bar]\nheight = 48\nright = [\"clock\", \"tray\"]\n[bar.clock]\nformat = \"%H:%M\"\n\
             [motion]\nspeed = 2.0\n[[notifications.rules]]\napp = \"Chat\"\nrun = []\n",
        )
        .unwrap();
        assert_eq!(
            nix(&table),
            "{\n  bar = {\n    clock = {\n      format = \"%H:%M\";\n    };\n    height = 48;\n    right = [ \"clock\" \"tray\" ];\n  };\n  motion = {\n    speed = 2.0;\n  };\n  notifications = {\n    rules = [\n      {\n        app = \"Chat\";\n        run = [];\n      }\n    ];\n  };\n}\n"
        );
    }

    #[test]
    fn what_nix_would_read_otherwise_is_kept_as_it_is() {
        assert_eq!(string("say \"${x}\" \\ $y"), "\"say \\\"\\${x}\\\" \\\\ $y\"");
        assert_eq!(name("on_click"), "on_click");
        assert_eq!(name("with"), "\"with\"");
        assert_eq!(name("2nd"), "\"2nd\"");
        assert_eq!(nix(&toml::Table::new()), "{ }\n");
    }
}
