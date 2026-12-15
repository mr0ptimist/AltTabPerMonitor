use crate::desktop::{Profile, Scope, advance, start_index};
use crate::input::{Action, Shortcuts};
use crate::panel::{Grid, Hit};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

#[test]
fn shortcuts_default_to_cursor_local_and_primary_global() {
    let main = 1usize as _;
    let left = 2usize as _;
    let [local, global] = Profile::DEFAULTS;
    assert_eq!(local.targets(left, main), (left, Some(left)));
    assert_eq!(global.targets(left, main), (main, None));
}

#[test]
fn changing_screens_can_move_the_panel_or_change_the_window_list() {
    let main = 1usize as _;
    let left = 2usize as _;
    let right = 3usize as _;
    let [local, global] = Profile::DEFAULTS;
    assert_ne!(local.targets(left, main), local.targets(right, main));
    assert_eq!(global.targets(left, main), global.targets(right, main));
    let fixed = Profile { primary: true, scope: Scope::Cursor };
    assert_eq!(fixed.targets(right, main), (main, Some(right)));
    let follow = Profile { primary: false, scope: Scope::All };
    assert_eq!(follow.targets(right, main), (right, None));
}

#[test]
fn location_and_filter_are_independent() {
    let main = 1usize as _;
    let left = 2usize as _;
    let rule = Profile { primary: true, scope: Scope::ExceptPrimary };
    assert_eq!(rule.targets(main, main), (main, None));
    assert_eq!(rule.targets(left, main), (main, Some(left)));
    let rule = Profile { primary: false, scope: Scope::All };
    assert_eq!(rule.targets(left, main), (left, None));
}

#[test]
fn first_tab_only_skips_a_local_foreground() {
    assert_eq!(start_index(0, false, false), None);
    assert_eq!(start_index(1, true, false), Some(0));
    assert_eq!(start_index(4, true, false), Some(1));
    assert_eq!(start_index(4, false, false), Some(0));
    assert_eq!(start_index(4, true, true), Some(3));
    assert_eq!(start_index(4, false, true), Some(3));
    assert_eq!(advance(3, 4, 1), 0);
    assert_eq!(advance(0, 4, -1), 3);
}

#[test]
fn centered_on_negative_coordinates_with_every_card_reachable() {
    let work = RECT { left: -2560, top: -100, right: 0, bottom: 1300 };
    for dpi in [96, 144, 192] {
        for count in [1, 2, 7, 19, 103] {
            let mut grid = Grid::new(work, dpi, count, false);
            let r = grid.bounds;
            assert!(r.left >= work.left && r.right <= work.right);
            assert!(r.top >= work.top && r.bottom <= work.bottom);
            assert!((r.left + r.right - work.left - work.right).abs() <= 1);
            assert!((r.top + r.bottom - work.top - work.bottom).abs() <= 1);
            for index in 0..count {
                grid.reveal(index);
                let page = grid.page();
                assert!(page.contains(&index) && page.end <= count);
                let card = grid.card(index);
                assert!(card.left >= 0 && card.right <= r.right - r.left);
                assert!(card.top >= 0 && card.bottom <= r.bottom - r.top);
                assert_eq!(
                    grid.hit((card.left + card.right) / 2, (card.top + card.bottom) / 2),
                    Some(Hit::Card(index))
                );
            }
        }
    }
}

#[test]
fn previews_grow_when_fewer_windows_share_the_screen() {
    let work = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
    for all in [false, true] {
        let mut grid = Grid::new(work, 144, 96, all);
        let mut previous = (0, 0);
        for count in [96, 48, 24, 3] {
            grid.resize(count, count - 1);
            assert_eq!(grid.page(), 0..count);
            let r = grid.card(0);
            let size = (r.right - r.left, r.bottom - r.top);
            assert!(size.0 > previous.0 && size.1 > previous.1);
            previous = size;
        }
        assert!(previous.0 > 414 && previous.1 > 285);
    }
}

#[test]
fn full_hd_fits_48_windows_without_scrolling() {
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
    let mut grid = Grid::new(work, 96, 48, true);
    assert_eq!(grid.page(), 0..48);
    assert_eq!(grid.scroll(47, -120), 0);
}

#[test]
fn large_previews_stay_inside_narrow_and_short_work_areas() {
    for (w, h) in [(600, 1024), (1280, 480)] {
        let work = RECT { left: 0, top: 0, right: w, bottom: h };
        let grid = Grid::new(work, 192, 1, true);
        let r = grid.bounds;
        assert!(r.left >= 0 && r.top >= 0 && r.right <= w && r.bottom <= h);
    }
}

#[test]
fn wheel_scrolls_rows_with_clamped_ends_and_clickable_thumbnails() {
    let work = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    let mut grid = Grid::new(work, 96, 101, false);
    let rows = grid.page().len() / grid.cols;
    assert!(rows > 1 && grid.page().end < 101);
    let first = grid.card(1);
    assert_eq!(first.top, grid.card(0).left);
    assert_eq!(grid.scroll(1, 120), 1);
    let next = grid.scroll(1, -120);
    assert_eq!(next, 1 + grid.cols);
    assert_eq!(grid.page().start, grid.cols);
    assert_eq!(grid.hit(first.left + 4, first.top + 4), Some(Hit::Card(next)));
    let later = grid.scroll(next, -240);
    assert_eq!(later, 1 + 3 * grid.cols);
    assert_eq!(grid.scroll(later, 360), 1);
    assert_eq!(grid.page().start, 0);
    let last = grid.scroll(grid.page().end - 1, -12000);
    assert_eq!(last, 100);
    assert_eq!(grid.page().end, 101);
    assert_eq!(grid.scroll(last, -120), last);
    let card = grid.card(last);
    assert_eq!(grid.hit(card.left + 1, card.top + 1), Some(Hit::Card(last)));
    grid.reveal(0);
    assert_eq!(grid.page().start, 0);
}

