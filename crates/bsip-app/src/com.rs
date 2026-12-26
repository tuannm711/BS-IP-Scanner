//! Objects of Windows, called by the place of a function in the table of the object. These places
//! are part of each interface and never change.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::core::{GUID, HRESULT};

pub type Object = *mut c_void;

pub fn check(code: HRESULT) -> Result<(), HRESULT> {
    if code < 0 {
        Err(code)
    } else {
        Ok(())
    }
}

/// An object that is let go of at the end.
pub struct Owned(pub Object);

impl Owned {
    /// SAFETY: `T` is the type of the function at this place of the table of the object.
    pub unsafe fn function<T: Copy>(&self, place: usize) -> T {
        let table = *self.0.cast::<*const *const c_void>();
        std::mem::transmute_copy(&*table.add(place))
    }

    pub fn as_a(&self, id: &GUID) -> Result<Owned, HRESULT> {
        let mut out = null_mut();
        // SAFETY: the first function of every object is `QueryInterface`.
        unsafe {
            let query: unsafe extern "system" fn(Object, *const GUID, *mut Object) -> HRESULT =
                self.function(0);
            check(query(self.0, id, &mut out))?;
        }
        Ok(Owned(out))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the third function of every object is `Release`, and this one is owned.
        unsafe {
            let release: unsafe extern "system" fn(Object) -> u32 = self.function(2);
            release(self.0);
        }
    }
}
