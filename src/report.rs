//! The report: one page for one phone, with every chart drawn from the
//! measurements, which are stored inside the page itself. Sending the page
//! therefore sends the data, and `extract` gets it back out.

use serde_json::Value;

const TEMPLATE: &str = include_str!("report.html");
const SLOT: &str = "__POCKETLATTICE_DATA__";
const OPEN: &str = "<script id=\"pl-data\" type=\"application/json\">";

/// The report page for one results file.
pub fn build(result: &Value) -> String {
    // JSON never needs a literal "<"; written as an escape, nothing in the data can close the script element
    let data = serde_json::to_string(result).unwrap_or_else(|_| "{}".into()).replace('<', "\\u003c");
    TEMPLATE.replacen(SLOT, &data, 1)
}

/// The measurements stored in a report page.
pub fn extract(page: &str) -> Option<Value> {
    let start = page.find(OPEN)? + OPEN.len();
    let end = start + page[start..].find("</script>")?;
    serde_json::from_str(page[start..end].trim()).ok()
}

/// Reads a results file, or the results stored in a report page.
pub fn read(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if text.trim_start().starts_with('<') {
        return extract(&text).ok_or_else(|| "this page holds no PocketLattice measurements".to_string());
    }
    serde_json::from_str(&text).map_err(|e| format!("not valid JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_data_comes_back_out_unchanged() {
        let result = json!({"schema": "pocketlattice/1", "device": {"model": "Acme X1"}, "runs": [{"ops": {"a|b": {"samples_ns": [1, 2, 3]}}}]});
        let page = build(&result);
        assert!(page.starts_with("<!doctype html>"));
        assert!(!page.contains(SLOT));
        assert_eq!(extract(&page), Some(result));
    }

    #[test]
    fn a_name_cannot_break_out_of_the_page() {
        let result = json!({"device": {"model": "</script><script>alert(1)</script>"}, "credit": "<!-- <b>"});
        let page = build(&result);
        assert!(!page.contains("<script>alert"));
        assert_eq!(page.matches("</script>").count(), TEMPLATE.matches("</script>").count());
        assert_eq!(extract(&page), Some(result));
    }

    #[test]
    fn a_page_without_data_is_refused() {
        assert_eq!(extract("<html><body>hello</body></html>"), None);
    }
}
