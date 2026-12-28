use crate::{
    log::end_at_panic,
    ndk::{self, ANativeActivity, ANativeWindow},
    post::Post,
};
use raw_window_handle::{
    AndroidNdkWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};
use std::{
    ffi::{CStr, CString, OsStr, c_int, c_void},
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::Arc,
    thread::{Builder, JoinHandle},
    time::Duration,
};
use taktvale_shell::Event;

#[derive(PartialEq, Eq, Debug)]
pub struct Window(NonNull<ANativeWindow>);
// SAFETY: Any thread may use an ANativeWindow, and it counts its references.
unsafe impl Send for Window {}
// SAFETY: As above.
unsafe impl Sync for Window {}

impl Window {
    /// # Safety
    /// The window is alive.
    unsafe fn new(raw: *mut ANativeWindow) -> Option<Self> {
        let raw = NonNull::new(raw)?;
        // SAFETY: As the caller promised. `drop` gives the reference back.
        unsafe { ndk::ANativeWindow_acquire(raw.as_ptr()) };
        Some(Self(raw))
    }
    fn size(&self) -> [u32; 2] {
        let raw = self.0.as_ptr();
        // SAFETY: This object holds a reference. An error is negative.
        let of = unsafe {
            [
                ndk::ANativeWindow_getWidth(raw),
                ndk::ANativeWindow_getHeight(raw),
            ]
        };
        of.map(|v| v.max(0) as u32)
    }
}
impl Clone for Window {
    fn clone(&self) -> Self {
        // SAFETY: This object holds a reference. `drop` gives the new one back.
        unsafe { ndk::ANativeWindow_acquire(self.0.as_ptr()) };
        Self(self.0)
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: The reference belongs to this object.
        unsafe { ndk::ANativeWindow_release(self.0.as_ptr()) }
    }
}
impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(self.0.cast()));
        // SAFETY: The window lives as long as the reference.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

struct Assets(NonNull<ndk::AAssetManager>);
// SAFETY: asset_manager.h allows several threads to share it. It lives until
// `onDestroy` returns, which waits for the game.
unsafe impl Send for Assets {}
// SAFETY: As above.
unsafe impl Sync for Assets {}

struct Asset(NonNull<ndk::AAsset>);
impl Drop for Asset {
    fn drop(&mut self) {
        // SAFETY: It was opened once, and nobody else closes it.
        unsafe { ndk::AAsset_close(self.0.as_ptr()) }
    }
}

pub struct Shell {
    post: Arc<Post<Window>>,
    assets: Assets,
    folder: PathBuf,
}

impl taktvale_shell::Shell for Shell {
    type Window = Window;

    fn next(&mut self, wait: Option<Duration>) -> Option<Event<Window>> {
        self.post.next(wait)
    }
    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let path = CString::new(name)?;
        // SAFETY: The manager is alive, see `Assets`, and the name terminated.
        let asset = unsafe {
            let raw = self.assets.0.as_ptr();
            ndk::AAssetManager_open(raw, path.as_ptr(), ndk::AASSET_MODE_BUFFER)
        };
        let none = || io::Error::new(io::ErrorKind::NotFound, format!("no asset {name}"));
        let asset = Asset(NonNull::new(asset).ok_or_else(none)?);
        // SAFETY: The asset is open.
        let length = unsafe { ndk::AAsset_getLength64(asset.0.as_ptr()) };
        let mut bytes = vec![0; length as usize];
        let mut to = &mut bytes[..];
        while !to.is_empty() {
            // SAFETY: The call writes at most as many bytes as it is told.
            let read =
                unsafe { ndk::AAsset_read(asset.0.as_ptr(), to.as_mut_ptr().cast(), to.len()) };
            match usize::try_from(read) {
                Ok(read @ 1..) => to = &mut to[read..],
                _ => return Err(io::Error::other(format!("{name} ends too early"))),
            }
        }
        Ok(bytes)
    }
    fn folder(&self) -> &Path {
        &self.folder
    }
}

/// What the thread of the system knows about one activity.
struct Host {
    post: Arc<Post<Window>>,
    game: Option<JoinHandle<()>>,
    window: Option<Window>,
    size: [u32; 2],
    resumed: bool,
    focused: bool,
    active: bool,
}
impl Host {
    fn look(&mut self) {
        let size = self.window.as_ref().map(Window::size);
        if let Some(size) = size.filter(|s| *s != self.size) {
            self.size = size;
            self.post.send(Event::Resized(size))
        }
    }
    fn weigh(&mut self) {
        let active = self.resumed && self.focused;
        if active != self.active {
            self.active = active;
            self.post.send(Event::Active(active))
        }
    }
}

struct Finish(*mut ANativeActivity);
// SAFETY: `ANativeActivity_finish` may be called from any thread. The activity
// lives until `onDestroy` returns, which waits for the game.
unsafe impl Send for Finish {}
impl Finish {
    fn now(self) {
        // SAFETY: As above.
        unsafe { ndk::ANativeActivity_finish(self.0) }
    }
}

