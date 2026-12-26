//! One line of advice under a tool's error, for mistakes agents were seen to repeat.
//!
//! The advice depends only on the result it is added to, so it is the same on every later
//! request and the model server can reuse what it has read.

/// Longer results are file contents or logs, which may only quote an error.
const LONGEST: usize = 4000;

/// Text that must all be in the result, and what to say.
const HINTS: [(&[&str], &str); 5] = [
    (
        &["(eval):", "= not found"],
        "In zsh, quote words that start with \"=\", such as \"=====\".",
    ),
    (
        &["command not found: timeout"],
        "macOS has no `timeout` command. Use the tool's own time limit instead.",
    ),
    (
        &["ModuleNotFoundError: No module named"],
        "This Python lacks the package. Look for a project environment that has it before installing anything.",
    ),
    (
        &["fatal: not a git repository"],
        "Run git inside the repository: change into its folder, or use `git -C FOLDER`.",
    ),
    (
        &["String to replace not found"],
        "Read the file again and copy the text exactly, with its spaces.",
    ),
];

/// The line to add under `result`, if it is an error seen before.
pub fn for_result(result: &str) -> Option<String> {
    if result.len() > LONGEST {
        return None;
    }
    let (_, advice) = HINTS.iter().find(|(all, _)| all.iter().all(|t| result.contains(t)))?;
    Some(format!("[sarissio: {advice}]"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advises_only_on_known_short_errors() {
        assert!(for_result("(eval):1: ===== not found").unwrap().contains("zsh"));
        assert!(for_result("zsh: command not found: timeout").is_some());
        assert_eq!(for_result("all tests passed"), None);
        let long = format!("{}fatal: not a git repository", "x".repeat(LONGEST));
        assert_eq!(for_result(&long), None);
    }
}
