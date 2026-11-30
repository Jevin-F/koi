//! New releases: looked for at startup and once a day, each announced once
//! in the main window. On request the release is downloaded and unpacked,
//! then swapped in when the user restarts Koi or next quits it.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Sizable, WindowExt, h_flex};
use gpui_kit::*;
use koi_core::AppPaths;
use koi_core::update::{self, Release, Version, install};
use rust_i18n::t;

use crate::{APP_NAME, main_window, settings};

/// Wait after startup before the first look, so it does not compete with
/// restoring sessions.
const FIRST_CHECK: Duration = Duration::from_secs(10);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Identifies the update notifications, so each replaces the previous one.
struct UpdateNotice;

/// When an unpacked release is swapped in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Install {
    /// Not asked for yet.
    Undecided,
    /// When Koi quits.
    OnQuit,
    /// Now, opening Koi again afterwards.
    Restart,
}

enum State {
    Idle,
    Downloading,
    /// The new app is unpacked and waiting to be swapped in.
    Ready {
        app: PathBuf,
        install: Install,
    },
}

struct Updater {
    paths: AppPaths,
    state: State,
    _checks: Task<()>,
    _quit: Subscription,
}

impl Global for Updater {}

/// Starts looking for releases while the setting allows it, and installs a
/// requested update when Koi quits.
pub fn init(paths: AppPaths, cx: &mut App) {
    let checks = cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_CHECK).await;
        loop {
            cx.update(|cx| {
                if settings::get(cx).check_updates {
                    check(false, cx);
                }
            });
            cx.background_executor().timer(CHECK_INTERVAL).await;
        }
    });
    let quit = cx.on_app_quit(|cx| {
        install_on_quit(cx);
        async {}
    });
    cx.set_global(Updater {
        paths,
        state: State::Idle,
        _checks: checks,
        _quit: quit,
    });
}

/// Looks for a release now, telling the outcome even when Koi is current.
pub fn check_now(cx: &mut App) {
    check(true, cx);
}

/// Looks for the latest release in the background. A `manual` check always
/// shows what it found; otherwise only a release not announced before is.
fn check(manual: bool, cx: &mut App) {
    let found = cx.background_spawn(async { update::latest_release() });
    cx.spawn(async move |cx| {
        let found = found.await;
        cx.update(|cx| match found {
            Ok(release) => found_release(release, manual, cx),
            Err(error) if manual => notify(
                Notification::error(t!("update.check_failed", error = error)),
                cx,
            ),
            Err(_) => {}
        });
    })
    .detach();
}

fn found_release(release: Release, manual: bool, cx: &mut App) {
    let current = Version::current();
    if release.version <= current {
        if manual {
            let message = t!("update.current", app = APP_NAME, version = current);
            notify(Notification::success(message), cx);
        }
        return;
    }
    let notified = settings::get(cx).notified_version.clone();
    if !manual && !update::should_notify(current, release.version, notified.as_deref()) {
        return;
    }
    let version = release.version.to_string();
    // Announced once: neither updating nor skipping brings it back.
    let _ = settings::update(cx, |settings| {
        settings.notified_version = Some(version);
    });
    notify(announcement(release), cx);
}

/// Offers to update to `release` or skip it.
fn announcement(release: Release) -> Notification {
    let title = t!(
        "update.available",
        app = APP_NAME,
        version = release.version
    );
    let message = t!("update.current_version", version = Version::current());
    Notification::info(message)
        .id::<UpdateNotice>()
        .title(title)
        .autohide(false)
        .content(move |_, _, cx| {
            let notice = cx.entity().downgrade();
            buttons(
                (t!("update.update").into(), {
                    let notice = notice.clone();
                    move |window: &mut Window, cx: &mut App| {
                        dismiss(&notice, window, cx);
                        download(release, window, cx);
                    }
                }),
                (
                    t!("update.skip").into(),
                    move |window: &mut Window, cx: &mut App| {
                        dismiss(&notice, window, cx);
                    },
                ),
            )
        })
}

