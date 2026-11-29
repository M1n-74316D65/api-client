use url::form_urlencoded;

/// Split a raw URL into `(base_without_query_with_fragment, query_pairs)`.
/// Preserves `{{VAR}}` template syntax in the scheme/host/path/fragment.
pub fn split_url_query(raw_url: &str) -> (String, Vec<(String, String)>) {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return (String::new(), Vec::new());
    }

    let (without_fragment, fragment) = match trimmed.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (trimmed, None),
    };

    let (base, query_str) = match without_fragment.split_once('?') {
        Some((b, q)) => (b, q),
        None => (without_fragment, ""),
    };

    let pairs: Vec<(String, String)> = if query_str.is_empty() {
        Vec::new()
    } else {
        form_urlencoded::parse(query_str.as_bytes())
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    };

    let rebuilt_base = match fragment {
        Some(frag) => format!("{base}#{frag}"),
        None => base.to_string(),
    };

    (rebuilt_base, pairs)
}

/// UTF-8 byte-safe percent-encoding for query parameters, keeping `{{VAR}}` intact
/// when passed verbatim, or encoding standard query characters cleanly.
pub fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char);
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }
    encoded
}

/// Append enabled query parameters to a base URL while preserving any `#fragment`.
pub fn build_url_with_params(base_url: &str, params: &[(String, String)]) -> String {
    let trimmed = base_url.trim();
    if trimmed.is_empty() || params.is_empty() {
        return trimmed.to_string();
    }

    let query = params
        .iter()
        .filter(|(k, _)| !k.trim().is_empty())
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&");

    if query.is_empty() {
        return trimmed.to_string();
    }

    let (without_fragment, fragment) = match trimmed.split_once('#') {
        Some((base, frag)) => (base, Some(frag)),
        None => (trimmed, None),
    };

    let joined = if without_fragment.contains('?') {
        if without_fragment.ends_with('?') || without_fragment.ends_with('&') {
            format!("{without_fragment}{query}")
        } else {
            format!("{without_fragment}&{query}")
        }
    } else {
        format!("{without_fragment}?{query}")
    };

    match fragment {
        Some(frag) => format!("{joined}#{frag}"),
        None => joined,
    }
}

/// Replace the query string of `raw_url` with `params`, preserving scheme, host, path, and `#fragment`.
pub fn replace_url_params(raw_url: &str, params: &[(String, String)]) -> String {
    let (base, _) = split_url_query(raw_url);
    build_url_with_params(&base, params)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_rebuild_url_preserves_template_vars_and_fragment() {
        let (base, params) = split_url_query("{{BASE_URL}}/items?page=1&q=rust+gpui#top");
        assert_eq!(base, "{{BASE_URL}}/items#top");
        assert_eq!(
            params,
            vec![
                ("page".into(), "1".into()),
                ("q".into(), "rust gpui".into())
            ]
        );
        assert_eq!(
            build_url_with_params(&base, &params),
            "{{BASE_URL}}/items?page=1&q=rust+gpui#top"
        );
    }

    #[test]
    fn replace_url_params_updates_query_cleanly() {
        assert_eq!(
            replace_url_params(
                "https://example.com/search?old=1#sec",
                &[("q".into(), "hello world".into())]
            ),
            "https://example.com/search?q=hello+world#sec"
        );
        assert_eq!(
            replace_url_params("https://example.com/search?old=1#sec", &[]),
            "https://example.com/search#sec"
        );
    }
}
