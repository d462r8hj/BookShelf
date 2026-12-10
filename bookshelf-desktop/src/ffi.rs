//! C ABI for the Windows app: one JSON dispatcher.
//!
//! `bs_init` opens the state once. `bs_call(method, args)` takes a JSON object
//! and returns `{"ok": …}` or `{"err": {…}}`; free the result with `bs_free`.
//! All calls block, so call them off the UI thread.

use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

use bookshelf_core::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{Desktop, i18n};

static DESKTOP: OnceLock<Desktop> = OnceLock::new();

fn text(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: the caller passes a valid, NUL-terminated UTF-8 string.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn out(value: Value) -> *mut c_char {
    CString::new(value.to_string())
        .unwrap_or_default()
        .into_raw()
}

/// Opens the state. Returns `{"ok": null}` or an error; later calls do nothing.
#[unsafe(no_mangle)]
pub extern "C" fn bs_init(
    data_dir: *const c_char,
    cache_dir: *const c_char,
    device: *const c_char,
    language: *const c_char,
) -> *mut c_char {
    i18n::set_language(&text(language));
    if DESKTOP.get().is_some() {
        return out(json!({ "ok": null }));
    }
    match Desktop::new(text(data_dir), text(cache_dir), &text(device)) {
        Ok(desktop) => {
            let _ = DESKTOP.set(desktop);
            out(json!({ "ok": null }))
        }
        Err(error) => out(json!({ "err": error })),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bs_call(method: *const c_char, args: *const c_char) -> *mut c_char {
    let method = text(method);
    let args: Value = serde_json::from_str(&text(args)).unwrap_or(Value::Null);
    let result = std::panic::catch_unwind(|| dispatch(&method, &args));
    out(match result {
        Ok(Ok(value)) => json!({ "ok": value }),
        Ok(Err(error)) => json!({ "err": error, "message": crate::error_text(&error) }),
        Err(_) => json!({ "err": { "kind": "invalid", "detail": "panic" } }),
    })
}

/// Frees a string returned by this library.
#[unsafe(no_mangle)]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn bs_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: `ptr` came from `CString::into_raw` in this library.
        drop(unsafe { CString::from_raw(ptr) });
    }
}

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, CoreError> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null)).map_err(|e| {
        CoreError::Invalid {
            detail: format!("{key}: {e}"),
        }
    })
}

fn to<T: serde::Serialize>(value: T) -> Result<Value, CoreError> {
    Ok(serde_json::to_value(value)?)
}

fn dispatch(method: &str, args: &Value) -> Result<Value, CoreError> {
    if method == "strings" {
        return to(i18n::all());
    }
    if method == "normalizeUrl" {
        return to(normalize_server_url(arg(args, "url")?));
    }
    let d = DESKTOP.get().ok_or(CoreError::Invalid {
        detail: "bs_init not called".into(),
    })?;
    let book = || arg::<Book>(args, "book");
    match method {
        "servers" => to(d.servers()),
        "newServerId" => to(new_server_id()),
        "secret" => to(d.secret(&arg::<String>(args, "id")?)),
        "kosyncSecret" => to(d.kosync_secret(&arg::<String>(args, "id")?)),
        "saveServer" => to(d.save_server(
            arg(args, "server")?,
            arg(args, "secret")?,
            arg(args, "kosync")?,
        )?),
        "removeServer" => to(d.remove_server(&arg::<String>(args, "id")?)?),
        "home" => to(d.home()),
        "readingNow" => to(crate::views(d.reading_now())),
        "catalog" => to(d.catalog(&arg::<String>(args, "serverId")?, arg(args, "ref")?)?),
        "search" => to(d.search(&arg::<String>(args, "query")?)),
        "searchLibrary" => to(crate::views(
            d.search_library(&arg::<String>(args, "query")?),
        )),
        "entries" => to(crate::views(d.library().entries())),
        "entry" => to(d
            .library()
            .entry(arg(args, "id")?)
            .map(crate::EntryView::from)),
        "downloadedIds" => to(d.library().downloaded_ids()),
        "downloadsSize" => to(d.library().downloads_size()),
        "refresh" => to(d.refresh(book()?)),
        "setFinished" => to(d.set_finished(book()?, arg(args, "finished")?)?),
        "addToLibrary" => to(d.library().add(book()?)?),
        "removeFromLibrary" => to(d.library().remove(arg(args, "id")?)?),
        "cover" => to(d.cover_path(&book()?)),
        "download" => to(d.download(&book()?)?),
        "downloadProgress" => to(d.download_progress()),
        "cancelDownload" => {
            d.cancel_download(&arg::<String>(args, "id")?);
            Ok(Value::Null)
        }
        "removeDownload" => to(d.library().remove_download(arg(args, "id")?)?),
        "deleteAllLocalFiles" => to(d.delete_all_local_files()?),
        "open" => to(d.open(&book()?)?),
        "isLocal" => to(d.library().local_file(book()?).is_some()),
        "formatName" => to(format_display_name(book_format(&book()?))),
        "refTitle" => to(crate::ref_title(&arg(args, "ref")?)),
        "label" => to(crate::label_text(
            arg(args, "label")?,
            arg::<Option<String>>(args, "title")?.as_deref(),
        )),
        _ => Err(CoreError::Invalid {
            detail: format!("unknown method {method}"),
        }),
    }
}
