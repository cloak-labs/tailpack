pub fn pre_process_input(content: &[u8], extension: &str) -> Vec<u8> {
    use crate::oxide::extractor::pre_processors::*;

    match extension {
        "clj" | "cljs" | "cljc" => Clojure.process(content),
        "heex" | "eex" | "ex" | "exs" => Elixir.process(content),
        "cshtml" | "razor" => Razor.process(content),
        "haml" => Haml.process(content),
        "json" => Json.process(content),
        "md" | "mdx" => Markdown.process(content),
        "pug" => Pug.process(content),
        "rb" | "erb" => Ruby.process(content),
        "slim" | "slang" => Slim.process(content),
        "svelte" => Svelte.process(content),
        "rs" => Rust.process(content),
        "vue" => Vue.process(content),
        _ => content.to_vec(),
    }
}
