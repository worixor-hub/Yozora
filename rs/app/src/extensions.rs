//! Night task 12: WebView2 browser extensions (Bitwarden & friends).
//!
//! Extensions are per-profile; Yozora's normal tabs all run on the "sites"
//! profile, so that is the one we manage. A hidden controller on the app pane
//! is created lazily the first time the extensions panel opens — it only owns
//! the Profile handle, nobody ever sees it.
//!
//! The environment must be created with `are_browser_extensions_enabled` set
//! (see `create_environment` in main.rs) and the folder handed to
//! `AddBrowserExtension` must be an unpacked extension root containing
//! `manifest.json` (e.g. the Bitwarden browser-extension folder).

use std::{cell::RefCell, path::Path, rc::Rc};

use serde::Serialize;
use windows::{
    core::{HRESULT, Interface, PWSTR},
    Win32::System::Com,
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
// Host-side pieces the `#[completed_callback]` expansion refers to by bare
// name, plus the `#[implement]` attribute its generated structs need.
use webview2_com::{ClosureArg, CompletedClosure, InvokeArg};
use windows_core::implement;

use crate::{App, Fail, R};

// ---------- async completion handlers ----------

#[completed_callback]
pub struct AddExtensionCompletedHandler(
    ICoreWebView2ProfileAddBrowserExtensionCompletedHandler,
    HRESULT,
    Option<ICoreWebView2BrowserExtension>,
);

#[completed_callback]
pub struct ListExtensionsCompletedHandler(
    ICoreWebView2ProfileGetBrowserExtensionsCompletedHandler,
    HRESULT,
    Option<ICoreWebView2BrowserExtensionList>,
);

#[completed_callback]
pub struct EnableCompletedHandler(ICoreWebView2BrowserExtensionEnableCompletedHandler, HRESULT);

#[completed_callback]
pub struct RemoveCompletedHandler(ICoreWebView2BrowserExtensionRemoveCompletedHandler, HRESULT);

// ---------- public data ----------

#[derive(Serialize)]
pub struct ExtInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

// ---------- profile plumbing ----------

/// The "sites" profile of the hidden management controller.
fn profile7(app: &App) -> R<ICoreWebView2Profile7> {
    let ctl = app
        .ext_ctl
        .as_ref()
        .ok_or_else(|| Fail("extensions: controller not ready".into()))?;
    let core13 = ctl.core.cast::<ICoreWebView2_13>()?;
    let profile = unsafe { core13.Profile()? };
    Ok(profile.cast::<ICoreWebView2Profile7>()?)
}

/// Lazily create the hidden "sites" controller; safe to call every time the
/// extensions panel opens.
pub fn ensure_controller(ptr: *mut App) -> R<()> {
    let app = unsafe { &mut *ptr };
    if app.ext_ctl.is_some() {
        return Ok(());
    }
    let env = app
        .env
        .clone()
        .ok_or_else(|| Fail("extensions: no WebView2 environment".into()))?;
    let ctl = crate::create_controller(&env, app.app_pane, Some("sites"), false)?;
    // It only exists to hold the Profile handle — never show it.
    unsafe { ctl.controller.SetIsVisible(false) }?;
    app.ext_ctl = Some(ctl);
    Ok(())
}

// ---------- listing ----------

fn list_raw(profile: ICoreWebView2Profile7) -> R<Vec<ICoreWebView2BrowserExtension>> {
    let got: Rc<RefCell<Option<ICoreWebView2BrowserExtensionList>>> = Rc::new(RefCell::new(None));
    let value = got.clone();
    ListExtensionsCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            profile
                .GetBrowserExtensions(&handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code, list| {
            error_code?;
            *value.borrow_mut() = list;
            Ok(())
        }),
    )
    .map_err(Fail::from)?;
    let list = Rc::try_unwrap(got)
        .map_err(|_| Fail("extensions: list still borrowed".into()))?
        .into_inner()
        .ok_or_else(|| Fail("extensions: no list".into()))?;
    let mut out = Vec::new();
    unsafe {
        let mut n = 0u32;
        list.Count(&mut n)?;
        for i in 0..n {
            out.push(list.GetValueAtIndex(i)?);
        }
    }
    Ok(out)
}

fn pw_to_str(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { Com::CoTaskMemFree(Some(p.0.cast())) };
    s
}

fn info_of(ext: &ICoreWebView2BrowserExtension) -> R<ExtInfo> {
    unsafe {
        let mut id = PWSTR::null();
        let mut name = PWSTR::null();
        ext.Id(&mut id)?;
        ext.Name(&mut name)?;
        let mut en = windows::core::BOOL(0);
        ext.IsEnabled(&mut en)?;
        Ok(ExtInfo {
            id: pw_to_str(id),
            name: pw_to_str(name),
            enabled: en.as_bool(),
        })
    }
}

pub fn list(app: &App) -> R<Vec<ExtInfo>> {
    let profile = profile7(app)?;
    let mut out = Vec::new();
    for ext in list_raw(profile)? {
        out.push(info_of(&ext)?);
    }
    Ok(out)
}

fn find(profile: &ICoreWebView2Profile7, id: &str) -> R<Option<ICoreWebView2BrowserExtension>> {
    for ext in list_raw(profile.clone())? {
        let info = info_of(&ext)?;
        if info.id == id {
            return Ok(Some(ext));
        }
    }
    Ok(None)
}

// ---------- actions ----------

/// Install an unpacked extension folder (must contain manifest.json).
pub fn install(ptr: *mut App, folder: &str) -> R<()> {
    ensure_controller(ptr)?;
    let app = unsafe { &mut *ptr };
    let profile = profile7(app)?;
    let manifest = Path::new(folder).join("manifest.json");
    if !manifest.is_file() {
        return Err(Fail(format!("{} does not contain manifest.json", folder)));
    }
    let folder = folder.to_string();
    AddExtensionCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            let pw = crate::wstr(&folder);
            crate::set_wstr(pw, &folder);
            let r = profile
                .AddBrowserExtension(pw, &handler)
                .map_err(webview2_com::Error::WindowsError);
            crate::free_wstr(pw);
            r
        }),
        Box::new(move |error_code, _ext| {
            error_code?;
            Ok(())
        }),
    )
    .map_err(Fail::from)?;
    Ok(())
}

/// Flip the enabled state of one extension.
pub fn toggle(ptr: *mut App, id: &str) -> R<()> {
    ensure_controller(ptr)?;
    let app = unsafe { &mut *ptr };
    let profile = profile7(app)?;
    let Some(ext) = find(&profile, id)? else {
        return Err(Fail("extension not found".into()));
    };
    let info = info_of(&ext)?;
    EnableCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            ext.Enable(!info.enabled, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code| {
            error_code?;
            Ok(())
        }),
    )
    .map_err(Fail::from)?;
    Ok(())
}

/// Remove one extension from the profile.
pub fn remove(ptr: *mut App, id: &str) -> R<()> {
    ensure_controller(ptr)?;
    let app = unsafe { &mut *ptr };
    let profile = profile7(app)?;
    let Some(ext) = find(&profile, id)? else {
        return Err(Fail("extension not found".into()));
    };
    RemoveCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            ext.Remove(&handler).map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code| {
            error_code?;
            Ok(())
        }),
    )
    .map_err(Fail::from)?;
    Ok(())
}
