/// 名前を受け取って、日本語のあいさつを返す。
pub fn greet(name: &str) -> String {
    format!("こんにちは、{name}さん")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_in_japanese() {
        assert_eq!(greet("kargui"), "こんにちは、karguiさん");
    }
}
