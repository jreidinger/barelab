use ratatui::style::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub mode: ThemeMode,
    pub fg_primary: Color,
    pub fg_secondary: Color,
    pub fg_muted: Color,
    pub border_normal: Color,
    pub border_focused: Color,
    pub accent_cyan: Color,
    pub accent_yellow: Color,
    pub accent_green: Color,
    pub accent_red: Color,
    pub accent_magenta: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub add_row_bg: Color,
    pub table_header_fg: Color,
    pub status_bar_fg: Color,
    pub help_footer_fg: Color,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            fg_primary: Color::White,
            fg_secondary: Color::Rgb(210, 210, 210),
            fg_muted: Color::Rgb(150, 150, 150),
            border_normal: Color::Cyan,
            border_focused: Color::Yellow,
            accent_cyan: Color::Cyan,
            accent_yellow: Color::Yellow,
            accent_green: Color::Green,
            accent_red: Color::LightRed,
            accent_magenta: Color::Magenta,
            selection_bg: Color::Rgb(30, 40, 60),
            selection_fg: Color::White,
            add_row_bg: Color::Rgb(20, 50, 30),
            table_header_fg: Color::Yellow,
            status_bar_fg: Color::Yellow,
            help_footer_fg: Color::Rgb(160, 160, 160),
        }
    }

    pub fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            fg_primary: Color::Black,
            fg_secondary: Color::Rgb(30, 30, 30),
            fg_muted: Color::Rgb(70, 70, 70),
            border_normal: Color::Rgb(20, 70, 160),     // Deep crisp blue
            border_focused: Color::Rgb(170, 80, 0),    // Deep warm amber
            accent_cyan: Color::Rgb(0, 90, 140),       // Deep ocean teal
            accent_yellow: Color::Rgb(150, 75, 0),     // High-contrast golden brown/amber
            accent_green: Color::Rgb(15, 110, 35),     // Deep forest green
            accent_red: Color::Rgb(180, 15, 15),       // Deep crimson
            accent_magenta: Color::Rgb(120, 20, 140),  // Deep royal purple
            selection_bg: Color::Rgb(215, 230, 250),   // Soft readable light-blue highlight
            selection_fg: Color::Black,
            add_row_bg: Color::Rgb(220, 245, 225),     // Soft readable light-green highlight
            table_header_fg: Color::Rgb(20, 70, 160),
            status_bar_fg: Color::Rgb(150, 75, 0),
            help_footer_fg: Color::Rgb(60, 60, 60),
        }
    }

    pub fn auto_detect() -> Self {
        if let Ok(val) = std::env::var("COLORFGBG") {
            let parts: Vec<&str> = val.split(';').collect();
            if let Some(bg) = parts.last() {
                let bg = bg.trim();
                if bg == "15" || bg == "7" || bg == "white" {
                    return Self::light();
                }
            }
        }
        Self::dark()
    }

    pub fn toggle(&mut self) {
        *self = match self.mode {
            ThemeMode::Dark => Self::light(),
            ThemeMode::Light => Self::dark(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_toggle() {
        let mut theme = Theme::dark();
        assert_eq!(theme.mode, ThemeMode::Dark);
        assert_eq!(theme.fg_primary, Color::White);

        theme.toggle();
        assert_eq!(theme.mode, ThemeMode::Light);
        assert_eq!(theme.fg_primary, Color::Black);

        theme.toggle();
        assert_eq!(theme.mode, ThemeMode::Dark);
    }
}