/// Runs the game on a thread of its own until it returns, then finishes the
/// activity. It may be called again in the same process, also while the game of
/// an older activity still runs.
///
/// # Safety
/// Only `ANativeActivity_onCreate` may call it, once, with its activity.
pub unsafe fn create(
    activity: *mut ANativeActivity,
    game: impl FnOnce(&mut Shell) + Send + 'static,
) {
    end_at_panic();
    let post = Arc::new(Post::new());
    // SAFETY: The system fills the structure before the call and keeps it until
    // `onDestroy` returns.
    let (callbacks, mut shell) = unsafe {
        let a = &*activity;
        let folder = CStr::from_ptr(a.internalDataPath).to_bytes();
        let shell = Shell {
            post: post.clone(),
            assets: Assets(NonNull::new(a.assetManager).expect("an asset manager")),
            folder: OsStr::from_bytes(folder).into(),
        };
        (&mut *a.callbacks, shell)
    };
    let finish = Finish(activity);
    let game = Builder::new().name("game".into()).spawn(move || {
        game(&mut shell);
        shell.post.end();
        finish.now()
    });
    let host = Box::new(Host {
        post,
        game: Some(game.expect("a thread for the game")),
        window: None,
        size: [0; 2],
        resumed: false,
        focused: false,
        active: false,
    });
    // SAFETY: As above. `destroyed` takes the box back.
    unsafe { (*activity).instance = Box::into_raw(host).cast() };
    callbacks.onResume = Some(resumed);
    callbacks.onPause = Some(paused);
    callbacks.onDestroy = Some(destroyed);
    callbacks.onWindowFocusChanged = Some(focused);
    callbacks.onNativeWindowCreated = Some(window_created);
    callbacks.onNativeWindowResized = Some(window_changed);
    callbacks.onNativeWindowRedrawNeeded = Some(window_changed);
    callbacks.onNativeWindowDestroyed = Some(window_destroyed);
    callbacks.onInputQueueCreated = Some(queue_created);
    callbacks.onInputQueueDestroyed = Some(queue_destroyed);
    callbacks.onContentRectChanged = Some(content_changed);
    callbacks.onConfigurationChanged = Some(configuration_changed)
}

/// # Safety
/// Only for the callbacks, which the system calls one after the other on one
/// thread.
unsafe fn host<'a>(activity: *mut ANativeActivity) -> &'a mut Host {
    // SAFETY: `create` stored the box, and `destroyed` is the last callback.
    unsafe { &mut *(*activity).instance.cast() }
}

unsafe extern "C" fn resumed(activity: *mut ANativeActivity) {
    // SAFETY: This is a callback.
    let host = unsafe { host(activity) };
    host.resumed = true;
    host.weigh()
}
unsafe extern "C" fn paused(activity: *mut ANativeActivity) {
    // SAFETY: This is a callback.
    let host = unsafe { host(activity) };
    host.resumed = false;
    host.weigh()
}
unsafe extern "C" fn focused(activity: *mut ANativeActivity, has: c_int) {
    // SAFETY: This is a callback.
    let host = unsafe { host(activity) };
    host.focused = has != 0;
    host.weigh()
}

unsafe extern "C" fn window_created(activity: *mut ANativeActivity, raw: *mut ANativeWindow) {
    // SAFETY: This is a callback, and the window is alive during it.
    let (host, window) = unsafe { (host(activity), Window::new(raw)) };
    if let Some(window) = window {
        host.window = Some(window.clone());
        host.post.send(Event::Shown(window));
        host.size = [0; 2];
        host.look()
    }
}
unsafe extern "C" fn window_changed(activity: *mut ANativeActivity, _: *mut ANativeWindow) {
    // SAFETY: This is a callback.
    unsafe { host(activity) }.look()
}
unsafe extern "C" fn window_destroyed(activity: *mut ANativeActivity, _: *mut ANativeWindow) {
    // SAFETY: This is a callback.
    let host = unsafe { host(activity) };
    host.window = None;
    host.post.take_window()
}
unsafe extern "C" fn content_changed(activity: *mut ANativeActivity, _: *const c_void) {
    // SAFETY: This is a callback.
    unsafe { host(activity) }.look()
}
unsafe extern "C" fn configuration_changed(activity: *mut ANativeActivity) {
    // SAFETY: This is a callback.
    unsafe { host(activity) }.look()
}

unsafe extern "C" fn queue_created(_: *mut ANativeActivity, queue: *mut ndk::AInputQueue) {
    // SAFETY: The thread of the callbacks has a looper, and the queue is
    // detached from it before it goes.
    unsafe {
        let (looper, ident) = (ndk::ALooper_forThread(), ndk::ALOOPER_POLL_CALLBACK);
        ndk::AInputQueue_attachLooper(queue, looper, ident, Some(drain), queue.cast())
    }
}
unsafe extern "C" fn queue_destroyed(_: *mut ANativeActivity, queue: *mut ndk::AInputQueue) {
    // SAFETY: The queue lives until this returns.
    unsafe { ndk::AInputQueue_detachLooper(queue) }
}
/// Says of every event that nobody used it, so the system does what it does by
/// itself, such as going back.
unsafe extern "C" fn drain(_: c_int, _: c_int, queue: *mut c_void) -> c_int {
    let (queue, mut event) = (queue.cast(), std::ptr::null_mut());
    // SAFETY: The looper calls this only while the queue is attached. An event
    // that `preDispatchEvent` keeps comes back later.
    unsafe {
        while ndk::AInputQueue_getEvent(queue, &mut event) >= 0 {
            if ndk::AInputQueue_preDispatchEvent(queue, event) == 0 {
                ndk::AInputQueue_finishEvent(queue, event, 0)
            }
        }
    }
    1
}

unsafe extern "C" fn destroyed(activity: *mut ANativeActivity) {
    // SAFETY: This is the last callback, so nobody uses the box after it.
    let mut host: Box<Host> = unsafe { Box::from_raw((*activity).instance.cast()) };
    host.post.send(Event::Stop);
    if let Some(game) = host.game.take() {
        let _ = game.join();
    }
}
