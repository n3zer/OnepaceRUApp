use anyhow::Result;

use super::Viewport;

#[derive(Clone, Copy)]
pub(super) struct Surface {
    #[cfg(windows)]
    handle: isize,
}

impl Surface {
    #[cfg(windows)]
    pub fn id(self) -> Option<u32> {
        Some(self.handle as u32)
    }

    #[cfg(not(windows))]
    pub fn id(self) -> Option<u32> {
        None
    }
}

#[cfg(not(windows))]
pub(super) async fn position(
    _: &tauri::WebviewWindow,
    _: Option<Surface>,
    _: Viewport,
) -> Result<Surface> {
    Ok(Surface {})
}

#[cfg(windows)]
pub(super) async fn position(
    window: &tauri::WebviewWindow,
    existing: Option<Surface>,
    rect: Viewport,
) -> Result<Surface> {
    use anyhow::Context;
    use std::{io, ptr};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_TOP, SWP_HIDEWINDOW, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SetWindowPos, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
        },
    };
    const STATIC: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];

    let parent = window.hwnd()?.0 as isize;
    let (tx, rx) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let result = (|| -> io::Result<Surface> {
            let hwnd = if let Some(surface) = existing {
                surface.handle as HWND
            } else {
                // SAFETY: the parent HWND belongs to this Tauri window and the
                // child is created on the UI thread with a built-in Win32 class.
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        STATIC.as_ptr(),
                        ptr::null(),
                        WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                        rect.x,
                        rect.y,
                        rect.width,
                        rect.height,
                        parent as HWND,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null(),
                    )
                };
                if hwnd.is_null() {
                    return Err(io::Error::last_os_error());
                }
                hwnd
            };
            // SAFETY: the video surface is owned by this thread. Keep it above
            // WebView2 only within the dedicated video viewport.
            if unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    SWP_NOACTIVATE
                        | if rect.hidden {
                            SWP_HIDEWINDOW
                        } else {
                            SWP_SHOWWINDOW
                        },
                )
            } == 0
            {
                let error = io::Error::last_os_error();
                if existing.is_none() {
                    unsafe { DestroyWindow(hwnd) };
                }
                return Err(error);
            }
            Ok(Surface {
                handle: hwnd as isize,
            })
        })();
        let _ = tx.send(result);
    })?;
    rx.await
        .context("The native video surface was closed")?
        .context("Could not position the native video surface")
}

#[cfg(windows)]
pub(super) fn destroy(window: &tauri::WebviewWindow, surface: Surface) {
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::DestroyWindow};
    let handle = surface.handle;
    let _ = window.run_on_main_thread(move || {
        // SAFETY: the child window was created by position() on the main UI thread.
        unsafe { DestroyWindow(handle as HWND) };
    });
}

#[cfg(not(windows))]
pub(super) fn destroy(_window: &tauri::WebviewWindow, _surface: Surface) {}
