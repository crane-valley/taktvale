use raw_window_handle::{
    AndroidNdkWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};
use std::{
    ffi::c_void,
    io::{Error, Result},
    ptr::{NonNull, null_mut},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// From media/NdkImageReader.h, media/NdkImage.h, android/native_window.h and
/// android/hardware_buffer.h of NDK 27.2.
mod ndk {
    use std::ffi::{c_int, c_void};

    pub enum AImageReader {}
    pub enum AImage {}
    #[repr(C)]
    pub struct AImageReader_ImageListener {
        pub context: *mut c_void,
        pub on_image_available: Option<unsafe extern "C" fn(*mut c_void, *mut AImageReader)>,
    }
    pub const RGBA_8888: i32 = 1;
    pub const CPU_READ_OFTEN: u64 = 3;

    #[link(name = "mediandk")]
    unsafe extern "C" {
        pub fn AImageReader_newWithUsage(
            width: i32,
            height: i32,
            format: i32,
            usage: u64,
            max_images: i32,
            reader: *mut *mut AImageReader,
        ) -> c_int;
        pub fn AImageReader_delete(reader: *mut AImageReader);
        pub fn AImageReader_getWindow(reader: *mut AImageReader, window: *mut *mut c_void)
        -> c_int;
        pub fn AImageReader_setImageListener(
            reader: *mut AImageReader,
            listener: *mut AImageReader_ImageListener,
        ) -> c_int;
        pub fn AImageReader_acquireLatestImage(
            reader: *mut AImageReader,
            image: *mut *mut AImage,
        ) -> c_int;
        pub fn AImage_delete(image: *mut AImage);
        pub fn AImage_getWidth(image: *const AImage, width: *mut i32) -> c_int;
        pub fn AImage_getHeight(image: *const AImage, height: *mut i32) -> c_int;
        pub fn AImage_getPlaneRowStride(image: *const AImage, plane: c_int, row: *mut i32)
        -> c_int;
        pub fn AImage_getPlaneData(
            image: *const AImage,
            plane: c_int,
            data: *mut *mut u8,
            length: *mut c_int,
        ) -> c_int;
    }
    #[link(name = "android")]
    unsafe extern "C" {
        pub fn ANativeWindow_setBuffersGeometry(
            window: *mut c_void,
            width: i32,
            height: i32,
            format: i32,
        ) -> i32;
    }
}

const IMAGES: i32 = 4;

fn done(code: i32, what: &str) -> Result<()> {
    match code {
        0 => Ok(()),
        _ => Err(Error::other(format!("{what}: media status {code}"))),
    }
}

struct Image(NonNull<ndk::AImage>);
// SAFETY: An image belongs to no thread. The mutex of the reader guards it.
unsafe impl Send for Image {}
impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: The image was acquired once, and the reader is still there.
        unsafe { ndk::AImage_delete(self.0.as_ptr()) }
    }
}

type Last = Mutex<Option<Image>>;
fn lock(last: &Last) -> MutexGuard<'_, Option<Image>> {
    last.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe extern "C" fn arrived(last: *mut c_void, reader: *mut ndk::AImageReader) {
    let mut image = null_mut();
    // SAFETY: `last` is the list that `Reader::new` gave, which goes after the
    // reader. `image` is written by the call.
    let last = unsafe {
        ndk::AImageReader_acquireLatestImage(reader, &mut image);
        &*last.cast::<Last>()
    };
    if let Some(image) = NonNull::new(image) {
        *lock(last) = Some(Image(image))
    }
}

/// A window without an activity. It keeps the last picture that was presented.
pub struct Reader {
    raw: NonNull<ndk::AImageReader>,
    window: NonNull<c_void>,
    size: Mutex<[u32; 2]>,
    last: Box<Last>,
}

impl Reader {
    pub fn new(size: [u32; 2]) -> Result<Self> {
        let [w, h] = size.map(|v| v as i32);
        let (mut raw, mut window) = (null_mut(), null_mut());
        let last: Box<Last> = Box::default();
        let mut listener = ndk::AImageReader_ImageListener {
            context: (&raw const *last).cast_mut().cast(),
            on_image_available: Some(arrived),
        };
        // SAFETY: The calls write through pointers to live variables. The
        // listener is copied, and what it points to goes after the reader.
        unsafe {
            let (format, usage) = (ndk::RGBA_8888, ndk::CPU_READ_OFTEN);
            let made = ndk::AImageReader_newWithUsage(w, h, format, usage, IMAGES, &mut raw);
            done(made, "image reader")?;
            done(ndk::AImageReader_getWindow(raw, &mut window), "its window")?;
            let heard = ndk::AImageReader_setImageListener(raw, &mut listener);
            done(heard, "its listener")?
        }
        let none = || Error::other("an image reader without a window");
        Ok(Self {
            raw: NonNull::new(raw).ok_or_else(none)?,
            window: NonNull::new(window).ok_or_else(none)?,
            size: Mutex::new(size),
            last,
        })
    }
    pub fn resize(&self, size: [u32; 2]) -> Result<()> {
        let [w, h] = size.map(|v| v as i32);
        let window = self.window.as_ptr();
        // SAFETY: The window belongs to the reader.
        let set = unsafe { ndk::ANativeWindow_setBuffersGeometry(window, w, h, ndk::RGBA_8888) };
        *self.size.lock().unwrap_or_else(PoisonError::into_inner) = size;
        done(set, "size of the window")
    }
    /// In the byte order of a Windows bitmap. Black until a picture of the size
    /// of the window arrived.
    pub fn picture(&self) -> Result<([u32; 2], Vec<u8>)> {
        let size = *self.size.lock().unwrap_or_else(PoisonError::into_inner);
        let [w, h] = size.map(|v| v as usize);
        let mut bytes = vec![0; w * h * 4];
        let last = lock(&self.last);
        let Some(Image(image)) = &*last else {
            return Ok((size, bytes));
        };
        let image = image.as_ptr();
        let (mut is, mut row) = ([0; 2], 0);
        let (mut data, mut length) = (null_mut(), 0);
        // SAFETY: The image is held by the lock. Its bytes stay readable until
        // it is deleted, and `length` says how many there are.
        let all = unsafe {
            done(ndk::AImage_getWidth(image, &mut is[0]), "width")?;
            done(ndk::AImage_getHeight(image, &mut is[1]), "height")?;
            if is.map(|v| v as u32) != size {
                return Ok((size, bytes));
            }
            done(ndk::AImage_getPlaneRowStride(image, 0, &mut row), "row")?;
            let got = ndk::AImage_getPlaneData(image, 0, &mut data, &mut length);
            done(got, "pixels")?;
            std::slice::from_raw_parts(data, length as usize)
        };
        for (to, from) in bytes.chunks_exact_mut(w * 4).zip(all.chunks(row as usize)) {
            for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks().0) {
                let [r, g, b, a]: [u8; 4] = *from;
                *to = [b, g, r, a]
            }
        }
        Ok((size, bytes))
    }
}

impl HasWindowHandle for Reader {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(self.window));
        // SAFETY: The window lives as long as the reader.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: After the first call `arrived` does not run any more, so the
        // last image goes before the reader.
        unsafe {
            ndk::AImageReader_setImageListener(self.raw.as_ptr(), null_mut());
            lock(&self.last).take();
            ndk::AImageReader_delete(self.raw.as_ptr())
        }
    }
}
