//! From the headers of NDK 27.2: android/native_activity.h, native_window.h,
//! asset_manager.h, input.h, looper.h and log.h.
#![allow(non_snake_case)]

use std::ffi::{c_char, c_int, c_void};

pub enum ANativeWindow {}
pub enum AInputQueue {}
pub enum AInputEvent {}
pub enum AAssetManager {}
pub enum AAsset {}
pub enum ALooper {}

type Call = Option<unsafe extern "C" fn(*mut ANativeActivity)>;
type WindowCall = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>;
type QueueCall = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>;

#[repr(C)]
pub struct ANativeActivityCallbacks {
    pub onStart: Call,
    pub onResume: Call,
    pub onSaveInstanceState:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    pub onPause: Call,
    pub onStop: Call,
    pub onDestroy: Call,
    pub onWindowFocusChanged: Option<unsafe extern "C" fn(*mut ANativeActivity, c_int)>,
    pub onNativeWindowCreated: WindowCall,
    pub onNativeWindowResized: WindowCall,
    pub onNativeWindowRedrawNeeded: WindowCall,
    pub onNativeWindowDestroyed: WindowCall,
    pub onInputQueueCreated: QueueCall,
    pub onInputQueueDestroyed: QueueCall,
    pub onContentRectChanged: Option<unsafe extern "C" fn(*mut ANativeActivity, *const c_void)>,
    pub onConfigurationChanged: Call,
    pub onLowMemory: Call,
}

#[repr(C)]
pub struct ANativeActivity {
    pub callbacks: *mut ANativeActivityCallbacks,
    pub vm: *mut c_void,
    pub env: *mut c_void,
    pub clazz: *mut c_void,
    pub internalDataPath: *const c_char,
    pub externalDataPath: *const c_char,
    pub sdkVersion: i32,
    pub instance: *mut c_void,
    pub assetManager: *mut AAssetManager,
    pub obbPath: *const c_char,
}

pub const ALOOPER_POLL_CALLBACK: c_int = -2;
pub const AASSET_MODE_BUFFER: c_int = 3;
pub const ANDROID_LOG_INFO: c_int = 4;
pub const ANDROID_LOG_ERROR: c_int = 6;
pub const ANDROID_LOG_FATAL: c_int = 7;

#[link(name = "android")]
unsafe extern "C" {
    pub fn ANativeActivity_finish(activity: *mut ANativeActivity);

    pub fn ANativeWindow_acquire(window: *mut ANativeWindow);
    pub fn ANativeWindow_release(window: *mut ANativeWindow);
    pub fn ANativeWindow_getWidth(window: *mut ANativeWindow) -> i32;
    pub fn ANativeWindow_getHeight(window: *mut ANativeWindow) -> i32;

    pub fn AAssetManager_open(
        manager: *mut AAssetManager,
        name: *const c_char,
        mode: c_int,
    ) -> *mut AAsset;
    pub fn AAsset_getLength64(asset: *mut AAsset) -> i64;
    pub fn AAsset_read(asset: *mut AAsset, to: *mut c_void, count: usize) -> c_int;
    pub fn AAsset_close(asset: *mut AAsset);

    pub fn ALooper_forThread() -> *mut ALooper;
    pub fn AInputQueue_attachLooper(
        queue: *mut AInputQueue,
        looper: *mut ALooper,
        ident: c_int,
        callback: Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>,
        data: *mut c_void,
    );
    pub fn AInputQueue_detachLooper(queue: *mut AInputQueue);
    pub fn AInputQueue_getEvent(queue: *mut AInputQueue, event: *mut *mut AInputEvent) -> i32;
    pub fn AInputQueue_preDispatchEvent(queue: *mut AInputQueue, event: *mut AInputEvent) -> i32;
    pub fn AInputQueue_finishEvent(
        queue: *mut AInputQueue,
        event: *mut AInputEvent,
        handled: c_int,
    );
}

#[link(name = "log")]
unsafe extern "C" {
    pub fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}
