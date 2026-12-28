//! Cùng một danh sách khoá dùng cho dấu thay đổi, đặt lại và hoàn tác.
//! Không đụng tới mật khẩu, tài khoản, tệp cá nhân hay quyền quản trị.
use super::{Config, table_mut};
use crate::settings::Tab;
use std::sync::{Arc, LazyLock, OnceLock};
use toml_edit::{DocumentMut, Item};

pub type Field = (&'static str, &'static str);

pub fn changed(tab: Tab, cfg: &Config) -> Vec<Field> {
    static DEFAULTS: LazyLock<Config> = LazyLock::new(Config::default);
    let mut fields = Vec::new();
    macro_rules! check {
        ($($section:ident { $($key:ident),+ })+) => {{
            $($(if cfg.$section.$key != DEFAULTS.$section.$key {
                fields.push((stringify!($section), stringify!($key)));
            })+)+
        }};
    }
    match tab {
        Tab::Bar => check! { bar { left, right, hidden_clusters, position, other_screens, desktop_corner, gap, shadow, hidden_screens, apps_per_screen, notices_on,
                fullscreen, auto_hide, reveal_delay, slide, wheel, double_click, middle_click, height, icon_size, icon_gap, hidden_status } machine { show } quota { show } },
        Tab::Look => check! {
            appearance { language, size, font_weight, motion, motion_speed, glass, theme, material, background_top,
                background_bottom, corners, thin_border, glass_blur, glass_tint, glass_saturation }
            color { follow_app, accent }
        },
        Tab::Walls => check! { wallpaper { folder } },
        Tab::Pill => check! { pill { shape, edge, reserve_space, hide_after, stay_for_music, icon_only, side_music, open_by, tiles, pages, lyrics_page_removed } clipboard { enabled } },
        Tab::Music => check! { music { lyrics, motion_cover, album_background, cover_quality } },
        Tab::Alerts => {
            check! { pill { notice_seconds, hide_banners, ignored_apps, download_notices } downloads { folder, use_hyperdownload } }
        }
        Tab::Apps => check! {
            dock { magnify, middle_click_closes, labels, split_windows, previews }
            tray { hidden } apps { hidden, icons } coding_time { enabled, apps } screen_time { enabled } dev_ports { extra }
        },
        Tab::Start => check! {
            start { terminal, hidden, pinned_only, project_folders, win_key, alt_tab, alt_tab_this_screen, alt_tab_delay, web_search, search_engines }
            keys { block_win_in_games, win_a, win_b, win_v, win_n, win_s, win_x, ctrl_shift_esc, volume }
            terminal { enabled, shortcut, shell, height, font, font_size }
            screenshot { auto_name, tool, print_screen, shortcut, folder }
        },
        Tab::Ai => {
            check! { github { enabled } t3code { enabled } chat { enabled, shortcut, provider, api, address, model }
            quick_commands { commands } sites { server } }
        }
        Tab::Clock => check! {
            calendar { early_reminder, final_reminder, chime, lunar, week_start }
            clock { twelve_hour, seconds, weekday, two_lines, date, pattern }
            weather { place, latitude, longitude } world_clock { places } news { sources }
        },
        Tab::Memory => {
            check! { ram { zones, excluded, auto, quiet_windows } cleanup { project_days, ignored } }
        }
        Tab::Privacy => check! { task_manager { history } },
        Tab::Hello | Tab::About | Tab::Plugins | Tab::Sort => {}
    }
    fields
}

// Luồng ghi lấy giá trị trong lúc giữ khoá tệp. Chỉ giữ các khoá đã bỏ,
// không sao chép toàn bộ cấu hình hoặc ghi đè thay đổi mới khi hoàn tác.
type Backup = Vec<(Field, Item)>;

#[derive(Clone, Default)]
pub struct PageReset(Arc<OnceLock<Backup>>);

impl PartialEq for PageReset {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for PageReset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PageReset")
    }
}

impl PageReset {
    pub(super) fn apply(&self, doc: &mut DocumentMut, tab: Tab, undo: bool) -> Result<(), String> {
        if undo {
            let Some(backup) = self.0.get() else {
                return Err(crate::t!("Chưa có bản hoàn tác", "Nothing to undo").into());
            };
            for ((section, key), value) in backup {
                let table = table_mut(doc, section)?;
                if !table.contains_key(key) {
                    table.insert(key, value.clone());
                }
            }
        } else {
            let mut backup = Vec::new();
            for (section, key) in changed(tab, &super::parse(&doc.to_string())?) {
                if let Some(value) = table_mut(doc, section)?.remove(key) {
                    backup.push(((section, key), value));
                }
            }
            self.0
                .set(backup)
                .map_err(|_| crate::t!("Đã đặt lại", "Already reset"))?;
        }
        Ok(())
    }
}

#[test]
fn reset_and_undo_preserve_other_pages_and_newer_edits() {
    use super::{Edit, edit, parse};
    let src = "[music]\nlyrics = false # test\nmotion_cover = false\n[pill]\nnotice_seconds = 12\n";
    let backup = PageReset::default();
    let reset = edit(src, &Edit::Page(Tab::Music, backup.clone(), false)).unwrap();
    assert_eq!(parse(&reset).unwrap().music, Config::default().music);
    assert_eq!(parse(&reset).unwrap().pill.notice_seconds, 12);
    let edited = reset.replace("[music]", "[music]\nmotion_cover = true");
    let restored = edit(&edited, &Edit::Page(Tab::Music, backup, true)).unwrap();
    assert!(restored.contains("# test"));
    assert!(!parse(&restored).unwrap().music.lyrics);
    assert!(parse(&restored).unwrap().music.motion_cover);
}
