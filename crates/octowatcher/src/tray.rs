use octowatcher_core::{engine::Command, store::PendingReview};
use rune::{AppHandle, TrayEvent, TrayIcon, TrayItem, TraySpec};
use semver::Version;

use crate::app::Octowatcher;

const SHOW_ID: &str = "show";
const QUIT_ID: &str = "quit";
const REFRESH_ID: &str = "refresh";
const MUTE_ID: &str = "mute-notifications";
const RESTART_ID: &str = "restart";
const CHECK_UPDATES_ID: &str = "check-updates";
const INSTALL_ID: &str = "install-update";
/// Menu ids for pull requests are their URL behind this prefix, so a click
/// carries everything needed to open it.
const OPEN_PREFIX: &str = "open:";
const MAX_TITLE_CHARS: usize = 60;

/// What the tray menu offers about updates.
pub enum UpdateItem<'a> {
    Check,
    Checking,
    Available(&'a Version),
    Installing(&'a Version),
    Ready(&'a Version),
}

/// The menu bar icon: its menu lists the pull requests waiting on a review,
/// and its title shows how many there are.
pub struct Tray {
    icon: rune::Tray,
}

impl Tray {
    pub fn new(
        handle: AppHandle<Octowatcher>,
        pending: &[PendingReview],
        status: Option<&str>,
        muted: bool,
    ) -> Result<Self, rune::TrayError> {
        let spec = TraySpec::new("octowatcher", "Octowatcher", tray_icon()?)
            .tooltip("Octowatcher")
            .menu_on_primary_click(true)
            .menu(build_menu(pending, UpdateItem::Check, status, muted));
        let icon = rune::Tray::new(spec, move |event| {
            let id = match event {
                TrayEvent::Menu(id) => id,
                TrayEvent::Activate { .. } => SHOW_ID.to_owned(),
                _ => return,
            };
            handle.update(move |s: &mut Octowatcher, tx| match id.as_str() {
                SHOW_ID => s.show_window(),
                MUTE_ID => s.command(Command::ToggleNotificationsMuted, tx),
                REFRESH_ID => s.command(Command::ForceRefresh, tx),
                RESTART_ID => s.restart(tx),
                CHECK_UPDATES_ID => s.command(Command::CheckForUpdates { manual: true }, tx),
                INSTALL_ID => s.command(Command::InstallUpdate, tx),
                QUIT_ID => s.quit(tx),
                id => {
                    if let Some((_, url)) = id
                        .strip_prefix(OPEN_PREFIX)
                        .and_then(|id| id.split_once(':'))
                    {
                        crate::app::open_url(url, tx);
                    }
                }
            });
        })?;
        let tray = Self { icon };
        tray.set_count(pending.len());
        Ok(tray)
    }

    pub fn update(
        &self,
        pending: &[PendingReview],
        update: UpdateItem,
        status: Option<&str>,
        muted: bool,
    ) {
        self.icon
            .set_menu(build_menu(pending, update, status, muted));
        self.set_count(pending.len());
    }

    fn set_count(&self, count: usize) {
        self.icon.set_title(if count == 0 {
            String::new()
        } else {
            count.to_string()
        });
    }
}

fn build_menu(
    pending: &[PendingReview],
    update: UpdateItem,
    status: Option<&str>,
    muted: bool,
) -> Vec<TrayItem> {
    let mut menu = Vec::new();
    if let Some(status) = status {
        menu.push(TrayItem::action("status", status).enabled(false));
    } else if pending.is_empty() {
        menu.push(TrayItem::action("empty", "Nothing waiting on your review.").enabled(false));
    }
    for pr in pending {
        let mut label = format!(
            "{}#{}: {}",
            pr.request_label(),
            pr.number,
            truncate(&pr.title)
        );
        if pr.rereview {
            label.push_str("  (re-review)");
        }
        if pr.is_draft {
            label.push_str("  (draft)");
        }
        menu.push(TrayItem::action(
            format!("{OPEN_PREFIX}{}:{}", pr.account, pr.url),
            label,
        ));
    }
    menu.push(TrayItem::Separator);
    menu.push(TrayItem::action(REFRESH_ID, "Refresh Now"));
    menu.push(TrayItem::action(
        MUTE_ID,
        if muted {
            "Resume Review Notifications"
        } else {
            "Mute Review Notifications"
        },
    ));
    menu.push(match update {
        UpdateItem::Check => TrayItem::action(CHECK_UPDATES_ID, "Check for Updates…"),
        UpdateItem::Checking => {
            TrayItem::action(CHECK_UPDATES_ID, "Checking for Updates…").enabled(false)
        }
        UpdateItem::Available(version) => {
            TrayItem::action(INSTALL_ID, format!("Update to {version}"))
        }
        UpdateItem::Installing(version) => {
            TrayItem::action(INSTALL_ID, format!("Installing {version}…")).enabled(false)
        }
        UpdateItem::Ready(version) => {
            TrayItem::action(RESTART_ID, format!("Restart to Update to {version}"))
        }
    });
    menu.push(TrayItem::action(SHOW_ID, "Open Octowatcher"));
    menu.push(TrayItem::action(QUIT_ID, "Quit Octowatcher"));
    menu
}

fn truncate(title: &str) -> String {
    if title.chars().count() <= MAX_TITLE_CHARS {
        return title.to_string();
    }
    let cut: String = title.chars().take(MAX_TITLE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The pull request glyph with eyes for commits, rendered from
/// `assets/tray.svg`. Black on transparent, used as a template so
/// macOS tints it for light and dark bars. Linux gets a white outline, since
/// the panel's theme can differ from both the desktop and the app preference.
fn tray_icon() -> Result<TrayIcon, rune::TrayError> {
    const PNG: &[u8] = include_bytes!("../../../assets/tray.png");
    let (width, height, rgba) = rune::image::png_rgba_bytes(PNG)
        .ok_or_else(|| rune::TrayError::Backend("invalid tray PNG".into()))?;
    #[cfg(not(target_os = "macos"))]
    let rgba = outlined_glyph(&rgba, width as usize, height as usize);
    Ok(TrayIcon::rgba(width, height, rgba).template(cfg!(target_os = "macos")))
}

/// Composite the black glyph over a two-pixel white halo (about one pixel at
/// usual panel sizes). Preserve antialiasing and transparency outside the halo.
#[cfg(any(test, not(target_os = "macos")))]
fn outlined_glyph(source: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut result = source.to_vec();
    for y in 0..height {
        for x in 0..width {
            let offset = (y * width + x) * 4;
            let mut halo = 0u8;
            for ny in y.saturating_sub(2)..=(y + 2).min(height - 1) {
                for nx in x.saturating_sub(2)..=(x + 2).min(width - 1) {
                    halo = halo.max(source[(ny * width + nx) * 4 + 3]);
                }
            }
            let alpha = source[offset + 3] as f64 / 255.;
            let white = halo as f64 / 255. * (1. - alpha);
            let output_alpha = alpha + white;
            if output_alpha > 0. {
                for channel in 0..3 {
                    result[offset + channel] =
                        ((source[offset + channel] as f64 * alpha + 255. * white) / output_alpha)
                            .round() as u8;
                }
                result[offset + 3] = (output_alpha * 255.).round() as u8;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_keeps_cached_reviews_clickable_while_showing_status() {
        let pending = octowatcher_core::demo::engine(1_800_000_000).tray_reviews();
        assert!(!pending.is_empty());
        let menu = build_menu(&pending, UpdateItem::Checking, Some("Loading"), true);
        assert_eq!(
            menu[0],
            TrayItem::action("status", "Loading").enabled(false)
        );
        for (pr, item) in pending.iter().zip(&menu[1..]) {
            let TrayItem::Action {
                id, enabled: true, ..
            } = item
            else {
                panic!("expected an enabled review link");
            };
            assert_eq!(id, &format!("open:{}:{}", pr.account, pr.url));
        }
        assert!(menu.contains(&TrayItem::action(MUTE_ID, "Resume Review Notifications")));
        assert!(
            menu.contains(
                &TrayItem::action(CHECK_UPDATES_ID, "Checking for Updates…").enabled(false)
            )
        );
    }

    #[test]
    fn linux_glyph_has_contrasting_strokes_for_light_and_dark_panels() {
        let (width, height, source) =
            rune::image::png_rgba_bytes(include_bytes!("../../../assets/tray.png")).unwrap();
        let outlined = outlined_glyph(&source, width as usize, height as usize);
        assert_eq!(outlined.len(), source.len());
        let mut black = 0;
        let mut white = 0;
        let mut transparent = 0;
        for (original, pixel) in source
            .as_chunks::<4>()
            .0
            .iter()
            .zip(outlined.as_chunks::<4>().0.iter())
        {
            if original[3] == 255 {
                assert_eq!(pixel, original, "opaque glyph details are preserved");
            }
            match pixel {
                [0, 0, 0, 255] => black += 1,
                [255, 255, 255, 255] => white += 1,
                [_, _, _, 0] => transparent += 1,
                _ => {}
            }
        }
        assert!(black > 100, "black stroke contrasts against light panels");
        assert!(white > 100, "white outline contrasts against dark panels");
        assert!(transparent > 100, "no opaque background box");
    }

    #[test]
    fn outline_preserves_antialiasing_at_image_edges() {
        let source = [0, 0, 0, 128, 0, 0, 0, 0];
        let outlined = outlined_glyph(&source, 2, 1);
        assert_eq!(&outlined[4..], &[255, 255, 255, 128]);
        assert!(outlined[3] > 128 && outlined[3] < 255);
        assert!(outlined[0] > 0 && outlined[0] < 255);
    }
}
