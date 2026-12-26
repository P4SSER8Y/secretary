use serde_json::{Map, Value};
use url::form_urlencoded;

/// A tiny, deliberately simple template context.
///
/// Supported syntax: `{{ body.url }}`, `{{ query.name }}`, `{{ headers.x-id }}`,
/// `{{ request.id }}`, `{{ hook.id }}`, dotted array indexes, and the
/// `urlencode` filter (`{{ body.url | urlencode }}`).
///
/// When rendering a JSON value, a string that consists of exactly one
/// placeholder without a filter is replaced by the referenced JSON value, so
/// numbers/objects/arrays keep their JSON type. Other strings are interpolated.
#[derive(Debug, Clone)]
pub struct TemplateContext {
    root: Value,
}

impl TemplateContext {
    pub fn new(root: Value) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Value {
        &self.root
    }

    pub fn render_str(&self, template: &str) -> Result<String, String> {
        let mut out = String::new();
        let mut rest = template;
        loop {
            let Some(start) = rest.find("{{") else {
                out.push_str(rest);
                break;
            };
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                return Err(format!("unclosed template placeholder in {:?}", template));
            };
            let expression = after[..end].trim();
            out.push_str(&self.eval_to_string(expression)?);
            rest = &after[end + 2..];
        }
        Ok(out)
    }

    pub fn render_json(&self, value: &Value) -> Result<Value, String> {
        match value {
            Value::String(s) => {
                if let Some(expression) = exact_placeholder(s) {
                    if expression.contains('|') {
                        return Ok(Value::String(self.eval_to_string(expression)?));
                    }
                    return self.lookup(expression).cloned();
                }
                Ok(Value::String(self.render_str(s)?))
            }
            Value::Array(items) => {
                let mut rendered = Vec::with_capacity(items.len());
                for item in items {
                    rendered.push(self.render_json(item)?);
                }
                Ok(Value::Array(rendered))
            }
            Value::Object(map) => {
                let mut rendered = Map::with_capacity(map.len());
                for (key, item) in map {
                    rendered.insert(key.clone(), self.render_json(item)?);
                }
                Ok(Value::Object(rendered))
            }
            other => Ok(other.clone()),
        }
    }

    fn eval_to_string(&self, expression: &str) -> Result<String, String> {
        let mut parts = expression.split('|').map(str::trim);
        let path = parts.next().unwrap_or("");
        let value = self.lookup(path)?;
        let mut rendered = value_to_string(value);
        for filter in parts {
            match filter {
                "urlencode" => {
                    // `byte_serialize` is the form-urlencoded variant and uses
                    // `+` for spaces; templates are more often used inside a URL
                    // path, where `%20` is expected.
                    rendered = form_urlencoded::byte_serialize(rendered.as_bytes())
                        .collect::<String>()
                        .replace('+', "%20");
                }
                other => return Err(format!("unknown template filter {:?}", other)),
            }
        }
        Ok(rendered)
    }

    fn lookup(&self, path: &str) -> Result<&Value, String> {
        if path.is_empty() {
            return Err("empty template path".to_string());
        }
        let mut current = &self.root;
        for part in path.split('.') {
            let part = part.trim();
            if part.is_empty() {
                return Err(format!("invalid template path {:?}", path));
            }
            current = match current {
                Value::Object(map) => map
                    .get(part)
                    .ok_or_else(|| format!("template variable {:?} not found", path))?,
                Value::Array(items) => {
                    let index: usize = part
                        .parse()
                        .map_err(|_| format!("template variable {:?} not found", path))?;
                    items
                        .get(index)
                        .ok_or_else(|| format!("template variable {:?} not found", path))?
                }
                _ => return Err(format!("template variable {:?} not found", path)),
            };
        }
        Ok(current)
    }
}

fn exact_placeholder(value: &str) -> Option<&str> {
    if value.len() >= 4 && value.starts_with("{{") && value.ends_with("}}") {
        let inner = &value[2..value.len() - 2];
        if !inner.contains("{{") && !inner.contains("}}") {
            return Some(inner.trim());
        }
    }
    None
}

fn value_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn context() -> TemplateContext {
        TemplateContext::new(json!({
            "body": { "url": "magnet:?xt=urn:btih:abc&dn=hello world", "n": 42, "nested": [10, 20] },
            "query": { "name": "photo-1" },
            "headers": { "x-id": "abc" },
            "hook": { "id": "download" },
            "request": { "id": "req-1", "method": "POST" }
        }))
    }

    #[test]
    fn renders_string_and_array_paths() {
        let ctx = context();
        assert_eq!(ctx.render_str("{{ hook.id }}").unwrap(), "download");
        assert_eq!(ctx.render_str("{{ body.nested.1 }}").unwrap(), "20");
        assert_eq!(ctx.render_str("{{ body.n }}").unwrap(), "42");
    }

    #[test]
    fn keeps_json_types_for_exact_placeholders() {
        let ctx = context();
        let rendered = ctx
            .render_json(&json!({
                "n": "{{ body.n }}",
                "list": "{{ body.nested }}",
                "text": "name={{ query.name }}",
                "fixed": true
            }))
            .unwrap();
        assert_eq!(
            rendered,
            json!({
                "n": 42,
                "list": [10, 20],
                "text": "name=photo-1",
                "fixed": true
            })
        );
    }

    #[test]
    fn supports_urlencode_filter() {
        let ctx = context();
        assert_eq!(
            ctx.render_str("{{ body.url | urlencode }}").unwrap(),
            "magnet%3A%3Fxt%3Durn%3Abtih%3Aabc%26dn%3Dhello%20world"
        );
    }

    #[test]
    fn missing_variable_is_an_error() {
        let ctx = context();
        assert!(ctx.render_str("{{ body.nope }}").is_err());
        assert!(ctx.render_str("{{ body.nope | nope }}").is_err());
        assert!(ctx.render_str("{{ body.url").is_err());
    }
}
