//! Reading Prometheus text, which the model server's `/metrics` is.

/// The value of one line, by metric name.
pub fn metric(text: &str, name: &str) -> Option<f64> {
    text.lines()
        .find(|l| l.strip_prefix(name).is_some_and(|r| r.starts_with(['{', ' '])))
        .and_then(|l| l.rsplit(' ').next()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_metric_by_its_whole_name() {
        let text = "# HELP a\na_total{m=\"x\"} 5\na{m=\"x\"} 0.25\n";
        assert_eq!(metric(text, "a"), Some(0.25));
        assert_eq!(metric(text, "b"), None);
    }
}
