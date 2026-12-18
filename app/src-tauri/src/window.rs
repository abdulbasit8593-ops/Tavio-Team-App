//! The app's window is an app's window, not a browser's.
//!
//! The page is drawn by the system's web view (WebView2), and a web view comes with a browser's habits: F5 and
//! Ctrl+R load the page again, Ctrl+F finds, Ctrl+P prints, F12 opens the developer tools, Alt+Left goes back, a
//! right-click offers Back, Refresh, Save as, Print and Inspect, a link can open a second window, and another
//! address can be loaded in place of the app. All of that is switched off here, in the web view itself, for a debug
//! build and a release build alike. The page has a second layer for the same things (`app/src/v2/browserGuard.ts`).
//!
//! What stays: every key of text editing in a text field (Ctrl+A, C, V, X, Z, Y, the arrows, Home, End): the web
//! view's own setting leaves those alone. The page gets every key press as before, so the app's own keys work
//! (Ctrl+T, Ctrl+W, Ctrl+Enter, Escape). A text field keeps the web view's menu with nothing but undo, redo, cut,
//! copy, paste and select all. The DevTools Protocol on a debugging port (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`,
//! which the walks use) is not a key or a menu and still works.
//!
//! The window's `additionalBrowserArgs` in `tauri.conf.json` belong to this too: tauri's own defaults
//! (`--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required`,
//! which it only passes when none are set) with `ElasticOverscroll` added to the features that are off: the web
//! view's rubber band when a touchpad scrolls past the end of the page.

use tauri::{Manager, Runtime, Url};

/// Only the app's own pages load in the window: the page server while developing (`build.devUrl`), else the pages
/// built into the app (`tauri.localhost`). A dropped file, a link or a script cannot take the window anywhere else.
pub fn stay_on_the_app<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("stay-on-the-app")
        .on_navigation(|webview, url| is_own_page(webview.app_handle().config().build.dev_url.as_ref(), url))
        .build()
}

/// True for an address of the app's own pages. `dev_url` is the page server's address of this build.
fn is_own_page(dev_url: Option<&Url>, url: &Url) -> bool {
    match dev_url.filter(|_| tauri::is_dev()) {
        Some(dev) => url.origin() == dev.origin(),
        // `http(s)://tauri.localhost` on Windows and Android, `tauri://localhost` elsewhere
        None => match (url.scheme(), url.host_str()) {
            ("http" | "https", Some("tauri.localhost")) | ("tauri", Some("localhost")) => true,
            _ => false,
        },
    }
}

/// Switches the browser's own keys, menu and second windows off in every window of the app. Called once, in `setup`:
/// the windows of `tauri.conf.json` exist by then, and nothing has been pressed yet.
pub fn no_browser_habits<R: Runtime>(app: &tauri::App<R>) {
    #[cfg(windows)]
    for window in app.webview_windows().values() {
        let asked = window.with_webview(|webview| {
            if let Err(e) = unsafe { webview2::guard(&webview.controller()) } {
                eprintln!("the web view's own keys and menu could not be switched off: {e}");
            }
        });
        if let Err(e) = asked {
            eprintln!("the web view's own keys and menu could not be switched off: {e}");
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(windows)]
mod webview2 {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ContextMenuRequestedEventArgs, ICoreWebView2Controller, ICoreWebView2Settings3, ICoreWebView2Settings5,
        ICoreWebView2Settings6, ICoreWebView2_11,
    };
    use webview2_com::{take_pwstr, ContextMenuRequestedEventHandler, NewWindowRequestedEventHandler};
    use windows_core::{Interface, Result, BOOL, PWSTR};

    /// What the web view's menu keeps in a text field, by the web view's own names for its items.
    const TEXT_ITEMS: [&str; 8] = ["undo", "redo", "cut", "copy", "paste", "pasteAndMatchStyle", "pasteAsPlainText", "selectAll"];

    pub unsafe fn guard(controller: &ICoreWebView2Controller) -> Result<()> {
        let webview = controller.CoreWebView2()?;
        let settings = webview.Settings()?;
        // The browser's own keys: reload, find, print, save, view source, downloads, zoom, back and forward, the
        // developer tools, caret browsing, a keyboard's browser keys. The keys of text editing stay on by this
        // setting's own rule, and the page still gets every key press.
        if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
            s.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        // Ctrl + wheel and Ctrl + plus or minus, two fingers pinched, a swipe that goes back, and the line at the
        // bottom that shows a link's address. (tauri switches these off too while its own settings are left alone.)
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        if let Ok(s) = settings.cast::<ICoreWebView2Settings5>() {
            s.SetIsPinchZoomEnabled(false)?;
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings6>() {
            s.SetIsSwipeNavigationEnabled(false)?;
        }

        // The handlers stay for the web view's whole life, so their tokens are not kept.
        let mut token = 0i64;
        // The right-click menu: nowhere but in a text field, and there only the items of text editing.
        match webview.cast::<ICoreWebView2_11>() {
            Ok(webview) => webview.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(Box::new(|_, args| match args {
                    Some(args) => unsafe { text_menu_only(&args) },
                    None => Ok(()),
                })),
                &mut token,
            )?,
            // a web view too old to change its menu has none at all
            Err(_) => settings.SetAreDefaultContextMenusEnabled(false)?,
        }
        // Nothing opens a second window (a link with Shift or the wheel button, a script): the request ends here.
        webview.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| match args {
                Some(args) => unsafe { args.SetHandled(true) },
                None => Ok(()),
            })),
            &mut token,
        )?;
        Ok(())
    }

    /// Takes everything but the text editing items out of the menu that is about to open. Outside a text field, or
    /// with nothing left, no menu opens.
    unsafe fn text_menu_only(args: &ICoreWebView2ContextMenuRequestedEventArgs) -> Result<()> {
        let mut editable = BOOL(0);
        args.ContextMenuTarget()?.IsEditable(&mut editable)?;
        let items = args.MenuItems()?;
        let mut count = 0u32;
        items.Count(&mut count)?;
        let mut kept = 0;
        for i in (0..count).rev() {
            let mut name = PWSTR::null();
            items.GetValueAtIndex(i)?.Name(&mut name)?;
            if editable.as_bool() && TEXT_ITEMS.contains(&take_pwstr(name).as_str()) {
                kept += 1;
            } else {
                items.RemoveValueAtIndex(i)?;
            }
        }
        if kept == 0 {
            args.SetHandled(true)?;
        }
        Ok(())
    }
}
