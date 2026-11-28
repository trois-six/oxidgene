//! How the interface runs its JavaScript.
//!
//! The browser glue lives in `.js` files beside the component it serves,
//! tested on Node.js (`just ui-js`), never as logic inside a Rust string
//! (`docs/development.md` §2.7; the `inline_scripts` guard keeps it so).
//! Two shapes exist, and a value always reaches a script as JSON, never
//! pasted into its text:
//!
//! - a [`Module`]: a file that builds one object per page,
//!   `window.oxidgeneX ??= (() => { … })()`, and a call appended by Rust;
//! - a [`script`]: a file run as the body of an async function, which
//!   answers with `dioxus.send` and is handed its values as constants.

use dioxus::document::{self, Eval};
use serde_json::Value;

pub mod page;
pub mod storage;

/// A script building the object `window.<object>` once per page.
#[derive(Clone, Copy)]
pub struct Module {
    object: &'static str,
    source: &'static str,
}

impl Module {
    /// The module `source`, which defines `window.<object>`.
    #[must_use]
    pub const fn new(object: &'static str, source: &'static str) -> Self {
        Self { object, source }
    }

    /// Calls `method` of the module with `args`. The answer is the value the
    /// method returns, which an awaited call reads.
    pub fn call(self, method: &str, args: &[Value]) -> Eval {
        document::eval(&self.call_script(method, args, false))
    }

    /// Like [`call`](Self::call), with a function sending its argument back
    /// to Rust (`Eval::recv`) as the first argument.
    pub fn call_sending(self, method: &str, args: &[Value]) -> Eval {
        document::eval(&self.call_script(method, args, true))
    }

    /// The text of a call, the module's source first.
    fn call_script(self, method: &str, args: &[Value], sending: bool) -> String {
        let mut arguments: Vec<String> = Vec::with_capacity(args.len() + 1);
        if sending {
            arguments.push("message => dioxus.send(message)".to_owned());
        }
        arguments.extend(args.iter().map(Value::to_string));
        format!(
            "{}\nreturn window.{}.{method}({});",
            self.source,
            self.object,
            arguments.join(", ")
        )
    }
}

/// Runs `source` as the body of an async function, `bindings` being the
/// constants it reads: `("id", json!("a"))` declares `const id = "a";`.
pub fn script(source: &str, bindings: &[(&str, Value)]) -> Eval {
    document::eval(&bound(source, bindings))
}

/// The text of a script: its constants, then `source`.
fn bound(source: &str, bindings: &[(&str, Value)]) -> String {
    let constants: String = bindings
        .iter()
        .map(|(name, value)| format!("const {name} = {value};\n"))
        .collect();
    format!("{constants}{source}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const MODULE: Module = Module::new("oxidgeneTest", "window.oxidgeneTest ??= {};");

    #[test]
    fn a_call_follows_the_module_and_carries_its_arguments_as_json() {
        let call = MODULE.call_script("open", &[json!("a\"b'c"), json!(3), json!(null)], false);
        assert_eq!(
            call,
            "window.oxidgeneTest ??= {};\nreturn window.oxidgeneTest.open(\"a\\\"b'c\", 3, null);"
        );
    }

    #[test]
    fn a_sending_call_hands_the_module_a_way_back_first() {
        let call = MODULE.call_script("pick", &[json!({ "k": 1 })], true);
        assert!(
            call.ends_with("window.oxidgeneTest.pick(message => dioxus.send(message), {\"k\":1});")
        );
    }

    #[test]
    fn text_in_a_binding_cannot_leave_its_string() {
        let text = bound("return value;", &[("value", json!("'; alert(1); '"))]);
        assert_eq!(text, "const value = \"'; alert(1); '\";\nreturn value;");
        let several = bound("go();", &[("a", json!(1)), ("b", json!(true))]);
        assert_eq!(several, "const a = 1;\nconst b = true;\ngo();");
    }
}
