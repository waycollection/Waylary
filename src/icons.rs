//! Waylary's icons, in the text color they're given.

macro_rules! icon {
    ($name:ident, $body:literal) => {
        pub const $name: &[u8] = concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"##,
            $body,
            "</svg>"
        )
        .as_bytes();
    };
}

icon!(LIBRARY, r#"<rect x="3.5" y="3.5" width="7" height="7" rx="2"/><rect x="13.5" y="3.5" width="7" height="7" rx="2"/><rect x="3.5" y="13.5" width="7" height="7" rx="2"/><rect x="13.5" y="13.5" width="7" height="7" rx="2"/>"#);
icon!(ALBUMS, r#"<rect x="3" y="8" width="18" height="12.5" rx="3"/><path d="M5.5 5h13M7.5 2.5h9"/>"#);
icon!(BACK, r#"<path d="m14.5 5-7 7 7 7"/>"#);
icon!(SHARE, r#"<path d="M12 15V3.5M8 7l4-3.8L16 7M5 11.5v6A2.5 2.5 0 0 0 7.5 20h9a2.5 2.5 0 0 0 2.5-2.5v-6"/>"#);
icon!(TRASH, r#"<path d="M4.5 6.5h15M9 6.500V4h6v2.500M6.500 6.500l1 13.500h9l1-13.500"/>"#);
icon!(PLAY, r##"<path d="M8 5.500v13l10.500-6.500Z" fill="#000"/>"##);
icon!(PAUSE, r##"<path d="M7.500 5h3v14h-3zM13.500 5h3v14h-3z" fill="#000" stroke-width="1"/>"##);
icon!(SEARCH, r#"<circle cx="10.500" cy="10.500" r="6.500"/><path d="m15.500 15.500 5 5"/>"#);
icon!(HEART, r#"<path d="M12 20S3.500 15 3.500 9A4.600 4.600 0 0 1 12 6.700 4.600 4.600 0 0 1 20.500 9C20.500 15 12 20 12 20Z"/>"#);
icon!(LOVED, r##"<path d="M12 20S3.500 15 3.500 9A4.600 4.600 0 0 1 12 6.700 4.600 4.600 0 0 1 20.500 9C20.500 15 12 20 12 20Z" fill="#000"/>"##);
icon!(CHECK, r#"<path d="m5.500 12.500 4.500 4.500 8.500-9.500" stroke-width="2.800"/>"#);