/// Downloads and unpacks `release` in the background. Where Koi cannot
/// replace itself, the release page is opened instead.
fn download(release: Release, window: &mut Window, cx: &mut App) {
    if matches!(cx.global::<Updater>().state, State::Downloading) {
        return;
    }
    let bundle = std::env::current_exe()
        .ok()
        .and_then(|executable| install::bundle_of(&executable))
        .filter(|bundle| install::can_replace(bundle));
    if bundle.is_none() {
        cx.open_url(&release.page());
        let message = t!("update.manual", app = APP_NAME);
        window.push_notification(Notification::warning(message), cx);
        return;
    };
    let version = release.version;
    let dir = cx
        .global::<Updater>()
        .paths
        .update_dir(&version.to_string());
    if let Some(app) = install::unpacked(&dir) {
        return ready(app, version, window, cx);
    }
    cx.global_mut::<Updater>().state = State::Downloading;
    let message = t!("update.downloading", app = APP_NAME, version = version);
    window.push_notification(Notification::info(message).id::<UpdateNotice>(), cx);
    let prepared = cx.background_spawn(async move { install::prepare(&release, &dir) });
    cx.spawn(async move |cx| {
        let prepared = prepared.await;
        cx.update(|cx| {
            main_window::update_workspace(cx, |_, window, cx| match prepared {
                Ok(app) => ready(app, version, window, cx),
                Err(error) => {
                    cx.global_mut::<Updater>().state = State::Idle;
                    let message = t!("update.download_failed", error = error);
                    window.push_notification(Notification::error(message).id::<UpdateNotice>(), cx);
                }
            });
        });
    })
    .detach();
}

/// Records the unpacked `app` and asks when to install it.
fn ready(app: PathBuf, version: Version, window: &mut Window, cx: &mut App) {
    cx.global_mut::<Updater>().state = State::Ready {
        app,
        install: Install::Undecided,
    };
    let title = t!("update.ready", app = APP_NAME, version = version);
    let notice = Notification::success(t!("update.ready_detail"))
        .id::<UpdateNotice>()
        .title(title)
        .autohide(false)
        .content(|_, _, cx| {
            let notice = cx.entity().downgrade();
            buttons(
                (t!("update.restart").into(), {
                    let notice = notice.clone();
                    move |window: &mut Window, cx: &mut App| {
                        dismiss(&notice, window, cx);
                        choose(Install::Restart, cx);
                        // Quitting asks about unsaved files in this window,
                        // so it waits until this click is handled.
                        cx.defer(main_window::quit);
                    }
                }),
                (
                    t!("update.on_quit").into(),
                    move |window: &mut Window, cx: &mut App| {
                        dismiss(&notice, window, cx);
                        choose(Install::OnQuit, cx);
                    },
                ),
            )
        });
    window.push_notification(notice, cx);
}

fn choose(choice: Install, cx: &mut App) {
    if let State::Ready { install, .. } = &mut cx.global_mut::<Updater>().state {
        *install = choice;
    }
}

/// Hands the unpacked app to the script that swaps it in once Koi exits.
fn install_on_quit(cx: &mut App) {
    let State::Ready { app, install } = &cx.global::<Updater>().state else {
        return;
    };
    if *install == Install::Undecided {
        return;
    }
    let bundle = std::env::current_exe()
        .ok()
        .and_then(|executable| install::bundle_of(&executable));
    if let Some(bundle) = bundle {
        // Nothing is left to report a failure in.
        let _ = install::install_after_exit(
            std::process::id(),
            &bundle,
            app,
            *install == Install::Restart,
        );
    }
}

/// A primary and a plain button side by side, each with its action.
fn buttons(
    (primary, on_primary): (SharedString, impl Fn(&mut Window, &mut App) + 'static),
    (other, on_other): (SharedString, impl Fn(&mut Window, &mut App) + 'static),
) -> AnyElement {
    h_flex()
        .mt_2()
        .gap_2()
        .child(
            Button::new("update-primary")
                .primary()
                .small()
                .label(primary)
                .cursor_pointer()
                .on_click(move |_, window, cx| on_primary(window, cx)),
        )
        .child(
            Button::new("update-other")
                .outline()
                .small()
                .label(other)
                .cursor_pointer()
                .on_click(move |_, window, cx| on_other(window, cx)),
        )
        .into_any_element()
}

fn dismiss(notice: &WeakEntity<Notification>, window: &mut Window, cx: &mut App) {
    notice
        .update(cx, |notice, cx| notice.dismiss(window, cx))
        .ok();
}

/// Shows `notification` in the main window.
fn notify(notification: Notification, cx: &mut App) {
    main_window::update_workspace(cx, |_, window, cx| {
        window.push_notification(notification.id::<UpdateNotice>(), cx);
    });
}
