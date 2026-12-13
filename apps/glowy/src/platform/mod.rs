//! Platform-isolated OS integration for Glowy (monitors, window placement,
//! and request-scoped global hotkeys).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    all_work_areas, cursor_screen_pos, focus_agent_window, is_auto_start_enabled,
    primary_work_area, set_auto_start, HotkeyController,
};

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{
    all_work_areas, cursor_screen_pos, focus_agent_window, is_auto_start_enabled,
    primary_work_area, set_auto_start, HotkeyController,
};

/// Physical-pixel rectangle representing a monitor's usable work area (excluding taskbar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl MonitorRect {
    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Global shortcut actions active only during `request` state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    Approve,
    Deny,
    ApproveForSession,
}

/// Computes the default mascot position above the Windows clock (bottom-right of primary work area).
pub fn default_mascot_position(work_area: MonitorRect, mascot_size: i32, margin: i32) -> (i32, i32) {
    let x = (work_area.right - mascot_size - margin).max(work_area.left);
    let y = (work_area.bottom - mascot_size - margin).max(work_area.top);
    (x, y)
}

/// Returns true if at least a 24x24 region of the mascot window lies within any connected monitor.
pub fn is_rect_visible_on_any_monitor(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    monitors: &[MonitorRect],
) -> bool {
    const MIN_VISIBLE_PX: i32 = 24;
    let right = x.saturating_add(width);
    let bottom = y.saturating_add(height);

    monitors.iter().any(|m| {
        let overlap_w = right.min(m.right) - x.max(m.left);
        let overlap_h = bottom.min(m.bottom) - y.max(m.top);
        overlap_w >= MIN_VISIBLE_PX && overlap_h >= MIN_VISIBLE_PX
    })
}

/// Computes the card window's (x, y) position so it opens toward the inside of
/// the screen containing the mascot and never clips outside that monitor.
pub fn compute_card_position(
    mascot_x: i32,
    mascot_y: i32,
    mascot_size: i32,
    card_w: i32,
    card_h: i32,
    gap: i32,
    monitors: &[MonitorRect],
    primary: MonitorRect,
) -> (i32, i32) {
    let center_x = mascot_x + mascot_size / 2;
    let center_y = mascot_y + mascot_size / 2;

    let mon = monitors
        .iter()
        .copied()
        .find(|m| m.contains_point(center_x, center_y))
        .unwrap_or(primary);

    let pad = 8;
    let mon_center_x = (mon.left + mon.right) / 2;
    let mon_center_y = (mon.top + mon.bottom) / 2;

    // Horizontal: open leftward when mascot is on the right half, rightward on the left half.
    let raw_x = if center_x >= mon_center_x {
        mascot_x + mascot_size - card_w
    } else {
        mascot_x
    };
    let min_x = mon.left + pad;
    let max_x = (mon.right - card_w - pad).max(min_x);
    let x = raw_x.clamp(min_x, max_x);

    // Vertical: open upward when mascot is on the bottom half (e.g. above clock),
    // downward when mascot is near the top edge.
    let raw_y = if center_y >= mon_center_y {
        mascot_y - gap - card_h
    } else {
        mascot_y + mascot_size + gap
    };
    let min_y = mon.top + pad;
    let max_y = (mon.bottom - card_h - pad).max(min_y);
    let y = raw_y.clamp(min_y, max_y);

    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON_1080P: MonitorRect = MonitorRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032, // 1080 - 48px taskbar
    };

    #[test]
    fn default_position_is_bottom_right_above_clock() {
        let (x, y) = default_mascot_position(MON_1080P, 64, 16);
        assert_eq!(x, 1920 - 64 - 16);
        assert_eq!(y, 1032 - 64 - 16);
    }

    #[test]
    fn detects_off_screen_mascot_coordinates() {
        let monitors = [MON_1080P];
        assert!(is_rect_visible_on_any_monitor(1840, 952, 64, 64, &monitors));
        assert!(!is_rect_visible_on_any_monitor(3000, 500, 64, 64, &monitors));
        assert!(!is_rect_visible_on_any_monitor(-200, -200, 64, 64, &monitors));
    }

    #[test]
    fn card_opens_inward_from_all_four_corners() {
        let monitors = [MON_1080P];
        let (card_w, card_h, gap, msize) = (480, 360, 12, 64);

        // Bottom-right (above clock) -> opens up and left.
        let (x, y) = compute_card_position(1840, 952, msize, card_w, card_h, gap, &monitors, MON_1080P);
        assert_eq!(x, 1840 + msize - card_w);
        assert_eq!(y, 952 - gap - card_h);

        // Top-left -> opens down and right.
        let (x, y) = compute_card_position(16, 16, msize, card_w, card_h, gap, &monitors, MON_1080P);
        assert_eq!(x, 16);
        assert_eq!(y, 16 + msize + gap);

        // Bottom-left -> opens up and right.
        let (x, y) = compute_card_position(16, 952, msize, card_w, card_h, gap, &monitors, MON_1080P);
        assert_eq!(x, 16);
        assert_eq!(y, 952 - gap - card_h);

        // Top-right -> opens down and left.
        let (x, y) = compute_card_position(1840, 16, msize, card_w, card_h, gap, &monitors, MON_1080P);
        assert_eq!(x, 1840 + msize - card_w);
        assert_eq!(y, 16 + msize + gap);
    }
}
