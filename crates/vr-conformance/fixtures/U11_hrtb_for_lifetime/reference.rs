pub fn apply<F>(f: F) where for<'a> F: Fn(&'a str) -> &'a str { let _ = f; }