#[test]
fn close_button_tracks_visible_cards_across_dpi_and_scroll() {
    let work = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    for dpi in [96, 120, 144, 192] {
        for all in [false, true] {
            let mut grid = Grid::new(work, dpi, 53, all);
            for i in 0..53 {
                grid.reveal(i);
                let card = grid.card(i);
                let x = card.right - 20 * dpi / 96;
                let y = card.top + 20 * dpi / 96;
                assert_eq!(grid.hit(x, y), Some(Hit::Close(i)));
                assert_eq!(grid.hit(card.right, y), None);
                assert_eq!(grid.hit(x, card.top + 41 * dpi / 96), Some(Hit::Card(i)));
                assert_eq!(grid.hit(card.right - 48 * dpi / 96, y), Some(Hit::Card(i)));
            }
        }
    }
}

#[test]
fn closing_windows_on_the_last_page_keeps_the_selection_reachable() {
    let work = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    let mut grid = Grid::new(work, 144, 53, true);
    grid.reveal(52);
    for count in (1..53).rev() {
        grid.resize(count, count - 1);
        assert!(grid.page().contains(&(count - 1)));
        assert_eq!(grid.page().end, count);
        let card = grid.card(count - 1);
        assert_eq!(grid.hit(card.right - 30, card.top + 30), Some(Hit::Close(count - 1)));
        assert!(card.bottom <= grid.bounds.bottom - grid.bounds.top);
    }
}

#[test]
fn wheel_accumulates_fractional_ticks_and_steps_when_everything_fits() {
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    let mut grid = Grid::new(work, 96, 3, false);
    assert_eq!(grid.scroll(1, -45), 1);
    assert_eq!(grid.scroll(1, -75), 2);
    assert_eq!(grid.scroll(2, -120), 0);
    assert_eq!(grid.scroll(0, 120), 2);
    let all = Grid::new(work, 96, 3, true);
    assert!(all.card(0).top > grid.card(0).top);
    assert_eq!(grid.card(0).top, grid.card(0).left);
}

#[test]
fn alt_release_commits_once_and_esc_cancels() {
    let mut keys = Shortcuts::default();
    let no = |_| false;
    let alt = LLKHF_ALTDOWN;
    assert_eq!(keys.route(VK_TAB, alt, no), Action::Step(false, 1));
    assert_eq!(keys.route(VK_TAB, alt | LLKHF_UP, no), Action::Swallow);
    assert_eq!(keys.route(VK_TAB, alt, |k| k == VK_SHIFT), Action::Step(false, -1));
    assert_eq!(keys.route(VK_RMENU, LLKHF_UP, no), Action::Release);
    assert_eq!(keys.route(VK_TAB, LLKHF_UP, no), Action::Swallow);
    assert_eq!(keys.route(VK_LMENU, LLKHF_UP, no), Action::Pass);
    assert_eq!(keys.route(VK_TAB, alt, |k| k == VK_LWIN), Action::Step(true, 1));
    assert_eq!(keys.route(VK_RIGHT, alt, no), Action::Navigate(VK_RIGHT));
    assert_eq!(keys.route(VK_ESCAPE, alt, no), Action::Cancel);
    assert_eq!(keys.route(VK_LMENU, LLKHF_UP, no), Action::Pass);
}

#[test]
fn leaves_other_shortcuts_and_the_second_alt_alone() {
    let mut keys = Shortcuts::default();
    let alt = LLKHF_ALTDOWN;
    assert_eq!(keys.route(VK_TAB, 0, |_| false), Action::Pass);
    assert_eq!(keys.route(VK_TAB, alt, |k| k == VK_CONTROL), Action::Pass);
    assert_eq!(keys.route(VK_ESCAPE, alt, |_| false), Action::Pass);
    assert_eq!(keys.route(VK_TAB, alt, |k| k == VK_RWIN || k == VK_SHIFT), Action::Step(true, -1));
    assert_eq!(keys.route(VK_LMENU, LLKHF_UP, |k| k == VK_RMENU), Action::Pass);
    assert_eq!(keys.route(VK_RETURN, alt, |_| false), Action::Confirm);
    assert_eq!(keys.route(VK_RMENU, LLKHF_UP, |_| false), Action::Pass);
}

#[test]
fn tray_preferences_round_trip_independently() {
    let path = std::env::current_exe().unwrap().with_extension(format!("{}.ini", std::process::id()));
    assert!(!path.exists());
    let mut profiles = crate::tray::read_profiles(&path);
    assert_eq!(profiles, Profile::DEFAULTS);
    crate::tray::apply_choice(&path, &mut profiles, 0).unwrap();
    assert!(!path.exists());
    crate::tray::apply_choice(&path, &mut profiles, 14).unwrap();
    crate::tray::apply_choice(&path, &mut profiles, 20).unwrap();
    assert_eq!(profiles[0], Profile { primary: false, scope: Scope::ExceptPrimary });
    assert_eq!(profiles[1], Profile { primary: false, scope: Scope::All });
    assert_eq!(crate::tray::read_profiles(&path), profiles);
    std::fs::remove_file(path).unwrap();
}
