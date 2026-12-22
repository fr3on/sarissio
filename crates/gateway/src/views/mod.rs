//! What the gateway shows about itself: two pages for people and JSON for programs.
//! The pages use no scripts and nothing from the network.

pub mod health;
pub mod json;
pub mod status;

const STYLE: &str = include_str!("style.css");
const LOGO: &str = "<svg viewBox='0 0 24 24' aria-hidden='true'><rect width='24' height='24' rx='6' class='mark'/>\
<g transform='translate(2.4,2.4) scale(0.8)' class='glyph'><path d='M12 2.5C6.75 2.5 2.5 6.75 2.5 12C2.5 14.08 3.17 16 4.3 17.56L17.56 4.3C16 3.17 14.08 2.5 12 2.5Z'/>\
<path d='M19.7 6.44L6.44 19.7C8 20.83 9.92 21.5 12 21.5C17.25 21.5 21.5 17.25 21.5 12C21.5 9.92 20.83 8 19.7 6.44Z'/></g></svg>";

/// Names come from the model server, so they are not trusted as markup.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A whole page that reloads itself every `refresh` seconds.
fn shell(title: &str, refresh: u32, class: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta http-equiv=refresh content={refresh}>\
<meta name=viewport content=\"width=device-width,initial-scale=1\"><title>{title}</title><style>{STYLE}</style>\
<body class={class}><main><header>{LOGO}<div><h1>Sarissio</h1><p>Gateway</p></div></header>{body}</main>"
    )
}
