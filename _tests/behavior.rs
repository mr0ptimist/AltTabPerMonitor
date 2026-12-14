use crate::desktop::{Profile, Scope, advance, start_index};
use crate::input::{Action, Shortcuts};
use crate::panel::Grid;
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
                assert_eq!(grid.hit((card.left + card.right) / 2, (card.top + card.bottom) / 2), Some(index));
            }
        }
    }
}

#[test]
fn wheel_scrolls_rows_with_clamped_ends_and_clickable_thumbnails() {
    let work = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
    let mut grid = Grid::new(work, 96, 53, false);
    let rows = grid.page().len() / grid.cols;
    assert!(rows > 1 && grid.page().end < 53);
    let first = grid.card(1);
    assert_eq!(first.top, grid.card(0).left);
    assert_eq!(grid.scroll(1, 120), 1);
    let next = grid.scroll(1, -120);
    assert_eq!(next, 1 + grid.cols);
    assert_eq!(grid.page().start, grid.cols);
    assert_eq!(grid.hit(first.left + 4, first.top + 4), Some(next));
    let later = grid.scroll(next, -240);
    assert_eq!(later, 1 + 3 * grid.cols);
    assert_eq!(grid.scroll(later, 360), 1);
    assert_eq!(grid.page().start, 0);
    let last = grid.scroll(grid.page().end - 1, -12000);
    assert_eq!(last, 52);
    assert_eq!(grid.page().end, 53);
    assert_eq!(grid.scroll(last, -120), last);
    let card = grid.card(last);
    assert_eq!(grid.hit(card.left + 1, card.top + 1), Some(last));
    grid.reveal(0);
    assert_eq!(grid.page().start, 0);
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
