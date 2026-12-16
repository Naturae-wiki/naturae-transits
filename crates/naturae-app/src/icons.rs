//! The small line icons of the side bar and the back links: thin strokes
//! on a 24-point grid, drawn in the colour of the text beside them.

use iced::widget::svg;
use iced::{Color, Length};

use crate::view::El;

/// One icon of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Search,
    Saved,
    Now,
    Stars,
    Signals,
    Computer,
    Moon,
    Sun,
    Back,
}

/// The strokes of each icon, inside a 24 x 24 box.
fn paths(icon: Icon) -> &'static str {
    match icon {
        Icon::Home => {
            r#"<path d="M4 11.5 12 5l8 6.5"/><path d="M6.5 10v9h11v-9"/><path d="M10.5 19v-4.5h3V19"/>"#
        }
        Icon::Search => r#"<circle cx="10.5" cy="10.5" r="5.5"/><path d="m15 15 4.5 4.5"/>"#,
        Icon::Saved => r#"<path d="M7 4.5h10v15l-5-3.5-5 3.5z"/>"#,
        Icon::Now => r#"<path d="M3.5 12h4l2-5 4 10 2-5h5"/>"#,
        Icon::Stars => {
            r#"<path d="M12 4.5 14.2 9.3l5.2.5-3.9 3.5 1.1 5.2L12 15.8l-4.6 2.7 1.1-5.2-3.9-3.5 5.2-.5z"/>"#
        }
        Icon::Signals => r#"<path d="M3.5 9.5h3.5v5h3V8h4v8h3v-6.5h3.5"/>"#,
        Icon::Computer => {
            r#"<rect x="5" y="6" width="14" height="9.5" rx="1.5"/><path d="M3 18.5h18"/>"#
        }
        Icon::Moon => r#"<path d="M18.5 14.5A7 7 0 0 1 9.5 5.5a7 7 0 1 0 9 9z"/>"#,
        Icon::Sun => {
            r#"<circle cx="12" cy="12" r="3.5"/><path d="M12 3.5v2M12 18.5v2M3.5 12h2M18.5 12h2M6 6l1.4 1.4M16.6 16.6 18 18M6 18l1.4-1.4M16.6 7.4 18 6"/>"#
        }
        Icon::Back => r#"<path d="M19 12H5.5"/><path d="m11 6-6 6 6 6"/>"#,
    }
}

/// The whole SVG of an icon. The stroke is black: [`icon`] paints it.
pub fn svg_text(icon: Icon) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
        paths(icon)
    )
}

/// `icon`, `size` points wide, in `color`.
pub fn icon<'a>(icon: Icon, size: f32, color: Color) -> El<'a> {
    svg(svg::Handle::from_memory(svg_text(icon).into_bytes()))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 10] = [
        Icon::Home,
        Icon::Search,
        Icon::Saved,
        Icon::Now,
        Icon::Stars,
        Icon::Signals,
        Icon::Computer,
        Icon::Moon,
        Icon::Sun,
        Icon::Back,
    ];

    #[test]
    fn every_icon_is_a_whole_svg() {
        for icon in ALL {
            let text = svg_text(icon);
            assert!(
                text.starts_with("<svg") && text.ends_with("</svg>"),
                "{icon:?}"
            );
            // Strokes only: a fill would come out as a solid blot.
            assert!(!paths(icon).contains("fill="), "{icon:?}");
        }
    }
}
