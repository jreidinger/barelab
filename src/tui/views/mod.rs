//! One module per screen, each holding that screen's rendering and key handling.
//! `ui::render` and `event::handle_key_event` dispatch on `ActiveView`.

pub mod create_vm;
pub mod dashboard;
pub mod file_browser;
pub mod network;
pub mod popups;
pub mod port_forward;
pub mod serial;
pub mod storage;

use ratatui::layout::Rect;

/// Calculates a centered rectangle of target dimensions clamped within container bounds.
pub fn centered_rect(area: Rect, target_width: u16, target_height: u16) -> Rect {
    let width = target_width.min(area.width);
    let height = target_height.min(area.height);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_centered_rect() {
        let area = Rect::new(0, 0, 100, 50);
        let centered = centered_rect(area, 60, 20);
        assert_eq!(centered, Rect::new(20, 15, 60, 20));

        // When target exceeds bounds, clamp to bounds and start at 0
        let clamped = centered_rect(area, 120, 60);
        assert_eq!(clamped, Rect::new(0, 0, 100, 50));

        // When container has an offset origin, preserve offset
        let offset_area = Rect::new(10, 20, 100, 50);
        let offset_centered = centered_rect(offset_area, 60, 20);
        assert_eq!(offset_centered, Rect::new(30, 35, 60, 20));

        let offset_clamped = centered_rect(offset_area, 120, 60);
        assert_eq!(offset_clamped, Rect::new(10, 20, 100, 50));
    }
}
