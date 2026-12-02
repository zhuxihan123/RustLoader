use std::{
    ffi::{c_char, c_int, c_void, CStr},
    fs, mem,
    path::Path,
};

type Handle = *mut c_void;

#[no_mangle]
static mut memdl_open: Option<unsafe extern "C" fn(*const u8, usize, c_int) -> Handle> = None;
#[no_mangle]
static mut memdl_sym: Option<unsafe extern "C" fn(Handle, *const c_char) -> Handle> = None;
#[no_mangle]
static mut memdl_close: Option<unsafe extern "C" fn(Handle) -> c_int> = None;
#[no_mangle]
static mut memdl_error: Option<unsafe extern "C" fn() -> *const c_char> = None;

pub(super) struct Library {
    handle: Handle,
    sym: unsafe extern "C" fn(Handle, *const c_char) -> Handle,
    close: unsafe extern "C" fn(Handle) -> c_int,
    _image: Vec<u8>,
}

unsafe impl Send for Library {}

fn error(fallback: &str) -> String {
    let Some(get_error) = (unsafe { memdl_error }) else {
        return fallback.into();
    };
    let message = unsafe { get_error() };
    if message.is_null() {
        return fallback.into();
    }
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

impl Library {
    pub(super) unsafe fn new(path: &Path) -> Result<Self, String> {
        let image = fs::read(path).map_err(|err| err.to_string())?;
        Self::from_image(image, 1)
    }

    pub(super) unsafe fn from_image(image: Vec<u8>, flags: c_int) -> Result<Self, String> {
        let (Some(open), Some(sym), Some(close)) = (memdl_open, memdl_sym, memdl_close) else {
            return Err("TEFKernel memdl API slots were not populated".into());
        };
        let handle = open(image.as_ptr(), image.len(), flags);
        if handle.is_null() {
            return Err(error("memdl_open returned a null handle"));
        }
        Ok(Self {
            handle,
            sym,
            close,
            _image: image,
        })
    }

    // Callers select the function pointer type for the known module ABI symbol.
    pub(super) unsafe fn get<T: Copy>(&self, name: &[u8]) -> Result<Box<T>, String> {
        let name = CStr::from_bytes_with_nul(name).map_err(|err| err.to_string())?;
        if mem::size_of::<T>() != mem::size_of::<Handle>() {
            return Err("symbol type has an invalid size".into());
        }
        let symbol = (self.sym)(self.handle, name.as_ptr());
        if symbol.is_null() {
            return Err(error("memdl_sym returned a null symbol"));
        }
        Ok(Box::new(mem::transmute_copy(&symbol)))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { (self.close)(self.handle) };
    }
}
